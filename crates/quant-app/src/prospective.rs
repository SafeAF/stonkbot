//! Atomic prospective observations and the existing internal-paper ledger.
use crate::{
    observed::FrozenFrame,
    portfolio::{PortfolioDefinition, PortfolioStore},
};
use anyhow::{bail, Context, Result};
use quant_core::{
    identity::{identity, valid_digest},
    internal_paper::{InternalPaperReport, PaperTick},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{pool::PoolConnection, PgPool, Postgres, Row};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tick {
    pub schema: String,
    pub plan_id: String,
    pub ordinal: i32,
    pub at_ns: i64,
    pub observation_prefix_len: usize,
    pub frames: Vec<FrozenFrame>,
    pub report_hash: String,
    pub portfolio_version: i64,
    pub portfolio_snapshot_hash: String,
    pub previous_tick_id: Option<String>,
}
impl Tick {
    pub fn id(&self) -> Result<String> {
        identity("prospective-paper-tick/1", self).map_err(anyhow::Error::msg)
    }
    pub fn core(&self) -> PaperTick {
        PaperTick {
            at: self.at_ns / 1_000_000_000,
            observation_prefix_len: self.observation_prefix_len,
        }
    }
}
pub struct ProspectiveStore<'a> {
    pool: &'a PgPool,
}
impl<'a> ProspectiveStore<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }
    pub async fn clock(&self) -> Result<i64> {
        Ok(
            sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp())*1000000000)::bigint")
                .fetch_one(self.pool)
                .await?,
        )
    }
    /// A dedicated connection owns the session lock; callers must close it.
    pub async fn gate(&self, id: &str) -> Result<PoolConnection<Postgres>> {
        if !valid_digest(id) {
            bail!("invalid prospective plan identity");
        }
        let mut c = self.pool.acquire().await?;
        c.close_on_drop();
        let locked: bool =
            sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1,729291))")
                .bind(id)
                .fetch_one(&mut *c)
                .await?;
        if !locked {
            c.close().await?;
            bail!("prospective plan is already processing");
        }
        Ok(c)
    }
    pub async fn register(
        &self,
        definition: &Value,
        portfolio: PortfolioDefinition,
    ) -> Result<String> {
        let id = identity("prospective-paper-session/1", definition).map_err(anyhow::Error::msg)?;
        let stream = definition["stream_plan_id"]
            .as_str()
            .filter(|s| valid_digest(s))
            .context("invalid prospective source identity")?;
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='10s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(71715561298370)")
            .execute(&mut *tx)
            .await?;
        let view = PortfolioStore::create_locked(&mut tx, portfolio).await?;
        if definition["portfolio_id"].as_str() != Some(&view.id) {
            bail!("prospective portfolio identity mismatch");
        }
        sqlx::query("INSERT INTO quant.prospective_plans(id,stream_plan_id,portfolio_id,definition)VALUES($1,$2,$3,$4)")
            .bind(&id).bind(stream).bind(&view.id).bind(definition).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(id)
    }
    pub async fn plan(&self, id: &str) -> Result<Value> {
        if !valid_digest(id) {
            bail!("invalid prospective plan identity");
        }
        let v: Value =
            sqlx::query_scalar("SELECT definition FROM quant.prospective_plans WHERE id=$1")
                .bind(id)
                .fetch_one(self.pool)
                .await?;
        if identity("prospective-paper-session/1", &v).map_err(anyhow::Error::msg)? != id {
            bail!("prospective plan checksum differs");
        }
        Ok(v)
    }
    pub async fn ticks(&self, id: &str) -> Result<Vec<Tick>> {
        let rows = sqlx::query("SELECT id,tick FROM quant.prospective_ticks WHERE plan_id=$1 ORDER BY ordinal LIMIT 101").bind(id).fetch_all(self.pool).await?;
        if rows.len() > 100 {
            bail!("prospective tick bound");
        }
        let mut ticks: Vec<Tick> = vec![];
        for row in rows {
            let t: Tick = serde_json::from_value(row.try_get("tick")?)?;
            if t.plan_id != id
                || t.ordinal != ticks.len() as i32 + 1
                || t.previous_tick_id != ticks.last().map(Tick::id).transpose()?
                || t.id()? != row.try_get::<String, _>("id")?
            {
                bail!("prospective tick chain differs");
            }
            ticks.push(t);
        }
        Ok(ticks)
    }
    pub async fn ended(&self, id: &str) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM quant.prospective_endings WHERE plan_id=$1)",
        )
        .bind(id)
        .fetch_one(self.pool)
        .await?)
    }
    /// The complete journal suffix and knowledge receipt commit together. A
    /// crash before commit changes neither; a retry replays the durable prefix.
    pub async fn record(
        &self,
        portfolio_id: &str,
        tick: &mut Tick,
        report: &InternalPaperReport,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='30s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,729292))")
            .bind(&tick.plan_id)
            .execute(&mut *tx)
            .await?;
        let mut view = PortfolioStore::load_locked(&mut tx, portfolio_id, true).await?;
        let rows = sqlx::query("SELECT id,tick FROM quant.prospective_ticks WHERE plan_id=$1 ORDER BY ordinal LIMIT 101")
            .bind(&tick.plan_id).fetch_all(&mut *tx).await?;
        if rows.len() >= 100 || report.ticks.len() != rows.len() + 1 {
            bail!("prospective replay must extend every durable tick exactly once");
        }
        let mut predecessor: Option<String> = None;
        let mut old_head: Option<(i64, String)> = None;
        for (index, (row, replayed)) in rows.iter().zip(&report.ticks).enumerate() {
            let stored: Tick = serde_json::from_value(row.try_get("tick")?)?;
            if stored.id()? != row.try_get::<String, _>("id")?
                || stored.plan_id != tick.plan_id
                || stored.ordinal != index as i32 + 1
                || stored.previous_tick_id != predecessor
                || replayed.ordinal != index
                || replayed.tick != stored.core()
                || replayed.journal_events as i64 != stored.portfolio_version
                || replayed.portfolio_snapshot_hash != stored.portfolio_snapshot_hash
            {
                bail!("prospective historical tick differs from exact financial replay");
            }
            predecessor = Some(stored.id()?);
            old_head = Some((stored.portfolio_version, stored.portfolio_snapshot_hash));
        }
        if tick.previous_tick_id != predecessor
            || report.ticks.last().is_none_or(|t| t.tick != tick.core())
            || old_head.as_ref().is_some_and(|(version, hash)| {
                *version != view.version || *hash != view.snapshot_hash
            })
            || (old_head.is_none() && view.version != 0)
        {
            bail!("prospective ledger must match its last atomic tick before advancing");
        }
        if report.portfolio.journals.len() < view.portfolio.journals.len()
            || report.portfolio.journals[..view.portfolio.journals.len()] != view.portfolio.journals
        {
            bail!("prospective ledger diverged from immutable model prefix");
        }
        for journal in &report.portfolio.journals[view.portfolio.journals.len()..] {
            let receipt = PortfolioStore::apply_locked(
                &mut tx,
                portfolio_id,
                view.version,
                &journal.event_id,
                journal.event.clone(),
            )
            .await?;
            view.version = receipt.version;
        }
        view = PortfolioStore::load_locked(&mut tx, portfolio_id, true).await?;
        if view.portfolio != report.portfolio {
            bail!("prospective existing-ledger replay mismatch");
        }
        tick.portfolio_version = view.version;
        tick.portfolio_snapshot_hash = view.snapshot_hash;
        let value = serde_json::to_value(&tick)?;
        sqlx::query(
            "INSERT INTO quant.prospective_ticks(id,plan_id,ordinal,tick)VALUES($1,$2,$3,$4)",
        )
        .bind(tick.id()?)
        .bind(&tick.plan_id)
        .bind(tick.ordinal)
        .bind(value)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn stop(&self, id: &str, reason: &str) -> Result<()> {
        if self.ended(id).await? {
            return Ok(());
        }
        sqlx::query("INSERT INTO quant.prospective_endings(plan_id,reason)VALUES($1,$2)ON CONFLICT DO NOTHING").bind(id).bind(reason).execute(self.pool).await?;
        Ok(())
    }
    pub async fn status(&self, id: &str) -> Result<Value> {
        self.plan(id).await?;
        let ticks = self.ticks(id).await?;
        let last = ticks.last();
        Ok(
            json!({"schema":"prospective-paper-status/1","plan_id":id,"ticks":ticks.len(),"last_tick_id":last.map(Tick::id).transpose()?,"last_at_ns":last.map(|t|t.at_ns),"observations":last.map(|t|t.observation_prefix_len),"report_hash":last.map(|t|&t.report_hash),"portfolio_version":last.map(|t|t.portfolio_version),"portfolio_snapshot_hash":last.map(|t|&t.portfolio_snapshot_hash),"stopped":self.ended(id).await?,"scope":"prospective_internal_model","native_fill_parity_established":false,"metadata_only":true,"qualified":false,"broker_authority":false,"live_eligible":false}),
        )
    }
}
