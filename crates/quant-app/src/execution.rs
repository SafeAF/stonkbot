//! Transactional execution lane plus existing portfolio event receipts.
use crate::portfolio::{PortfolioDefinition, PortfolioReceipt};
use anyhow::{bail, Context, Result};
use quant_core::{
    execution::{CapitalGrant, Environment, Event, Lane, LaneDefinition, LoadedBundle},
    identity::{identity, valid_digest},
    portfolio::Portfolio,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Connection, PgConnection, PgPool, Postgres, Row, Transaction};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LaneView {
    pub id: String,
    pub version: i64,
    pub snapshot_hash: String,
    pub portfolio_version: i64,
    pub portfolio_snapshot_hash: String,
    pub lane: Lane,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub newly_applied: bool,
    pub lane_id: String,
    pub event_id: String,
    pub version: i64,
    pub event_hash: String,
    pub snapshot_hash: String,
    pub portfolio_version: i64,
    pub portfolio_snapshot_hash: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceBinding {
    pub bundle: quant_core::execution::LoadedBundle,
    pub objects: std::collections::BTreeMap<String, Value>,
}
impl AcceptanceBinding {
    fn object<T: serde::de::DeserializeOwned>(&self, name: &str) -> Result<T> {
        let object = self
            .objects
            .get(name)
            .with_context(|| format!("required typed evidence object {name} absent"))?;
        let digest = quant_core::identity::digest(
            &quant_core::identity::canonical(object).map_err(anyhow::Error::msg)?,
        );
        if self.bundle.artifacts.get(name) != Some(&digest) {
            bail!("typed evidence object differs from exact loaded closure");
        }
        Ok(serde_json::from_value(object.clone())?)
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HumanAcceptance {
    pub schema: String,
    pub signer_key_id: String,
    pub kind: String,
    pub bundle_id: String,
    pub bundle: LoadedBundle,
    pub account_id: String,
    pub environment: Environment,
    pub report_digest: String,
    pub reviewed_at: i64,
    pub expires_at: i64,
    pub accepted: bool,
    pub review_reference: String,
}
pub fn verify_ed25519(pem: &str, message: &[u8], signature_hex: &str) -> Result<()> {
    if signature_hex.len() != 128 || !signature_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("invalid detached signature encoding");
    }
    let signature = (0..64)
        .map(|i| u8::from_str_radix(&signature_hex[i * 2..i * 2 + 2], 16))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if signature.len() != 64 || pem.len() > 4096 || !pem.starts_with("-----BEGIN PUBLIC KEY-----") {
        bail!("invalid Ed25519 public key or detached signature");
    }
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("kerrco-ed25519-{}-{suffix}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let result = (|| {
        for (name, bytes) in [
            ("key.pem", pem.as_bytes()),
            ("message", message),
            ("signature", signature.as_slice()),
        ] {
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(dir.join(name))?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        let inspect = std::process::Command::new("/usr/bin/openssl")
            .args(["pkey", "-pubin", "-in"])
            .arg(dir.join("key.pem"))
            .args(["-text", "-noout"])
            .env_clear()
            .output()?;
        if !inspect.status.success()
            || !String::from_utf8_lossy(&inspect.stdout).contains("ED25519")
        {
            bail!("authority key must be Ed25519");
        }
        let output = std::process::Command::new("/usr/bin/openssl")
            .args(["pkeyutl", "-verify", "-pubin", "-inkey"])
            .arg(dir.join("key.pem"))
            .args(["-rawin", "-in"])
            .arg(dir.join("message"))
            .arg("-sigfile")
            .arg(dir.join("signature"))
            .env_clear()
            .output()?;
        if !output.status.success() {
            bail!("detached Ed25519 signature verification failed");
        }
        Ok(())
    })();
    let cleanup = fs::remove_dir_all(&dir);
    result?;
    cleanup?;
    Ok(())
}
fn authority_deadline(current: i64, signed_expiry: i64, database_expiry: i64) -> i64 {
    current.min(signed_expiry).min(database_expiry)
}
#[derive(Clone)]
pub struct ExecutionStore {
    pool: PgPool,
}
fn hash<T: Serialize>(domain: &str, v: &T) -> Result<String> {
    identity(domain, v).map_err(anyhow::Error::msg)
}
impl ExecutionStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
    pub async fn create(&self, d: LaneDefinition) -> Result<LaneView> {
        let id = d.id().map_err(anyhow::Error::msg)?;
        let lane = Lane::new(d.clone()).map_err(anyhow::Error::msg)?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(71715561298370)")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,14))")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        if let Some(value) = sqlx::query_scalar::<_, Value>(
            "SELECT definition FROM quant.execution_definitions WHERE id=$1",
        )
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        {
            if value != serde_json::to_value(&d)? {
                bail!("immutable execution definition conflict");
            }
            let view = Self::load_locked(&mut tx, &id).await?;
            tx.commit().await?;
            return Ok(view);
        }

        if d.environment != quant_core::execution::Environment::Offline {
            let now: i64 =
                sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp()))::bigint")
                    .fetch_one(&mut *tx)
                    .await?;
            if d.session.starts_at <= now {
                bail!("broker paper/live session must be frozen before its prospective start");
            }
        }

        let p=sqlx::query("SELECT version,snapshot_hash,snapshot FROM quant.portfolio_heads WHERE portfolio_id=$1 FOR UPDATE").bind(&d.portfolio_id).fetch_optional(&mut *tx).await?.context("unknown portfolio")?;
        let portfolio: Portfolio = serde_json::from_value(p.try_get("snapshot")?)?;
        portfolio.validate().map_err(anyhow::Error::msg)?;
        if !portfolio.orders.is_empty() || portfolio.initial_cash > d.capital_ceiling {
            bail!("execution lane requires unused portfolio within capital ceiling");
        }
        let ph: String = p.try_get("snapshot_hash")?;
        if ph != hash("internal-paper-portfolio-snapshot/1", &portfolio)? {
            bail!("portfolio head hash mismatch");
        }
        let pv: i64 = p.try_get("version")?;
        let inserted=sqlx::query("INSERT INTO quant.execution_definitions(id,account_id,portfolio_id,definition,initial_portfolio_version,initial_portfolio_hash)VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(id) DO NOTHING")
   .bind(&id).bind(&d.account_id).bind(&d.portfolio_id).bind(serde_json::to_value(&d)?).bind(pv).bind(&ph).execute(&mut *tx).await?.rows_affected();
        if inserted == 1 {
            sqlx::query("INSERT INTO quant.execution_heads(lane_id,version,snapshot_hash,snapshot,portfolio_version,portfolio_snapshot_hash)VALUES($1,0,$2,$3,$4,$5)").bind(&id).bind(hash("execution-lane-snapshot/1",&lane)?).bind(serde_json::to_value(lane)?).bind(pv).bind(ph).execute(&mut *tx).await?;
        }
        let view = Self::load_locked(&mut tx, &id).await?;
        tx.commit().await?;
        Ok(view)
    }
    pub async fn load(&self, id: &str) -> Result<LaneView> {
        let mut tx = self.pool.begin().await?;
        let v = Self::load_locked(&mut tx, id).await?;
        tx.commit().await?;
        Ok(v)
    }
    pub async fn load_consistent(&self, id: &str) -> Result<LaneView> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let view = Self::load_mode(&mut tx, id, false).await?;
        tx.commit().await?;
        Ok(view)
    }
    async fn load_locked(tx: &mut Transaction<'_, Postgres>, id: &str) -> Result<LaneView> {
        Self::load_mode(tx, id, true).await
    }
    async fn load_mode(
        tx: &mut Transaction<'_, Postgres>,
        id: &str,
        locked: bool,
    ) -> Result<LaneView> {
        if !valid_digest(id) {
            bail!("invalid execution lane identity");
        }
        if locked {
            sqlx::query("SELECT pg_advisory_xact_lock(71715561298370)")
                .execute(&mut **tx)
                .await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,14))")
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
        let head_sql="SELECT d.definition,d.initial_portfolio_version,d.initial_portfolio_hash,h.version,h.snapshot_hash,h.snapshot,h.portfolio_version,h.portfolio_snapshot_hash FROM quant.execution_heads h JOIN quant.execution_definitions d ON d.id=h.lane_id WHERE h.lane_id=$1";
        let head_sql = if locked {
            format!("{head_sql} FOR UPDATE OF h")
        } else {
            head_sql.into()
        };
        let h = sqlx::query(&head_sql)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .context("unknown execution lane")?;
        let d: LaneDefinition = serde_json::from_value(h.try_get("definition")?)?;
        if d.id().map_err(anyhow::Error::msg)? != id {
            bail!("execution definition identity mismatch");
        }
        let portfolio_sql="SELECT d.definition,h.version,h.snapshot_hash,h.snapshot FROM quant.portfolio_heads h JOIN quant.portfolio_definitions d ON d.id=h.portfolio_id WHERE h.portfolio_id=$1";
        let portfolio_sql = if locked {
            format!("{portfolio_sql} FOR UPDATE OF h")
        } else {
            portfolio_sql.into()
        };
        let ph = sqlx::query(&portfolio_sql)
            .bind(&d.portfolio_id)
            .fetch_one(&mut **tx)
            .await?;
        let pd: PortfolioDefinition = serde_json::from_value(ph.try_get("definition")?)?;
        if pd.id()? != d.portfolio_id {
            bail!("portfolio definition mismatch");
        }
        let stored_p: Portfolio = serde_json::from_value(ph.try_get("snapshot")?)?;
        stored_p.validate().map_err(anyhow::Error::msg)?;
        let pv: i64 = ph.try_get("version")?;
        let p_hash: String = ph.try_get("snapshot_hash")?;
        if stored_p.journals.len() != pv as usize
            || hash("internal-paper-portfolio-snapshot/1", &stored_p)? != p_hash
            || h.try_get::<i64, _>("portfolio_version")? != pv
            || h.try_get::<String, _>("portfolio_snapshot_hash")? != p_hash
        {
            bail!("portfolio changed outside its execution lane or head mismatch");
        }
        // Cross-check actual immutable portfolio receipts, not merely the cached journals.
        let financial_rows=sqlx::query("SELECT version,event_id,event,event_hash,previous_snapshot_hash,snapshot_hash,receipt_id FROM quant.portfolio_events WHERE portfolio_id=$1 ORDER BY version LIMIT 20001").bind(&d.portfolio_id).fetch_all(&mut **tx).await?;
        if financial_rows.len() != stored_p.journals.len() {
            bail!("portfolio event table/history mismatch");
        }
        let mut financial =
            Portfolio::new(pd.initial_cash, pd.policy.clone()).map_err(anyhow::Error::msg)?;
        let mut previous = hash("internal-paper-portfolio-snapshot/1", &financial)?;
        for (index, row) in financial_rows.iter().enumerate() {
            let event_id: String = row.try_get("event_id")?;
            let event: quant_core::portfolio::PortfolioEvent =
                serde_json::from_value(row.try_get("event")?)?;
            let journal = &stored_p.journals[index];
            if journal.event_id != event_id
                || journal.event != event
                || row.try_get::<i64, _>("version")? != (index + 1) as i64
            {
                bail!("portfolio immutable journal differs");
            }
            financial
                .apply(&event_id, event.clone())
                .map_err(anyhow::Error::msg)?;
            let next = hash("internal-paper-portfolio-snapshot/1", &financial)?;
            let receipt = PortfolioReceipt {
                portfolio_id: d.portfolio_id.clone(),
                event_id,
                version: (index + 1) as i64,
                event_hash: hash("internal-paper-portfolio-event/1", &event)?,
                previous_snapshot_hash: previous,
                snapshot_hash: next.clone(),
            };
            if row.try_get::<String, _>("event_hash")? != receipt.event_hash
                || row.try_get::<String, _>("previous_snapshot_hash")?
                    != receipt.previous_snapshot_hash
                || row.try_get::<String, _>("snapshot_hash")? != next
                || row.try_get::<String, _>("receipt_id")? != receipt.id()?
            {
                bail!("portfolio financial receipt mismatch");
            }
            previous = next;
        }
        if financial != stored_p {
            bail!("portfolio replay differs from stored state");
        }
        let initial: i64 = h.try_get("initial_portfolio_version")?;
        if initial < 0 || initial > pv {
            bail!("invalid execution portfolio prefix");
        }
        let mut p = Portfolio::new(pd.initial_cash, pd.policy).map_err(anyhow::Error::msg)?;
        for j in stored_p.journals.iter().take(initial as usize) {
            p.apply(&j.event_id, j.event.clone())
                .map_err(anyhow::Error::msg)?;
        }
        if hash("internal-paper-portfolio-snapshot/1", &p)?
            != h.try_get::<String, _>("initial_portfolio_hash")?
        {
            bail!("initial portfolio prefix differs");
        }
        let rows=sqlx::query("SELECT version,event_id,event,event_hash,previous_snapshot_hash,snapshot_hash,portfolio_previous_version,portfolio_version,portfolio_previous_hash,portfolio_snapshot_hash FROM quant.execution_events WHERE lane_id=$1 ORDER BY version LIMIT 20001").bind(id).fetch_all(&mut **tx).await?;
        let version: i64 = h.try_get("version")?;
        if !(0..=20000).contains(&version) || rows.len() != version as usize {
            bail!("execution history length mismatch");
        }
        let mut lane = Lane::new(d).map_err(anyhow::Error::msg)?;
        let mut lh = hash("execution-lane-snapshot/1", &lane)?;
        let mut cursor = initial;
        for (i, row) in rows.iter().enumerate() {
            let eid: String = row.try_get("event_id")?;
            let e: Event = serde_json::from_value(row.try_get("event")?)?;
            if row.try_get::<i64, _>("version")? != (i + 1) as i64
                || row.try_get::<String, _>("event_hash")? != hash("execution-event/1", &e)?
                || row.try_get::<String, _>("previous_snapshot_hash")? != lh
                || row.try_get::<i64, _>("portfolio_previous_version")? != cursor
                || row.try_get::<String, _>("portfolio_previous_hash")?
                    != hash("internal-paper-portfolio-snapshot/1", &p)?
            {
                bail!("execution immutable history mismatch");
            }
            let generated = lane.apply(&mut p, &e, &eid).map_err(anyhow::Error::msg)?;
            for (n, pe) in generated.iter().enumerate() {
                let j = stored_p
                    .journals
                    .get(cursor as usize + n)
                    .context("missing portfolio effect")?;
                if j.event_id != format!("x-{eid}-{n}") || j.event != *pe {
                    bail!("execution financial receipt differs");
                }
            }
            cursor += generated.len() as i64;
            lh = hash("execution-lane-snapshot/1", &lane)?;
            if row.try_get::<i64, _>("portfolio_version")? != cursor
                || row.try_get::<String, _>("portfolio_snapshot_hash")?
                    != hash("internal-paper-portfolio-snapshot/1", &p)?
                || row.try_get::<String, _>("snapshot_hash")? != lh
            {
                bail!("execution effect chain mismatch");
            }
        }
        let cached: Lane = serde_json::from_value(h.try_get("snapshot")?)?;
        if lane != cached
            || lh != h.try_get::<String, _>("snapshot_hash")?
            || cursor != pv
            || p != stored_p
        {
            bail!("execution projection differs from immutable replay");
        }
        Ok(LaneView {
            id: id.into(),
            version,
            snapshot_hash: lh,
            portfolio_version: pv,
            portfolio_snapshot_hash: p_hash,
            lane,
        })
    }
    /// Hold the dispatch authorization gate through transport on one dedicated
    /// session. Closing this connection on drop releases all session locks even
    /// on cancellation/crash; a pooled connection never retains a dispatch lock.
    /// Emergency stop serializes after already-authorized transport, then uses
    /// the latest version so a caller does not lose its stop to a stale CAS.
    pub async fn halt(
        &self,
        id: &str,
        event_id: &str,
        reason: &str,
        at: i64,
        revoke: bool,
    ) -> Result<Receipt> {
        let mut fence = self.dispatch_fence(id).await?;
        let view = fence.load().await?;
        let event = if revoke {
            Event::Revoke {
                reason: reason.into(),
                at,
            }
        } else {
            Event::Kill {
                reason: reason.into(),
                at,
            }
        };
        fence.apply(view.version, event_id, event).await
    }
    pub async fn dispatch_fence(&self, id: &str) -> Result<DispatchFence> {
        if !valid_digest(id) {
            bail!("invalid dispatch lane identity");
        }
        let mut connection = self.pool.acquire().await?;
        connection.close_on_drop();
        sqlx::query("SELECT pg_advisory_lock(71715561298370)")
            .execute(&mut *connection)
            .await?;
        sqlx::query("SELECT pg_advisory_lock(hashtextextended($1,14))")
            .bind(id)
            .execute(&mut *connection)
            .await?;
        Ok(DispatchFence {
            connection,
            lane_id: id.into(),
        })
    }
    pub async fn apply(
        &self,
        id: &str,
        expected: i64,
        event_id: &str,
        event: Event,
    ) -> Result<Receipt> {
        let mut connection = self.pool.acquire().await?;
        Self::apply_connection(&mut connection, id, expected, event_id, event).await
    }
    async fn apply_connection(
        connection: &mut PgConnection,
        id: &str,
        expected: i64,
        event_id: &str,
        event: Event,
    ) -> Result<Receipt> {
        if event_id.is_empty() || event_id.len() > 96 || !(0..20000).contains(&expected) {
            bail!("invalid execution event/version");
        }
        let value = serde_json::to_value(&event)?;
        if serde_json::to_vec(&value)?.len() > 1048576 {
            bail!("execution event resource bound");
        }
        let eh = hash("execution-event/1", &event)?;
        let mut tx = connection.begin().await?;
        let mut view = Self::load_locked(&mut tx, id).await?;
        if let Some(old)=sqlx::query("SELECT event,event_hash,version,snapshot_hash,portfolio_version,portfolio_snapshot_hash FROM quant.execution_events WHERE lane_id=$1 AND event_id=$2").bind(id).bind(event_id).fetch_optional(&mut *tx).await?{
   if old.try_get::<Value,_>("event")?!=value||old.try_get::<String,_>("event_hash")?!=eh{bail!("conflicting execution event identity");}
   let r=Receipt{newly_applied:false,lane_id:id.into(),event_id:event_id.into(),version:old.try_get("version")?,event_hash:eh,snapshot_hash:old.try_get("snapshot_hash")?,portfolio_version:old.try_get("portfolio_version")?,portfolio_snapshot_hash:old.try_get("portfolio_snapshot_hash")?};tx.commit().await?;return Ok(r);
  }
        if expected != view.version {
            bail!("execution compare-and-swap conflict");
        }
        if let Event::Look { at, .. } = &event {
            if view.lane.definition.environment != quant_core::execution::Environment::Offline {
                let now: i64 = sqlx::query_scalar(
                    "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint",
                )
                .fetch_one(&mut *tx)
                .await?;
                if now.abs_diff(*at) > 5 {
                    bail!("prospective operating look requires current database time");
                }
            }
        }
        if let Some(at) = event.risk_admission_at() {
            if view.lane.definition.environment != quant_core::execution::Environment::Offline {
                let now: i64 = sqlx::query_scalar(
                    "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint",
                )
                .fetch_one(&mut *tx)
                .await?;
                if now.abs_diff(at) > 5 {
                    bail!("broker execution admission requires current database time");
                }
                let catalog_hash = view
                    .lane
                    .definition
                    .bundle
                    .artifacts
                    .get("instrument_catalog")
                    .context("frozen instrument catalog required for broker execution")?;
                let document: Value = sqlx::query_scalar(
                    "SELECT document FROM quant.catalog_snapshots WHERE object_hash=$1",
                )
                .bind(catalog_hash)
                .fetch_optional(&mut *tx)
                .await?
                .context("frozen instrument catalog absent")?;
                let catalog: quant_core::catalog::CatalogSnapshot =
                    serde_json::from_value(document)?;
                if quant_core::identity::digest(
                    &quant_core::identity::canonical(&catalog).map_err(anyhow::Error::msg)?,
                ) != *catalog_hash
                {
                    bail!("catalog raw object hash mismatch");
                }
                for symbol in &view.lane.definition.symbols {
                    let instrument = catalog
                        .resolve(symbol, at, at, now)
                        .map_err(anyhow::Error::msg)?;
                    quant_core::execution::validate_cash_instrument(
                        instrument,
                        at,
                        &view.lane.definition.bundle,
                    )
                    .map_err(anyhow::Error::msg)?;
                }
            }

            let mut digests: Vec<String> = view
                .lane
                .definition
                .bundle
                .artifacts
                .values()
                .cloned()
                .collect();
            digests.push(view.lane.definition.bundle.root_digest.clone());
            digests.push(
                view.lane
                    .definition
                    .bundle
                    .id()
                    .map_err(anyhow::Error::msg)?,
            );
            let blocked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant_public.active_restrictions WHERE blocking AND subject_id=ANY($1))").bind(digests).fetch_one(&mut *tx).await?;
            if blocked {
                bail!("active data restriction blocks execution admission");
            }
        }
        if view.lane.definition.environment == quant_core::execution::Environment::Live
            && event.risk_admission_at().is_some()
            && !matches!(event, Event::Activate { .. })
        {
            let at = event
                .risk_admission_at()
                .context("live admission time missing")?;
            Self::check_authority(
                &mut tx,
                view.lane
                    .verified_grant
                    .as_ref()
                    .context("live grant missing")?,
                at,
            )
            .await?;
        }
        if let Event::Activate { grant: Some(g), at } = &event {
            Self::check_authority(&mut tx, g, *at).await?;
        }
        let p_json: Value =
            sqlx::query_scalar("SELECT snapshot FROM quant.portfolio_heads WHERE portfolio_id=$1")
                .bind(&view.lane.definition.portfolio_id)
                .fetch_one(&mut *tx)
                .await?;
        let mut p: Portfolio = serde_json::from_value(p_json)?;
        let old_p = p.clone();
        let effects = view
            .lane
            .apply(&mut p, &event, event_id)
            .map_err(anyhow::Error::msg)?;
        // Portfolio effects use the existing receipt schema, triggers, ledger and FIFO implementation.
        let mut staged = old_p;
        let mut p_version = view.portfolio_version;
        let mut p_hash = view.portfolio_snapshot_hash.clone();
        for (i, effect) in effects.into_iter().enumerate() {
            let pid = format!("x-{event_id}-{i}");
            let previous = p_hash;
            staged
                .apply(&pid, effect.clone())
                .map_err(anyhow::Error::msg)?;
            p_hash = hash("internal-paper-portfolio-snapshot/1", &staged)?;
            p_version += 1;
            let pr = PortfolioReceipt {
                portfolio_id: view.lane.definition.portfolio_id.clone(),
                event_id: pid.clone(),
                version: p_version,
                event_hash: hash("internal-paper-portfolio-event/1", &effect)?,
                previous_snapshot_hash: previous,
                snapshot_hash: p_hash.clone(),
            };
            sqlx::query("INSERT INTO quant.portfolio_events(portfolio_id,version,event_id,event,event_hash,previous_snapshot_hash,snapshot_hash,receipt_id)VALUES($1,$2,$3,$4,$5,$6,$7,$8)").bind(&pr.portfolio_id).bind(p_version).bind(pid).bind(serde_json::to_value(effect)?).bind(&pr.event_hash).bind(&pr.previous_snapshot_hash).bind(&pr.snapshot_hash).bind(pr.id()?).execute(&mut *tx).await?;
            sqlx::query("UPDATE quant.portfolio_heads SET version=$2,snapshot_hash=$3,snapshot=$4,updated_at=clock_timestamp() WHERE portfolio_id=$1 AND version=$5").bind(&pr.portfolio_id).bind(p_version).bind(&p_hash).bind(serde_json::to_value(&staged)?).bind(p_version-1).execute(&mut *tx).await?;
        }
        if staged != p {
            bail!("portfolio staged effects mismatch");
        }
        let lh = hash("execution-lane-snapshot/1", &view.lane)?;
        let version = view.version + 1;
        sqlx::query("INSERT INTO quant.execution_events(lane_id,version,event_id,event,event_hash,previous_snapshot_hash,snapshot_hash,portfolio_previous_version,portfolio_version,portfolio_previous_hash,portfolio_snapshot_hash)VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)").bind(id).bind(version).bind(event_id).bind(value).bind(&eh).bind(&view.snapshot_hash).bind(&lh).bind(view.portfolio_version).bind(p_version).bind(&view.portfolio_snapshot_hash).bind(&p_hash).execute(&mut *tx).await?;
        if sqlx::query("UPDATE quant.execution_heads SET version=$2,snapshot_hash=$3,snapshot=$4,portfolio_version=$5,portfolio_snapshot_hash=$6,updated_at=clock_timestamp() WHERE lane_id=$1 AND version=$7").bind(id).bind(version).bind(&lh).bind(serde_json::to_value(&view.lane)?).bind(p_version).bind(&p_hash).bind(expected).execute(&mut *tx).await?.rows_affected()!=1{bail!("execution head CAS failed");}
        tx.commit().await?;
        Ok(Receipt {
            newly_applied: true,
            lane_id: id.into(),
            event_id: event_id.into(),
            version,
            event_hash: eh,
            snapshot_hash: lh,
            portfolio_version: p_version,
            portfolio_snapshot_hash: p_hash,
        })
    }
    pub async fn validate_binding(
        &self,
        binding: &AcceptanceBinding,
        kind: &str,
        report_digest: &str,
        at: i64,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        Self::validate_binding_tx(&mut tx, binding, kind, report_digest, at, false).await?;
        tx.commit().await?;
        Ok(())
    }
    async fn validate_binding_tx(
        tx: &mut Transaction<'_, Postgres>,
        binding: &AcceptanceBinding,
        kind: &str,
        report_digest: &str,
        at: i64,
        locked: bool,
    ) -> Result<()> {
        binding.bundle.id().map_err(anyhow::Error::msg)?;
        if binding
            .bundle
            .artifacts
            .get(&format!("{kind}_report"))
            .map(String::as_str)
            != Some(report_digest)
        {
            bail!("accepted report is outside exact loaded bundle");
        }
        match kind {
            "scientific" => {
                use quant_core::confirmation::{
                    ConfirmationPolicy, FrozenConfirmation, ReviewedCalibration,
                };
                let request: FrozenConfirmation = binding.object("validation_request")?;
                let policy: ConfirmationPolicy = binding.object("confirmation_policy")?;
                let calibration: ReviewedCalibration = binding.object("reviewed_calibration")?;
                let strategy: quant_core::strategy::Strategy = binding.object("strategy_spec")?;
                let execution: quant_core::simulation::ExecutionConfig =
                    binding.object("execution_config")?;
                strategy.validate().map_err(anyhow::Error::msg)?;
                execution.risk.validate().map_err(anyhow::Error::msg)?;
                let request_id = request.id().map_err(anyhow::Error::msg)?;
                let policy_id = policy.id().map_err(anyhow::Error::msg)?;
                let calibration_id = calibration.id().map_err(anyhow::Error::msg)?;
                let status: Option<Value> =
                    sqlx::query_scalar("SELECT quant_validation.execution_status($1)")
                        .bind(&request_id)
                        .fetch_one(&mut **tx)
                        .await?;
                let status = status.context("protected scientific request is absent")?;
                let report: Value = binding.object("scientific_report")?;
                if status["schema"] != "execution-scientific-status/1"
                    || status["request_id"] != request_id
                    || status["eligible"] != true
                    || status["state"] != "completed"
                    || status["report"] != report
                    || status["policy_id"] != policy_id
                    || status["runner_id"] != request.runner_id
                    || binding.bundle.artifacts.get("execution_binary") != Some(&request.runner_id)
                    || status["complete_program_identity"]
                        != serde_json::to_value(&request.complete_program_identity)?
                    || status["calibration_evidence_id"]
                        != serde_json::to_value(&policy.calibration_evidence_id)?
                    || status["candidates"] != serde_json::to_value(&request.candidates)?
                {
                    bail!("current protected scientific qualification does not match the exact loaded evidence");
                }
                if calibration.policy_id != policy_id
                    || calibration.runner_id != request.runner_id
                    || Some(&calibration.complete_program_identity)
                        != request.complete_program_identity.as_ref()
                    || Some(&calibration.evidence_manifest_id)
                        != policy.calibration_evidence_id.as_ref()
                    || !status["matching_calibration_ids"]
                        .as_array()
                        .is_some_and(|ids| {
                            ids.iter()
                                .any(|id| id == &Value::String(calibration_id.clone()))
                        })
                {
                    bail!("approved calibration identity is absent or mismatched");
                }
                let strategy_id = hash("strategy/1", &strategy)?;
                let execution_id = hash("execution/1", &execution)?;
                if request.candidates.len() != 1
                    || request.candidates[0].strategy_id != strategy_id
                    || request.candidates[0].execution_id != execution_id
                    || request.candidates[0].candidate_id
                        != hash("confirmation-candidate/1", &(&strategy_id, &execution_id))?
                {
                    bail!("loaded strategy/execution differs from protected candidate");
                }
            }
            "operating" => {
                let report: quant_core::execution::QualificationReport =
                    binding.object("operating_report")?;
                if report.at > at
                    || !report.eligible_for_human_operating_review
                    || !report.native_execution_provenance_complete
                    || !report.blockers.is_empty()
                {
                    bail!(
                        "operating report lacks completed native broker provenance or has blockers"
                    );
                }
                let paper = Self::load_mode(tx, &report.lane_id, locked).await?;
                let portfolio_halted:bool=sqlx::query_scalar("SELECT (snapshot->>'halted')::boolean FROM quant.portfolio_heads WHERE portfolio_id=$1").bind(&paper.lane.definition.portfolio_id).fetch_one(&mut **tx).await?;
                if paper.lane.definition.environment
                    != quant_core::execution::Environment::AlpacaPaper
                    || portfolio_halted
                    || paper.lane.report(report.at).map_err(anyhow::Error::msg)? != report
                {
                    bail!("operating report does not reproduce from the actual durable paper lane");
                }
                // Every behavior dependency, including the executable, must
                // have operated prospectively. Only qualification evidence may
                // be added after that session; it cannot alter behavior.
                let behavior = |bundle: &quant_core::execution::LoadedBundle| {
                    bundle
                        .artifacts
                        .iter()
                        .filter(|(name, _)| {
                            ![
                                "scientific_report",
                                "operating_report",
                                "validation_request",
                                "confirmation_policy",
                                "reviewed_calibration",
                            ]
                            .contains(&name.as_str())
                        })
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect::<std::collections::BTreeMap<_, _>>()
                };
                if behavior(&paper.lane.definition.bundle) != behavior(&binding.bundle) {
                    bail!(
                        "paper operating evidence differs from the complete live behavior closure"
                    );
                }
            }
            _ => bail!("unknown execution acceptance kind"),
        }
        Ok(())
    }
    async fn check_authority(
        tx: &mut Transaction<'_, Postgres>,
        g: &CapitalGrant,
        at: i64,
    ) -> Result<i64> {
        let mut deadline = g.expires_at;
        let id = g.id().map_err(anyhow::Error::msg)?;
        let row=sqlx::query("SELECT g.signature_hex,k.public_key_pem FROM quant.execution_grants g JOIN quant.execution_authority_keys k ON k.key_id=g.key_id WHERE g.id=$1 AND g.grant_document=$2 AND g.key_id=$3 AND k.enabled AND 'capital'=ANY(k.purposes)").bind(id).bind(serde_json::to_value(g)?).bind(&g.signer_key_id).fetch_optional(&mut **tx).await?.context("current signed human capital grant absent")?;
        let mut message = b"kerrco-human-capital-grant/1\0".to_vec();
        message.extend(quant_core::identity::canonical(g).map_err(anyhow::Error::msg)?);
        verify_ed25519(
            &row.try_get::<String, _>("public_key_pem")?,
            &message,
            &row.try_get::<String, _>("signature_hex")?,
        )?;
        for (receipt, kind) in [
            (&g.scientific_receipt, "scientific"),
            (&g.operating_receipt, "operating"),
        ] {
            let ok:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.execution_authority_receipts r JOIN quant.execution_authority_keys k ON k.key_id=(r.detail->'acceptance'->>'signer_key_id') WHERE r.id=$1 AND r.kind=$2 AND r.bundle_id=$3 AND r.account_id=$4 AND r.environment='live' AND r.accepted AND r.expires_at>$5 AND k.enabled AND r.kind=ANY(k.purposes))").bind(receipt).bind(kind).bind(&g.bundle_id).bind(&g.account_id).bind(at).fetch_one(&mut **tx).await?;
            if !ok {
                bail!("genuine accepted {kind} authority receipt missing or expired");
            }

            let detail: Value = sqlx::query_scalar(
                "SELECT detail FROM quant.execution_authority_receipts WHERE id=$1",
            )
            .bind(receipt)
            .fetch_one(&mut **tx)
            .await?;
            let binding: AcceptanceBinding = serde_json::from_value(detail["binding"].clone())
                .context("authority acceptance lacks typed independent evidence binding")?;
            let acceptance: HumanAcceptance = serde_json::from_value(detail["acceptance"].clone())?;
            let db_expiry: i64 = sqlx::query_scalar(
                "SELECT expires_at FROM quant.execution_authority_receipts WHERE id=$1",
            )
            .bind(receipt)
            .fetch_one(&mut **tx)
            .await?;
            deadline = authority_deadline(deadline, acceptance.expires_at, db_expiry);
            if acceptance.schema != "human-evidence-acceptance/1"
                || acceptance.kind != kind
                || !acceptance.accepted
                || acceptance.bundle != binding.bundle
                || acceptance.bundle_id != g.bundle_id
                || acceptance.account_id != g.account_id
                || acceptance.environment != Environment::Live
                || acceptance.reviewed_at < 0
                || acceptance.reviewed_at > at
                || acceptance.expires_at <= at
                || acceptance.review_reference.trim().is_empty()
                || acceptance.review_reference.len() > 1024
                || hash("human-evidence-acceptance/1", &acceptance)? != *receipt
            {
                bail!("signed human acceptance does not match exact current grant scope");
            }
            let pem:String=sqlx::query_scalar("SELECT public_key_pem FROM quant.execution_authority_keys WHERE key_id=$1 AND enabled AND $2=ANY(purposes)").bind(&acceptance.signer_key_id).bind(kind).fetch_one(&mut **tx).await?;
            let signature = detail["signature_hex"]
                .as_str()
                .context("genuine detached acceptance signature absent")?;
            let mut message = b"kerrco-human-evidence-acceptance/1\0".to_vec();
            message
                .extend(quant_core::identity::canonical(&acceptance).map_err(anyhow::Error::msg)?);
            verify_ed25519(&pem, &message, signature)?;
            if binding.bundle.id().map_err(anyhow::Error::msg)? != g.bundle_id {
                bail!("acceptance bundle differs from capital grant");
            }
            let report_digest = detail["acceptance"]["report_digest"]
                .as_str()
                .context("acceptance report digest absent")?;
            Self::validate_binding_tx(tx, &binding, kind, report_digest, at, true).await?;
        }
        Ok(deadline)
    }
    pub async fn list(&self) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM quant.execution_definitions ORDER BY created_at,id LIMIT 100",
        )
        .fetch_all(&self.pool)
        .await?)
    }
}

