//! Private append-only paper account observation receipts. No order authority.
use anyhow::{bail, Result};
use quant_core::identity::{identity, valid_digest};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool, Row};

pub const PAPER_STREAM_GATE: i64 = 71715561298390;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FrameReceipt {
    pub attempt_id: String,
    pub ordinal: i32,
    pub sequence: i64,
    pub received_at_ns: i64,
    pub raw_hash: String,
    pub bytes: i32,
    pub disposition: String,
}

pub struct PaperStreamStore<'a> {
    pool: &'a PgPool,
}
impl<'a> PaperStreamStore<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }
    pub async fn principal(&self) -> Result<()> {
        let (db, user): (String, String) =
            sqlx::query_as("SELECT current_database()::text,session_user::text")
                .fetch_one(self.pool)
                .await?;
        if user != "kerrco_broker" && !(db == "kerrco_quant_test" && user == "kerrco_admin") {
            bail!("paper observations require the actual isolated broker login");
        }
        Ok(())
    }
    pub async fn register(&self, definition: &Value) -> Result<String> {
        self.principal().await?;
        let id = identity("paper-stream-plan/1", definition).map_err(anyhow::Error::msg)?;
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO quant.paper_stream_plans(id,lane_id,definition)VALUES($1,$2,$3)ON CONFLICT DO NOTHING").bind(&id).bind(definition["lane_id"].as_str()).bind(definition).execute(&mut *tx).await?;
        let same: bool =
            sqlx::query_scalar("SELECT definition=$2 FROM quant.paper_stream_plans WHERE id=$1")
                .bind(&id)
                .bind(definition)
                .fetch_one(&mut *tx)
                .await?;
        if !same {
            bail!("immutable paper stream plan conflict");
        }
        tx.commit().await?;
        Ok(id)
    }
    pub async fn plan(&self, id: &str) -> Result<Value> {
        if !valid_digest(id) {
            bail!("invalid paper stream plan identity");
        }
        let value: Value =
            sqlx::query_scalar("SELECT definition FROM quant.paper_stream_plans WHERE id=$1")
                .bind(id)
                .fetch_one(self.pool)
                .await?;
        if identity("paper-stream-plan/1", &value).map_err(anyhow::Error::msg)? != id {
            bail!("paper stream plan checksum differs");
        }
        Ok(value)
    }
    pub async fn reserve(&self, id: &str, build: &str) -> Result<String> {
        Ok(
            sqlx::query_scalar("SELECT quant.reserve_paper_stream($1,$2)")
                .bind(id)
                .bind(build)
                .fetch_one(self.pool)
                .await?,
        )
    }
    pub async fn usage(&self, id: &str) -> Result<(i64, i64)> {
        Ok(sqlx::query_as("SELECT count(*),coalesce(sum(f.bytes),0)::bigint FROM quant.paper_stream_frames f JOIN quant.paper_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=$1").bind(id).fetch_one(self.pool).await?)
    }
    pub async fn preflight(&self, attempt: &str, receipt: &str, matched: bool) -> Result<()> {
        sqlx::query("INSERT INTO quant.paper_stream_preflights(attempt_id,receipt_hash,account_matched)VALUES($1,$2,$3)").bind(attempt).bind(receipt).bind(matched).execute(self.pool).await?;
        Ok(())
    }
    pub async fn append(
        &self,
        attempt: &str,
        received: i64,
        raw: &str,
        bytes: usize,
        disposition: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(71715561298391)")
            .execute(&mut *tx)
            .await?;
        let sequence: i64 = sqlx::query_scalar(
            "SELECT coalesce(max(sequence),0)+1 FROM quant.paper_stream_frames WHERE attempt_id=$1",
        )
        .bind(attempt)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query("INSERT INTO quant.paper_stream_frames(attempt_id,sequence,received_at_ns,raw_hash,bytes,disposition)VALUES($1,$2,$3,$4,$5,$6)").bind(attempt).bind(sequence).bind(received).bind(raw).bind(i32::try_from(bytes)?).bind(disposition).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn finish(&self, attempt: &str, outcome: &str) -> Result<()> {
        sqlx::query("INSERT INTO quant.paper_stream_endings(attempt_id,outcome)VALUES($1,$2)ON CONFLICT DO NOTHING").bind(attempt).bind(outcome).execute(self.pool).await?;
        let actual: String = sqlx::query_scalar(
            "SELECT outcome FROM quant.paper_stream_endings WHERE attempt_id=$1",
        )
        .bind(attempt)
        .fetch_one(self.pool)
        .await?;
        if actual != outcome {
            bail!("paper stream terminal receipt conflict");
        }
        Ok(())
    }
    pub async fn close(&self, attempt: &str) -> Result<Value> {
        if !valid_digest(attempt) {
            bail!("invalid paper attempt identity");
        }
        self.principal().await?;
        sqlx::query("INSERT INTO quant.paper_stream_endings(attempt_id,outcome)VALUES($1,'operator_closed_unresolved')ON CONFLICT DO NOTHING").bind(attempt).execute(self.pool).await?;
        Ok(
            json!({"attempt":attempt,"terminal":true,"reconciliation_required":true,"allowance_refunded":false,"qualified":false,"live_eligible":false}),
        )
    }
    pub async fn frames(&self, id: &str) -> Result<Vec<FrameReceipt>> {
        let rows=sqlx::query("SELECT a.id attempt_id,a.ordinal,f.sequence,f.received_at_ns,f.raw_hash,f.bytes,f.disposition FROM quant.paper_stream_frames f JOIN quant.paper_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=$1 ORDER BY a.ordinal,f.sequence LIMIT 10001").bind(id).fetch_all(self.pool).await?;
        if rows.len() > 10000 {
            bail!("paper receipt prefix exceeds frozen capacity");
        }
        Ok(rows
            .into_iter()
            .map(|r| FrameReceipt {
                attempt_id: r.get("attempt_id"),
                ordinal: r.get("ordinal"),
                sequence: r.get("sequence"),
                received_at_ns: r.get("received_at_ns"),
                raw_hash: r.get("raw_hash"),
                bytes: r.get("bytes"),
                disposition: r.get("disposition"),
            })
            .collect())
    }
    pub async fn link(&self, record: &Value) -> Result<String> {
        self.principal().await?;
        let id = identity("paper-stream-recovery-link/1", record).map_err(anyhow::Error::msg)?;
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO quant.paper_stream_recovery_links(id,plan_id,recovery_hash,record)VALUES($1,$2,$3,$4)ON CONFLICT DO NOTHING").bind(&id).bind(record["plan_id"].as_str()).bind(record["recovery_result_hash"].as_str()).bind(record).execute(&mut *tx).await?;
        let same: bool = sqlx::query_scalar(
            "SELECT record=$2 FROM quant.paper_stream_recovery_links WHERE id=$1",
        )
        .bind(&id)
        .bind(record)
        .fetch_one(&mut *tx)
        .await?;
        if !same {
            bail!("paper recovery link identity conflict");
        }
        tx.commit().await?;
        Ok(id)
    }
    pub async fn recovery_link(&self, id: &str) -> Result<Value> {
        if !valid_digest(id) {
            bail!("invalid paper recovery link identity");
        }
        let value: Value =
            sqlx::query_scalar("SELECT record FROM quant.paper_stream_recovery_links WHERE id=$1")
                .bind(id)
                .fetch_one(self.pool)
                .await?;
        if identity("paper-stream-recovery-link/1", &value).map_err(anyhow::Error::msg)? != id {
            bail!("paper recovery link checksum differs");
        }
        Ok(value)
    }
    pub async fn handoff(&self, predecessor: &str, successor: &str, link: &str) -> Result<Value> {
        self.principal().await?;
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET LOCAL lock_timeout='2s';SET LOCAL statement_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO quant.paper_stream_handoffs(predecessor_plan_id,successor_plan_id,recovery_link_id)VALUES($1,$2,$3)ON CONFLICT DO NOTHING").bind(predecessor).bind(successor).bind(link).execute(&mut *tx).await?;
        let same:bool=sqlx::query_scalar("SELECT successor_plan_id=$2 AND recovery_link_id=$3 FROM quant.paper_stream_handoffs WHERE predecessor_plan_id=$1").bind(predecessor).bind(successor).bind(link).fetch_one(&mut *tx).await?;
        if !same {
            bail!("immutable observation handoff conflict");
        }
        tx.commit().await?;
        Ok(
            json!({"schema":"paper-observation-handoff/1","predecessor_plan_id":predecessor,"successor_plan_id":successor,"recovery_link_id":link,"same_financial_lane":true,"trading_session_extended":false,"activation_performed":false,"rearm_performed":false,"qualified":false,"live_eligible":false}),
        )
    }
    pub async fn status(&self, id: Option<&str>) -> Result<Value> {
        if id.is_some_and(|s| !valid_digest(s)) {
            bail!("invalid paper plan identity");
        }
        let rows=sqlx::query("SELECT p.id,(SELECT count(*) FROM quant.paper_stream_attempts a WHERE a.plan_id=p.id)::bigint attempts,(SELECT count(*) FROM quant.paper_stream_attempts a WHERE a.plan_id=p.id AND NOT EXISTS(SELECT 1 FROM quant.paper_stream_endings e WHERE e.attempt_id=a.id))::bigint unresolved,(SELECT count(*) FROM quant.paper_stream_recovery_links l WHERE l.plan_id=p.id)::bigint links,(SELECT successor_plan_id FROM quant.paper_stream_handoffs h WHERE h.predecessor_plan_id=p.id) successor FROM quant.paper_stream_plans p WHERE $1::text IS NULL OR p.id=$1 ORDER BY p.created_at DESC,p.id LIMIT 100").bind(id).fetch_all(self.pool).await?;
        let mut values = Vec::new();
        for row in rows {
            let id: String = row.get("id");
            let usage = self.usage(&id).await?;
            values.push(json!({"plan_id":id,"connections_debited":row.get::<i64,_>("attempts"),"unresolved_connections":row.get::<i64,_>("unresolved"),"frames":usage.0,"payload_bytes":usage.1,"recovery_links":row.get::<i64,_>("links"),"successor_plan_id":row.get::<Option<String>,_>("successor"),"reconciliation_required":true}));
        }
        Ok(
            json!({"schema":"paper-stream-status/1","plans":values,"metadata_only":true,"source_ai_use_permitted":false,"continuous_coverage_established":false,"qualified":false,"live_eligible":false}),
        )
    }
}
pub async fn acquire_gate(connection: &mut PgConnection) -> Result<()> {
    let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(PAPER_STREAM_GATE)
        .fetch_one(connection)
        .await?;
    if !acquired {
        bail!("another paper account observation recorder is active");
    }
    Ok(())
}
