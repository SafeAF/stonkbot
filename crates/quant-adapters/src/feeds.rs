//! Bounded, authenticated historical acquisition. Provider responses are corrected
//! history, never evidence of the information originally available to a trader.
use crate::store::{json, now, Store};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, NaiveDate, NaiveTime, TimeZone};
use chrono_tz::America::New_York;
use quant_core::{
    calendar::{Calendar, Coverage, Session},
    data::{Bar, DatasetInput, Frequency, LicenseDeclaration},
    identity::{canonical, identity, valid_digest, valid_symbol},
    ledger::{format_micros, parse_micros},
};
use serde::{Deserialize, Serialize};
use serde_json::{json as j, Value};
use sqlx::{PgPool, Row};
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
    time::Duration,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Alpaca,
    Massive,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entitlement {
    /// Non-secret reference to an operator-reviewed subscription/rights record.
    pub reference: String,
    pub attested_at: i64,
    pub expires_at: i64,
    pub history_start: String,
    pub history_end: String,
    /// IEX or SIP for Alpaca; `stocks` for Massive.
    pub feed: String,
    pub minimum_delay_seconds: u64,
    pub license: LicenseDeclaration,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub max_requests: u32,
    pub max_pages: u32,
    pub max_page_bytes: usize,
    pub max_total_bytes: u64,
    pub max_rows: usize,
    pub minimum_interval_ms: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_requests: 100,
            max_pages: 100,
            max_page_bytes: 8 * 1024 * 1024,
            max_total_bytes: 128 * 1024 * 1024,
            max_rows: 500_000,
            minimum_interval_ms: 12_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedRequest {
    pub schema: String,
    pub provider: Provider,
    pub symbols: Vec<String>,
    pub start_date: String,
    pub end_date: String,
    pub frequency: Frequency,
    pub entitlement: Entitlement,
    pub limits: Limits,
    /// Massive has no historical exchange-calendar endpoint in this adapter;
    /// provide an independently sourced, explicit UTC calendar.
    pub calendar: Option<Calendar>,
}
impl FeedRequest {
    pub fn validate(&self, at: i64) -> Result<()> {
        let date = |s: &str| -> Result<NaiveDate> {
            quant_core::data::parse_date(s).map_err(anyhow::Error::msg)?;
            let d = NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map_err(|_| anyhow!("invalid ISO date"))?;
            if d.format("%Y-%m-%d").to_string() != s {
                bail!("dates require exact YYYY-MM-DD form");
            }
            Ok(d)
        };
        let start = date(&self.start_date)?;
        let end = date(&self.end_date)?;
        let earliest = date(&self.entitlement.history_start)?;
        let latest = date(&self.entitlement.history_end)?;
        if self.schema != "feed-request/1"
            || self.symbols.is_empty()
            || self.symbols.len() > 16
            || self.symbols.iter().any(|s| !valid_symbol(s))
            || self.symbols.iter().collect::<BTreeSet<_>>().len() != self.symbols.len()
            || start > end
            || (end - start).num_days() > 366
            || start < earliest
            || end > latest
        {
            bail!("invalid feed request schema/symbols/date bounds (maximum 367 calendar days)");
        }
        let e = &self.entitlement;
        if e.reference.is_empty()
            || e.reference.len() > 2048
            || e.attested_at < 0
            || e.attested_at > at
            || e.expires_at <= at
            || e.expires_at <= e.attested_at
            || e.license.expires_at.is_none_or(|t| t <= at)
        {
            bail!("fresh, expiring entitlement and license attestations are required");
        }
        e.license.validate(at).map_err(anyhow::Error::msg)?;
        match self.provider {
            Provider::Alpaca if !["iex", "sip"].contains(&e.feed.as_str()) => {
                bail!("Alpaca feed must be explicitly iex or sip")
            }
            Provider::Massive if e.feed != "stocks" => {
                bail!("Massive entitlement must specify stocks")
            }
            _ => {}
        }
        let end_utc = New_York
            .from_local_datetime(
                &end.succ_opt()
                    .ok_or_else(|| anyhow!("date overflow"))?
                    .and_hms_opt(0, 0, 0)
                    .unwrap(),
            )
            .single()
            .ok_or_else(|| anyhow!("ambiguous request end"))?
            .timestamp();
        if e.minimum_delay_seconds > 366 * 86400
            || end_utc
                .checked_add(i64::try_from(e.minimum_delay_seconds)?)
                .is_none_or(|t| t > at)
        {
            bail!("requested interval violates attested delay or contains an incomplete day");
        }
        let l = &self.limits;
        if l.max_requests == 0
            || l.max_requests > 1000
            || l.max_pages == 0
            || l.max_pages > 1000
            || l.max_page_bytes == 0
            || l.max_page_bytes > 16 * 1024 * 1024
            || l.max_total_bytes == 0
            || l.max_total_bytes > 256 * 1024 * 1024
            || l.max_rows == 0
            || l.max_rows > 2_000_000
            || !(300..=60_000).contains(&l.minimum_interval_ms)
            || (self.provider == Provider::Massive && l.minimum_interval_ms < 12_000)
        {
            bail!("acquisition limits exceed bounded policy");
        }
        if let Some(c) = &self.calendar {
            validate_calendar(c, self, at)?;
        }
        if self.provider == Provider::Massive && self.calendar.is_none() {
            bail!("Massive acquisition requires an explicit licensed historical session calendar");
        }
        Ok(())
    }
    pub fn id(&self) -> Result<String> {
        identity("feed-acquisition/1", self).map_err(anyhow::Error::msg)
    }
}

/// Only constructors in this module can create HTTP destinations. Page tokens
/// are query values, never URLs. Massive next_url is validated and only its
/// opaque cursor is reused with the original fixed request.
#[derive(Debug, Clone)]
pub struct HttpRequest {
    provider: Provider,
    url: String,
}
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub received_at: i64,
}
pub trait Transport {
    fn get<'a>(
        &'a mut self,
        request: &'a HttpRequest,
        limit: usize,
    ) -> Pin<Box<dyn Future<Output = Result<HttpResponse>> + Send + 'a>>;
}