/// Serialized no-retry transport authorization. Keep this value alive until the
/// request outcome is journaled. Kill/revoke/restriction commits share its gate.
pub struct DispatchFence {
    connection: sqlx::pool::PoolConnection<Postgres>,
    lane_id: String,
}
impl DispatchFence {
    pub async fn authorize_activation(&mut self, grant: &CapitalGrant, at: i64) -> Result<()> {
        let mut tx = self.connection.begin().await?;
        let view = ExecutionStore::load_locked(&mut tx, &self.lane_id).await?;
        grant
            .validate(&view.lane.definition, at, view.lane.revocation_epoch)
            .map_err(anyhow::Error::msg)?;
        ExecutionStore::check_authority(&mut tx, grant, at).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn authorize_transport(&mut self, at: i64) -> Result<i64> {
        let mut tx = self.connection.begin().await?;
        let view = ExecutionStore::load_locked(&mut tx, &self.lane_id).await?;
        let mut deadline = view
            .lane
            .transport_deadline(at)
            .map_err(anyhow::Error::msg)?;
        let hash = view
            .lane
            .definition
            .bundle
            .artifacts
            .get("instrument_catalog")
            .context("catalog absent at transport boundary")?;
        let document: Value =
            sqlx::query_scalar("SELECT document FROM quant.catalog_snapshots WHERE object_hash=$1")
                .bind(hash)
                .fetch_one(&mut *tx)
                .await?;
        let catalog: quant_core::catalog::CatalogSnapshot = serde_json::from_value(document)?;
        if quant_core::identity::digest(
            &quant_core::identity::canonical(&catalog).map_err(anyhow::Error::msg)?,
        ) != *hash
        {
            bail!("transport catalog bytes differ");
        }
        if let Some(end) = catalog.license.expires_at {
            deadline = deadline.min(end);
        }
        for symbol in &view.lane.definition.symbols {
            let instrument = catalog
                .resolve(symbol, at, at, at)
                .map_err(anyhow::Error::msg)?;
            quant_core::execution::validate_cash_instrument(
                instrument,
                at,
                &view.lane.definition.bundle,
            )
            .map_err(anyhow::Error::msg)?;
            if let Some(end) = instrument.listing_end {
                deadline = deadline.min(end);
            }
            if let Some(end) = instrument.exposure.as_ref().and_then(|x| x.valid_until) {
                deadline = deadline.min(end);
            }
            for assignment in &instrument.symbols {
                if assignment.symbol == *symbol
                    && assignment.valid_from <= at
                    && assignment.known_at <= at
                {
                    if let Some(end) = assignment.valid_until.filter(|end| *end > at) {
                        deadline = deadline.min(end);
                    }
                }
            }
        }
        let mut digests: Vec<String> = view
            .lane
            .definition
            .bundle
            .artifacts
            .values()
            .cloned()
            .collect();
        digests.push(view.lane.definition.bundle.root_digest.clone());
        digests.push(
            view.lane
                .definition
                .bundle
                .id()
                .map_err(anyhow::Error::msg)?,
        );
        let blocked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant_public.active_restrictions WHERE blocking AND subject_id=ANY($1))").bind(digests).fetch_one(&mut *tx).await?;
        if blocked {
            bail!("active restriction denies transport authorization");
        }
        if view.lane.definition.environment == quant_core::execution::Environment::Live {
            deadline = deadline.min(
                ExecutionStore::check_authority(
                    &mut tx,
                    view.lane
                        .verified_grant
                        .as_ref()
                        .context("live grant missing")?,
                    at,
                )
                .await?,
            );
        }
        tx.commit().await?;
        Ok(deadline)
    }

