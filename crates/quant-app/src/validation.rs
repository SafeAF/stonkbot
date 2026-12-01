//! Role-bound protected confirmation control plane. Private inputs are obtained
//! only after a separately committed irreversible disclosure reservation.
use anyhow::{bail, Context, Result};
use quant_core::confirmation::{
    ConfirmationPolicy, ConfirmationReport, FrozenConfirmation, ReviewedCalibration,
};
use quant_core::identity::{identity, valid_digest};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};

/// Applied by the trusted provisioner after creating SCRAM-authenticated logins.
/// The private schema remains inaccessible to all three runtime identities.
pub const ROLE_GRANTS_SQL: &str = r#"
GRANT USAGE ON SCHEMA quant_validation TO kerrco_research,kerrco_validation_operator,kerrco_validator;
GRANT EXECUTE ON FUNCTION quant_validation.propose_policy(text,jsonb),quant_validation.submit(text,jsonb),quant_validation.status(text) TO kerrco_research;
GRANT EXECUTE ON FUNCTION quant_validation.register_family(text,jsonb),quant_validation.register_partition(text,text,jsonb),quant_validation.register_alias(text,text),quant_validation.approve_policy(text,text),quant_validation.approve_calibration(text,jsonb,text),quant_validation.approve_request(text,text),quant_validation.cancel(text,text),quant_validation.review_request(text),quant_validation.status(text) TO kerrco_validation_operator;
GRANT EXECUTE ON FUNCTION quant_validation.preflight_runner(text,text),quant_validation.reserve(text,integer),quant_validation.read_reserved(text,bigint),quant_validation.finish_reserved(text,bigint,jsonb),quant_validation.status(text) TO kerrco_validator;
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FamilyDefinition {
    pub schema: String,
    pub trial_manifest_id: String,
    pub external_history_id: String,
    pub related_family_ids: Vec<String>,
    pub information_family_description: String,
}
impl FamilyDefinition {
    pub fn id(&self) -> Result<String> {
        if self.schema != "confirmation-family/1"
            || !valid_digest(&self.trial_manifest_id)
            || !valid_digest(&self.external_history_id)
            || self.related_family_ids.len() > 256
            || self.related_family_ids.iter().any(|x| !valid_digest(x))
            || self.related_family_ids.windows(2).any(|w| w[0] >= w[1])
            || self.information_family_description.trim().is_empty()
            || self.information_family_description.len() > 16_384
        {
            bail!("invalid frozen information family");
        }
        identity("confirmation-family/1", self).map_err(anyhow::Error::msg)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrivatePartition {
    pub schema: String,
    /// All aliases and overlapping partitions must receive the same canonical
    /// cohort identity. Only the trusted operator can assign this identity.
    pub cohort_id: String,
    pub source_snapshot_id: String,
    pub previous_exposure_attestation: String,
    /// Typed by the trusted fixed runner. Never accepted as researcher-derived
    /// performance evidence; the runner computes from sealed source bars itself.
    pub private_payload: Value,
}
impl PrivatePartition {
    pub fn id(&self) -> Result<String> {
        if self.schema != "private-confirmation-partition/1"
            || !valid_digest(&self.cohort_id)
            || !valid_digest(&self.source_snapshot_id)
            || self.previous_exposure_attestation.trim().is_empty()
            || self.previous_exposure_attestation.len() > 16_384
            || serde_json::to_vec(self)?.len() > 64 * 1024 * 1024
        {
            bail!("invalid bounded private partition");
        }
        identity("private-confirmation-partition/1", self).map_err(anyhow::Error::msg)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReservedDisclosure {
    pub state: String,
    pub request_id: String,
    #[serde(default)]
    pub fence: Option<i64>,
    #[serde(default)]
    pub report: Option<Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SealedInput {
    pub request: FrozenConfirmation,
    pub policy: ConfirmationPolicy,
    pub private_payload: PrivatePartition,
    pub calibration: Option<ReviewedCalibration>,
}
impl SealedInput {
    pub fn validate_identities(&self, request_id: &str) -> Result<()> {
        if self.request.id().map_err(anyhow::Error::msg)? != request_id
            || self.policy.id().map_err(anyhow::Error::msg)? != self.request.policy_id
            || self.private_payload.id()? != self.request.partition_id
        {
            bail!("private confirmation content identities differ from frozen request");
        }
        if let Some(c) = &self.calibration {
            c.id().map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
}
#[derive(Clone)]
pub struct ValidationStore {
    pool: PgPool,
}
impl ValidationStore {
    pub async fn connect(url: &str) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect(url)
            .await?;
        Self::from_pool(pool).await
    }
    pub async fn from_pool(pool: PgPool) -> Result<Self> {
        let name: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&pool)
            .await?;
        if !name.starts_with("kerrco_validation_")
            && name != "kerrco_quant_validation"
            && name != "kerrco_quant_protected"
            && name != "kerrco_quant_test"
        {
            bail!("protected confirmation requires a dedicated kerrco_validation_ database");
        }
        Ok(Self { pool })
    }
    pub async fn actor(&self) -> Result<String> {
        Ok(sqlx::query_scalar("SELECT session_user::text")
            .fetch_one(&self.pool)
            .await?)
    }
    pub async fn propose_policy(&self, policy: &ConfirmationPolicy) -> Result<String> {
        let id = policy.id().map_err(anyhow::Error::msg)?;
        sqlx::query("SELECT quant_validation.propose_policy($1,$2)")
            .bind(&id)
            .bind(serde_json::to_value(policy)?)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }
    pub async fn register_family(&self, family: &FamilyDefinition) -> Result<String> {
        let id = family.id()?;
        sqlx::query("SELECT quant_validation.register_family($1,$2)")
            .bind(&id)
            .bind(serde_json::to_value(family)?)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }
    pub async fn register_partition(&self, partition: &PrivatePartition) -> Result<String> {
        let id = partition.id()?;
        sqlx::query("SELECT quant_validation.register_partition($1,$2,$3)")
            .bind(&id)
            .bind(&partition.cohort_id)
            .bind(serde_json::to_value(partition)?)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }
    pub async fn register_alias(&self, alias: &str, partition: &str) -> Result<()> {
        if alias.is_empty() || alias.len() > 256 || !valid_digest(partition) {
            bail!("invalid partition alias");
        }
        sqlx::query("SELECT quant_validation.register_alias($1,$2)")
            .bind(alias)
            .bind(partition)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    pub async fn approve_policy(&self, policy: &str, review_reference: &str) -> Result<()> {
        hashes(&[policy, review_reference])?;
        sqlx::query("SELECT quant_validation.approve_policy($1,$2)")
            .bind(policy)
            .bind(review_reference)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    pub async fn approve_calibration(
        &self,
        c: &ReviewedCalibration,
        review_reference: &str,
    ) -> Result<String> {
        hashes(&[review_reference])?;
        let id = c.id().map_err(anyhow::Error::msg)?;
        sqlx::query("SELECT quant_validation.approve_calibration($1,$2,$3)")
            .bind(&id)
            .bind(serde_json::to_value(c)?)
            .bind(review_reference)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }
    pub async fn submit(&self, request: &FrozenConfirmation) -> Result<String> {
        let id = request.id().map_err(anyhow::Error::msg)?;
        sqlx::query("SELECT quant_validation.submit($1,$2)")
            .bind(&id)
            .bind(serde_json::to_value(request)?)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }
    pub async fn review_request(&self, id: &str) -> Result<Value> {
        hashes(&[id])?;
        let v: Option<Value> = sqlx::query_scalar("SELECT quant_validation.review_request($1)")
            .bind(id)
            .fetch_one(&self.pool)
            .await?;
        v.context("unknown confirmation request")
    }
    pub async fn approve_request(&self, request: &str, review_reference: &str) -> Result<()> {
        hashes(&[request, review_reference])?;
        sqlx::query("SELECT quant_validation.approve_request($1,$2)")
            .bind(request)
            .bind(review_reference)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    /// This checks only immutable public request/installed-binary identities.
    /// It must precede reserve so a runner upgrade cannot waste an old holdout.
    pub async fn preflight_runner(&self, request: &str, runner: &str) -> Result<()> {
        hashes(&[request, runner])?;
        sqlx::query("SELECT quant_validation.preflight_runner($1,$2)")
            .bind(request)
            .bind(runner)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    /// A successful call commits the debit before this method returns. Do not
    /// combine reserve/read inside a caller-controlled transaction.
    pub async fn reserve(&self, request: &str, lease_seconds: i32) -> Result<ReservedDisclosure> {
        hashes(&[request])?;
        let v: Value = sqlx::query_scalar("SELECT quant_validation.reserve($1,$2)")
            .bind(request)
            .bind(lease_seconds)
            .fetch_one(&self.pool)
            .await?;
        Ok(serde_json::from_value(v)?)
    }
    /// May succeed only once, following reserve. A lost response still spends
    /// the family/cohort; neither stale leases nor crashes authorize a reread.
    pub async fn read_reserved(&self, request: &str, fence: i64) -> Result<SealedInput> {
        hashes(&[request])?;
        let v: Value = sqlx::query_scalar("SELECT quant_validation.read_reserved($1,$2)")
            .bind(request)
            .bind(fence)
            .fetch_one(&self.pool)
            .await?;
        let input: SealedInput = serde_json::from_value(v)?;
        input.validate_identities(request)?;
        Ok(input)
    }
    pub async fn finish(&self, report: &ConfirmationReport, fence: i64) -> Result<Value> {
        if report.live_eligible {
            bail!("confirmation never confers capital authority");
        }
        self.finish_value(&report.request_id, fence, &serde_json::to_value(report)?)
            .await
    }
    async fn finish_value(&self, request: &str, fence: i64, report: &Value) -> Result<Value> {
        hashes(&[request])?;
        Ok(
            sqlx::query_scalar("SELECT quant_validation.finish_reserved($1,$2,$3)")
                .bind(request)
                .bind(fence)
                .bind(report)
                .fetch_one(&self.pool)
                .await?,
        )
    }
    /// Retains errors privately at the caller; only a fixed coarse failure is
    /// disclosed. Error messages must not expose hidden observations/timings.
    pub async fn finish_invalid(&self, input: &SealedInput, fence: i64) -> Result<Value> {
        let id = input.request.id().map_err(anyhow::Error::msg)?;
        self.finish_value(
            &id,
            fence,
            &json!({"schema":"confirmation-report/1",
            "request_id":id,"policy_id":input.request.policy_id,"runner_id":input.request.runner_id,
            "outcome":"INVALID","qualified_for_bounded_research_claim":false,
            "calibration_qualified":false,"live_eligible":false,
            "reason":"protected runner could not establish the frozen measurement contract"}),
        )
        .await
    }
    pub async fn cancel(&self, request: &str, reason: &str) -> Result<()> {
        hashes(&[request])?;
        if reason.trim().is_empty() || reason.len() > 1024 {
            bail!("bounded cancellation reason required");
        }
        sqlx::query("SELECT quant_validation.cancel($1,$2)")
            .bind(request)
            .bind(reason)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    pub async fn status(&self, request: &str) -> Result<Value> {
        hashes(&[request])?;
        let v: Option<Value> = sqlx::query_scalar("SELECT quant_validation.status($1)")
            .bind(request)
            .fetch_one(&self.pool)
            .await?;
        v.context("unknown or unauthorized confirmation request")
    }
}
fn hashes(values: &[&str]) -> Result<()> {
    if values.iter().any(|x| !valid_digest(x)) {
        bail!("invalid confirmation content identity");
    }
    Ok(())
}
