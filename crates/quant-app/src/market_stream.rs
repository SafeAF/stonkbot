//! Append-only capture receipts. No market value, credential or trading
//! authority is exposed by these read models.
use anyhow::{bail, Context, Result};
use quant_core::identity::{identity, valid_digest};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool, Row};

pub const STREAM_GATE: i64 = 71715561298380;
fn safe_ending(value: &Value) -> Value {
    let outcome = value["outcome"]
        .as_str()
        .filter(|name| {
            [
                "operator_closed_unresolved",
                "bounded_window_complete",
                "capture_allowance_exhausted",
                "idle_or_handshake_timeout",
                "operator_interrupted",
                "provider_closed",
                "capture_failed",
            ]
            .contains(name)
        })
        .unwrap_or("unrecognized_quarantined");
    json!({"outcome":outcome,"capture_failed":value["capture_failed"].as_bool().unwrap_or(true),"unresolved_gap":true,"allowance_refunded":false,"qualified":false,"live_eligible":false})
}

pub struct StreamStore<'a> {
    pool: &'a PgPool,
}
impl<'a> StreamStore<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }
    pub async fn register(&self, plan: &Value) -> Result<String> {
        let id = identity("market-stream-plan/1", plan).map_err(anyhow::Error::msg)?;
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO quant.market_stream_plans(id,definition)VALUES($1,$2)ON CONFLICT DO NOTHING").bind(&id).bind(plan).execute(&mut *tx).await?;
        let same: bool =
            sqlx::query_scalar("SELECT definition=$2 FROM quant.market_stream_plans WHERE id=$1")
                .bind(&id)
                .bind(plan)
                .fetch_one(&mut *tx)
                .await?;
        if !same {
            bail!("stream plan identity conflict");
        }
        tx.commit().await?;
        Ok(id)
    }
    pub async fn plan(&self, id: &str) -> Result<Value> {
        if !valid_digest(id) {
            bail!("invalid stream plan identity");
        }
        let plan: Value =
            sqlx::query_scalar("SELECT definition FROM quant.market_stream_plans WHERE id=$1")
                .bind(id)
                .fetch_one(self.pool)
                .await?;
        if identity("market-stream-plan/1", &plan).map_err(anyhow::Error::msg)? != id {
            bail!("stream plan checksum mismatch");
        }
        Ok(plan)
    }
    pub async fn reserve(&self, id: &str, build: &str) -> Result<String> {
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        let attempt = sqlx::query_scalar("SELECT quant.reserve_market_stream($1,$2)")
            .bind(id)
            .bind(build)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(attempt)
    }
    pub async fn usage(&self, id: &str) -> Result<(i64, i64, i64)> {
        Ok(sqlx::query_as("SELECT count(*),coalesce(sum(bytes),0)::bigint,coalesce(sum(observations),0)::bigint FROM quant.market_stream_frames f JOIN quant.market_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=$1").bind(id).fetch_one(self.pool).await?)
    }
    #[allow(clippy::too_many_arguments)] // one immutable frame's SQL receipt fields
    pub async fn append(
        &self,
        attempt: &str,
        received: i64,
        raw: &str,
        bytes: usize,
        normalized: Option<&str>,
        observations: usize,
        disposition: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(attempt)
            .execute(&mut *tx)
            .await?;
        let ended: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM quant.market_stream_endings WHERE attempt_id=$1)",
        )
        .bind(attempt)
        .fetch_one(&mut *tx)
        .await?;
        if ended {
            bail!("stream attempt already terminal");
        }
        let (sequence, previous): (i64,i64) = sqlx::query_as("SELECT coalesce(max(sequence),0)+1,coalesce(max(received_at_ns),0)FROM quant.market_stream_frames WHERE attempt_id=$1").bind(attempt).fetch_one(&mut *tx).await?;
        if received < previous {
            bail!("capture clock moved backwards; retain gap");
        }
        sqlx::query("INSERT INTO quant.market_stream_frames(attempt_id,sequence,received_at_ns,raw_hash,bytes,normalized_hash,observations,disposition)VALUES($1,$2,$3,$4,$5,$6,$7,$8)").bind(attempt).bind(sequence).bind(received).bind(raw).bind(i32::try_from(bytes)?).bind(normalized).bind(i32::try_from(observations)?).bind(disposition).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn finish(&self, attempt: &str, receipt: &Value) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(attempt)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO quant.market_stream_endings(attempt_id,receipt)VALUES($1,$2)ON CONFLICT DO NOTHING").bind(attempt).bind(receipt).execute(&mut *tx).await?;
        let same: bool = sqlx::query_scalar(
            "SELECT receipt=$2 FROM quant.market_stream_endings WHERE attempt_id=$1",
        )
        .bind(attempt)
        .bind(receipt)
        .fetch_one(&mut *tx)
        .await?;
        if !same {
            bail!("stream terminal receipt conflict");
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn close_unresolved(&self, attempt: &str) -> Result<Value> {
        if !valid_digest(attempt) {
            bail!("invalid attempt identity");
        }
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM quant.market_stream_attempts WHERE id=$1)",
        )
        .bind(attempt)
        .fetch_one(self.pool)
        .await?;
        if !exists {
            bail!("unknown stream attempt");
        }
        if let Some(value) = sqlx::query_scalar::<_, Value>(
            "SELECT receipt FROM quant.market_stream_endings WHERE attempt_id=$1",
        )
        .bind(attempt)
        .fetch_optional(self.pool)
        .await?
        {
            return Ok(safe_ending(&value));
        }
        let receipt = json!({"schema":"market-stream-ending/1","attempt":attempt,"outcome":"operator_closed_unresolved","unresolved_gap":true,"allowance_refunded":false,"qualified":false,"live_eligible":false});
        self.finish(attempt, &receipt).await?;
        Ok(receipt)
    }
    pub async fn normalized(&self, plan: &str) -> Result<Vec<(String, String, i64, i64, i64)>> {
        // Rows remain receipt ordered. Each tuple independently binds raw bytes,
        // normalized bytes and actual frame capture time.
        Ok(sqlx::query_as("SELECT normalized_hash,raw_hash,received_at_ns,observations::bigint,f.bytes::bigint FROM quant.market_stream_frames f JOIN quant.market_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=$1 AND normalized_hash IS NOT NULL ORDER BY a.ordinal,f.sequence").bind(plan).fetch_all(self.pool).await?)
    }
    pub async fn status(&self, plan: Option<&str>) -> Result<Value> {
        if plan.is_some_and(|id| !valid_digest(id)) {
            bail!("invalid stream identity");
        }
        let rows=sqlx::query("SELECT p.id,(SELECT count(*)FROM quant.market_stream_attempts a WHERE a.plan_id=p.id)::bigint attempts,(SELECT count(*)FROM quant.market_stream_attempts a WHERE a.plan_id=p.id AND NOT EXISTS(SELECT 1 FROM quant.market_stream_endings e WHERE e.attempt_id=a.id))::bigint unresolved,(SELECT coalesce(jsonb_agg(jsonb_build_object('attempt',a.id,'ordinal',a.ordinal,'terminal',e.receipt)ORDER BY a.ordinal),'[]')FROM quant.market_stream_attempts a LEFT JOIN quant.market_stream_endings e ON e.attempt_id=a.id WHERE a.plan_id=p.id)connections FROM quant.market_stream_plans p WHERE $1::text IS NULL OR p.id=$1 ORDER BY p.created_at DESC,p.id LIMIT 100").bind(plan).fetch_all(self.pool).await?;
        let mut values = Vec::new();
        for row in rows {
            let id: String = row.get("id");
            let usage = self.usage(&id).await?;
            let untrusted: Value = row.get("connections");
            let connections:Vec<Value>=untrusted.as_array().context("invalid stream connection metadata")?.iter().take(8).map(|item|{
                let attempt=item["attempt"].as_str().filter(|id|valid_digest(id));
                json!({"attempt":attempt,"ordinal":item["ordinal"].as_u64().filter(|n|*n<=8),"terminal":if item["terminal"].is_null(){Value::Null}else{safe_ending(&item["terminal"])}})
            }).collect();
            values.push(json!({"plan_id":id,"connections_debited":row.get::<i64,_>("attempts"),"unresolved_connections":row.get::<i64,_>("unresolved"),"frames":usage.0,"payload_bytes":usage.1,"minute_observations":usage.2,"connections":connections,"qualified":false,"live_eligible":false}));
        }
        Ok(
            json!({"schema":"market-stream-status/1","plans":values,"metadata_only":true,"maximum_plans":100,"qualified":false,"live_eligible":false}),
        )
    }
}
pub async fn acquire_gate(connection: &mut PgConnection) -> Result<()> {
    let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(STREAM_GATE)
        .fetch_one(connection)
        .await
        .context("stream capability lock failed")?;
    if !acquired {
        bail!("another native market-stream recorder is active");
    }
    Ok(())
}