    pub async fn load(&mut self) -> Result<LaneView> {
        let mut tx = self.connection.begin().await?;
        let view = ExecutionStore::load_locked(&mut tx, &self.lane_id).await?;
        tx.commit().await?;
        Ok(view)
    }
    pub async fn apply(&mut self, expected: i64, event_id: &str, event: Event) -> Result<Receipt> {
        ExecutionStore::apply_connection(
            &mut self.connection,
            &self.lane_id,
            expected,
            event_id,
            event,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quant_core::{
        execution::{Environment, Health, LoadedBundle, PaperSession},
        portfolio::{ObservedMark, OrderAllocation, PortfolioPolicy, SharedOrder, HOUSE},
        risk::OrderState,
    };
    use std::collections::{BTreeMap, BTreeSet};
    #[test]
    fn signed_and_database_acceptance_expiries_bound_dispatch_deadline() {
        assert_eq!(authority_deadline(1000, 105, 900), 105);
        assert_eq!(authority_deadline(1000, 900, 104), 104);
        assert_eq!(authority_deadline(103, 900, 104), 103);
    }
    #[test]
    fn typed_acceptance_objects_cannot_escape_the_exact_canonical_closure() {
        let value =
            serde_json::json!({"schema":"deliberately-unqualified-fixture/1","eligible":false});
        let digest =
            quant_core::identity::digest(&quant_core::identity::canonical(&value).unwrap());
        let mut binding = AcceptanceBinding {
            bundle: LoadedBundle {
                schema: "loaded-execution-bundle/1".into(),
                root_digest: "2".repeat(64),
                artifacts: BTreeMap::from([("scientific_report".into(), digest)]),
            },
            objects: BTreeMap::from([("scientific_report".into(), value.clone())]),
        };
        assert_eq!(binding.object::<Value>("scientific_report").unwrap(), value);
        assert!(binding.object::<Value>("operating_report").is_err());
        binding.objects.insert(
            "scientific_report".into(),
            serde_json::json!({"eligible":true}),
        );
        assert!(binding.object::<Value>("scientific_report").is_err());
    }
    #[tokio::test]
    #[ignore = "requires dedicated KERRCO_TEST_DATABASE_URL and migrations 0014/0016"]
    async fn postgres_execution_atomic_portfolio_fences_dedup_and_immutable_history() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
        let registry = crate::registry::Registry::connect(&url).await.unwrap();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(registry.pool())
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let portfolios = crate::portfolio::PortfolioStore::new(registry.pool().clone());
        let p = portfolios
            .create(PortfolioDefinition {
                schema: "internal-paper-portfolio/1".into(),
                name: format!("execution-test-{suffix}"),
                initial_cash: 100_000_000,
                policy: PortfolioPolicy::default(),
            })
            .await
            .unwrap();
        let d = LaneDefinition {
            schema: "broker-execution-lane/1".into(),
            account_id: format!("execution-account-{suffix}"),
            environment: Environment::Offline,
            portfolio_id: p.id.clone(),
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
        let store = ExecutionStore::new(registry.pool().clone());
        let lane = store.create(d.clone()).await.unwrap();
        assert_eq!(store.create(d.clone()).await.unwrap(), lane);
        let h = Health {
            account_id: d.account_id,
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
        };
        store
            .apply(
                &lane.id,
                0,
                "observe",
                Event::Observe { health: h, at: 100 },
            )
            .await
            .unwrap();
        store
            .apply(
                &lane.id,
                1,
                "activate",
                Event::Activate {
                    grant: None,
                    at: 100,
                },
            )
            .await
            .unwrap();
        let order = SharedOrder {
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
        };
        let event = Event::Reserve {
            order,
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
        };
        let first = store
            .apply(&lane.id, 2, "reserve", event.clone())
            .await
            .unwrap();
        assert!(first.newly_applied);
        let retry = store
            .apply(&lane.id, 2, "reserve", event.clone())
            .await
            .unwrap();
        assert!(!retry.newly_applied);
        assert_eq!(first.snapshot_hash, retry.snapshot_hash);
        assert!(store
            .apply(&lane.id, 2, "other-reserve", event)
            .await
            .is_err());
        let loaded = store.load(&lane.id).await.unwrap();
        let client = loaded.lane.orders.keys().next().unwrap().clone();
        let begin = Event::BeginSend {
            client_order_id: client.clone(),
            at: 101,
        };
        let (a, b) = tokio::join!(
            store.apply(&lane.id, 3, "send", begin.clone()),
            store.apply(&lane.id, 3, "send", begin)
        );
        let a = a.unwrap();
        let b = b.unwrap();
        assert_ne!(a.newly_applied, b.newly_applied);
        assert_eq!(a.snapshot_hash, b.snapshot_hash);
        // Hold the same session gate used by real transport. Actual PostgreSQL
        // lock waiters prove halt, direct key revocation and restriction writes
        // cannot acknowledge a commit before the authorized transport finishes.
        let key_id = format!("dispatch-gate-test-{suffix}");
        sqlx::query("INSERT INTO quant.execution_authority_keys(key_id,public_key_pem,purposes)VALUES($1,$2,ARRAY['capital'])").bind(&key_id).bind("-----BEGIN PUBLIC KEY-----\nSYNTHETIC_OFFLINE_GATE_TEST_ONLY\n-----END PUBLIC KEY-----").execute(registry.pool()).await.unwrap();
        let app_name = format!("execution-dispatch-waiters-{suffix}");
        let options = url
            .parse::<sqlx::postgres::PgConnectOptions>()
            .unwrap()
            .application_name(&app_name);
        let wait_pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(3)
            .connect_with(options)
            .await
            .unwrap();
        let mut fence = store.dispatch_fence(&lane.id).await.unwrap();
        let kill_store = ExecutionStore::new(wait_pool.clone());
        let kill_id = lane.id.clone();
        let kill = tokio::spawn(async move {
            kill_store
                .halt(
                    &kill_id,
                    "concurrent-kill",
                    "synthetic concurrent stop",
                    103,
                    false,
                )
                .await
        });
        let revoke_pool = wait_pool.clone();
        let revoke_key = key_id.clone();
        let revoke = tokio::spawn(async move {
            sqlx::query("UPDATE quant.execution_authority_keys SET enabled=false WHERE key_id=$1")
                .bind(revoke_key)
                .execute(&revoke_pool)
                .await
        });
        let restriction_pool = wait_pool.clone();
        let restriction_id = hash("synthetic-dispatch-restriction", &suffix).unwrap();
        let restriction_subject = hash("synthetic-dispatch-subject", &suffix).unwrap();
        let restrict = tokio::spawn(async move {
            sqlx::query("INSERT INTO quant.data_restrictions(restriction_id,subject_id,reason,blocking,document)VALUES($1,$2,'synthetic dispatch gate proof',true,'{}')").bind(restriction_id).bind(restriction_subject).execute(&restriction_pool).await
        });
        let mut all_waiting = false;
        for _ in 0..300 {
            let waiting:i64=sqlx::query_scalar("SELECT count(DISTINCT a.pid) FROM pg_stat_activity a JOIN pg_locks l ON l.pid=a.pid WHERE a.application_name=$1 AND l.locktype='advisory' AND NOT l.granted").bind(&app_name).fetch_one(registry.pool()).await.unwrap();
            if waiting == 3 {
                all_waiting = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(
            all_waiting,
            "all three actual database operations must wait at the dispatch gate"
        );
        assert!(!kill.is_finished() && !revoke.is_finished() && !restrict.is_finished());
        fence
            .apply(
                4,
                "unknown",
                Event::Unknown {
                    client_order_id: client,
                    reason: "fault-injected transport timeout".into(),
                    at: 102,
                },
            )
            .await
            .unwrap();
        assert_eq!(fence.load().await.unwrap().version, 5);
        drop(fence);
        kill.await.unwrap().unwrap();
        revoke.await.unwrap().unwrap();
        restrict.await.unwrap().unwrap();
        wait_pool.close().await;
        let loaded = store.load(&lane.id).await.unwrap();
        assert!(loaded.lane.killed);
        assert_eq!(store.load_consistent(&lane.id).await.unwrap(), loaded);
        let report = serde_json::to_value(loaded.lane.report(1000).unwrap()).unwrap();
        let digest =
            quant_core::identity::digest(&quant_core::identity::canonical(&report).unwrap());
        let mut binding = AcceptanceBinding {
            bundle: LoadedBundle {
                schema: "loaded-execution-bundle/1".into(),
                root_digest: "9".repeat(64),
                artifacts: BTreeMap::from([("operating_report".into(), digest.clone())]),
            },
            objects: BTreeMap::from([("operating_report".into(), report)]),
        };
        assert!(store
            .validate_binding(&binding, "operating", &digest, 1000)
            .await
            .is_err());
        // Even a row inserted directly with the operator's SQL capability is
        // not a signed human grant. This entire negative fixture rolls back.
        let mut forged_tx = registry.pool().begin().await.unwrap();
        let forged_key = format!("synthetic-forged-signature-{suffix}");
        let public="-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=\n-----END PUBLIC KEY-----\n";
        sqlx::query("INSERT INTO quant.execution_authority_keys(key_id,public_key_pem,purposes)VALUES($1,$2,ARRAY['capital'])").bind(&forged_key).bind(public).execute(&mut *forged_tx).await.unwrap();
        let forged = CapitalGrant {
            schema: "human-capital-grant/1".into(),
            signer_key_id: forged_key.clone(),
            bundle_id: loaded.lane.definition.bundle.id().unwrap(),
            account_id: loaded.lane.definition.account_id.clone(),
            environment: Environment::Live,
            capital_ceiling: 100_000_000,
            symbols: vec!["SPY".into()],
            issued_at: 100,
            expires_at: 1000,
            revocation_epoch: 0,
            scientific_receipt: "4".repeat(64),
            operating_receipt: "5".repeat(64),
            scope: "long_cash_limit_day".into(),
        };
        sqlx::query("INSERT INTO quant.execution_grants(id,grant_document,signature_hex,key_id)VALUES($1,$2,$3,$4)").bind(forged.id().unwrap()).bind(serde_json::to_value(&forged).unwrap()).bind("0".repeat(128)).bind(&forged_key).execute(&mut *forged_tx).await.unwrap();
        let error = ExecutionStore::check_authority(&mut forged_tx, &forged, 103)
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("detached Ed25519 signature verification failed"),
            "{error}"
        );
        forged_tx.rollback().await.unwrap();
        assert!(store
            .validate_binding(&binding, "scientific", &digest, 1000)
            .await
            .is_err());
        binding
            .bundle
            .artifacts
            .insert("operating_report".into(), "8".repeat(64));
        assert!(store
            .validate_binding(&binding, "operating", &digest, 1000)
            .await
            .is_err());
        let financial = portfolios.load(&p.id).await.unwrap();
        assert_eq!(financial.version, 3);
        assert_eq!(financial.portfolio.reserved_cash().unwrap(), 50_050_000);
        assert!(
            sqlx::query("UPDATE quant.execution_events SET event='{}' WHERE lane_id=$1")
                .bind(&lane.id)
                .execute(registry.pool())
                .await
                .is_err()
        );
        assert!(
            sqlx::query("DELETE FROM quant.execution_events WHERE lane_id=$1")
                .bind(&lane.id)
                .execute(registry.pool())
                .await
                .is_err()
        );
        assert!(
            sqlx::query("UPDATE quant.execution_heads SET snapshot='{}' WHERE lane_id=$1")
                .bind(&lane.id)
                .execute(registry.pool())
                .await
                .is_err()
        );
    }
}
