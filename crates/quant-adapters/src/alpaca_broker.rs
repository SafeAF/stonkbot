//! Fixed-endpoint Alpaca transport; live uses a separate dormant capability.
use crate::store::Store;
use anyhow::{bail, Context, Result};
use quant_core::{
    execution::{BrokerOrder, Event, ExecutionFill, Health, Lane},
    identity::valid_symbol,
    ledger::{format_micros, parse_micros},
    portfolio::ObservedMark,
    risk::OrderState,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
const PAPER: &str = "https://paper-api.alpaca.markets";
const LIVE: &str = "https://api.alpaca.markets";
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .with_context(|| format!("broker field {k} missing or not string"))
}
fn whole(s: &str) -> Result<u64> {
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
        bail!("fractional, signed or invalid broker quantity unsupported");
    }
    Ok(s.parse()?)
}
fn amount(v: &Value, k: &str) -> Result<i128> {
    parse_micros(field(v, k)?).map_err(anyhow::Error::msg)
}
fn time(v: &Value, k: &str) -> Result<i64> {
    Ok(chrono::DateTime::parse_from_rfc3339(field(v, k)?)?.timestamp())
}
fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_: .".contains(&c))
}
fn live_pair_with(get: impl Fn(&str) -> Option<String>) -> Result<(String, String)> {
    let key = get("KERRCO_LIVE_ALPACA_API_KEY")
        .context("dedicated live API key unavailable; ordinary paper keys are never used")?;
    let secret = get("KERRCO_LIVE_ALPACA_SECRET_KEY")
        .context("dedicated live API secret unavailable; ordinary paper keys are never used")?;
    if [&key, &secret]
        .into_iter()
        .any(|v| v.is_empty() || v.len() > 4096 || !v.bytes().all(|b| (33..=126).contains(&b)))
    {
        bail!("invalid dedicated live credential encoding; values suppressed");
    }
    Ok((key, secret))
}
pub fn live_scope(lane: &Lane, account: &str, enabled: bool, at: i64) -> Result<()> {
    if !enabled
        || lane.definition.environment != quant_core::execution::Environment::Live
        || lane.definition.account_id != account
        || !lane.activated
        || lane.killed
    {
        bail!("live transport disabled or exact active live account scope absent");
    }
    lane.verified_grant
        .as_ref()
        .context("verified human live grant missing")?
        .validate(&lane.definition, at, lane.revocation_epoch)
        .map_err(anyhow::Error::msg)
}
pub struct PaperBroker {
    cleanup_only: bool,
    endpoint: &'static str,
    environment: quant_core::execution::Environment,
    store: Store,
    captures: std::sync::Mutex<Vec<(String, String)>>,
    client: reqwest::Client,
    key: String,
    secret: String,
}
/// A deliberately finite read protocol, shared by native HTTP and offline fault
/// transports. No submit operation exists in this capability.
pub(crate) trait FillReader {
    async fn exact_account(&self, expected: &str) -> Result<()>;
    async fn original_order(&self, client: &str) -> Result<Value>;
    async fn fill_page(&self, after: &str, until: &str, cursor: Option<&str>) -> Result<Value>;
}
pub(crate) async fn poll_fills_once(
    reader: &impl FillReader,
    account: &str,
    client: Option<&str>,
    after: &str,
    until: &str,
    cursor: Option<&str>,
) -> Result<(Option<Value>, Value)> {
    reader.exact_account(account).await?;
    let order = match client {
        Some(c) => Some(reader.original_order(c).await?),
        None => None,
    };
    let page = reader.fill_page(after, until, cursor).await?;
    if page["activities"].as_array().is_none_or(|a| a.len() > 100) {
        bail!("native FILL page exceeds finite protocol bound");
    }
    Ok((order, page))
}
impl FillReader for PaperBroker {
    async fn exact_account(&self, expected: &str) -> Result<()> {
        self.verify_account(expected).await
    }
    async fn original_order(&self, client: &str) -> Result<Value> {
        self.by_client(client).await
    }
    async fn fill_page(&self, after: &str, until: &str, cursor: Option<&str>) -> Result<Value> {
        self.fills(after, until, cursor).await
    }
}
impl PaperBroker {
    pub fn from_environment(store: Store) -> Result<Self> {
        // This function reads only explicitly supplied credential variables, never shell files.
        let c = crate::credentials::alpaca()?;
        let (key, secret) = c.alpaca_pair()?;
        Ok(Self {
            cleanup_only: false,
            endpoint: PAPER,
            environment: quant_core::execution::Environment::AlpacaPaper,
            store,
            captures: std::sync::Mutex::new(vec![]),
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .https_only(true)
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(15))
                .build()?,
            key: key.into(),
            secret: secret.into(),
        })
    }
    /// Dormant live route: no aliases/fallback to ordinary Alpaca credentials.
    /// The caller must have committed fresh database authority/readiness under
    /// the shared dispatch fence before invoking any transport method.
    pub fn from_live_environment(
        store: Store,
        lane: &Lane,
        account: &str,
        enabled: bool,
        at: i64,
    ) -> Result<Self> {
        live_scope(lane, account, enabled, at)?;
        let (key, secret) = live_pair_with(|name| std::env::var(name).ok())?;
        Ok(Self {
            cleanup_only: false,
            endpoint: LIVE,
            environment: quant_core::execution::Environment::Live,
            store,
            captures: std::sync::Mutex::new(vec![]),
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .https_only(true)
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(15))
                .build()?,
            key,
            secret,
        })
    }
    /// Explicit cancel/read-only cleanup remains possible after a stop or grant
    /// expiry. This capability cannot submit or replace an order.
    pub fn from_live_cleanup_environment(
        store: Store,
        lane: &Lane,
        account: &str,
        enabled: bool,
    ) -> Result<Self> {
        if !enabled
            || lane.definition.environment != quant_core::execution::Environment::Live
            || lane.definition.account_id != account
        {
            bail!("live cleanup requires exact known live lane/account and explicit flag");
        }
        let (key, secret) = live_pair_with(|name| std::env::var(name).ok())?;
        Ok(Self {
            cleanup_only: true,
            endpoint: LIVE,
            environment: quant_core::execution::Environment::Live,
            store,
            captures: std::sync::Mutex::new(vec![]),
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .https_only(true)
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(15))
                .build()?,
            key,
            secret,
        })
    }
    pub fn take_captures(&self) -> Result<Vec<(String, String)>> {
        Ok(std::mem::take(
            &mut *self
                .captures
                .lock()
                .map_err(|_| anyhow::anyhow!("capture lock poisoned"))?,
        ))
    }
    async fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<Value> {
        self.request_until(method, path, query, body, None).await
    }
    async fn request_until(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
        deadline: Option<i64>,
    ) -> Result<Value> {
        if !path.starts_with("/v2/")
            || path.contains("..")
            || path.contains('?')
            || path.contains('#')
        {
            bail!("invalid fixed broker route");
        }
        if self.cleanup_only && !matches!(method, reqwest::Method::GET | reqwest::Method::DELETE) {
            bail!("cleanup transport cannot submit new risk");
        }
        let descriptor = json!({"schema":"alpaca-paper-request/1","environment":self.environment,"endpoint":self.endpoint,"method":method.as_str(),"path":path,"query":query,"body":body});
        let request_hash = self
            .store
            .publish(&quant_core::identity::canonical(&descriptor).map_err(anyhow::Error::msg)?)?;
        self.captures
            .lock()
            .map_err(|_| anyhow::anyhow!("capture lock poisoned"))?
            .push(("http_request".into(), request_hash));
        let mut req = self
            .client
            .request(method, format!("{}{path}", self.endpoint))
            .header("APCA-API-KEY-ID", &self.key)
            .header("APCA-API-SECRET-KEY", &self.secret)
            .query(query);
        if let Some(b) = body {
            req = req.json(&b);
        }
        if let Some(deadline) = deadline {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs() as i64;
            if now >= deadline {
                bail!("transport authority expired after durable request capture; reconcile retained commitment");
            }
        }
        // Never include response bodies, request headers, credentials or URLs in errors.
        let mut response = req.send().await.map_err(|_| {
            anyhow::anyhow!("paper broker transport failed; reconcile before another send")
        })?;
        let status = response.status();
        let mut bytes = vec![];
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| anyhow::anyhow!("paper broker body interrupted"))?
        {
            if bytes.len() + chunk.len() > 4194304 {
                bail!("broker response exceeds resource bound");
            }
            bytes.extend_from_slice(&chunk);
        }
        if [&self.key, &self.secret].into_iter().any(|secret| {
            bytes
                .windows(secret.len())
                .any(|chunk| chunk == secret.as_bytes())
        }) {
            bail!("broker response contains credential material; discarded");
        }
        let hash = self.store.publish(&bytes)?;
        let status_hash=self.store.publish(&quant_core::identity::canonical(&json!({"schema":"alpaca-paper-response/1","status":status.as_u16(),"body_digest":hash})).map_err(anyhow::Error::msg)?)?;
        let mut captures = self
            .captures
            .lock()
            .map_err(|_| anyhow::anyhow!("capture lock poisoned"))?;
        captures.push((
            if self.environment == quant_core::execution::Environment::AlpacaPaper {
                "native_paper_response"
            } else {
                "native_live_response"
            }
            .into(),
            hash,
        ));
        captures.push(("http_status".into(), status_hash));
        drop(captures);
        if !status.is_success() {
            bail!(
                "paper broker HTTP status {}; reconcile before another send",
                status.as_u16()
            );
        }
        if status == reqwest::StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        crate::store::json(&bytes).context("invalid paper broker JSON")
    }
    pub async fn verify_account(&self, expected: &str) -> Result<()> {
        let account = self.account().await?;
        if field(&account, "id")? != expected {
            bail!("dedicated credential account differs from the exact frozen account");
        }
        Ok(())
    }
    pub async fn account(&self) -> Result<Value> {
        self.request(reqwest::Method::GET, "/v2/account", &[], None)
            .await
    }
    pub async fn asset(&self, symbol: &str) -> Result<Value> {
        if !valid_symbol(symbol) {
            bail!("invalid asset symbol");
        }
        self.request(
            reqwest::Method::GET,
            &format!("/v2/assets/{symbol}"),
            &[],
            None,
        )
        .await
    }
    pub async fn snapshot(&self) -> Result<Value> {
        let account = self.account().await?;
        let positions = self
            .request(reqwest::Method::GET, "/v2/positions", &[], None)
            .await?;
        let orders = self
            .request(
                reqwest::Method::GET,
                "/v2/orders",
                &[("status", "open"), ("limit", "500"), ("nested", "false")],
                None,
            )
            .await?;
        if orders.as_array().context("invalid orders snapshot")?.len() >= 500 {
            bail!("broker snapshot may be truncated; account halted");
        }
        let clock = self
            .request(reqwest::Method::GET, "/v2/clock", &[], None)
            .await?;
        Ok(
            json!({"schema":"alpaca-paper-account-snapshot/1","account":account,"positions":positions,"orders":orders,"clock":clock,"environment":self.environment}),
        )
    }
    pub async fn fills(&self, after: &str, until: &str, page_token: Option<&str>) -> Result<Value> {
        let begin = chrono::DateTime::parse_from_rfc3339(after)?.timestamp();
        let end = chrono::DateTime::parse_from_rfc3339(until)?.timestamp();
        if begin < 0
            || end <= begin
            || end - begin > 366 * 86400
            || page_token.is_some_and(|s| !id(s))
        {
            bail!("historical fills require a bounded interval and valid cursor");
        }
        let mut query = vec![
            ("direction", "asc"),
            ("page_size", "100"),
            ("after", after),
            ("until", until),
        ];
        if let Some(token) = page_token {
            query.push(("page_token", token));
        }
        let page = self
            .request(
                reqwest::Method::GET,
                "/v2/account/activities/FILL",
                &query,
                None,
            )
            .await?;
        let rows = page.as_array().context("invalid historical fills page")?;
        if rows.len() > 100 {
            bail!("historical page exceeds requested bound");
        }
        let next = if rows.len() == 100 {
            Some(field(rows.last().unwrap(), "id")?)
        } else {
            None
        };
        Ok(
            json!({"schema":"alpaca-paper-fill-page/1","after":after,"until":until,"activities":rows,"next_page_token":next,"complete":next.is_none()}),
        )
    }
    pub async fn by_client(&self, client: &str) -> Result<Value> {
        if !id(client) {
            bail!("invalid client order ID");
        }
        self.request(
            reqwest::Method::GET,
            "/v2/orders:by_client_order_id",
            &[("client_order_id", client)],
            None,
        )
        .await
    }
    pub async fn send_limit(&self, o: &BrokerOrder, deadline: i64) -> Result<Value> {
        if self.cleanup_only {
            bail!("cleanup-only capability cannot submit orders");
        }
        if o.state != OrderState::PotentiallySent
            || o.send_attempts != 1
            || o.quantity == 0
            || o.limit_micros <= 0
            || o.limit_micros % 10000 != 0
            || !valid_symbol(&o.symbol)
        {
            bail!("transport requires an exactly once durable bounded send intent");
        }
        self.request_until(reqwest::Method::POST,"/v2/orders",&[],Some(json!({"client_order_id":o.client_order_id,"symbol":o.symbol,"side":if o.buy{"buy"}else{"sell"},"qty":o.quantity.to_string(),"type":"limit","limit_price":format_micros(o.limit_micros),"time_in_force":"day","extended_hours":false,"order_class":"simple"})),Some(deadline)).await
    }
    pub async fn cancel(&self, broker_id: &str) -> Result<Value> {
        if !id(broker_id) || broker_id.contains(' ') {
            bail!("invalid broker ID");
        }
        self.request(
            reqwest::Method::DELETE,
            &format!("/v2/orders/{broker_id}"),
            &[],
            None,
        )
        .await
    }
}
pub fn normalize_health(v: &Value, observed_at: i64, feed_observed_at: i64) -> Result<Health> {
    if v.get("schema").and_then(Value::as_str) != Some("alpaca-paper-account-snapshot/1") {
        bail!("snapshot schema mismatch");
    }
    let a = &v["account"];
    let mut holdings = BTreeMap::new();
    for p in v["positions"].as_array().context("positions missing")? {
        let s = field(p, "symbol")?;
        if field(p, "asset_class")? != "us_equity"
            || field(p, "side")? != "long"
            || !valid_symbol(s)
        {
            bail!("unsupported account position");
        }
        let q = whole(field(p, "qty")?)?;
        if q == 0 || holdings.insert(s.into(), q).is_some() {
            bail!("duplicate/empty position");
        }
    }
    let mut opens = BTreeSet::new();
    for o in v["orders"].as_array().context("orders missing")? {
        let c = field(o, "client_order_id")?;
        if !id(c) || !opens.insert(c.into()) {
            bail!("duplicate or invalid open client order");
        }
    }
    let boolfield = |k: &str| {
        a.get(k)
            .and_then(Value::as_bool)
            .with_context(|| format!("account flag {k} missing"))
    };
    Ok(Health {
        account_id: field(a, "id")?.into(),
        observed_at,
        feed_observed_at,
        authenticated: true,
        active: field(a, "status")? == "ACTIVE",
        trading_blocked: boolfield("trading_blocked")?
            || boolfield("account_blocked")?
            || boolfield("trade_suspended_by_user")?,
        market_open: v["clock"]["is_open"]
            .as_bool()
            .context("market clock missing")?,
        cash: amount(a, "cash")?,
        holdings,
        open_client_ids: opens,
        full_snapshot: true,
    })
}
fn match_order(v: &Value, o: &BrokerOrder) -> Result<()> {
    if field(v, "client_order_id")? != o.client_order_id
        || field(v, "symbol")? != o.symbol
        || field(v, "asset_class")? != "us_equity"
        || whole(field(v, "qty")?)? != o.quantity
        || field(v, "side")? != if o.buy { "buy" } else { "sell" }
        || field(v, "type")? != "limit"
        || field(v, "time_in_force")? != "day"
        || v.get("extended_hours").and_then(Value::as_bool) != Some(false)
        || amount(v, "limit_price")? != o.limit_micros
        || v.get("legs")
            .is_some_and(|x| !x.is_null() && x.as_array().is_none_or(|a| !a.is_empty()))
    {
        bail!("broker order does not match the frozen bounded intent");
    }
    Ok(())
}
/// Order history resolves state only. Missing executions are never manufactured
/// from rounded cumulative average prices.
pub fn normalize_order(lane: &Lane, v: &Value, at: i64) -> Result<Vec<Event>> {
    let c = field(v, "client_order_id")?;
    let o = lane
        .orders
        .get(c)
        .context("foreign broker order; reconciliation required")?;
    match_order(v, o)?;
    let qty = whole(field(v, "filled_qty")?)?;
    if qty < o.filled || qty > o.quantity {
        bail!("broker cumulative quantity regressed or exceeds the exact intent");
    }
    let bid = field(v, "id")?;
    if !id(bid) {
        bail!("invalid broker order ID");
    }
    let mut out = vec![];
    if matches!(o.state, OrderState::PotentiallySent | OrderState::Unknown)
        || (o.broker_order_id.is_none() && o.send_attempts == 1)
    {
        out.push(Event::Acknowledge {
            client_order_id: c.into(),
            broker_order_id: bid.into(),
            at,
        });
    } else if o.broker_order_id.as_deref() != Some(bid) {
        bail!("broker order identity changed");
    }
    if qty > o.filled {
        out.push(Event::Kill{reason:"broker reports missing executions; import exact historical fills before terminal state reconciliation".into(),at});
        return Ok(out);
    }
    match field(v, "status")? {
        "new" | "accepted" | "pending_new" | "accepted_for_bidding" | "partially_filled" => {}
        "filled" => {
            if qty != o.quantity {
                bail!("filled state quantity mismatch");
            }
        }
        "pending_cancel" => {
            if o.state != OrderState::CancelPending {
                out.push(Event::RequestCancel {
                    client_order_id: c.into(),
                    at,
                });
            }
        }
        "canceled" | "expired" => {
            if o.state != OrderState::Canceled {
                if o.state != OrderState::CancelPending {
                    out.push(Event::RequestCancel {
                        client_order_id: c.into(),
                        at,
                    });
                }
                out.push(Event::CancelConfirmed {
                    client_order_id: c.into(),
                    at,
                });
            }
        }
        "rejected" => out.push(Event::Rejected {
            client_order_id: c.into(),
            at,
        }),
        _ => bail!("unsupported broker order lifecycle; lane must remain halted"),
    }
    Ok(out)
}
/// Accept one polled/captured trade_updates message. Unsupported corrections,
/// busts, replacements and fee ambiguity halt rather than silently alter cash.
pub fn normalize_trade(
    lane: &Lane,
    v: &Value,
    fee_micros: i128,
    marks: BTreeMap<String, ObservedMark>,
) -> Result<Event> {
    if v.get("stream").and_then(Value::as_str) != Some("trade_updates") {
        bail!("not a trade_updates envelope");
    }
    let d = &v["data"];
    let kind = field(d, "event")?;
    if !["fill", "partial_fill"].contains(&kind) {
        bail!("only exact execution fill messages are accepted here");
    }
    let order = &d["order"];
    let client = field(order, "client_order_id")?;
    let o = lane.orders.get(client).context("foreign execution order")?;
    match_order(order, o)?;
    let fill = ExecutionFill {
        execution_id: field(d, "execution_id")?.into(),
        client_order_id: client.into(),
        quantity: whole(field(d, "qty")?)?,
        cumulative_quantity: Some(whole(field(order, "filled_qty")?)?),
        source_capture: None,
        price: amount(d, "price")?,
        fee: fee_micros,
        at: time(d, "timestamp")?,
    };
    Ok(Event::Fill { fill, marks })
}

