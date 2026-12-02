use anyhow::{bail, Result};
use quant_core::identity::valid_digest;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool, Row};
const MIGRATIONS: &[&str] = &[
    include_str!("../../../migrations/research/0001_foundation.sql"),
    include_str!("../../../migrations/research/0002_attempt_ownership.sql"),
    include_str!("../../../migrations/research/0003_knowledge.sql"),
    include_str!("../../../migrations/research/0004_read_models.sql"),
    include_str!("../../../migrations/research/0005_ingestion.sql"),
    include_str!("../../../migrations/research/0006_validation.sql"),
    include_str!("../../../migrations/research/0007_portfolio.sql"),
    include_str!("../../../migrations/research/0008_read_models_v2.sql"),
    include_str!("../../../migrations/research/0009_validation_lineage.sql"),
    include_str!("../../../migrations/research/0010_feed_quotas.sql"),
    include_str!("../../../migrations/research/0011_validation_lineage_review.sql"),
    include_str!("../../../migrations/research/0012_action_evidence.sql"),
    include_str!("../../../migrations/research/0013_orchestration.sql"),
    include_str!("../../../migrations/research/0014_execution.sql"),
    include_str!("../../../migrations/research/0015_evidence.sql"),
    include_str!("../../../migrations/research/0016_catalog_governance.sql"),
    include_str!("../../../migrations/research/0017_capability_budgets.sql"),
    include_str!("../../../migrations/research/0018_program_read_models.sql"),
    include_str!("../../../migrations/research/0019_execution_ledger_boundary.sql"),
    include_str!("../../../migrations/research/0020_execution_dispatch_gate.sql"),
    include_str!("../../../migrations/research/0021_execution_scientific_status.sql"),
    include_str!("../../../migrations/research/0022_portfolio_creation_boundary.sql"),
    include_str!("../../../migrations/research/0023_ai_source_authority.sql"),
    include_str!("../../../migrations/research/0024_operator_ledger_review.sql"),
    include_str!("../../../migrations/research/0025_model_request_authority.sql"),
    include_str!("../../../migrations/research/0026_bounded_knowledge_search.sql"),
    include_str!("../../../migrations/research/0027_market_stream.sql"),
    include_str!("../../../migrations/research/0028_observed_replay.sql"),
    include_str!("../../../migrations/research/0029_prospective_paper.sql"),
    include_str!("../../../migrations/research/0030_paper_stream.sql"),
    include_str!("../../../migrations/research/0031_prospective_shapes.sql"),
];
#[derive(Clone)]
pub struct Registry {
    pool: PgPool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimedJob {
    pub id: String,
    pub kind: String,
    pub payload: Value,
    pub fence: i64,
}
fn name(s: &str) -> Result<()> {
    if s.is_empty() || s.len() > 256 {
        bail!("invalid bounded identifier")
    }
    Ok(())
}
impl Registry {
    pub async fn connect(url: &str) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect(url)
            .await?;
        let database: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&pool)
            .await?;
        if !database.starts_with("kerrco_") {
            bail!("database identity must begin kerrco_; refusing unrelated target");
        }
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
    pub async fn migrate(&self) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(71715561298329)")
            .execute(&mut *tx)
            .await?;
        sqlx::raw_sql("CREATE SCHEMA IF NOT EXISTS quant; CREATE TABLE IF NOT EXISTS quant.schema_migrations(version bigint PRIMARY KEY,source_sql text NOT NULL);").execute(&mut *tx).await?;
        let newest: i64 =
            sqlx::query_scalar("SELECT COALESCE(max(version),0)FROM quant.schema_migrations")
                .fetch_one(&mut *tx)
                .await?;
        if newest > MIGRATIONS.len() as i64 {
            bail!("database migration is newer than this binary");
        }
        for (index, source) in MIGRATIONS.iter().enumerate() {
            let version = (index + 1) as i64;
            let prev: Option<String> = sqlx::query_scalar(
                "SELECT source_sql FROM quant.schema_migrations WHERE version=$1",
            )
            .bind(version)
            .fetch_optional(&mut *tx)
            .await?;
            match prev {
                Some(x) if x != *source => bail!("applied migration {version} differs from binary"),
                Some(_) => {}
                None => {
                    sqlx::raw_sql(source).execute(&mut *tx).await?;
                    sqlx::query("INSERT INTO quant.schema_migrations VALUES($1,$2)")
                        .bind(version)
                        .bind(source)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        tx.commit().await?;
        Ok(())
    }
    async fn definition(&self, id: &str, payload: &Value, strategy: bool) -> Result<()> {
        if !valid_digest(id) {
            bail!("invalid digest")
        }
        let mut tx = self.pool.begin().await?;
        let (insert, compare) = if strategy {
            (
                "INSERT INTO quant.strategies(id,spec)VALUES($1,$2)ON CONFLICT DO NOTHING",
                "SELECT spec=$2 FROM quant.strategies WHERE id=$1",
            )
        } else {
            (
                "INSERT INTO quant.datasets(id,manifest)VALUES($1,$2)ON CONFLICT DO NOTHING",
                "SELECT manifest=$2 FROM quant.datasets WHERE id=$1",
            )
        };
        let changed = sqlx::query(insert)
            .bind(id)
            .bind(payload)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        let same: bool = sqlx::query_scalar(compare)
            .bind(id)
            .bind(payload)
            .fetch_one(&mut *tx)
            .await?;
        if !same {
            bail!("content identity collision")
        }
        if changed == 1 {
            sqlx::query("INSERT INTO quant.audit(action,entity_id,detail)VALUES('definition_registered',$1,$2)").bind(id).bind(json!({"strategy":strategy})).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn save_dataset(&self, id: &str, v: &Value) -> Result<()> {
        self.definition(id, v, false).await
    }
    pub async fn save_strategy(&self, id: &str, v: &Value) -> Result<()> {
        self.definition(id, v, true).await
    }
    pub async fn save_hypothesis(&self, id: &str, mechanism: &str, evidence: &Value) -> Result<()> {
        name(id)?;
        if mechanism.is_empty() || mechanism.len() > 16384 {
            bail!("invalid mechanism")
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO quant.hypotheses(id,mechanism,evidence)VALUES($1,$2,$3)ON CONFLICT DO NOTHING").bind(id).bind(mechanism).bind(evidence).execute(&mut *tx).await?;
        let same: bool = sqlx::query_scalar(
            "SELECT mechanism=$2 AND evidence=$3 FROM quant.hypotheses WHERE id=$1",
        )
        .bind(id)
        .bind(mechanism)
        .bind(evidence)
        .fetch_one(&mut *tx)
        .await?;
        if !same {
            bail!("hypothesis identity collision")
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn register_experiment(
        &self,
        id: &str,
        strategy: &str,
        dataset: &str,
        config: &Value,
    ) -> Result<()> {
        if ![id, strategy, dataset].iter().all(|s| valid_digest(s)) {
            bail!("invalid experiment identity")
        }
        let mut tx = self.pool.begin().await?;
        let n=sqlx::query("INSERT INTO quant.experiments(id,strategy_id,dataset_id,config)VALUES($1,$2,$3,$4)ON CONFLICT DO NOTHING").bind(id).bind(strategy).bind(dataset).bind(config).execute(&mut *tx).await?.rows_affected();
        let same:bool=sqlx::query_scalar("SELECT strategy_id=$2 AND dataset_id=$3 AND config=$4 FROM quant.experiments WHERE id=$1").bind(id).bind(strategy).bind(dataset).bind(config).fetch_one(&mut *tx).await?;
        if !same {
            bail!("experiment identity collision")
        }
        if n == 1 {
            sqlx::query("INSERT INTO quant.audit(action,entity_id,detail)VALUES('experiment_registered',$1,'{}')").bind(id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn start_attempt(&self, id: &str, experiment: &str) -> Result<()> {
        name(id)?;
        let mut tx = self.pool.begin().await?;
        let status: String =
            sqlx::query_scalar("SELECT status FROM quant.experiments WHERE id=$1 FOR UPDATE")
                .bind(experiment)
                .fetch_one(&mut *tx)
                .await?;
        if status == "running" {
            bail!("experiment already running; recover its retained attempt before retry")
        }
        sqlx::query("INSERT INTO quant.attempts(id,experiment_id,state)VALUES($1,$2,'running')")
            .bind(id)
            .bind(experiment)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE quant.experiments SET status='running' WHERE id=$1")
            .bind(experiment)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn start_job_attempt(
        &self,
        id: &str,
        experiment: &str,
        worker: &str,
        fence: i64,
    ) -> Result<()> {
        name(id)?;
        let mut tx = self.pool.begin().await?;
        let valid: Option<String> = sqlx::query_scalar("SELECT id FROM quant.jobs WHERE id=$1 AND lease_owner=$2 AND fence=$3 AND state='running' AND lease_until>clock_timestamp() AND(deadline IS NULL OR deadline>clock_timestamp()) FOR UPDATE").bind(experiment).bind(worker).bind(fence).fetch_optional(&mut *tx).await?;
        if valid.is_none() {
            bail!("stale worker cannot start experiment attempt");
        }
        let status: String =
            sqlx::query_scalar("SELECT status FROM quant.experiments WHERE id=$1 FOR UPDATE")
                .bind(experiment)
                .fetch_one(&mut *tx)
                .await?;
        if status == "running" {
            bail!("experiment already running");
        }
        sqlx::query("INSERT INTO quant.attempts(id,experiment_id,state,job_id,job_fence)VALUES($1,$2,'running',$2,$3)").bind(id).bind(experiment).bind(fence).execute(&mut *tx).await?;
        sqlx::query("UPDATE quant.experiments SET status='running'WHERE id=$1")
            .bind(experiment)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn interrupt_job_attempt(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        job: &str,
        fence: i64,
        reason: &str,
    ) -> Result<()> {
        // Caller holds the job lock. Every path uses job -> experiment -> attempt.
        let experiments: Vec<String> = sqlx::query_scalar("SELECT DISTINCT experiment_id FROM quant.attempts WHERE job_id=$1 AND job_fence=$2 AND state='running'ORDER BY experiment_id").bind(job).bind(fence).fetch_all(&mut **tx).await?;
        for experiment in experiments {
            sqlx::query("SELECT id FROM quant.experiments WHERE id=$1 FOR UPDATE")
                .bind(&experiment)
                .fetch_one(&mut **tx)
                .await?;
            sqlx::query("UPDATE quant.attempts SET state='failed',error=$3,ended_at=clock_timestamp() WHERE job_id=$1 AND job_fence=$2 AND state='running'").bind(job).bind(fence).bind(reason).execute(&mut **tx).await?;
            sqlx::query("UPDATE quant.experiments SET status='failed'WHERE id=$1")
                .bind(&experiment)
                .execute(&mut **tx)
                .await?;
            sqlx::query("INSERT INTO quant.audit(action,entity_id,detail)VALUES('worker_interrupted',$1,$2)").bind(&experiment).bind(json!({"job":job,"fence":fence,"reason":reason})).execute(&mut **tx).await?;
        }
        Ok(())
    }
    pub async fn finish_attempt(
        &self,
        id: &str,
        outcome: std::result::Result<&Value, &str>,
    ) -> Result<()> {
        let (state, result, error) = match outcome {
            Ok(v) => ("completed", Some(v), None),
            Err(e) => ("failed", None, Some(e)),
        };
        let mut tx = self.pool.begin().await?;
        let job: Option<String> =
            sqlx::query_scalar("SELECT job_id FROM quant.attempts WHERE id=$1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        if job.is_some() {
            bail!("job-backed attempts require current fenced job authority");
        }
        let experiment: String =
            sqlx::query_scalar("SELECT experiment_id FROM quant.attempts WHERE id=$1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        sqlx::query("SELECT id FROM quant.experiments WHERE id=$1 FOR UPDATE")
            .bind(&experiment)
            .fetch_one(&mut *tx)
            .await?;
        let prev: String =
            sqlx::query_scalar("SELECT state FROM quant.attempts WHERE id=$1 FOR UPDATE")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        if prev != "running" {
            let same:bool=sqlx::query_scalar("SELECT state=$2 AND result IS NOT DISTINCT FROM $3::jsonb AND error IS NOT DISTINCT FROM $4::text FROM quant.attempts WHERE id=$1").bind(id).bind(state).bind(result).bind(error).fetch_one(&mut *tx).await?;
            if !same {
                bail!("terminal attempt is immutable")
            }
            return Ok(());
        }
        sqlx::query("UPDATE quant.attempts SET state=$2,result=$3,error=$4,ended_at=clock_timestamp()WHERE id=$1").bind(id).bind(state).bind(result).bind(error).execute(&mut *tx).await?;
        sqlx::query("UPDATE quant.experiments SET status=$2 WHERE id=$1")
            .bind(&experiment)
            .bind(state)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO quant.audit(action,entity_id,detail)VALUES($1,$2,$3)")
            .bind(state)
            .bind(id)
            .bind(json!({"experiment":experiment}))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn list_experiments(&self) -> Result<Vec<Value>> {
        Ok(sqlx::query_scalar(
            "SELECT record FROM quant_public.experiments ORDER BY created_at DESC,id LIMIT 500",
        )
        .fetch_all(&self.pool)
        .await?)
    }
    pub async fn enqueue_job(
        &self,
        id: &str,
        kind: &str,
        payload: &Value,
        max_attempts: i32,
    ) -> Result<()> {
        name(id)?;
        name(kind)?;
        if !(1..=100).contains(&max_attempts) {
            bail!("invalid attempt limit")
        }
        let mut tx = self.pool.begin().await?;
        // Existing immutable work remains idempotent after its campaign closes.
        // Do not invoke the admission trigger for an operation that inserts nothing.
        let existing: Option<bool> = sqlx::query_scalar(
            "SELECT kind=$2 AND payload=$3 AND max_attempts=$4 FROM quant.jobs WHERE id=$1",
        )
        .bind(id)
        .bind(kind)
        .bind(payload)
        .bind(max_attempts)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(same) = existing {
            if !same {
                bail!("job identity collision");
            }
            tx.commit().await?;
            return Ok(());
        }
        sqlx::query("INSERT INTO quant.jobs(id,kind,payload,max_attempts)VALUES($1,$2,$3,$4)ON CONFLICT DO NOTHING").bind(id).bind(kind).bind(payload).bind(max_attempts).execute(&mut *tx).await?;
        let same: bool = sqlx::query_scalar(
            "SELECT kind=$2 AND payload=$3 AND max_attempts=$4 FROM quant.jobs WHERE id=$1",
        )
        .bind(id)
        .bind(kind)
        .bind(payload)
        .bind(max_attempts)
        .fetch_one(&mut *tx)
        .await?;
        if !same {
            bail!("job identity collision")
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn claim_job(&self, worker: &str, lease: i64) -> Result<Option<ClaimedJob>> {
        name(worker)?;
        if !(1..=86400).contains(&lease) {
            bail!("invalid lease")
        }
        let mut tx = self.pool.begin().await?;
        let expired=sqlx::query("SELECT id,fence,attempt_count,max_attempts,(deadline IS NOT NULL AND deadline<=clock_timestamp()) AS past_deadline FROM quant.jobs WHERE (state='running'AND lease_until<=clock_timestamp())OR(state IN('queued','running')AND deadline<=clock_timestamp()) ORDER BY id FOR UPDATE SKIP LOCKED LIMIT 100").fetch_all(&mut *tx).await?;
        for r in expired {
            let id: String = r.try_get("id")?;
            let fence: i64 = r.try_get("fence")?;
            let exhausted = r.try_get::<i32, _>("attempt_count")?
                >= r.try_get::<i32, _>("max_attempts")?
                || r.try_get::<bool, _>("past_deadline")?;
            Self::interrupt_job_attempt(
                &mut tx,
                &id,
                fence,
                "worker lease/deadline expired; no result accepted",
            )
            .await?;
            sqlx::query("UPDATE quant.job_attempts SET state='expired',ended_at=clock_timestamp(),error='lease/deadline expired'WHERE job_id=$1 AND fence=$2 AND state='running'").bind(&id).bind(fence).execute(&mut *tx).await?;
            sqlx::query("UPDATE quant.jobs SET state=$2,lease_owner=NULL,lease_until=NULL,fence=fence+1,error='lease/deadline expired'WHERE id=$1").bind(&id).bind(if exhausted{"failed"}else{"queued"}).execute(&mut *tx).await?;
        }
        let row=sqlx::query("WITH c AS(SELECT id FROM quant.jobs WHERE state='queued'AND available_at<=clock_timestamp()AND attempt_count<max_attempts AND(deadline IS NULL OR deadline>clock_timestamp())ORDER BY priority DESC,available_at,id FOR UPDATE SKIP LOCKED LIMIT 1)UPDATE quant.jobs j SET state='running',lease_owner=$1,lease_until=clock_timestamp()+$2::bigint*interval '1 second',fence=fence+1,attempt_count=attempt_count+1 FROM c WHERE j.id=c.id RETURNING j.id,j.kind,j.payload,j.fence").bind(worker).bind(lease).fetch_optional(&mut *tx).await?;
        let result = if let Some(r) = row {
            let j = ClaimedJob {
                id: r.try_get("id")?,
                kind: r.try_get("kind")?,
                payload: r.try_get("payload")?,
                fence: r.try_get("fence")?,
            };
            sqlx::query("INSERT INTO quant.job_attempts(job_id,fence,worker,state)VALUES($1,$2,$3,'running')").bind(&j.id).bind(j.fence).bind(worker).execute(&mut *tx).await?;
            Some(j)
        } else {
            None
        };
        tx.commit().await?;
        Ok(result)
    }
    pub async fn renew_job_lease(
        &self,
        id: &str,
        worker: &str,
        fence: i64,
        lease: i64,
    ) -> Result<()> {
        if !(1..=86400).contains(&lease) {
            bail!("invalid lease")
        }
        let n=sqlx::query("UPDATE quant.jobs SET lease_until=clock_timestamp()+$4::bigint*interval '1 second'WHERE id=$1 AND lease_owner=$2 AND fence=$3 AND state='running'AND lease_until>clock_timestamp()AND(deadline IS NULL OR deadline>clock_timestamp())").bind(id).bind(worker).bind(fence).bind(lease).execute(&self.pool).await?.rows_affected();
        if n != 1 {
            bail!("stale job lease")
        }
        Ok(())
    }
    pub async fn complete_job(&self, id: &str, worker: &str, fence: i64) -> Result<()> {
        self.end_job(id, worker, fence, None).await
    }
    pub async fn end_job(
        &self,
        id: &str,
        worker: &str,
        fence: i64,
        error: Option<&str>,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let state = if error.is_some() {
            "failed"
        } else {
            "completed"
        };
        let n=sqlx::query("UPDATE quant.jobs SET state=$4,error=$5,lease_owner=NULL,lease_until=NULL WHERE id=$1 AND lease_owner=$2 AND fence=$3 AND state='running'AND lease_until>clock_timestamp()AND(deadline IS NULL OR deadline>clock_timestamp())").bind(id).bind(worker).bind(fence).bind(state).bind(error).execute(&mut *tx).await?.rows_affected();
        if n != 1 {
            bail!("stale job lease")
        }
        if let Some(reason) = error {
            Self::interrupt_job_attempt(&mut tx, id, fence, reason).await?;
        } else {
            let active: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.attempts WHERE job_id=$1 AND job_fence=$2 AND state='running')").bind(id).bind(fence).fetch_one(&mut *tx).await?;
            if active {
                bail!("job has active experiment; use atomic fenced result commit");
            }
        }
        sqlx::query("UPDATE quant.job_attempts SET state=$3,error=$4,ended_at=clock_timestamp()WHERE job_id=$1 AND fence=$2 AND state='running'").bind(id).bind(fence).bind(state).bind(error).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn cancel_job(&self, id: &str) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let row=sqlx::query("UPDATE quant.jobs SET state='cancelled',lease_owner=NULL,lease_until=NULL,fence=fence+1 WHERE id=$1 AND state IN('queued','running') RETURNING fence-1 AS old_fence").bind(id).fetch_optional(&mut *tx).await?;
        if let Some(r) = row {
            Self::interrupt_job_attempt(
                &mut tx,
                id,
                r.try_get("old_fence")?,
                "job cancelled; no result accepted",
            )
            .await?;
            sqlx::query("UPDATE quant.job_attempts SET state='cancelled',ended_at=clock_timestamp()WHERE job_id=$1 AND fence=$2 AND state='running'").bind(id).bind(r.try_get::<i64,_>("old_fence")?).execute(&mut *tx).await?;
        } else {
            bail!("job is absent or terminal")
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn configure_budget(&self, id: &str, limit: i64) -> Result<()> {
        name(id)?;
        if limit < 0 {
            bail!("negative budget")
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO quant.budget_accounts(id,limit_microusd)VALUES($1,$2)ON CONFLICT DO NOTHING").bind(id).bind(limit).execute(&mut *tx).await?;
        let n=sqlx::query("UPDATE quant.budget_accounts SET limit_microusd=$2 WHERE id=$1 AND spent_microusd<= $2 AND reserved_microusd<= $2-spent_microusd").bind(id).bind(limit).execute(&mut *tx).await?.rows_affected();
        if n != 1 {
            bail!("limit below committed spending")
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn reserve_budget(&self, id: &str, budget: &str, amount: i64) -> Result<()> {
        name(id)?;
        if amount < 0 {
            bail!("negative reservation")
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT id FROM quant.budget_accounts WHERE id=$1 FOR UPDATE")
            .bind(budget)
            .fetch_one(&mut *tx)
            .await?;
        let n=sqlx::query("INSERT INTO quant.budget_reservations(id,budget_id,amount_microusd)VALUES($1,$2,$3)ON CONFLICT DO NOTHING").bind(id).bind(budget).bind(amount).execute(&mut *tx).await?.rows_affected();
        if n == 0 {
            let same:bool=sqlx::query_scalar("SELECT budget_id=$2 AND amount_microusd=$3 FROM quant.budget_reservations WHERE id=$1").bind(id).bind(budget).bind(amount).fetch_one(&mut *tx).await?;
            if !same {
                bail!("reservation identity collision")
            }
            return Ok(());
        }
        let n=sqlx::query("UPDATE quant.budget_accounts SET reserved_microusd=reserved_microusd+$2 WHERE id=$1 AND $2<=limit_microusd-spent_microusd-reserved_microusd").bind(budget).bind(amount).execute(&mut *tx).await?.rows_affected();
        if n != 1 {
            bail!("budget exhausted")
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn mark_budget_unknown(&self, id: &str) -> Result<()> {
        let n=sqlx::query("UPDATE quant.budget_reservations SET state='unknown'WHERE id=$1 AND state IN('active','unknown')").bind(id).execute(&self.pool).await?.rows_affected();
        if n != 1 {
            bail!("reservation absent or settled")
        }
        Ok(())
    }
    pub async fn settle_budget(&self, id: &str, actual: i64) -> Result<()> {
        if actual < 0 {
            bail!("negative charge")
        }
        let mut tx = self.pool.begin().await?;
        let budget: String =
            sqlx::query_scalar("SELECT budget_id FROM quant.budget_reservations WHERE id=$1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        sqlx::query("SELECT id FROM quant.budget_accounts WHERE id=$1 FOR UPDATE")
            .bind(&budget)
            .fetch_one(&mut *tx)
            .await?;
        let r=sqlx::query("SELECT state,amount_microusd,actual_microusd FROM quant.budget_reservations WHERE id=$1 FOR UPDATE").bind(id).fetch_one(&mut *tx).await?;
        let state: String = r.try_get("state")?;
        let amount: i64 = r.try_get("amount_microusd")?;
        if state == "settled" {
            if r.try_get::<Option<i64>, _>("actual_microusd")? != Some(actual) {
                bail!("settled charge is immutable")
            }
            return Ok(());
        }
        if actual > amount {
            bail!("charge exceeds reserved cap")
        }
        let n=sqlx::query("UPDATE quant.budget_accounts SET reserved_microusd=reserved_microusd-$2,spent_microusd=spent_microusd+$3 WHERE id=$1 AND reserved_microusd >= $2").bind(&budget).bind(amount).bind(actual).execute(&mut *tx).await?.rows_affected();
        if n != 1 {
            bail!("budget invariant failed")
        }
        sqlx::query(
            "UPDATE quant.budget_reservations SET state='settled',actual_microusd=$2 WHERE id=$1",
        )
        .bind(id)
        .bind(actual)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn commit_job_result(
        &self,
        job: &str,
        worker: &str,
        fence: i64,
        attempt: &str,
        result: &Value,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let valid:Option<String>=sqlx::query_scalar("SELECT id FROM quant.jobs WHERE id=$1 AND lease_owner=$2 AND fence=$3 AND state='running'AND lease_until>clock_timestamp()AND(deadline IS NULL OR deadline>clock_timestamp())FOR UPDATE").bind(job).bind(worker).bind(fence).fetch_optional(&mut *tx).await?;
        if valid.is_none() {
            bail!("stale worker cannot import result")
        }
        let experiment: String = sqlx::query_scalar(
            "SELECT experiment_id FROM quant.attempts WHERE id=$1 AND state='running' AND job_id=$2 AND job_fence=$3",
        )
        .bind(attempt)
        .bind(job)
        .bind(fence)
        .fetch_one(&mut *tx)
        .await?;
        if experiment != job {
            bail!("job/experiment identity mismatch")
        }
        sqlx::query("SELECT id FROM quant.experiments WHERE id=$1 FOR UPDATE")
            .bind(&experiment)
            .fetch_one(&mut *tx)
            .await?;
        sqlx::query("UPDATE quant.attempts SET state='completed',result=$2,ended_at=clock_timestamp()WHERE id=$1 AND state='running'").bind(attempt).bind(result).execute(&mut *tx).await?;
        sqlx::query("UPDATE quant.experiments SET status='completed'WHERE id=$1")
            .bind(&experiment)
            .execute(&mut *tx)
            .await?;
        let accepted = sqlx::query("UPDATE quant.jobs SET state='completed',lease_owner=NULL,lease_until=NULL WHERE id=$1 AND state='running' AND lease_owner=$2 AND fence=$3 AND lease_until>clock_timestamp() AND(deadline IS NULL OR deadline>clock_timestamp())").bind(job).bind(worker).bind(fence).execute(&mut *tx).await?.rows_affected();
        if accepted != 1 {
            bail!("lease expired during result publication; transaction rolled back");
        }
        sqlx::query("UPDATE quant.job_attempts SET state='completed',ended_at=clock_timestamp()WHERE job_id=$1 AND fence=$2").bind(job).bind(fence).execute(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO quant.audit(action,entity_id,detail)VALUES('fenced_result_import',$1,$2)",
        )
        .bind(job)
        .bind(result)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn save_source(&self, id: &str, record: &Value) -> Result<()> {
        if !valid_digest(id) {
            bail!("invalid source identity");
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO quant.sources(id,record)VALUES($1,$2)ON CONFLICT DO NOTHING")
            .bind(id)
            .bind(record)
            .execute(&mut *tx)
            .await?;
        let same: bool = sqlx::query_scalar("SELECT record=$2 FROM quant.sources WHERE id=$1")
            .bind(id)
            .bind(record)
            .fetch_one(&mut *tx)
            .await?;
        if !same {
            bail!("source identity collision");
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn source(&self, id: &str) -> Result<Value> {
        Ok(
            sqlx::query_scalar("SELECT record FROM quant.sources WHERE id=$1")
                .bind(id)
                .fetch_one(&self.pool)
                .await?,
        )
    }
    pub async fn save_finding(
        &self,
        id: &str,
        experiment: Option<&str>,
        record: &Value,
    ) -> Result<()> {
        if !valid_digest(id) {
            bail!("invalid finding identity");
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO quant.findings(id,experiment_id,record)VALUES($1,$2,$3)ON CONFLICT DO NOTHING").bind(id).bind(experiment).bind(record).execute(&mut *tx).await?;
        let same:bool=sqlx::query_scalar("SELECT experiment_id IS NOT DISTINCT FROM $2::text AND record=$3 FROM quant.findings WHERE id=$1").bind(id).bind(experiment).bind(record).fetch_one(&mut *tx).await?;
        if !same {
            bail!("finding identity collision");
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn knowledge(&self, query: &str) -> Result<Vec<Value>> {
        if query.len() > 1024 {
            bail!("search query too long");
        }
        Ok(sqlx::query_scalar("SELECT jsonb_build_object('id',id,'kind',kind,'record',CASE WHEN octet_length(record::text)<=65536 THEN record ELSE jsonb_build_object('schema','knowledge-record-preview/1','retained_record_id',id,'preview',left(record::text,8192),'record_bytes',octet_length(record::text)) END,'record_truncated',octet_length(record::text)>65536,'search_truncated',search_truncated) FROM quant_public.knowledge WHERE $1=''OR document@@plainto_tsquery('simple',$1) ORDER BY kind,id LIMIT 200").bind(query).fetch_all(&self.pool).await?)
    }
    pub async fn accepted_artifact(&self, hash: &str, report: bool) -> Result<bool> {
        if !valid_digest(hash) {
            return Ok(false);
        }
        let kind = if report { "report" } else { "result" };
        Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant_public.accepted_artifacts WHERE hash=$1 AND kind=$2)").bind(hash).bind(kind).fetch_one(&self.pool).await?)
    }
    pub async fn dashboard(&self) -> Result<Value> {
        let counts: Value = sqlx::query_scalar("SELECT record FROM quant_public.dashboard")
            .fetch_one(&self.pool)
            .await?;
        Ok(counts)
    }
}