/// Secrets deliberately have no Serialize or Debug implementation. Callers
/// supply them explicitly; this module never searches files or environment.
pub struct Credentials {
    key: String,
    secret: Option<String>,
}
impl Credentials {
    pub fn alpaca(key: String, secret: String) -> Result<Self> {
        validate_secret(&key)?;
        validate_secret(&secret)?;
        Ok(Self {
            key,
            secret: Some(secret),
        })
    }
    pub fn massive(key: String) -> Result<Self> {
        validate_secret(&key)?;
        Ok(Self { key, secret: None })
    }
}
fn validate_secret(s: &str) -> Result<()> {
    if s.is_empty() || s.len() > 4096 || !s.bytes().all(|b| (33..=126).contains(&b)) {
        bail!("invalid credential encoding");
    }
    Ok(())
}
pub struct HttpsTransport {
    client: reqwest::Client,
    credentials: Credentials,
}
impl HttpsTransport {
    pub fn new(credentials: Credentials) -> Result<Self> {
        Ok(Self {
            client: reqwest::Client::builder()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(45))
                .user_agent("kerrco-quant/0.1 bounded historical acquisition")
                .build()
                .map_err(|_| anyhow!("cannot initialize HTTPS client"))?,
            credentials,
        })
    }
}
impl Transport for HttpsTransport {
    fn get<'a>(
        &'a mut self,
        r: &'a HttpRequest,
        limit: usize,
    ) -> Pin<Box<dyn Future<Output = Result<HttpResponse>> + Send + 'a>> {
        Box::pin(async move {
            check_destination(&r.url, &r.provider)?;
            let mut req = self.client.get(&r.url).header("accept", "application/json");
            match r.provider {
                Provider::Alpaca => {
                    req = req.header("APCA-API-KEY-ID", &self.credentials.key).header(
                        "APCA-API-SECRET-KEY",
                        self.credentials
                            .secret
                            .as_ref()
                            .ok_or_else(|| anyhow!("Alpaca needs two credentials"))?,
                    );
                }
                Provider::Massive => req = req.bearer_auth(&self.credentials.key),
            }
            let mut res = req.send().await.map_err(|_| {
                anyhow!("provider HTTPS request failed; URL and credentials suppressed")
            })?;
            let status = res.status().as_u16();
            if res.content_length().is_some_and(|n| n > limit as u64) {
                bail!("provider response exceeds byte bound");
            }
            let mut body = Vec::new();
            while let Some(chunk) = res
                .chunk()
                .await
                .map_err(|_| anyhow!("provider response read failed"))?
            {
                if body
                    .len()
                    .checked_add(chunk.len())
                    .is_none_or(|n| n > limit)
                {
                    bail!("provider response exceeds byte bound");
                }
                body.extend_from_slice(&chunk);
            }
            Ok(HttpResponse {
                status,
                body,
                received_at: now(),
            })
        })
    }
}
fn check_destination(raw: &str, provider: &Provider) -> Result<()> {
    let url = reqwest::Url::parse(raw).map_err(|_| anyhow!("invalid provider destination"))?;
    let host = match provider {
        Provider::Alpaca => ["data.alpaca.markets", "paper-api.alpaca.markets"].as_slice(),
        Provider::Massive => ["api.massive.com"].as_slice(),
    };
    if url.scheme() != "https"
        || !host.contains(&url.host_str().unwrap_or(""))
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url
            .query_pairs()
            .any(|(k, _)| ["apiKey", "apikey", "api_key", "token", "key"].contains(&k.as_ref()))
    {
        bail!("provider destination is outside the fixed HTTPS allowlist");
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub phase: String,
    pub symbol_index: usize,
    pub token: Option<String>,
}
impl Cursor {
    fn first(r: &FeedRequest) -> Self {
        Self {
            phase: if r.provider == Provider::Alpaca && r.calendar.is_none() {
                "calendar"
            } else {
                "bars"
            }
            .into(),
            symbol_index: 0,
            token: None,
        }
    }
    fn validate(&self, r: &FeedRequest) -> Result<()> {
        if !["calendar", "bars", "actions", "splits", "dividends", "done"]
            .contains(&self.phase.as_str())
            || self.symbol_index >= r.symbols.len()
            || self
                .token
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 4096 || s.chars().any(char::is_control))
        {
            bail!("invalid acquisition cursor");
        }
        Ok(())
    }
}
fn endpoint(r: &FeedRequest, c: &Cursor) -> Result<HttpRequest> {
    c.validate(r)?;
    let symbols = r.symbols.join(",");
    let start = NaiveDate::parse_from_str(&r.start_date, "%Y-%m-%d")?;
    let end = NaiveDate::parse_from_str(&r.end_date, "%Y-%m-%d")?;
    let midnight = |d: NaiveDate| -> Result<DateTime<chrono_tz::Tz>> {
        New_York
            .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
            .single()
            .ok_or_else(|| anyhow!("ambiguous source date boundary"))
    };
    let start_rfc3339 = midnight(start)?.to_rfc3339();
    let end_rfc3339 = (midnight(end.succ_opt().ok_or_else(|| anyhow!("date overflow"))?)?
        - chrono::Duration::seconds(1))
    .to_rfc3339();
    let (base, mut q) = match (&r.provider, c.phase.as_str()) {
        (Provider::Alpaca, "calendar") => (
            "https://paper-api.alpaca.markets/v2/calendar".into(),
            vec![("start", r.start_date.clone()), ("end", r.end_date.clone())],
        ),
        (Provider::Alpaca, "bars") => (
            "https://data.alpaca.markets/v2/stocks/bars".into(),
            vec![
                ("symbols", symbols),
                ("timeframe", "5Min".into()),
                ("start", start_rfc3339),
                ("end", end_rfc3339),
                ("limit", "10000".into()),
                ("adjustment", "raw".into()),
                ("asof", "-".into()),
                ("feed", r.entitlement.feed.clone()),
                ("sort", "asc".into()),
            ],
        ),
        (Provider::Alpaca, "actions") => (
            "https://data.alpaca.markets/v1/corporate-actions".into(),
            vec![
                ("symbols", symbols),
                ("start", r.start_date.clone()),
                ("end", r.end_date.clone()),
                ("limit", "1000".into()),
                ("sort", "asc".into()),
            ],
        ),
        (Provider::Massive, "bars") => (
            format!(
                "https://api.massive.com/v2/aggs/ticker/{}/range/5/minute/{}/{}",
                r.symbols[c.symbol_index], r.start_date, r.end_date
            ),
            vec![
                ("adjusted", "false".into()),
                ("sort", "asc".into()),
                ("limit", "50000".into()),
            ],
        ),
        (Provider::Massive, "splits") => (
            "https://api.massive.com/stocks/v1/splits".into(),
            vec![
                ("ticker", r.symbols[c.symbol_index].clone()),
                ("execution_date.gte", r.start_date.clone()),
                ("execution_date.lte", r.end_date.clone()),
                ("limit", "5000".into()),
                ("sort", "execution_date.asc".into()),
            ],
        ),
        (Provider::Massive, "dividends") => (
            "https://api.massive.com/stocks/v1/dividends".into(),
            vec![
                ("ticker", r.symbols[c.symbol_index].clone()),
                ("ex_dividend_date.gte", r.start_date.clone()),
                ("ex_dividend_date.lte", r.end_date.clone()),
                ("limit", "5000".into()),
                ("sort", "ex_dividend_date.asc".into()),
            ],
        ),
        _ => bail!("unsupported acquisition cursor/provider"),
    };
    if let Some(token) = &c.token {
        q.push((
            if r.provider == Provider::Alpaca {
                "page_token"
            } else {
                "cursor"
            },
            token.clone(),
        ));
    }
    let mut url = reqwest::Url::parse(&base)?;
    url.query_pairs_mut().extend_pairs(q);
    check_destination(url.as_str(), &r.provider)?;
    Ok(HttpRequest {
        provider: r.provider.clone(),
        url: url.to_string(),
    })
}

