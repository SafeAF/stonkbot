//! Immutable retrospective observation replay records. No execution authority.
use anyhow::{bail, Result};
use quant_core::identity::{identity, valid_digest};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FrozenFrame {
    pub attempt_id: String,
    pub ordinal: i32,
    pub sequence: i64,
    pub received_at_ns: i64,
    pub raw_hash: String,
    pub bytes: i32,
    pub normalized_hash: Option<String>,
    pub observations: i32,
    pub disposition: String,
}

pub struct ObservedStore<'a> {
    pool: &'a PgPool,
}
impl<'a> ObservedStore<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }
    /// A single PostgreSQL statement snapshot freezes a finite receipt prefix,
    /// including control/rejected frames. Future appends are deliberately absent.
    pub async fn frames(&self, stream: &str, limit: usize) -> Result<Vec<FrozenFrame>> {
        if !valid_digest(stream) || limit > 10001 {
            bail!("invalid frozen stream receipt bound");
        }
        let rows=sqlx::query("SELECT a.id attempt_id,a.ordinal,f.sequence,f.received_at_ns,f.raw_hash,f.bytes,f.normalized_hash,f.observations,f.disposition FROM quant.market_stream_frames f JOIN quant.market_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=$1 ORDER BY a.ordinal,f.sequence LIMIT $2")
            .bind(stream).bind(i64::try_from(limit)?).fetch_all(self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|r| FrozenFrame {
                attempt_id: r.get("attempt_id"),
                ordinal: r.get("ordinal"),
                sequence: r.get("sequence"),
                received_at_ns: r.get("received_at_ns"),
                raw_hash: r.get("raw_hash"),
                bytes: r.get("bytes"),
                normalized_hash: r.get("normalized_hash"),
                observations: r.get("observations"),
                disposition: r.get("disposition"),
            })
            .collect())
    }
    pub async fn verify_prefix(&self, stream: &str, frames: &[FrozenFrame]) -> Result<()> {
        if frames.is_empty() || frames.len() > 10000 {
            bail!("empty or oversized frozen receipt prefix");
        }
        if self.frames(stream, frames.len()).await? != frames {
            bail!("frozen stream receipt prefix differs");
        }
        Ok(())
    }
    pub async fn register(&self, definition: &Value) -> Result<String> {
        let id = identity("observed-replay-freeze/1", definition).map_err(anyhow::Error::msg)?;
        let stream = definition["stream_plan_id"]
            .as_str()
            .filter(|s| valid_digest(s))
            .ok_or_else(|| anyhow::anyhow!("invalid observed stream identity"))?;
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO quant.observed_replay_plans(id,stream_plan_id,definition)VALUES($1,$2,$3)ON CONFLICT DO NOTHING").bind(&id).bind(stream).bind(definition).execute(&mut *tx).await?;
        let same: bool =
            sqlx::query_scalar("SELECT definition=$2 FROM quant.observed_replay_plans WHERE id=$1")
                .bind(&id)
                .bind(definition)
                .fetch_one(&mut *tx)
                .await?;
        if !same {
            bail!("observed replay plan identity conflict");
        }
        tx.commit().await?;
        Ok(id)
    }
    pub async fn plan(&self, id: &str) -> Result<Value> {
        if !valid_digest(id) {
            bail!("invalid observed replay identity");
        }
        let value: Value =
            sqlx::query_scalar("SELECT definition FROM quant.observed_replay_plans WHERE id=$1")
                .bind(id)
                .fetch_one(self.pool)
                .await?;
        if identity("observed-replay-freeze/1", &value).map_err(anyhow::Error::msg)? != id {
            bail!("observed replay plan checksum differs");
        }
        Ok(value)
    }
    pub async fn record(
        &self,
        id: &str,
        result: &str,
        timeline: &str,
        build: &str,
        counts: (usize, usize),
    ) -> Result<Value> {
        if [id, result, timeline, build]
            .iter()
            .any(|s| !valid_digest(s))
            || counts.0 == 0
            || counts.0 > 1000
            || counts.1 > counts.0
        {
            bail!("invalid observed replay result metadata");
        }
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO quant.observed_replay_results(plan_id,result_hash,timeline_hash,build_hash,decisions,ready,blocked)VALUES($1,$2,$3,$4,$5,$6,$7)ON CONFLICT DO NOTHING").bind(id).bind(result).bind(timeline).bind(build).bind(i32::try_from(counts.0)?).bind(i32::try_from(counts.1)?).bind(i32::try_from(counts.0-counts.1)?).execute(&mut *tx).await?;
        let same:bool=sqlx::query_scalar("SELECT result_hash=$2 AND timeline_hash=$3 AND build_hash=$4 AND decisions=$5 AND ready=$6 FROM quant.observed_replay_results WHERE plan_id=$1").bind(id).bind(result).bind(timeline).bind(build).bind(i32::try_from(counts.0)?).bind(i32::try_from(counts.1)?).fetch_one(&mut *tx).await?;
        if !same {
            bail!("immutable observed replay result differs");
        }
        tx.commit().await?;
        self.show(id).await
    }
    pub async fn show(&self, id: &str) -> Result<Value> {
        if !valid_digest(id) {
            bail!("invalid observed replay identity");
        }
        let row=sqlx::query("SELECT p.id,r.result_hash,r.timeline_hash,r.build_hash,r.decisions,r.ready,r.blocked FROM quant.observed_replay_plans p LEFT JOIN quant.observed_replay_results r ON r.plan_id=p.id WHERE p.id=$1").bind(id).fetch_one(self.pool).await?;
        Ok(
            json!({"schema":"observed-replay-status/1","plan_id":row.get::<String,_>("id"),"result_hash":row.get::<Option<String>,_>("result_hash"),"timeline_hash":row.get::<Option<String>,_>("timeline_hash"),"build_hash":row.get::<Option<String>,_>("build_hash"),"decisions":row.get::<Option<i32>,_>("decisions"),"ready":row.get::<Option<i32>,_>("ready"),"blocked":row.get::<Option<i32>,_>("blocked"),"scope":"retrospective_signal_only","metadata_only":true,"holdings_simulated":false,"broker_authority":false,"known_coverage_gaps":true,"qualified":false,"live_eligible":false}),
        )
    }
}
