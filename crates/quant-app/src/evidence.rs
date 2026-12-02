//! Immutable exploratory evidence. No method approves a calibration, scientific
//! claim, broker order, or allocation. Fixed protected approval remains separate.
use anyhow::{bail, Context, Result};
use quant_core::{
    calibration::{CalibrationPlan, CalibrationReport},
    identity::{identity, valid_digest},
    temporal::{self, MonitorEvent, MonitorSnapshot, ProspectivePlan},
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
#[derive(Clone)]
pub struct EvidenceStore {
    pool: PgPool,
}
pub enum CalibrationStart {
    Ready(Box<CalibrationPlan>),
    Completed(Value),
}
pub struct RetainedSourceCapture {
    pub artifact_id: String,
    pub request_id: String,
    pub provider: String,
    pub request: Value,
    pub raw_hash: String,
    pub captured_at: i64,
    pub request_debited_at_floor_seconds: i64,
}
impl EvidenceStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
    async fn now(&self) -> Result<i64> {
        Ok(
            sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp()))::bigint")
                .fetch_one(&self.pool)
                .await?,
        )
    }
    pub async fn publish<T: Serialize>(&self, kind: &str, content: &T) -> Result<String> {
        Ok(self.publish_record(kind, content).await?.0)
    }
    /// The boolean means an identical immutable proof was already retained.
    /// Callers must still revalidate current rights and all input/object hashes.
    pub async fn publish_source_recovery<T: Serialize>(
        &self,
        content: &T,
    ) -> Result<(String, bool)> {
        self.publish_record("source_recovery", content).await
    }
    async fn publish_record<T: Serialize>(
        &self,
        kind: &str,
        content: &T,
    ) -> Result<(String, bool)> {
        if !matches!(
            kind,
            "calibration_report"
                | "temporal_dataset"
                | "temporal_as_of"
                | "monitor_snapshot"
                | "ohlcv_features"
                | "source_acquisition"
                | "source_recovery"
                | "research_source_capture"
                | "research_series_dataset"
                | "research_series_as_of"
                | "research_series_features"
        ) {
            bail!("unknown evidence kind");
        }
        let envelope = json!({"schema":"research-evidence-artifact/1","kind":kind,"content":content,"qualified":false,"live_eligible":false});
        // JSONB preserves numeric value but can expand exponent notation into an
        // integer lexeme. Hash its stable parsed representation, so analytical
        // values such as 1e18 retain a verifiable identity after storage. Exact
        // ledger amounts remain strings and are unaffected.
        let envelope: Value = sqlx::query_scalar("SELECT $1::jsonb")
            .bind(envelope)
            .fetch_one(&self.pool)
            .await?;
        let id = identity("research-evidence-artifact/1", &envelope).map_err(anyhow::Error::msg)?;
        let mut tx = self.pool.begin().await?;
        let inserted = sqlx::query("INSERT INTO quant.evidence_artifacts(id,kind,payload) VALUES($1,$2,$3) ON CONFLICT(id) DO NOTHING").bind(&id).bind(kind).bind(&envelope).execute(&mut *tx).await?.rows_affected();
        let same: bool = sqlx::query_scalar(
            "SELECT payload=$2 AND kind=$3 FROM quant.evidence_artifacts WHERE id=$1",
        )
        .bind(&id)
        .bind(&envelope)
        .bind(kind)
        .fetch_one(&mut *tx)
        .await?;
        if !same {
            bail!("evidence artifact identity conflict");
        }
        tx.commit().await?;
        Ok((id, inserted == 0))
    }
    pub async fn load<T: DeserializeOwned>(&self, id: &str, kind: &str) -> Result<T> {
        if !valid_digest(id) {
            bail!("invalid evidence identity");
        }
        let value: Value = sqlx::query_scalar(
            "SELECT payload FROM quant.evidence_artifacts WHERE id=$1 AND kind=$2",
        )
        .bind(id)
        .bind(kind)
        .fetch_optional(&self.pool)
        .await?
        .context("evidence artifact absent or different kind")?;
        if identity("research-evidence-artifact/1", &value).map_err(anyhow::Error::msg)? != id
            || value["kind"] != kind
            || value["qualified"] != false
            || value["live_eligible"] != false
        {
            bail!("evidence checksum or authority flags differ");
        }
        Ok(serde_json::from_value(value["content"].clone())?)
    }
    pub async fn list(&self) -> Result<Vec<Value>> {
        Ok(sqlx::query_scalar("SELECT jsonb_build_object('artifact_id',id,'kind',kind,'created_at',created_at,'qualified',false,'live_eligible',false) FROM quant.evidence_artifacts ORDER BY created_at DESC,id LIMIT 100").fetch_all(&self.pool).await?)
    }
    /// Resolve the exact historical capture and original irreversible request.
    /// Old capture records have no authenticated creator column: this verifies
    /// their immutable identity, never upgrades their transport-origin claim.
    pub async fn retained_source_capture(&self, artifact: &str) -> Result<RetainedSourceCapture> {
        let capture: Value = self.load(artifact, "source_acquisition").await?;
        let request_id = capture["request_id"]
            .as_str()
            .filter(|v| valid_digest(v))
            .context("retained capture request identity absent")?;
        let raw_hash = capture["raw_hash"]
            .as_str()
            .filter(|v| valid_digest(v))
            .context("retained capture raw identity absent")?;
        let captured_at = capture["captured_at"]
            .as_i64()
            .context("retained capture timestamp absent")?;
        if capture["schema"] != "fixed-source-capture/1"
            || capture["actual_transport"] != true
            || capture["normalization_state"] != "captured_before_normalization"
            || capture["qualified"] != false
            || capture["live_eligible"] != false
            || captured_at < 0
            || captured_at > self.now().await?
        {
            bail!("artifact is not an eligible retained source-capture claim");
        }
        let (provider, request, debited_at): (String, Value, i64) = sqlx::query_as(
            "SELECT provider,request,floor(extract(epoch FROM created_at))::bigint FROM quant.evidence_source_requests WHERE id=$1",
        )
        .bind(request_id)
        .fetch_optional(&self.pool)
        .await?
        .context("retained capture has no original debited request")?;
        if !matches!(provider.as_str(), "sec_submissions" | "bls_timeseries")
            || identity("fixed-external-source-request/1", &(&provider, &request))
                .map_err(anyhow::Error::msg)?
                != request_id
        {
            bail!("retained source request identity differs from immutable content");
        }
        if captured_at < debited_at {
            bail!("retained source capture predates its original request debit");
        }
        Ok(RetainedSourceCapture {
            artifact_id: artifact.into(),
            request_id: request_id.into(),
            provider,
            request,
            raw_hash: raw_hash.into(),
            captured_at,
            request_debited_at_floor_seconds: debited_at,
        })
    }
    pub async fn register_calibration(&self, plan: &CalibrationPlan) -> Result<String> {
        let id = plan.id().map_err(anyhow::Error::msg)?;
        let payload = json!({"schema":"registered-calibration-input/1","plan":plan,
            "runner_id":quant_core::calibration::runner_id().map_err(anyhow::Error::msg)?});
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        if let Some(old) = sqlx::query_scalar::<_, Value>(
            "SELECT payload FROM quant.evidence_calibration_plans WHERE id=$1",
        )
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        {
            if old != payload {
                bail!("calibration plan identity conflict");
            }
            tx.commit().await?;
            return Ok(id);
        }
        sqlx::query("INSERT INTO quant.evidence_calibration_plans(id,payload) VALUES($1,$2)")
            .bind(&id)
            .bind(payload)
            .execute(&mut *tx)
            .await?;
        for (split, seeds) in [
            ("calibration", &plan.calibration_seeds),
            ("final", &plan.final_seeds),
        ] {
            for seed in seeds {
                // A different program cannot quietly recycle an exposed synthetic
                // world as fresh final evidence. Textual assumptions and positive
                // drift do not change the null world. Reserve each actual DGP
                // separately, rather than letting a metadata edit mint freshness.
                let rho = if plan.model.ar1 == 0. {
                    0.
                } else {
                    plan.model.ar1
                };
                for drift in [None, Some(plan.model.positive_control_drift)] {
                    let world = identity(
                        "reserved-return-world/2",
                        &(
                            plan.model.schema.as_str(),
                            rho,
                            plan.model.innovation_scale,
                            seed,
                            drift,
                        ),
                    )
                    .map_err(anyhow::Error::msg)?;
                    sqlx::query("INSERT INTO quant.evidence_world_reservations(world_id,plan_id,split) VALUES($1,$2,$3)").bind(world).bind(&id).bind(split).execute(&mut *tx).await.context("synthetic world already reserved by another frozen plan")?;
                }
            }
        }
        tx.commit().await?;
        Ok(id)
    }
    pub async fn begin_calibration(&self, id: &str) -> Result<CalibrationStart> {
        if !valid_digest(id) {
            bail!("invalid calibration plan identity");
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if let Some(artifact) = sqlx::query_scalar::<_, String>(
            "SELECT artifact_id FROM quant.evidence_calibration_reports WHERE plan_id=$1",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        {
            tx.commit().await?;
            return Ok(CalibrationStart::Completed(
                json!({"artifact_id":artifact,"reused":true,"qualified":false,"live_eligible":false}),
            ));
        }
        let payload: Value =
            sqlx::query_scalar("SELECT payload FROM quant.evidence_calibration_plans WHERE id=$1")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
                .context("calibration plan must be frozen before execution")?;
        if payload["schema"] != "registered-calibration-input/1"
            || payload["runner_id"]
                != quant_core::calibration::runner_id().map_err(anyhow::Error::msg)?
        {
            bail!("calibration runner changed after preregistration");
        }
        let plan: CalibrationPlan = serde_json::from_value(payload["plan"].clone())?;
        if plan.id().map_err(anyhow::Error::msg)? != id {
            bail!("calibration plan checksum differs");
        }
        // Irreversible debit precedes any simulation, including failed/crashed
        // runs. A crash cannot be retried under the same final-seed authority.
        sqlx::query("INSERT INTO quant.evidence_calibration_executions(plan_id) VALUES($1)")
            .bind(id)
            .execute(&mut *tx)
            .await
            .context("calibration execution was already debited; no hidden retry")?;
        tx.commit().await?;
        Ok(CalibrationStart::Ready(Box::new(plan)))
    }
    pub async fn finish_calibration(&self, report: &CalibrationReport) -> Result<String> {
        if report.independently_reviewed
            || report.qualified_for_bounded_research_claim
            || report.live_eligible
        {
            bail!("exploratory calibration cannot approve itself");
        }
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM quant.evidence_calibration_executions WHERE plan_id=$1)",
        )
        .bind(&report.plan_id)
        .fetch_one(&self.pool)
        .await?;
        if !exists {
            bail!("calibration lacks pre-execution debit");
        }
        let frozen: Value =
            sqlx::query_scalar("SELECT payload FROM quant.evidence_calibration_plans WHERE id=$1")
                .bind(&report.plan_id)
                .fetch_one(&self.pool)
                .await?;
        let plan: CalibrationPlan = serde_json::from_value(frozen["plan"].clone())?;
        report.validate_for(&plan).map_err(anyhow::Error::msg)?;
        if frozen["runner_id"] != report.runner_id
            || report.complete_program_identity != plan.program.id().map_err(anyhow::Error::msg)?
        {
            bail!("calibration report differs from frozen runner/program identity");
        }
        let id = self.publish("calibration_report", report).await?;
        sqlx::query(
            "INSERT INTO quant.evidence_calibration_reports(plan_id,artifact_id) VALUES($1,$2)",
        )
        .bind(&report.plan_id)
        .bind(&id)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }
    pub async fn reserve_source(&self, provider: &str, request: &Value) -> Result<String> {
        if !matches!(provider, "sec_submissions" | "bls_timeseries") {
            bail!("source provider is not fixed/allowlisted");
        }
        let id = identity("fixed-external-source-request/1", &(provider, request))
            .map_err(anyhow::Error::msg)?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("external-source-{provider}"))
            .execute(&mut *tx)
            .await?;
        let used:i64=sqlx::query_scalar("SELECT count(*) FROM quant.evidence_source_requests WHERE provider=$1 AND created_at >= date_trunc('day',clock_timestamp() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'").bind(provider).fetch_one(&mut *tx).await?;
        let spaced:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM quant.evidence_source_requests WHERE provider=$1 AND created_at>clock_timestamp()-interval '1 second')").bind(provider).fetch_one(&mut *tx).await?;
        if used >= 25 || !spaced {
            bail!(
                "local free source daily budget or one-second spacing exhausted; no request sent"
            );
        }
        sqlx::query("INSERT INTO quant.evidence_source_requests(id,provider,request) VALUES($1,$2,$3)").bind(&id).bind(provider).bind(request).execute(&mut *tx).await.context("fixed source request already debited; import existing capture rather than retry invisibly")?;
        tx.commit().await?;
        Ok(id)
    }
    pub async fn register_monitor(&self, plan: &ProspectivePlan) -> Result<String> {
        let id = plan.id().map_err(anyhow::Error::msg)?;
        let payload = serde_json::to_value(plan)?;
        if let Some(old) = sqlx::query_scalar::<_, Value>(
            "SELECT payload FROM quant.evidence_monitor_plans WHERE id=$1",
        )
        .bind(&id)
        .fetch_optional(&self.pool)
        .await?
        {
            if old != payload {
                bail!("monitor plan identity conflict");
            }
            return Ok(id);
        }
        let now = self.now().await?;
        if plan.frozen_at > now || plan.frozen_at < now - 300 || plan.looks[0] <= now {
            bail!("monitor must be registered now before its first planned look; retrospective plans rejected");
        }
        sqlx::query("INSERT INTO quant.evidence_monitor_plans(id,payload) VALUES($1,$2)")
            .bind(&id)
            .bind(payload)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }
    pub async fn monitor_snapshot(&self, id: &str) -> Result<MonitorSnapshot> {
        let plan: Value =
            sqlx::query_scalar("SELECT payload FROM quant.evidence_monitor_plans WHERE id=$1")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?
                .context("unknown monitor plan")?;
        let plan: ProspectivePlan = serde_json::from_value(plan)?;
        if plan.id().map_err(anyhow::Error::msg)? != id {
            bail!("monitor plan checksum differs");
        }
        let rows: Vec<Value> = sqlx::query_scalar(
            "SELECT payload FROM quant.evidence_monitor_events WHERE plan_id=$1 ORDER BY sequence",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;
        let events = rows
            .into_iter()
            .map(serde_json::from_value)
            .collect::<std::result::Result<Vec<MonitorEvent>, _>>()?;
        temporal::monitor(&plan, &events, self.now().await?).map_err(anyhow::Error::msg)
    }
    pub async fn monitor_event(
        &self,
        id: &str,
        expected_version: i64,
        event: &MonitorEvent,
    ) -> Result<(i64, MonitorSnapshot)> {
        if !valid_digest(id) || expected_version < 0 {
            bail!("invalid monitor identity/version");
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp()))::bigint")
                .fetch_one(&mut *tx)
                .await?;
        let plan: Value =
            sqlx::query_scalar("SELECT payload FROM quant.evidence_monitor_plans WHERE id=$1")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
                .context("unknown monitor plan")?;
        let plan: ProspectivePlan = serde_json::from_value(plan)?;
        if plan.id().map_err(anyhow::Error::msg)? != id {
            bail!("monitor plan checksum differs");
        }
        let rows: Vec<Value> = sqlx::query_scalar(
            "SELECT payload FROM quant.evidence_monitor_events WHERE plan_id=$1 ORDER BY sequence",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        if rows.len() as i64 != expected_version {
            bail!("monitor event version conflict");
        }
        if event.at() > now || event.at() < now - 300 {
            bail!("monitor event must be captured now; backdated observations rejected");
        }
        let mut events = rows
            .into_iter()
            .map(serde_json::from_value)
            .collect::<std::result::Result<Vec<MonitorEvent>, _>>()?;
        events.push(event.clone());
        let snapshot = temporal::monitor(&plan, &events, now).map_err(anyhow::Error::msg)?;
        let sequence = expected_version + 1;
        let event_id =
            identity("prospective-monitor-event/1", event).map_err(anyhow::Error::msg)?;
        sqlx::query("INSERT INTO quant.evidence_monitor_events(plan_id,sequence,event_id,payload) VALUES($1,$2,$3,$4)").bind(id).bind(sequence).bind(event_id).bind(serde_json::to_value(event)?).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok((sequence, snapshot))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requires dedicated KERRCO_TEST_DATABASE_URL and migration 0015"]
    async fn postgres_calibration_freeze_seed_reuse_and_irreversible_run_debit() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").expect("dedicated test URL");
        let registry = crate::registry::Registry::connect(&url).await.unwrap();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(registry.pool())
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        let s = EvidenceStore::new(registry.pool().clone());
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos() as u64;
        let mut plan: CalibrationPlan = serde_json::from_str(include_str!(
            "../../../tests/fixtures/evidence/calibration-plan.json"
        ))
        .unwrap();
        plan.calibration_seeds = vec![suffix, suffix + 1];
        plan.final_seeds = vec![suffix + 2, suffix + 3];
        let id = s.register_calibration(&plan).await.unwrap();
        assert_eq!(s.register_calibration(&plan).await.unwrap(), id);
        let mut recycled = plan.clone();
        recycled.program.cost_bps_per_unit_turnover = 2.;
        assert!(s.register_calibration(&recycled).await.is_err());
        let mut relabeled = plan.clone();
        relabeled.model.assumptions = "same actual generator under another description".into();
        relabeled.model.positive_control_drift = 0.02;
        assert!(s.register_calibration(&relabeled).await.is_err());
        assert!(matches!(
            s.begin_calibration(&id).await.unwrap(),
            CalibrationStart::Ready(_)
        ));
        assert!(s.begin_calibration(&id).await.is_err());
        let report = quant_core::calibration::run(&plan).unwrap();
        let artifact = s.finish_calibration(&report).await.unwrap();
        assert!(matches!(
            s.begin_calibration(&id).await.unwrap(),
            CalibrationStart::Completed(_)
        ));
        let loaded: CalibrationReport = s.load(&artifact, "calibration_report").await.unwrap();
        assert_eq!(loaded.plan_id, id);
        assert!(
            !loaded.live_eligible
                && !loaded.independently_reviewed
                && !loaded.qualified_for_bounded_research_claim
        );
        assert!(
            sqlx::query("DELETE FROM quant.evidence_world_reservations WHERE plan_id=$1")
                .bind(&id)
                .execute(registry.pool())
                .await
                .is_err()
        );
        assert!(
            sqlx::query("DELETE FROM quant.evidence_calibration_executions WHERE plan_id=$1")
                .bind(&id)
                .execute(registry.pool())
                .await
                .is_err()
        );
    }
    #[tokio::test]
    #[ignore = "requires dedicated KERRCO_TEST_DATABASE_URL and migration 0015"]
    async fn postgres_evidence_immutability_prospective_cas_and_budget() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").expect("dedicated test URL");
        let registry = crate::registry::Registry::connect(&url).await.unwrap();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(registry.pool())
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        let s = EvidenceStore::new(registry.pool().clone());
        let now = s.now().await.unwrap();
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let artifact = s
            .publish("monitor_snapshot", &json!({"fixture":suffix}))
            .await
            .unwrap();
        let loaded: Value = s.load(&artifact, "monitor_snapshot").await.unwrap();
        assert_eq!(loaded["fixture"], json!(suffix));
        let numeric = s
            .publish("monitor_snapshot", &json!({"large":1e18,"tiny":1e-20}))
            .await
            .unwrap();
        let loaded_numeric: Value = s.load(&numeric, "monitor_snapshot").await.unwrap();
        assert_eq!(loaded_numeric["large"].as_f64(), Some(1e18));
        assert_eq!(loaded_numeric["tiny"].as_f64(), Some(1e-20));
        assert!(s
            .load::<Value>(&artifact, "calibration_report")
            .await
            .is_err());
        assert!(
            sqlx::query("UPDATE quant.evidence_artifacts SET payload='{}' WHERE id=$1")
                .bind(&artifact)
                .execute(registry.pool())
                .await
                .is_err()
        );
        assert!(
            sqlx::query("DELETE FROM quant.evidence_artifacts WHERE id=$1")
                .bind(&artifact)
                .execute(registry.pool())
                .await
                .is_err()
        );
        let p = ProspectivePlan {
            schema: "prospective-monitor-plan/1".into(),
            hypothesis_id: identity("test", &suffix).unwrap(),
            strategy_id: "b".repeat(64),
            source_contract_id: "c".repeat(64),
            frozen_at: now,
            looks: vec![now + 60, now + 120],
            grace_seconds: 10,
            minimum_observations: 2,
            baseline_mean: 0.,
            baseline_scale: 1.,
            maximum_absolute_drift: 2.,
            maximum_missing_looks: 0,
            missing_policy: "record_and_degrade_when_budget_exceeded".into(),
            stop_policy: "record_all_stops_restarts_contamination_and_permanent_degradation".into(),
        };
        let id = s.register_monitor(&p).await.unwrap();
        let event = MonitorEvent::Stop {
            at: now,
            reason: "synthetic outage".into(),
        };
        let (a, b) = tokio::join!(
            s.monitor_event(&id, 0, &event),
            s.monitor_event(&id, 0, &event)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let snapshot = s.monitor_snapshot(&id).await.unwrap();
        assert!(snapshot.stopped && snapshot.degraded && !snapshot.live_eligible);
        assert!(s
            .monitor_event(
                &id,
                0,
                &MonitorEvent::Restart {
                    at: now,
                    reason: "stale client".into()
                }
            )
            .await
            .is_err());
        let mut retrospective = p.clone();
        retrospective.looks = vec![now];
        assert!(s.register_monitor(&retrospective).await.is_err());
        // No actual transport: prove the irreversible request allowance and repeat
        // identity rejection using a synthetic request only.
        let provider = "sec_submissions";
        let request = json!({"synthetic_budget_receipt":suffix});
        let used:i64=sqlx::query_scalar("SELECT count(*) FROM quant.evidence_source_requests WHERE provider=$1 AND created_at >= date_trunc('day',clock_timestamp() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'").bind(provider).fetch_one(registry.pool()).await.unwrap();
        if used < 25 {
            let reserved = s.reserve_source(provider, &request).await;
            if let Ok(id) = reserved {
                assert!(s.reserve_source(provider, &request).await.is_err());
                assert!(
                    sqlx::query("DELETE FROM quant.evidence_source_requests WHERE id=$1")
                        .bind(id)
                        .execute(registry.pool())
                        .await
                        .is_err()
                );
            }
        }
    }
}