fn next_cursor(r: &FeedRequest, c: &Cursor, v: &Value) -> Result<Cursor> {
    let token = if r.provider == Provider::Alpaca {
        match v.get("next_page_token") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            _ => bail!("invalid provider page token"),
        }
    } else {
        match v.get("next_url") {
            None | Some(Value::Null) => None,
            Some(Value::String(raw)) => {
                check_destination(raw, &r.provider)?;
                let next = reqwest::Url::parse(raw)?;
                let original = reqwest::Url::parse(&endpoint(r, c)?.url)?;
                if next.path() != original.path() {
                    bail!("provider next_url changes endpoint");
                }
                let cursors: Vec<_> = next
                    .query_pairs()
                    .filter(|(k, _)| k == "cursor")
                    .map(|(_, v)| v.into_owned())
                    .collect();
                if cursors.len() != 1 {
                    bail!("Massive next_url must contain one cursor");
                }
                Some(cursors[0].clone())
            }
            _ => bail!("invalid provider pagination URL"),
        }
    };
    if let Some(token) = token {
        let mut next = c.clone();
        next.token = Some(token);
        next.validate(r)?;
        if next == *c {
            bail!("provider returned a repeated pagination cursor");
        }
        return Ok(next);
    }
    let mut next = c.clone();
    next.token = None;
    next.phase = match (&r.provider, c.phase.as_str()) {
        (Provider::Alpaca, "calendar") => "bars".into(),
        (Provider::Alpaca, "bars") => "actions".into(),
        (Provider::Alpaca, "actions") => "done".into(),
        (Provider::Massive, "bars" | "splits" | "dividends")
            if c.symbol_index + 1 < r.symbols.len() =>
        {
            next.symbol_index += 1;
            c.phase.clone()
        }
        (Provider::Massive, "bars") => {
            next.symbol_index = 0;
            "splits".into()
        }
        (Provider::Massive, "splits") => {
            next.symbol_index = 0;
            "dividends".into()
        }
        (Provider::Massive, "dividends") => "done".into(),
        _ => bail!("invalid completed cursor"),
    };
    Ok(next)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcquisitionOutput {
    pub schema: String,
    pub acquisition_id: String,
    pub input_hash: String,
    pub calendar_hash: String,
    pub provenance_hash: String,
    pub coverage: Coverage,
    pub action_records: usize,
    pub qualified: bool,
    pub limitations: Vec<String>,
}

/// Register a reviewable bounded acquisition without credentials or network I/O.
pub async fn register(pool: &PgPool, request: &FeedRequest) -> Result<String> {
    request.validate(now())?;
    let id = request.id()?;
    sqlx::query("INSERT INTO quant.acquisitions(id,request,cursor) VALUES($1,$2,$3) ON CONFLICT(id) DO NOTHING")
        .bind(&id).bind(serde_json::to_value(request)?).bind(serde_json::to_value(Cursor::first(request))?).execute(pool).await?;
    let saved: Value = sqlx::query_scalar("SELECT request FROM quant.acquisitions WHERE id=$1")
        .bind(&id)
        .fetch_one(pool)
        .await?;
    if saved != serde_json::to_value(request)? {
        bail!("acquisition identity conflict");
    }
    Ok(id)
}

/// Preregisters exact sanitized request before the first network operation.
/// All counters persist across failure/resume, and every accepted checkpoint is
/// fenced in the same transaction as the raw response receipt.
pub async fn acquire<T: Transport>(
    pool: &PgPool,
    store: &Store,
    request: &FeedRequest,
    transport: &mut T,
) -> Result<AcquisitionOutput> {
    let id = register(pool, request).await?;
    let current =
        sqlx::query("SELECT request,state,output_hash FROM quant.acquisitions WHERE id=$1")
            .bind(&id)
            .fetch_one(pool)
            .await?;
    if current.get::<Value, _>("request") != serde_json::to_value(request)? {
        bail!("acquisition identity conflict");
    }
    if current.get::<String, _>("state") == "completed" {
        let hash: String = current.try_get("output_hash")?;
        return json(&store.object(&hash)?);
    }
    let owner = format!("feed-{}", crate::store::unique());
    let claimed=sqlx::query("UPDATE quant.acquisitions SET state='running',lease_owner=$2,lease_until=clock_timestamp()+interval '180 seconds',fence=fence+1,failure=NULL,updated_at=clock_timestamp() WHERE id=$1 AND state<>'completed' AND (lease_until IS NULL OR lease_until<=clock_timestamp()) RETURNING fence")
        .bind(&id).bind(&owner).fetch_optional(pool).await?.ok_or_else(||anyhow!("acquisition has an active lease"))?;
    let fence: i64 = claimed.get("fence");
    let result = acquire_owned(pool, store, request, transport, &id, &owner, fence).await;
    if result.is_err() {
        // Provider error bodies, URLs and secrets never enter the failure field.
        sqlx::query("UPDATE quant.acquisitions SET state='failed',failure='bounded acquisition failed; inspect retained page receipts',lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND lease_owner=$2 AND fence=$3 AND state='running'")
            .bind(&id).bind(&owner).bind(fence).execute(pool).await?;
    }
    result
}