/// Normalize one actual FILL activity; cross-channel cumulative identities are
/// checked by the core before changing cash, preventing stream/history doubles.
pub fn normalize_activity(
    lane: &Lane,
    v: &Value,
    fee_micros: i128,
    marks: BTreeMap<String, ObservedMark>,
) -> Result<Event> {
    if field(v, "activity_type")? != "FILL"
        || !["fill", "partial_fill"].contains(&field(v, "type")?)
    {
        bail!("unsupported historical activity");
    }
    let broker_id = field(v, "order_id")?;
    let order = lane
        .orders
        .values()
        .find(|o| o.broker_order_id.as_deref() == Some(broker_id))
        .context(
            "historical fill has unknown broker order ID; resolve the original client ID first",
        )?;
    if field(v, "symbol")? != order.symbol
        || field(v, "side")? != if order.buy { "buy" } else { "sell" }
    {
        bail!("historical execution intent mismatch");
    }
    Ok(Event::Fill {
        fill: ExecutionFill {
            execution_id: field(v, "id")?.into(),
            client_order_id: order.client_order_id.clone(),
            quantity: whole(field(v, "qty")?)?,
            cumulative_quantity: Some(whole(field(v, "cum_qty")?)?),
            source_capture: None,
            price: amount(v, "price")?,
            fee: fee_micros,
            at: time(v, "transaction_time")?,
        },
        marks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Lane, quant_core::portfolio::Portfolio, String) {
        use quant_core::{
            execution::{Environment, LaneDefinition, LoadedBundle, PaperSession},
            portfolio::{OrderAllocation, Portfolio, PortfolioPolicy, SharedOrder, HOUSE},
        };
        let definition = LaneDefinition {
            schema: "broker-execution-lane/1".into(),
            account_id: "fixture-account".into(),
            environment: Environment::Offline,
            portfolio_id: "1".repeat(64),
            bundle: LoadedBundle {
                schema: "loaded-execution-bundle/1".into(),
                root_digest: "2".repeat(64),
                artifacts: BTreeMap::from([("execution_binary".into(), "3".repeat(64))]),
            },
            capital_ceiling: 100_000_000,
            symbols: vec!["SPY".into()],
            max_account_age_seconds: 30,
            max_feed_age_seconds: 30,
            max_orders: 10,
            session: PaperSession {
                starts_at: 100,
                expires_at: 1000,
                look_schedule: vec![200, 1000],
                minimum_fills: 1,
                max_slippage_bps: 50,
                max_cost_bps: 60,
            },
        };
        let mut lane = Lane::new(definition).unwrap();
        let mut p = Portfolio::new(100_000_000, PortfolioPolicy::default()).unwrap();
        lane.apply(
            &mut p,
            &Event::Observe {
                health: Health {
                    account_id: "fixture-account".into(),
                    observed_at: 100,
                    feed_observed_at: 100,
                    authenticated: true,
                    active: true,
                    trading_blocked: false,
                    market_open: true,
                    cash: 100_000_000,
                    holdings: BTreeMap::new(),
                    open_client_ids: BTreeSet::new(),
                    full_snapshot: true,
                },
                at: 100,
            },
            "observe",
        )
        .unwrap();
        lane.apply(
            &mut p,
            &Event::Activate {
                grant: None,
                at: 100,
            },
            "activate",
        )
        .unwrap();
        lane.apply(
            &mut p,
            &Event::Reserve {
                order: SharedOrder {
                    id: "order-a".into(),
                    symbol: "SPY".into(),
                    buy: true,
                    bound_micros: 10_010_000,
                    fee_bound_micros: 0,
                    allocations: vec![OrderAllocation {
                        sleeve: HOUSE.into(),
                        intent_id: "intent-a".into(),
                        quantity: 5,
                        filled: 0,
                    }],
                    state: OrderState::Reserved,
                },
                limit_micros: 10_000_000,
                decision_micros: 10_000_000,
                marks: BTreeMap::from([(
                    "SPY".into(),
                    ObservedMark {
                        price: 10_000_000,
                        observed_at: 100,
                    },
                )]),
                at: 100,
            },
            "reserve",
        )
        .unwrap();
        let client = lane.orders.keys().next().unwrap().clone();
        (lane, p, client)
    }
    #[test]
    fn live_scope_denies_missing_mismatched_expired_or_revoked_authority_before_transport() {
        use quant_core::execution::{CapitalGrant, Environment};
        let (mut lane, _, _) = fixture();
        lane.definition.environment = Environment::Live;
        lane.killed = false;
        assert!(live_scope(&lane, "fixture-account", true, 103).is_err());
        lane.verified_grant = Some(CapitalGrant {
            schema: "human-capital-grant/1".into(),
            signer_key_id: "synthetic-key".into(),
            bundle_id: lane.definition.bundle.id().unwrap(),
            account_id: "fixture-account".into(),
            environment: Environment::Live,
            capital_ceiling: 100_000_000,
            symbols: vec!["SPY".into()],
            issued_at: 100,
            expires_at: 1000,
            revocation_epoch: 0,
            scientific_receipt: "4".repeat(64),
            operating_receipt: "5".repeat(64),
            scope: "long_cash_limit_day".into(),
        });
        live_scope(&lane, "fixture-account", true, 103).unwrap();
        assert!(live_scope(&lane, "fixture-account", false, 103).is_err());
        assert!(live_scope(&lane, "other-account", true, 103).is_err());
        assert!(live_scope(&lane, "fixture-account", true, 1000).is_err());
        lane.revocation_epoch = 1;
        assert!(live_scope(&lane, "fixture-account", true, 103).is_err());
        lane.revocation_epoch = 0;
        lane.verified_grant.as_mut().unwrap().bundle_id = "6".repeat(64);
        assert!(live_scope(&lane, "fixture-account", true, 103).is_err());
    }
    #[test]
    fn live_credentials_have_no_paper_alias_fallback() {
        let mut names = vec![];
        assert!(live_pair_with(|name| {
            assert!(name.starts_with("KERRCO_LIVE_ALPACA_"));
            None
        })
        .is_err());
        let pair = live_pair_with(|name| {
            Some(
                if name.ends_with("SECRET_KEY") {
                    "SYNTHETIC_SECRET"
                } else {
                    "SYNTHETIC_KEY"
                }
                .into(),
            )
        })
        .unwrap();
        names.push(pair.0);
        assert_eq!(names, ["SYNTHETIC_KEY"]);
        assert!(live_pair_with(|_| Some("bad\ncredential".into())).is_err());
        assert_eq!(LIVE, "https://api.alpaca.markets");
        assert_eq!(PAPER, "https://paper-api.alpaca.markets");
    }
    #[tokio::test]
    async fn expired_dispatch_and_cleanup_post_are_denied_before_any_http_send() {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kerrco-expired-transport-{}-{suffix}",
            std::process::id()
        ));
        let mut broker = PaperBroker {
            cleanup_only: false,
            endpoint: LIVE,
            environment: quant_core::execution::Environment::Live,
            store: Store::open(&path).unwrap(),
            captures: std::sync::Mutex::new(vec![]),
            client: reqwest::Client::builder()
                .no_proxy()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap(),
            key: "SYNTHETIC_OFFLINE_KEY".into(),
            secret: "SYNTHETIC_OFFLINE_SECRET".into(),
        };
        assert!(broker
            .request_until(
                reqwest::Method::POST,
                "/v2/orders",
                &[],
                Some(json!({"fixture":true})),
                Some(0)
            )
            .await
            .is_err());
        assert_eq!(broker.take_captures().unwrap().len(), 1);
        broker.cleanup_only = true;
        assert!(broker
            .request_until(reqwest::Method::POST, "/v2/orders", &[], None, None)
            .await
            .is_err());
        assert!(broker.take_captures().unwrap().is_empty());
        drop(broker);
        std::fs::remove_dir_all(path).unwrap();
    }
    #[tokio::test]
    async fn finite_fake_poll_recovers_unknown_exact_fill_and_replay_never_debits_twice() {
        use std::cell::RefCell;
        struct Fake {
            calls: RefCell<Vec<&'static str>>,
            order: Value,
            page: Value,
        }
        impl FillReader for Fake {
            async fn exact_account(&self, expected: &str) -> Result<()> {
                assert_eq!(expected, "fixture-account");
                self.calls.borrow_mut().push("account");
                Ok(())
            }
            async fn original_order(&self, client: &str) -> Result<Value> {
                assert_eq!(self.order["client_order_id"], client);
                self.calls.borrow_mut().push("order");
                Ok(self.order.clone())
            }
            async fn fill_page(&self, _: &str, _: &str, cursor: Option<&str>) -> Result<Value> {
                assert!(cursor.is_none());
                self.calls.borrow_mut().push("fills");
                Ok(self.page.clone())
            }
        }
        let (mut lane, mut portfolio, client) = fixture();
        lane.apply(
            &mut portfolio,
            &Event::BeginSend {
                client_order_id: client.clone(),
                at: 101,
            },
            "send",
        )
        .unwrap();
        lane.apply(
            &mut portfolio,
            &Event::Unknown {
                client_order_id: client.clone(),
                reason: "synthetic timeout".into(),
                at: 102,
            },
            "unknown",
        )
        .unwrap();
        let raw = json!({"id":"broker-original","client_order_id":client,"symbol":"SPY","asset_class":"us_equity","qty":"5","filled_qty":"5","side":"buy","type":"limit","time_in_force":"day","extended_hours":false,"limit_price":"10.00","status":"filled","legs":null});
        let activity = json!({"id":"history-original","activity_type":"FILL","type":"fill","order_id":"broker-original","symbol":"SPY","side":"buy","qty":"5","cum_qty":"5","price":"10.00","transaction_time":"1970-01-01T00:01:43Z"});
        let fake = Fake {
            calls: RefCell::new(vec![]),
            order: raw,
            page: json!({"activities":[activity],"complete":true,"next_page_token":null}),
        };
        let (order, page) = poll_fills_once(
            &fake,
            "fixture-account",
            Some(&client),
            "1970-01-01T00:01:40Z",
            "1970-01-01T00:02:00Z",
            None,
        )
        .await
        .unwrap();
        assert_eq!(*fake.calls.borrow(), ["account", "order", "fills"]);
        let capture = "7".repeat(64);
        lane.apply(
            &mut portfolio,
            &Event::Capture {
                capture_id: "fixture-page".into(),
                digest: capture.clone(),
                evidence_kind: "native_paper_response".into(),
                at: 103,
            },
            "capture",
        )
        .unwrap();
        for (i, e) in normalize_order(&lane, &order.unwrap(), 103)
            .unwrap()
            .iter()
            .enumerate()
        {
            lane.apply(&mut portfolio, e, &format!("lookup-{i}"))
                .unwrap();
        }
        assert_eq!(
            lane.orders[&client].broker_order_id.as_deref(),
            Some("broker-original")
        );
        assert_eq!(portfolio.reserved_cash().unwrap(), 50_050_000);
        let marks = BTreeMap::from([(
            "SPY".into(),
            ObservedMark {
                price: 10_000_000,
                observed_at: 103,
            },
        )]);
        let mut event = normalize_activity(&lane, &page["activities"][0], 0, marks).unwrap();
        if let Event::Fill { fill, .. } = &mut event {
            fill.source_capture = Some(capture);
        }
        lane.apply(&mut portfolio, &event, "native-fill").unwrap();
        let before = portfolio.clone();
        lane.apply(&mut portfolio, &event, "native-fill-replay")
            .unwrap();
        assert_eq!(portfolio, before);
        assert_eq!(portfolio.aggregate.cash, 50_000_000);
        assert_eq!(lane.fills.len(), 1);
        assert_eq!(lane.orders[&client].send_attempts, 1);
        assert_eq!(lane.orders[&client].state, OrderState::Filled);
        assert!(lane.killed);
        assert!(
            !lane
                .report(1000)
                .unwrap()
                .eligible_for_human_operating_review
        );
        assert!(lane
            .apply(
                &mut portfolio,
                &Event::BeginSend {
                    client_order_id: client,
                    at: 104
                },
                "never-resend"
            )
            .is_err());
    }
    fn snapshot() -> Value {
        json!({"schema":"alpaca-paper-account-snapshot/1","account":{"id":"account-a","status":"ACTIVE","trading_blocked":false,"account_blocked":false,"trade_suspended_by_user":false,"cash":"100.000001"},"positions":[{"symbol":"SPY","asset_class":"us_equity","side":"long","qty":"2"}],"orders":[],"clock":{"is_open":true}})
    }
    #[test]
    fn native_preflight_blocked_inactive_cash_or_open_order_mismatch_prevents_dispatch() {
        for case in 0..4 {
            let (mut lane, mut portfolio, client) = fixture();
            let before = portfolio.clone();
            let mut raw = json!({"schema":"alpaca-paper-account-snapshot/1","account":{"id":"fixture-account","status":"ACTIVE","trading_blocked":false,"account_blocked":false,"trade_suspended_by_user":false,"cash":"100.00"},"positions":[],"orders":[],"clock":{"is_open":true}});
            match case {
                0 => raw["account"]["trading_blocked"] = json!(true),
                1 => raw["account"]["status"] = json!("INACTIVE"),
                2 => raw["account"]["cash"] = json!("99.00"),
                _ => raw["orders"] = json!([{"client_order_id":"foreign-open-order"}]),
            }
            let health = normalize_health(&raw, 101, 100).unwrap();
            lane.apply(
                &mut portfolio,
                &Event::Observe { health, at: 101 },
                "native-observe",
            )
            .unwrap();
            assert!(lane.killed);
            assert!(lane
                .apply(
                    &mut portfolio,
                    &Event::BeginSend {
                        client_order_id: client.clone(),
                        at: 101
                    },
                    "denied-before-post"
                )
                .is_err());
            assert_eq!(portfolio, before);
            assert_eq!(lane.orders[&client].send_attempts, 0);
        }
    }
    #[test]
    fn exact_health_snapshot_refuses_fractional_short_and_missing_authority_flags() {
        let v = snapshot();
        let h = normalize_health(&v, 100, 99).unwrap();
        assert_eq!(h.cash, 100_000_001);
        assert_eq!(h.holdings["SPY"], 2);
        let mut bad = v.clone();
        bad["positions"][0]["qty"] = json!("2.5");
        assert!(normalize_health(&bad, 100, 99).is_err());
        let mut bad = v.clone();
        bad["positions"][0]["side"] = json!("short");
        assert!(normalize_health(&bad, 100, 99).is_err());
        let mut bad = v;
        bad["account"]
            .as_object_mut()
            .unwrap()
            .remove("trading_blocked");
        assert!(normalize_health(&bad, 100, 99).is_err());
    }
    #[test]
    fn quantity_precision_never_uses_binary_floating_point() {
        assert_eq!(whole("9007199254740993").unwrap(), 9_007_199_254_740_993);
        assert!(whole("1.0").is_err());
        assert!(whole("-1").is_err());
        assert_eq!(amount(&json!({"p":"0.000001"}), "p").unwrap(), 1);
        assert!(amount(&json!({"p":0.000001}), "p").is_err());
    }
}