async fn acquire_owned<T: Transport>(
    pool: &PgPool,
    store: &Store,
    r: &FeedRequest,
    transport: &mut T,
    id: &str,
    owner: &str,
    fence: i64,
) -> Result<AcquisitionOutput> {
    // Reserve a worst-case response allowance for every sent request, including
    // disconnected/oversized responses that have no complete receipt. A failed
    // transfer must not reset the total byte budget through repeated resumes.
    let page_allowance = r
        .limits
        .max_page_bytes
        .min(usize::try_from(r.limits.max_total_bytes)?);
    let byte_bounded_requests = r.limits.max_total_bytes / u64::try_from(page_allowance)?;
    let request_allowance = u64::from(r.limits.max_requests).min(byte_bounded_requests);
    loop {
        r.validate(now())?;
        let row=sqlx::query("SELECT cursor,requests_used,bytes_received,(SELECT count(*) FROM quant.acquisition_pages p WHERE p.acquisition_id=a.id) AS pages FROM quant.acquisitions a WHERE id=$1 AND lease_owner=$2 AND fence=$3 AND lease_until>clock_timestamp() AND state='running'")
            .bind(id).bind(owner).bind(fence).fetch_optional(pool).await?.ok_or_else(||anyhow!("acquisition lease expired"))?;
        let cursor: Cursor = serde_json::from_value(row.get("cursor"))?;
        cursor.validate(r)?;
        if cursor.phase == "done" {
            break;
        }
        if row.get::<i64, _>("pages") >= i64::from(r.limits.max_pages) {
            bail!("acquisition page budget exhausted");
        }
        if u64::try_from(row.get::<i32, _>("requests_used"))? >= request_allowance {
            bail!("acquisition request/worst-case byte budget exhausted");
        }
        if row.get::<i32, _>("requests_used") > 0 && r.limits.minimum_interval_ms <= 45_000 {
            tokio::time::sleep(Duration::from_millis(r.limits.minimum_interval_ms)).await;
        }
        let reservation = sqlx::query("SELECT * FROM quant.reserve_feed_request($1,$2,$3)")
            .bind(id)
            .bind(owner)
            .bind(fence)
            .fetch_one(pool)
            .await?;
        let Some(ordinal): Option<i32> = reservation.get("request_ordinal") else {
            bail!("provider database rate/day quota unavailable; request remains retryable after UTC epoch {}",reservation.get::<Option<i64>,_>("retry_at").unwrap_or(0));
        };
        let remaining =
            r.limits.max_total_bytes - u64::try_from(reservation.get::<i64, _>("bytes_received"))?;
        let response = transport
            .get(
                &endpoint(r, &cursor)?,
                page_allowance.min(usize::try_from(remaining)?),
            )
            .await?;
        if response.body.len() > r.limits.max_page_bytes
            || response.body.len() as u64 > remaining
            || response.received_at < 0
        {
            bail!("transport exceeded acquisition bound");
        }
        r.validate(response.received_at)?;
        let raw_hash = store.publish(&response.body)?;
        let parsed = (|| -> Result<Cursor> {
            if response.status != 200 {
                bail!(
                    "provider HTTP status {}; response retained",
                    response.status
                );
            }
            let v: Value = json(&response.body)?;
            validate_page(r, &cursor, &v, response.received_at)?;
            next_cursor(r, &cursor, &v)
        })();
        let mut tx = pool.begin().await?;
        let accepted = parsed.is_ok();
        let out = parsed.as_ref().ok().map(serde_json::to_value).transpose()?;
        let update=sqlx::query("UPDATE quant.acquisitions SET bytes_received=bytes_received+$4,cursor=COALESCE($5,cursor),lease_until=clock_timestamp()+interval '180 seconds',updated_at=clock_timestamp() WHERE id=$1 AND lease_owner=$2 AND fence=$3 AND lease_until>clock_timestamp() AND state='running'")
            .bind(id).bind(owner).bind(fence).bind(i64::try_from(response.body.len())?).bind(&out).execute(&mut *tx).await?;
        if update.rows_affected() != 1 {
            bail!("stale acquisition worker cannot checkpoint");
        }
        sqlx::query("INSERT INTO quant.acquisition_pages(acquisition_id,request_ordinal,cursor_in,cursor_out,raw_hash,status,bytes,received_at,accepted) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(id).bind(ordinal).bind(serde_json::to_value(&cursor)?).bind(out).bind(&raw_hash).bind(i32::from(response.status))
            .bind(i64::try_from(response.body.len())?).bind(response.received_at).bind(accepted).execute(&mut *tx).await?;
        tx.commit().await?;
        parsed?;
    }
    let rows=sqlx::query("SELECT cursor_in,raw_hash,received_at FROM quant.acquisition_pages WHERE acquisition_id=$1 AND accepted ORDER BY request_ordinal").bind(id).fetch_all(pool).await?;
    let mut pages = vec![];
    for row in rows {
        let cursor: Cursor = serde_json::from_value(row.get("cursor_in"))?;
        let hash: String = row.get("raw_hash");
        pages.push((
            cursor,
            hash.clone(),
            row.get::<i64, _>("received_at"),
            json::<Value>(&store.object(&hash)?)?,
        ));
    }
    let (input, calendar, coverage, action_records) = assemble(r, &pages)?;
    let input_hash = store.publish(&canonical(&input).map_err(anyhow::Error::msg)?)?;
    let calendar_hash = store.publish(&canonical(&calendar).map_err(anyhow::Error::msg)?)?;
    let provenance = j!({"schema":"feed-provenance/1","acquisition_id":id,"request":r,"pages":pages.iter().map(|(c,h,t,_)|j!({"cursor":c,"raw_hash":h,"received_at":t})).collect::<Vec<_>>(),"input_hash":input_hash,"calendar_hash":calendar_hash,"qualified":false});
    let provenance_hash = store.publish(&canonical(&provenance).map_err(anyhow::Error::msg)?)?;
    let output=AcquisitionOutput{schema:"feed-output/1".into(),acquisition_id:id.into(),input_hash,calendar_hash,provenance_hash,coverage,action_records,qualified:false,
        limitations:vec!["Authenticated source acquisition is not independent data qualification or historical point-in-time evidence.".into(),
        "Raw, unadjusted five-minute trades are filtered to declared regular sessions and resampled only from complete five-minute intervals. No missing bars are forward-filled.".into(),
        "Corporate-action endpoint snapshots do not prove absence of actions; replay remains blocked until a separate action-free attestation or supported action model exists.".into()]};
    let hash = store.publish(&canonical(&output).map_err(anyhow::Error::msg)?)?;
    let updated=sqlx::query("UPDATE quant.acquisitions SET state='completed',output_hash=$4,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND lease_owner=$2 AND fence=$3 AND lease_until>clock_timestamp() AND state='running'")
        .bind(id).bind(owner).bind(fence).bind(hash).execute(pool).await?;
    if updated.rows_affected() != 1 {
        bail!("stale acquisition worker cannot publish completed output");
    }
    Ok(output)
}

fn validate_calendar(c: &Calendar, r: &FeedRequest, at: i64) -> Result<()> {
    c.validate(at).map_err(anyhow::Error::msg)?;
    if c.sessions
        .iter()
        .any(|s| s.date < r.start_date || s.date > r.end_date || (s.close - s.open) % 300 != 0)
    {
        bail!("calendar extends outside request or has a non-five-minute regular session");
    }
    Ok(())
}
fn calendar_from_page(r: &FeedRequest, v: &Value, at: i64) -> Result<Calendar> {
    #[derive(Deserialize)]
    struct Day {
        date: String,
        open: String,
        close: String,
    }
    let days: Vec<Day> = serde_json::from_value(v.clone())?;
    let mut sessions = vec![];
    for d in days {
        let date = NaiveDate::parse_from_str(&d.date, "%Y-%m-%d")?;
        let to_utc = |s: &str| -> Result<i64> {
            let t = NaiveTime::parse_from_str(s, "%H:%M")?;
            Ok(New_York
                .from_local_datetime(&date.and_time(t))
                .single()
                .ok_or_else(|| anyhow!("ambiguous/nonexistent calendar time"))?
                .timestamp())
        };
        sessions.push(Session {
            date: d.date,
            open: to_utc(&d.open)?,
            close: to_utc(&d.close)?,
        });
    }
    let c = Calendar {
        schema: "session-calendar/1".into(),
        name: "Alpaca US regular-session calendar".into(),
        timezone_reference:
            "America/New_York (chrono-tz IANA database; source local open/close converted to UTC)"
                .into(),
        source_reference: "https://paper-api.alpaca.markets/v2/calendar".into(),
        license: r.entitlement.license.clone(),
        sessions,
    };
    validate_calendar(&c, r, at)?;
    Ok(c)
}
fn decimal(v: &Value) -> Result<String> {
    let raw = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => bail!("provider price must be a decimal"),
    };
    let (mantissa, exp) = if let Some((m, e)) = raw.split_once(['e', 'E']) {
        (
            m,
            e.parse::<i32>()
                .map_err(|_| anyhow!("invalid decimal exponent"))?,
        )
    } else {
        (raw.as_str(), 0)
    };
    if exp.unsigned_abs() > 18 {
        bail!("provider decimal exponent outside bound");
    }
    let negative = mantissa.starts_with('-');
    let m = mantissa.strip_prefix('-').unwrap_or(mantissa);
    let (whole, frac) = m.split_once('.').unwrap_or((m, ""));
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
        || whole.len() + frac.len() > 40
    {
        bail!("invalid provider decimal");
    }
    let mut digits = format!("{whole}{frac}");
    let scale = i32::try_from(frac.len())? - exp;
    if scale > 6 {
        let remove = usize::try_from(scale - 6)?;
        if remove > digits.len() || !digits[digits.len() - remove..].bytes().all(|b| b == b'0') {
            bail!("provider decimal exceeds exact six-place accounting precision");
        }
        digits.truncate(digits.len() - remove);
    } else if scale < 6 {
        digits.extend(std::iter::repeat_n('0', usize::try_from(6 - scale)?));
    }
    let mut micros: i128 = digits
        .parse()
        .map_err(|_| anyhow!("provider decimal overflow"))?;
    if negative {
        micros = -micros;
    }
    if micros <= 0 || i64::try_from(micros).is_err() {
        bail!("provider price outside positive Parquet accounting bound");
    }
    Ok(format_micros(micros))
}
fn whole_volume(v: &Value) -> Result<u64> {
    if let Some(n) = v.as_u64() {
        if n > i64::MAX as u64 {
            bail!("provider volume exceeds Parquet integer bound");
        }
        return Ok(n);
    }
    let f = v
        .as_f64()
        .ok_or_else(|| anyhow!("provider volume is not numeric"))?;
    if !f.is_finite() || f < 0.0 || f.fract() != 0.0 || f > 9_007_199_254_740_991.0 {
        bail!("provider volume must be an exact whole-share integer");
    }
    Ok(f as u64)
}
fn action_count(r: &FeedRequest, c: &Cursor, v: &Value) -> Result<usize> {
    if r.provider == Provider::Alpaca {
        let obj = v
            .get("corporate_actions")
            .and_then(Value::as_object)
            .ok_or_else(|| anyhow!("missing corporate_actions object"))?;
        let mut count = 0usize;
        for values in obj.values() {
            let entries = values
                .as_array()
                .ok_or_else(|| anyhow!("invalid action group"))?;
            count = count
                .checked_add(entries.len())
                .ok_or_else(|| anyhow!("action count overflow"))?;
        }
        Ok(count)
    } else {
        let rows = v
            .get("results")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("missing corporate-action results"))?;
        for row in rows {
            if row.get("ticker").and_then(Value::as_str) != Some(&r.symbols[c.symbol_index]) {
                bail!("corporate-action ticker differs from request");
            }
        }
        Ok(rows.len())
    }
}
fn validate_page(r: &FeedRequest, c: &Cursor, v: &Value, at: i64) -> Result<()> {
    if c.phase == "calendar" {
        calendar_from_page(r, v, at)?;
    } else if c.phase == "bars" {
        source_bars(r, c, v)?;
    } else if action_count(r, c, v)? > r.limits.max_rows {
        bail!("corporate-action page exceeds row bound");
    }
    Ok(())
}
#[derive(Debug, Clone)]
struct SourceBar {
    symbol: String,
    start: i64,
    prices: [String; 4],
    volume: u64,
}
fn source_bars(r: &FeedRequest, c: &Cursor, v: &Value) -> Result<Vec<SourceBar>> {
    let mut out = vec![];
    let boundary = |date: NaiveDate| -> Result<i64> {
        Ok(New_York
            .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
            .single()
            .ok_or_else(|| anyhow!("ambiguous source date boundary"))?
            .timestamp())
    };
    let first = boundary(NaiveDate::parse_from_str(&r.start_date, "%Y-%m-%d")?)?;
    let last = boundary(
        NaiveDate::parse_from_str(&r.end_date, "%Y-%m-%d")?
            .succ_opt()
            .ok_or_else(|| anyhow!("date overflow"))?,
    )?;
    let mut add = |symbol: &str, b: &Value| -> Result<()> {
        if !r.symbols.iter().any(|s| s == symbol) {
            bail!("provider returned an unrequested symbol");
        }
        let start = if r.provider == Provider::Alpaca {
            let raw = b
                .get("t")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("missing bar timestamp"))?;
            let d = DateTime::parse_from_rfc3339(raw)?;
            if d.timestamp_subsec_nanos() != 0 {
                bail!("bar timestamp does not align to whole seconds");
            }
            d.timestamp()
        } else {
            let ms = b
                .get("t")
                .and_then(Value::as_i64)
                .ok_or_else(|| anyhow!("invalid millisecond bar time"))?;
            if ms % 1000 != 0 {
                bail!("bar timestamp has subsecond precision");
            }
            ms / 1000
        };
        if start < 0 || start % 300 != 0 || start < first || start >= last {
            bail!("source bar is not a five-minute interval");
        }
        let price = |name: &str| {
            decimal(
                b.get(name)
                    .ok_or_else(|| anyhow!("missing provider price"))?,
            )
        };
        let prices = [price("o")?, price("h")?, price("l")?, price("c")?];
        let vals = prices
            .iter()
            .map(|p| parse_micros(p).map_err(anyhow::Error::msg))
            .collect::<Result<Vec<_>>>()?;
        if vals[2] > vals[1]
            || vals[0] < vals[2]
            || vals[0] > vals[1]
            || vals[3] < vals[2]
            || vals[3] > vals[1]
        {
            bail!("invalid provider OHLC relationship");
        }
        let volume = whole_volume(
            b.get("v")
                .ok_or_else(|| anyhow!("missing provider volume"))?,
        )?;
        out.push(SourceBar {
            symbol: symbol.into(),
            start,
            prices,
            volume,
        });
        if out.len() > r.limits.max_rows {
            bail!("source response exceeds row bound");
        }
        Ok(())
    };
    if r.provider == Provider::Alpaca {
        let bars = v
            .get("bars")
            .and_then(Value::as_object)
            .ok_or_else(|| anyhow!("missing provider bars object"))?;
        for (symbol, rows) in bars {
            for b in rows
                .as_array()
                .ok_or_else(|| anyhow!("invalid provider bars array"))?
            {
                add(symbol, b)?;
            }
        }
    } else {
        if v.get("adjusted").and_then(Value::as_bool) != Some(false) {
            bail!("Massive response must confirm unadjusted prices");
        }
        if v.get("ticker").and_then(Value::as_str) != Some(&r.symbols[c.symbol_index]) {
            bail!("Massive response ticker mismatch");
        }
        for b in v
            .get("results")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("missing provider aggregate results"))?
        {
            add(&r.symbols[c.symbol_index], b)?;
        }
    }
    Ok(out)
}
type Page = (Cursor, String, i64, Value);
fn assemble(r: &FeedRequest, pages: &[Page]) -> Result<(DatasetInput, Calendar, Coverage, usize)> {
    let mut calendar = r.calendar.clone();
    let mut sources = BTreeMap::new();
    let mut actions = 0usize;
    for (cursor, _, at, v) in pages {
        match cursor.phase.as_str() {
            "calendar" => {
                if calendar.is_some() {
                    bail!("duplicate source calendar");
                }
                calendar = Some(calendar_from_page(r, v, *at)?);
            }
            "bars" => {
                for bar in source_bars(r, cursor, v)? {
                    let key = (bar.symbol.clone(), bar.start);
                    if let Some(old) = sources.insert(key, bar.clone()) {
                        if old.prices != bar.prices || old.volume != bar.volume {
                            bail!("conflicting source bar across pages");
                        }
                    }
                    if sources.len() > r.limits.max_rows {
                        bail!("acquisition total row bound exceeded");
                    }
                }
            }
            _ => {
                actions = actions
                    .checked_add(action_count(r, cursor, v)?)
                    .ok_or_else(|| anyhow!("action count overflow"))?;
                if actions > r.limits.max_rows {
                    bail!("acquisition corporate-action row bound exceeded");
                }
            }
        }
    }
    let calendar = calendar.ok_or_else(|| anyhow!("source calendar missing"))?;
    validate_calendar(&calendar, r, now())?;
    let mut bars = vec![];
    for symbol in &r.symbols {
        for s in &calendar.sessions {
            let mut start = s.open;
            while start < s.close {
                let end = if r.frequency == Frequency::Daily {
                    s.close
                } else {
                    (start + r.frequency.seconds()).min(s.close)
                };
                let mut pieces = vec![];
                let mut t = start;
                while t < end {
                    if let Some(b) = sources.get(&(symbol.clone(), t)) {
                        pieces.push(b);
                    }
                    t += 300;
                }
                if pieces.len() == usize::try_from((end - start) / 300)? {
                    let high = pieces
                        .iter()
                        .map(|b| parse_micros(&b.prices[1]).map_err(anyhow::Error::msg))
                        .collect::<Result<Vec<_>>>()?
                        .into_iter()
                        .max()
                        .unwrap();
                    let low = pieces
                        .iter()
                        .map(|b| parse_micros(&b.prices[2]).map_err(anyhow::Error::msg))
                        .collect::<Result<Vec<_>>>()?
                        .into_iter()
                        .min()
                        .unwrap();
                    let volume = pieces.iter().try_fold(0u64, |a, b| {
                        a.checked_add(b.volume)
                            .ok_or_else(|| anyhow!("aggregate volume overflow"))
                    })?;
                    bars.push(Bar {
                        symbol: symbol.clone(),
                        session: s.date.clone(),
                        start,
                        end,
                        available_at: end,
                        open: pieces[0].prices[0].clone(),
                        high: format_micros(high),
                        low: format_micros(low),
                        close: pieces.last().unwrap().prices[3].clone(),
                        volume,
                    });
                }
                start = end;
            }
        }
    }
    if bars.is_empty() {
        bail!("no complete regular-session bars; source pages retained");
    }
    // Calendar.coverage derives symbols from observed rows. Explicitly reject a
    // totally absent requested symbol rather than concealing its missing grid.
    if r.symbols
        .iter()
        .any(|s| !bars.iter().any(|b| &b.symbol == s))
    {
        bail!("a requested symbol has no complete regular-session bars");
    }
    let mut input = DatasetInput {
        schema: "dataset-input/1".into(),
        frequency: r.frequency,
        availability_basis: "provider_corrected_history".into(),
        calendar_reference: identity("feed-calendar/1", &calendar).map_err(anyhow::Error::msg)?,
        corporate_action_basis: if actions > 0 {
            "actions_present"
        } else {
            "unknown"
        }
        .into(),
        price_adjustment: "unadjusted".into(),
        license: r.entitlement.license.clone(),
        bars,
    };
    input.normalize(now()).map_err(anyhow::Error::msg)?;
    let coverage = calendar
        .coverage(&input.bars, r.frequency, now())
        .map_err(anyhow::Error::msg)?;
    Ok((input, calendar, coverage, actions))
}

/// Retrieve the normalized import contract after acquisition. The parent
/// service imports it through the existing immutable dataset registry.
pub fn input(store: &Store, output: &AcquisitionOutput) -> Result<DatasetInput> {
    if !valid_digest(&output.input_hash) || !valid_digest(&output.acquisition_id) {
        bail!("invalid feed output identity");
    }
    json(&store.object(&output.input_hash)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> FeedRequest {
        FeedRequest {
            schema: "feed-request/1".into(),
            provider: Provider::Alpaca,
            symbols: vec!["SPY".into()],
            start_date: "2024-03-08".into(),
            end_date: "2024-03-11".into(),
            frequency: Frequency::Hourly,
            entitlement: Entitlement {
                reference: "offline test only".into(),
                attested_at: 0,
                expires_at: 4_000_000_000,
                history_start: "2024-01-01".into(),
                history_end: "2024-12-31".into(),
                feed: "iex".into(),
                minimum_delay_seconds: 900,
                license: LicenseDeclaration {
                    source: "offline fixture".into(),
                    reference: "synthetic; not provider evidence".into(),
                    permitted_use: "test".into(),
                    storage_permitted: true,
                    research_permitted: true,
                    ai_use_permitted: false,
                    redistribution_permitted: false,
                    expires_at: Some(4_000_000_000),
                },
            },
            limits: Limits::default(),
            calendar: None,
        }
    }
    #[test]
    fn calendar_dst_early_close_and_entitlement_bounds() {
        let r = request();
        r.validate(2_000_000_000).unwrap();
        let v = j!([{"date":"2024-03-08","open":"09:30","close":"16:00"},{"date":"2024-03-11","open":"09:30","close":"13:00"}]);
        let c = calendar_from_page(&r, &v, 2_000_000_000).unwrap();
        assert_eq!(c.sessions[0].open, 1_709_908_200);
        assert_eq!(c.sessions[1].open, 1_710_163_800);
        assert_eq!(c.sessions[1].close - c.sessions[1].open, 12600);
        let mut bad = r.clone();
        bad.entitlement.expires_at = 1;
        assert!(bad.validate(2_000_000_000).is_err());
        bad = r.clone();
        bad.entitlement.license.expires_at = None;
        assert!(bad.validate(2_000_000_000).is_err());
        bad = r;
        bad.start_date = "2020-01-01".into();
        assert!(bad.validate(2_000_000_000).is_err());
    }
    #[test]
    fn endpoints_cannot_be_redirected_by_provider_page() {
        let mut r = request();
        r.provider = Provider::Massive;
        r.entitlement.feed = "stocks".into();
        let c = Cursor {
            phase: "bars".into(),
            symbol_index: 0,
            token: None,
        };
        for url in ["https://evil.test/path?cursor=x","http://api.massive.com/path?cursor=x","https://api.massive.com:444/path?cursor=x","https://api.massive.com/v2/aggs/ticker/SPY/range/5/minute/2024-03-08/2024-03-11?cursor=x&apiKey=secret"] {
            assert!(next_cursor(&r,&c,&j!({"next_url":url})).is_err());
        }
        let mut url = endpoint(&r, &c).unwrap().url;
        url.push_str("&cursor=safe");
        assert_eq!(
            next_cursor(&r, &c, &j!({"next_url":url}))
                .unwrap()
                .token
                .as_deref(),
            Some("safe")
        );
        assert!(check_destination(
            "https://user@data.alpaca.markets/v2/stocks/bars",
            &Provider::Alpaca
        )
        .is_err());
    }
    #[test]
    fn exact_decimal_and_volume_conversion() {
        assert_eq!(decimal(&j!("1e2")).unwrap(), "100.000000");
        assert_eq!(decimal(&j!("123.1234560")).unwrap(), "123.123456");
        assert!(decimal(&j!("0.0000001")).is_err());
        assert!(decimal(&j!("1e100")).is_err());
        assert!(decimal(&j!("1e-2147483648")).is_err());
        assert!(decimal(&j!("--10")).is_err());
        assert_eq!(whole_volume(&j!(100.0)).unwrap(), 100);
        assert!(whole_volume(&j!(1.5)).is_err());
    }
    #[test]
    fn complete_regular_session_resampling_does_not_fill_missing_bars() {
        let mut r = request();
        r.start_date = "2024-03-08".into();
        r.end_date = r.start_date.clone();
        r.frequency = Frequency::Hourly;
        let cv = j!([{"date":"2024-03-08","open":"09:30","close":"11:30"}]);
        let c = calendar_from_page(&r, &cv, 2_000_000_000).unwrap();
        let open = c.sessions[0].open;
        let mut bars = vec![];
        for i in -1..25 {
            if i == 13 {
                continue;
            }
            bars.push(j!({"t":chrono::DateTime::from_timestamp(open+i*300,0).unwrap().to_rfc3339(),"o":10,"h":11,"l":9,"c":10,"v":100}));
        }
        let pages = vec![
            (Cursor::first(&r), "a".repeat(64), 2_000_000_000, cv),
            (
                Cursor {
                    phase: "bars".into(),
                    symbol_index: 0,
                    token: None,
                },
                "b".repeat(64),
                2_000_000_000,
                j!({"bars":{"SPY":bars}}),
            ),
            (
                Cursor {
                    phase: "actions".into(),
                    symbol_index: 0,
                    token: None,
                },
                "c".repeat(64),
                2_000_000_000,
                j!({"corporate_actions":{"cash_dividends":[]}}),
            ),
        ];
        let (input, _, coverage, actions) = assemble(&r, &pages).unwrap();
        assert_eq!(input.bars.len(), 1);
        assert_eq!(input.bars[0].start, open);
        assert_eq!(input.bars[0].volume, 1200);
        assert_eq!(coverage.missing_bars, 1);
        assert_eq!(actions, 0);
        assert_eq!(input.corporate_action_basis, "unknown");
        assert_eq!(input.availability_basis, "provider_corrected_history");
        assert!(!coverage.qualified);
    }
    #[test]
    fn duplicate_json_and_foreign_symbols_are_rejected() {
        assert!(json::<Value>(br#"{"bars":{},"bars":{}}"#).is_err());
        let r = request();
        let c = Cursor {
            phase: "bars".into(),
            symbol_index: 0,
            token: None,
        };
        assert!(source_bars(
            &r,
            &c,
            &j!({"bars":{"OTHER":[{"t":"2024-03-08T14:30:00Z","o":10,"h":10,"l":10,"c":10,"v":1}]}})
        )
        .is_err());
    }

    struct MockTransport {
        responses: std::collections::VecDeque<HttpResponse>,
        calls: usize,
    }
    impl Transport for MockTransport {
        fn get<'a>(
            &'a mut self,
            r: &'a HttpRequest,
            limit: usize,
        ) -> Pin<Box<dyn Future<Output = Result<HttpResponse>> + Send + 'a>> {
            self.calls += 1;
            let result = (|| {
                check_destination(&r.url, &r.provider)?;
                let response = self
                    .responses
                    .pop_front()
                    .ok_or_else(|| anyhow!("unexpected mock request"))?;
                if response.body.len() > limit {
                    bail!("mock response too large");
                }
                Ok(response)
            })();
            Box::pin(async move { result })
        }
    }
    fn mock_response(status: u16, v: Value) -> HttpResponse {
        HttpResponse {
            status,
            body: serde_json::to_vec(&v).unwrap(),
            received_at: now(),
        }
    }
    fn short_request() -> FeedRequest {
        let mut r = request();
        r.start_date = "2024-03-08".into();
        r.end_date = r.start_date.clone();
        r.frequency = Frequency::FiveMinute;
        r.limits.minimum_interval_ms = 300;
        r.entitlement.reference = format!("offline mock test {}", crate::store::unique());
        r
    }
    async fn wait_for_test_provider_slot(pool: &PgPool) {
        let delay:i64=sqlx::query_scalar("SELECT GREATEST(0,ceil(extract(epoch FROM (next_allowed-clock_timestamp()))*1000)::bigint) FROM quant.feed_provider_budgets WHERE provider='alpaca'")
            .fetch_one(pool).await.unwrap();
        assert!(
            delay <= 45_000,
            "test provider deadline unexpectedly far in future"
        );
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay as u64 + 20)).await;
        }
    }
    #[tokio::test]
    #[ignore = "requires a disposable KERRCO_TEST_DATABASE_URL and migration 5"]
    async fn postgres_offline_acquisition_resume_raw_receipts_and_quotas() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
        let registry = quant_app::registry::Registry::connect(&url).await.unwrap();
        let pool = registry.pool();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        wait_for_test_provider_slot(pool).await;
        let path =
            std::env::temp_dir().join(format!("kerrco-feed-test-{}", crate::store::unique()));
        let store = Store::open(&path).unwrap();
        let r = short_request();
        let cv = j!([{"date":"2024-03-08","open":"09:30","close":"09:40"}]);
        let bv = j!({"bars":{"SPY":[{"t":"2024-03-08T14:30:00Z","o":10,"h":11,"l":9,"c":10,"v":100},{"t":"2024-03-08T14:35:00Z","o":10,"h":11,"l":9,"c":10,"v":200}]},"next_page_token":null});
        let av = j!({"corporate_actions":{"cash_dividends":[]},"next_page_token":null});
        let mut failed = MockTransport {
            responses: [
                mock_response(200, cv.clone()),
                mock_response(429, j!({"error":"offline rate-limit fixture"})),
            ]
            .into(),
            calls: 0,
        };
        assert!(acquire(pool, &store, &r, &mut failed).await.is_err());
        assert_eq!(failed.calls, 2);
        let id = r.id().unwrap();
        let row =
            sqlx::query("SELECT state,requests_used,cursor FROM quant.acquisitions WHERE id=$1")
                .bind(&id)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(row.get::<String, _>("state"), "failed");
        assert_eq!(row.get::<i32, _>("requests_used"), 2);
        assert_eq!(row.get::<Value, _>("cursor")["phase"], "bars");
        let mut resumed = MockTransport {
            responses: [mock_response(200, bv), mock_response(200, av)].into(),
            calls: 0,
        };
        let output = acquire(pool, &store, &r, &mut resumed).await.unwrap();
        assert_eq!(resumed.calls, 2);
        assert_eq!(output.coverage.expected_bars, 2);
        assert_eq!(output.coverage.missing_bars, 0);
        assert!(!output.qualified);
        let input = input(&store, &output).unwrap();
        assert_eq!(input.bars.len(), 2);
        assert_eq!(input.corporate_action_basis, "unknown");
        let pages=sqlx::query("SELECT raw_hash,status,accepted FROM quant.acquisition_pages WHERE acquisition_id=$1 ORDER BY request_ordinal").bind(&id).fetch_all(pool).await.unwrap();
        assert_eq!(pages.len(), 4);
        assert_eq!(pages[1].get::<i32, _>("status"), 429);
        assert!(!pages[1].get::<bool, _>("accepted"));
        assert_eq!(
            store
                .object(&pages[0].get::<String, _>("raw_hash"))
                .unwrap(),
            serde_json::to_vec(&cv).unwrap()
        );
        assert!(sqlx::query(
            "UPDATE quant.acquisition_pages SET accepted=true WHERE acquisition_id=$1"
        )
        .bind(&id)
        .execute(pool)
        .await
        .is_err());
        let mut empty = MockTransport {
            responses: Default::default(),
            calls: 0,
        };
        assert_eq!(
            acquire(pool, &store, &r, &mut empty)
                .await
                .unwrap()
                .input_hash,
            output.input_hash
        );
        assert_eq!(empty.calls, 0);
        let mut bounded = short_request();
        bounded.limits.max_requests = 100;
        bounded.limits.max_total_bytes = bounded.limits.max_page_bytes as u64;
        wait_for_test_provider_slot(pool).await;
        let mut one = MockTransport {
            responses: [mock_response(200, cv)].into(),
            calls: 0,
        };
        assert!(acquire(pool, &store, &bounded, &mut one).await.is_err());
        assert_eq!(one.calls, 1);
        assert!(acquire(pool, &store, &bounded, &mut empty).await.is_err());
        assert_eq!(empty.calls, 0);
        std::fs::remove_dir_all(path).unwrap();
    }

    struct FenceStealingTransport {
        pool: PgPool,
        id: String,
        response: Option<HttpResponse>,
    }
    impl Transport for FenceStealingTransport {
        fn get<'a>(
            &'a mut self,
            _r: &'a HttpRequest,
            _limit: usize,
        ) -> Pin<Box<dyn Future<Output = Result<HttpResponse>> + Send + 'a>> {
            Box::pin(async move {
                // An expired worker must not be able to checkpoint a response
                // after another owner has acquired the next fence.
                sqlx::query("UPDATE quant.acquisitions SET fence=fence+1,lease_owner='offline-replacement-worker',lease_until=clock_timestamp()+interval '180 seconds' WHERE id=$1")
                    .bind(&self.id).execute(&self.pool).await?;
                self.response
                    .take()
                    .ok_or_else(|| anyhow!("unexpected repeated test transport call"))
            })
        }
    }
    #[tokio::test]
    #[ignore = "requires a disposable KERRCO_TEST_DATABASE_URL and migration 5"]
    async fn postgres_offline_stale_feed_worker_cannot_checkpoint_or_complete() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
        let registry = quant_app::registry::Registry::connect(&url).await.unwrap();
        let pool = registry.pool();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        wait_for_test_provider_slot(pool).await;
        let path =
            std::env::temp_dir().join(format!("kerrco-feed-fence-test-{}", crate::store::unique()));
        let store = Store::open(&path).unwrap();
        let r = short_request();
        let id = r.id().unwrap();
        let cv = j!([{"date":"2024-03-08","open":"09:30","close":"09:35"}]);
        let mut stale = FenceStealingTransport {
            pool: pool.clone(),
            id: id.clone(),
            response: Some(mock_response(200, cv.clone())),
        };
        assert!(acquire(pool, &store, &r, &mut stale).await.is_err());
        let row=sqlx::query("SELECT state,lease_owner,fence,cursor,(SELECT count(*) FROM quant.acquisition_pages WHERE acquisition_id=$1) AS pages FROM quant.acquisitions WHERE id=$1").bind(&id).fetch_one(pool).await.unwrap();
        assert_eq!(row.get::<String, _>("state"), "running");
        assert_eq!(
            row.get::<String, _>("lease_owner"),
            "offline-replacement-worker"
        );
        assert_eq!(row.get::<i64, _>("fence"), 2);
        assert_eq!(row.get::<i64, _>("pages"), 0);
        assert_eq!(row.get::<Value, _>("cursor")["phase"], "calendar");
        sqlx::query("UPDATE quant.acquisitions SET lease_until=clock_timestamp()-interval '1 second' WHERE id=$1").bind(&id).execute(pool).await.unwrap();
        let mut resumed=MockTransport{responses:[mock_response(200,cv),mock_response(200,j!({"bars":{"SPY":[{"t":"2024-03-08T14:30:00Z","o":10,"h":10,"l":10,"c":10,"v":1}]},"next_page_token":null})),mock_response(200,j!({"corporate_actions":{},"next_page_token":null}))].into(),calls:0};
        let output = acquire(pool, &store, &r, &mut resumed).await.unwrap();
        assert!(!output.qualified);
        assert_eq!(resumed.calls, 3);
        let used: i32 =
            sqlx::query_scalar("SELECT requests_used FROM quant.acquisitions WHERE id=$1")
                .bind(id)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(used, 4);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[tokio::test]
    #[ignore = "requires disposable KERRCO_TEST_DATABASE_URL, ingestion role and migration 10"]
    async fn postgres_offline_global_provider_quota_survives_new_identity_and_direct_reset() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
        let registry = quant_app::registry::Registry::connect(&url).await.unwrap();
        let pool = registry.pool();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        wait_for_test_provider_slot(pool).await;
        let path = std::env::temp_dir().join(format!(
            "kerrco-feed-global-test-{}",
            crate::store::unique()
        ));
        let store = Store::open(&path).unwrap();
        let mut ingest_url = reqwest::Url::parse(&url).unwrap();
        ingest_url.set_username("kerrco_ingest").unwrap();
        let ingest = PgPool::connect(ingest_url.as_str()).await.unwrap();
        let mut first = short_request();
        first.limits.max_requests = 1;
        first.limits.minimum_interval_ms = 2000;
        let before: i32 = sqlx::query_scalar(
            "SELECT requests_used FROM quant.feed_provider_budgets WHERE provider='alpaca'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        let mut one = MockTransport {
            responses: [mock_response(
                200,
                j!([{"date":"2024-03-08","open":"09:30","close":"09:35"}]),
            )]
            .into(),
            calls: 0,
        };
        assert!(acquire(&ingest, &store, &first, &mut one).await.is_err());
        assert_eq!(one.calls, 1);
        let id = first.id().unwrap();
        let mut second = first.clone();
        second
            .entitlement
            .reference
            .push_str(" different immutable identity");
        let second_id = second.id().unwrap();
        assert_ne!(id, second_id);
        let mut empty = MockTransport {
            responses: Default::default(),
            calls: 0,
        };
        let error = acquire(&ingest, &store, &second, &mut empty)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("retryable"), "{error}");
        assert_eq!(empty.calls, 0);
        let after: i32 = sqlx::query_scalar(
            "SELECT requests_used FROM quant.feed_provider_budgets WHERE provider='alpaca'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, before + 1);
        let second_used: i32 =
            sqlx::query_scalar("SELECT requests_used FROM quant.acquisitions WHERE id=$1")
                .bind(second_id)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(second_used, 0);
        for sql in [
            "UPDATE quant.acquisitions SET requests_used=0 WHERE id=$1",
            "UPDATE quant.acquisitions SET bytes_received=0 WHERE id=$1",
            "UPDATE quant.acquisitions SET fence=0 WHERE id=$1",
        ] {
            assert!(
                sqlx::query(sql).bind(&id).execute(&ingest).await.is_err(),
                "{sql}"
            );
        }
        assert!(sqlx::query("UPDATE quant.feed_provider_budgets SET requests_used=0,next_allowed=clock_timestamp() WHERE provider='alpaca'").execute(&ingest).await.is_err());
        // Exact source and daily allowance survive both refusal and new IDs.
        let pages: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM quant.acquisition_pages WHERE acquisition_id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(pages, 1);
        wait_for_test_provider_slot(pool).await;
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn request_boundaries_follow_new_york_dst_and_raw_adjustment() {
        let r = request();
        let c = Cursor {
            phase: "bars".into(),
            symbol_index: 0,
            token: None,
        };
        let url = reqwest::Url::parse(&endpoint(&r, &c).unwrap().url).unwrap();
        let pairs: BTreeMap<_, _> = url.query_pairs().collect();
        assert_eq!(pairs["start"], "2024-03-08T00:00:00-05:00");
        assert_eq!(pairs["end"], "2024-03-11T23:59:59-04:00");
        assert_eq!(pairs["adjustment"], "raw");
        assert_eq!(pairs["asof"], "-");
        assert_eq!(pairs["timeframe"], "5Min");
    }
}
