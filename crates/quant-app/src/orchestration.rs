//! Durable public research scheduling and provider charge reservations.
use crate::registry::{ClaimedJob, Registry};
use anyhow::{bail, Result};
use quant_core::{
    identity::{identity, valid_digest},
    orchestration::{CampaignPlan, ModelRequest, SchedulePolicy},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;

fn name(x: &str) -> Result<()> {
    if x.is_empty() || x.len() > 128 {
        bail!("invalid bounded worker/identifier")
    }
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Registration {
    pub campaign: String,
    pub disposition: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claim {
    pub campaign: String,
    pub definition: Value,
    pub experiments: Vec<String>,
    pub worker: String,
    pub fence: i64,
    pub cancellation_revision: i64,
}
async fn fence_trials(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: &str,
    reason: &str,
) -> Result<()> {
    let jobs=sqlx::query("SELECT j.id,j.fence FROM quant.jobs j JOIN quant.research_trial_owners o ON o.experiment_id=j.id WHERE o.campaign_id=$1 AND j.state IN('queued','running')ORDER BY j.id FOR UPDATE OF j").bind(id).fetch_all(&mut **tx).await?;
    for j in jobs {
        let job: String = j.try_get("id")?;
        let fence: i64 = j.try_get("fence")?;
        sqlx::query("UPDATE quant.attempts SET state='failed',error=$3,ended_at=clock_timestamp()WHERE job_id=$1 AND job_fence=$2 AND state='running'").bind(&job).bind(fence).bind(reason).execute(&mut **tx).await?;
        sqlx::query("UPDATE quant.experiments SET status='failed'WHERE id=$1 AND status='running'")
            .bind(&job)
            .execute(&mut **tx)
            .await?;
        sqlx::query("UPDATE quant.job_attempts SET state='cancelled',error=$3,ended_at=clock_timestamp()WHERE job_id=$1 AND fence=$2 AND state='running'").bind(&job).bind(fence).bind(reason).execute(&mut **tx).await?;
        sqlx::query("UPDATE quant.jobs SET state='cancelled',lease_owner=NULL,lease_until=NULL,fence=fence+1,error=$2 WHERE id=$1").bind(&job).bind(reason).execute(&mut **tx).await?;
    }
    Ok(())
}
pub async fn register(
    registry: &Registry,
    plan: &CampaignPlan,
    build: &str,
    experiments: &[String],
) -> Result<Registration> {
    plan.validate().map_err(anyhow::Error::msg)?;
    let id = plan.id(build).map_err(anyhow::Error::msg)?;
    let structural = plan.structural_id().map_err(anyhow::Error::msg)?;
    if experiments.len() != plan.strategies.len() || experiments.iter().any(|x| !valid_digest(x)) {
        bail!("campaign registration requires every frozen experiment")
    }
    let definition = json!({"schema":"research-campaign/1","plan":plan,"build_digest":build,"mandate":quant_core::orchestration::mandate(quant_core::orchestration::Seat::ChiefOfStaff),"qualified":false,"live_eligible":false});
    let mut tx = registry.pool().begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(71715561298331)")
        .execute(&mut *tx)
        .await?;
    if let Some(existing)=sqlx::query("SELECT id,definition,experiment_ids FROM quant.research_campaigns WHERE id=$1 OR structural_id=$2 FOR UPDATE").bind(&id).bind(&structural).fetch_optional(&mut *tx).await? {
        let original:String=existing.try_get("id")?;
        let exact=original==id;
        if exact && (existing.try_get::<Value,_>("definition")?!=definition || existing.try_get::<Value,_>("experiment_ids")?!=json!(experiments)) { bail!("campaign content collision") }
        sqlx::query("INSERT INTO quant.research_events(campaign_id,kind,detail)VALUES($1,$2,$3)").bind(&original).bind(if exact{"exact_duplicate"}else{"structural_duplicate_rejected"}).bind(json!({"submitted":id,"retained":original,"new_trial_slots":0})).execute(&mut *tx).await?;
        tx.commit().await?;
        return Ok(Registration{campaign:original,disposition:if exact{"already_registered"}else{"structural_duplicate_rejected"}.into()});
    }
    sqlx::query("INSERT INTO quant.research_campaigns(id,structural_id,definition,experiment_ids,trial_slots_reserved,job_attempt_slots_reserved)VALUES($1,$2,$3,$4,$5,$6)")
        .bind(&id).bind(&structural).bind(&definition).bind(json!(experiments)).bind(plan.strategies.len() as i32).bind(plan.strategies.len() as i32*3).execute(&mut *tx).await?;
    for experiment in experiments {
        let registered: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM quant.experiments WHERE id=$1 AND dataset_id=$2)",
        )
        .bind(experiment)
        .bind(&plan.dataset)
        .fetch_one(&mut *tx)
        .await?;
        if !registered {
            bail!("campaign references unavailable registered experiment")
        }
        let owner: Option<String> = sqlx::query_scalar(
            "SELECT campaign_id FROM quant.research_trial_owners WHERE experiment_id=$1",
        )
        .bind(experiment)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(owner) = owner {
            let complete: bool =
                sqlx::query_scalar("SELECT status='completed' FROM quant.experiments WHERE id=$1")
                    .bind(experiment)
                    .fetch_one(&mut *tx)
                    .await?;
            if !complete {
                bail!("trial already assigned to active campaign {owner}")
            }
        } else {
            sqlx::query("INSERT INTO quant.research_trial_owners VALUES($1,$2)")
                .bind(experiment)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        }
    }
    sqlx::query("INSERT INTO quant.research_events(campaign_id,kind,detail)VALUES($1,'frozen_plan_registered',$2)").bind(&id).bind(json!({"trial_slots_reserved":experiments.len(),"job_attempt_slots_reserved":experiments.len()*3,"refund_policy":"never"})).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Registration {
        campaign: id,
        disposition: "registered".into(),
    })
}
pub async fn schedule(registry: &Registry, id: &str, policy: &SchedulePolicy) -> Result<()> {
    policy.validate().map_err(anyhow::Error::msg)?;
    let mut tx = registry.pool().begin().await?;
    let state: String =
        sqlx::query_scalar("SELECT state FROM quant.research_campaigns WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let p = serde_json::to_value(policy)?;
    let old: Option<Value> =
        sqlx::query_scalar("SELECT policy FROM quant.research_schedules WHERE campaign_id=$1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(old) = old {
        if old != p {
            bail!("frozen schedule cannot change")
        };
        tx.commit().await?;
        return Ok(());
    }
    if state != "registered" {
        bail!("campaign cannot be scheduled from this state")
    }
    sqlx::query("INSERT INTO quant.research_schedules(campaign_id,policy,not_before,deadline,max_attempts,max_pending_jobs,max_store_bytes)VALUES($1,$2,to_timestamp($3::double precision),to_timestamp($4::double precision),$5,$6,$7)")
        .bind(id).bind(p).bind(policy.not_before).bind(policy.deadline).bind(policy.max_attempts as i32).bind(policy.max_pending_jobs as i32).bind(policy.max_store_bytes as i64).execute(&mut *tx).await?;
    sqlx::query("UPDATE quant.research_campaigns SET state='scheduled'WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
/// One bounded claim. Expired workers retain evidence and lose their fence.
pub async fn claim(registry: &Registry, worker: &str, store_bytes: u64) -> Result<Option<Claim>> {
    claim_scoped(registry, worker, store_bytes, None).await
}
pub async fn claim_campaign(
    registry: &Registry,
    worker: &str,
    store_bytes: u64,
    campaign: &str,
) -> Result<Option<Claim>> {
    if !valid_digest(campaign) {
        bail!("invalid scoped campaign identity")
    }
    claim_scoped(registry, worker, store_bytes, Some(campaign)).await
}
async fn claim_scoped(
    registry: &Registry,
    worker: &str,
    store_bytes: u64,
    campaign: Option<&str>,
) -> Result<Option<Claim>> {
    name(worker)?;
    let used = i64::try_from(store_bytes)?;
    let mut tx = registry.pool().begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(71715561298332)")
        .execute(&mut *tx)
        .await?;
    let expired=sqlx::query("SELECT campaign_id,fence,attempts,max_attempts,deadline<=clock_timestamp() AS deadline_expired FROM quant.research_schedules WHERE(state='running'AND lease_until<=clock_timestamp())OR(state IN('queued','running')AND deadline<=clock_timestamp()) ORDER BY campaign_id FOR UPDATE SKIP LOCKED LIMIT 32").fetch_all(&mut *tx).await?;
    for row in expired {
        let id: String = row.try_get("campaign_id")?;
        let fence: i64 = row.try_get("fence")?;
        let failed = row.try_get::<bool, _>("deadline_expired")?
            || row.try_get::<i32, _>("attempts")? >= row.try_get::<i32, _>("max_attempts")?;
        sqlx::query("UPDATE quant.research_schedule_attempts SET state='expired',ended_at=clock_timestamp(),detail='{}'WHERE campaign_id=$1 AND fence=$2 AND state='running'").bind(&id).bind(fence).execute(&mut *tx).await?;
        sqlx::query("UPDATE quant.research_schedules SET state=$2,lease_owner=NULL,lease_until=NULL,fence=fence+1,error='lease/deadline expired; prior artifacts not accepted'WHERE campaign_id=$1").bind(&id).bind(if failed{"failed"}else{"queued"}).execute(&mut *tx).await?;
        sqlx::query("UPDATE quant.research_campaigns SET state=$2 WHERE id=$1 AND state NOT IN('completed','failed','cancelled')").bind(&id).bind(if failed{"failed"}else{"scheduled"}).execute(&mut *tx).await?;
        if failed {
            fence_trials(&mut tx, &id, "campaign schedule expired or exhausted").await?;
        }
    }
    let running: i64 =
        sqlx::query_scalar("SELECT count(*)FROM quant.research_schedules WHERE state='running'")
            .fetch_one(&mut *tx)
            .await?;
    if running >= 1 {
        tx.commit().await?;
        return Ok(None);
    }
    let pending: i64 =
        sqlx::query_scalar("SELECT count(*)FROM quant.jobs WHERE state IN('queued','running')")
            .fetch_one(&mut *tx)
            .await?;
    let row=sqlx::query("SELECT s.campaign_id,c.definition,c.experiment_ids,s.fence,s.cancellation_revision FROM quant.research_schedules s JOIN quant.research_campaigns c ON c.id=s.campaign_id WHERE s.state='queued' AND c.state='scheduled' AND s.not_before<=clock_timestamp()AND s.deadline>clock_timestamp()AND s.attempts<s.max_attempts AND $1<=s.max_pending_jobs AND $2<=s.max_store_bytes AND($3::text IS NULL OR s.campaign_id=$3) ORDER BY s.not_before,s.campaign_id FOR UPDATE OF s,c SKIP LOCKED LIMIT 1").bind(pending).bind(used).bind(campaign).fetch_optional(&mut *tx).await?;
    let Some(row) = row else {
        tx.commit().await?;
        return Ok(None);
    };
    let id: String = row.try_get("campaign_id")?;
    let fence: i64 = row.try_get::<i64, _>("fence")? + 1;
    let revision: i64 = row.try_get("cancellation_revision")?;
    sqlx::query("UPDATE quant.research_schedules SET state='running',lease_owner=$2,lease_until=LEAST(deadline,clock_timestamp()+interval '60 seconds'),fence=$3,attempts=attempts+1 WHERE campaign_id=$1").bind(&id).bind(worker).bind(fence).execute(&mut *tx).await?;
    sqlx::query("UPDATE quant.research_campaigns SET state='running'WHERE id=$1")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO quant.research_schedule_attempts(campaign_id,fence,worker,cancellation_revision,state)VALUES($1,$2,$3,$4,'running')").bind(&id).bind(fence).bind(worker).bind(revision).execute(&mut *tx).await?;
    let claim = Claim {
        campaign: id,
        definition: row.try_get("definition")?,
        experiments: serde_json::from_value(row.try_get("experiment_ids")?)?,
        worker: worker.into(),
        fence,
        cancellation_revision: revision,
    };
    tx.commit().await?;
    Ok(Some(claim))
}
pub async fn heartbeat(registry: &Registry, c: &Claim) -> Result<()> {
    let n=sqlx::query("UPDATE quant.research_schedules SET lease_until=LEAST(deadline,clock_timestamp()+interval '60 seconds')WHERE campaign_id=$1 AND lease_owner=$2 AND fence=$3 AND cancellation_revision=$4 AND state='running'AND lease_until>clock_timestamp()AND deadline>clock_timestamp()")
        .bind(&c.campaign).bind(&c.worker).bind(c.fence).bind(c.cancellation_revision).execute(registry.pool()).await?.rows_affected();
    if n != 1 {
        bail!("stale/cancelled campaign lease")
    };
    Ok(())
}
pub async fn finish(registry: &Registry, c: &Claim, report: &Value, failed: bool) -> Result<()> {
    if report["qualified"] != false || report["live_eligible"] != false {
        bail!("campaign report cannot grant eligibility")
    }
    let mut tx = registry.pool().begin().await?;
    sqlx::query("SELECT id FROM quant.research_campaigns WHERE id=$1 FOR UPDATE")
        .bind(&c.campaign)
        .execute(&mut *tx)
        .await?;
    let n=sqlx::query("UPDATE quant.research_schedules SET state=$5,lease_owner=NULL,lease_until=NULL WHERE campaign_id=$1 AND lease_owner=$2 AND fence=$3 AND cancellation_revision=$4 AND state='running'AND lease_until>clock_timestamp()AND deadline>clock_timestamp()")
        .bind(&c.campaign).bind(&c.worker).bind(c.fence).bind(c.cancellation_revision).bind(if failed{"failed"}else{"completed"}).execute(&mut *tx).await?.rows_affected();
    if n != 1 {
        bail!("stale/cancelled campaign output quarantined")
    }
    fence_trials(
        &mut tx,
        &c.campaign,
        "campaign terminal; remaining trial results cannot be accepted",
    )
    .await?;
    let state = if failed { "failed" } else { "completed" };
    sqlx::query(
        "UPDATE quant.research_campaigns SET state=$2,report=$3 WHERE id=$1 AND state='running'",
    )
    .bind(&c.campaign)
    .bind(state)
    .bind(report)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE quant.research_schedule_attempts SET state=$3,ended_at=clock_timestamp(),detail=$4 WHERE campaign_id=$1 AND fence=$2 AND state='running'").bind(&c.campaign).bind(c.fence).bind(state).bind(report).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO quant.research_events(campaign_id,kind,detail)VALUES($1,$2,$3)")
        .bind(&c.campaign)
        .bind(if failed {
            "negative_infrastructure_finding"
        } else {
            "bounded_research_complete"
        })
        .bind(report)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
pub async fn cancel(registry: &Registry, id: &str, reason: &str) -> Result<()> {
    name(reason)?;
    let mut tx = registry.pool().begin().await?;
    let state: String =
        sqlx::query_scalar("SELECT state FROM quant.research_campaigns WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if state == "cancelled" {
        tx.commit().await?;
        return Ok(());
    }
    if state == "completed" || state == "failed" {
        bail!("terminal campaign is immutable")
    }
    let jobs=sqlx::query("SELECT j.id,j.fence FROM quant.jobs j JOIN quant.research_trial_owners o ON o.experiment_id=j.id WHERE o.campaign_id=$1 AND j.state IN('queued','running')ORDER BY j.id FOR UPDATE OF j").bind(id).fetch_all(&mut *tx).await?;
    for j in jobs {
        let job: String = j.try_get("id")?;
        let fence: i64 = j.try_get("fence")?;
        sqlx::query("UPDATE quant.attempts SET state='failed',error=$3,ended_at=clock_timestamp()WHERE job_id=$1 AND job_fence=$2 AND state='running'").bind(&job).bind(fence).bind(reason).execute(&mut *tx).await?;
        sqlx::query("UPDATE quant.experiments SET status='failed'WHERE id=$1 AND status='running'")
            .bind(&job)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE quant.job_attempts SET state='cancelled',error=$3,ended_at=clock_timestamp()WHERE job_id=$1 AND fence=$2 AND state='running'").bind(&job).bind(fence).bind(reason).execute(&mut *tx).await?;
        sqlx::query("UPDATE quant.jobs SET state='cancelled',lease_owner=NULL,lease_until=NULL,fence=fence+1,error=$2 WHERE id=$1").bind(&job).bind(reason).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE quant.research_schedule_attempts SET state='cancelled',ended_at=clock_timestamp(),detail=$2 WHERE campaign_id=$1 AND state='running'").bind(id).bind(json!({"reason":reason})).execute(&mut *tx).await?;
    sqlx::query("UPDATE quant.research_schedules SET state='cancelled',lease_owner=NULL,lease_until=NULL,fence=fence+1,cancellation_revision=cancellation_revision+1,error=$2 WHERE campaign_id=$1 AND state IN('queued','running')").bind(id).bind(reason).execute(&mut *tx).await?;
    sqlx::query("UPDATE quant.research_campaigns SET state='cancelled',report=$2 WHERE id=$1").bind(id).bind(json!({"outcome":"cancelled","reason":reason,"reserved_trial_slots_retained":true,"qualified":false,"live_eligible":false})).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO quant.research_events(campaign_id,kind,detail)VALUES($1,'cancelled',$2)",
    )
    .bind(id)
    .bind(json!({"reason":reason}))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
/// Claim only a campaign-owned registered experiment; unrelated jobs are untouched.
pub async fn claim_trial(
    registry: &Registry,
    c: &Claim,
    experiment: &str,
) -> Result<Option<ClaimedJob>> {
    if !c.experiments.iter().any(|x| x == experiment) {
        bail!("experiment outside campaign")
    }
    let mut tx = registry.pool().begin().await?;
    let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.research_schedules WHERE campaign_id=$1 AND lease_owner=$2 AND fence=$3 AND cancellation_revision=$4 AND state='running'AND lease_until>clock_timestamp()AND deadline>clock_timestamp())").bind(&c.campaign).bind(&c.worker).bind(c.fence).bind(c.cancellation_revision).fetch_one(&mut *tx).await?;
    if !valid {
        bail!("stale/cancelled campaign lease")
    }
    let expired=sqlx::query("SELECT fence,attempt_count,max_attempts FROM quant.jobs WHERE id=$1 AND state='running'AND lease_until<=clock_timestamp()FOR UPDATE").bind(experiment).fetch_optional(&mut *tx).await?;
    if let Some(old) = expired {
        let fence: i64 = old.try_get("fence")?;
        let exhausted =
            old.try_get::<i32, _>("attempt_count")? >= old.try_get::<i32, _>("max_attempts")?;
        sqlx::query("UPDATE quant.attempts SET state='failed',error='expired campaign trial lease',ended_at=clock_timestamp()WHERE job_id=$1 AND job_fence=$2 AND state='running'").bind(experiment).bind(fence).execute(&mut *tx).await?;
        sqlx::query("UPDATE quant.experiments SET status='failed'WHERE id=$1 AND status='running'")
            .bind(experiment)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE quant.job_attempts SET state='expired',error='expired campaign trial lease',ended_at=clock_timestamp()WHERE job_id=$1 AND fence=$2 AND state='running'").bind(experiment).bind(fence).execute(&mut *tx).await?;
        sqlx::query("UPDATE quant.jobs SET state=$2,lease_owner=NULL,lease_until=NULL,fence=fence+1,error='expired campaign trial lease'WHERE id=$1").bind(experiment).bind(if exhausted{"failed"}else{"queued"}).execute(&mut *tx).await?;
    }
    let row=sqlx::query("UPDATE quant.jobs j SET state='running',lease_owner=$2,lease_until=LEAST(COALESCE(j.deadline,'infinity'::timestamptz),s.deadline,clock_timestamp()+interval '60 seconds'),deadline=LEAST(COALESCE(j.deadline,'infinity'::timestamptz),s.deadline),fence=j.fence+1,attempt_count=j.attempt_count+1 FROM quant.research_schedules s,quant.research_trial_owners o WHERE j.id=$1 AND s.campaign_id=$3 AND s.state='running'AND s.lease_owner=$2 AND s.fence=$4 AND s.cancellation_revision=$5 AND s.lease_until>clock_timestamp()AND s.deadline>clock_timestamp()AND o.campaign_id=$3 AND o.experiment_id=j.id AND j.state='queued'AND j.available_at<=clock_timestamp()AND j.attempt_count<j.max_attempts AND(j.deadline IS NULL OR j.deadline>clock_timestamp()) RETURNING j.id,j.kind,j.payload,j.fence").bind(experiment).bind(&c.worker).bind(&c.campaign).bind(c.fence).bind(c.cancellation_revision).fetch_optional(&mut *tx).await?;
    let job = if let Some(row) = row {
        let j = ClaimedJob {
            id: row.try_get("id")?,
            kind: row.try_get("kind")?,
            payload: row.try_get("payload")?,
            fence: row.try_get("fence")?,
        };
        sqlx::query(
            "INSERT INTO quant.job_attempts(job_id,fence,worker,state)VALUES($1,$2,$3,'running')",
        )
        .bind(&j.id)
        .bind(j.fence)
        .bind(&c.worker)
        .execute(&mut *tx)
        .await?;
        Some(j)
    } else {
        None
    };
    tx.commit().await?;
    Ok(job)
}
pub async fn bound_trial_deadline(registry: &Registry, c: &Claim, seconds: u32) -> Result<()> {
    if seconds == 0 || seconds > 3600 {
        bail!("invalid campaign wall deadline")
    }
    sqlx::query("UPDATE quant.jobs j SET deadline=LEAST(COALESCE(j.deadline,'infinity'::timestamptz),s.deadline,clock_timestamp()+$2::bigint*interval '1 second')FROM quant.research_schedules s,quant.research_trial_owners o WHERE s.campaign_id=$1 AND o.campaign_id=$1 AND o.experiment_id=j.id AND j.state='queued'").bind(&c.campaign).bind(seconds as i64).execute(registry.pool()).await?;
    Ok(())
}
/// Explicit independent operator ceiling, immutable after first configuration.
pub async fn configure_model_budget(registry: &Registry, id: &str, limit: i64) -> Result<()> {
    name(id)?;
    if !id.starts_with("model:") || limit < 0 {
        bail!("model budget requires model: identity and nonnegative microUSD ceiling")
    }
    let actor = sqlx::query("SELECT current_database()AS database,session_user AS principal")
        .fetch_one(registry.pool())
        .await?;
    if actor.try_get::<String, _>("principal")? != "kerrco_validation_operator"
        && !(actor.try_get::<String, _>("database")? == "kerrco_quant_test"
            && actor.try_get::<String, _>("principal")? == "kerrco_admin")
    {
        bail!("model budget configuration requires the actual independent operator principal")
    }
    let mut tx = registry.pool().begin().await?;
    sqlx::query(
        "INSERT INTO quant.budget_accounts(id,limit_microusd)VALUES($1,$2)ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(limit)
    .execute(&mut *tx)
    .await?;
    let same: bool =
        sqlx::query_scalar("SELECT limit_microusd=$2 FROM quant.budget_accounts WHERE id=$1")
            .bind(id)
            .bind(limit)
            .fetch_one(&mut *tx)
            .await?;
    if !same {
        bail!("existing model ceiling is immutable; configuration cannot raise, lower or refund it")
    }
    tx.commit().await?;
    Ok(())
}

/// Operator authority is separate from a research author's license declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiSourceApproval {
    pub schema: String,
    pub source_id: String,
    pub source_record_digest: String,
    pub evidence_hash: String,
    pub approved_at: i64,
    pub expires_at: i64,
    pub review_reference: String,
}
pub async fn ai_source_for_review(registry: &Registry, source: &str) -> Result<Value> {
    if !valid_digest(source) {
        bail!("invalid exact source identity")
    }
    Ok(sqlx::query_scalar("SELECT quant.ai_source_for_review($1)")
        .bind(source)
        .fetch_one(registry.pool())
        .await?)
}
pub async fn approve_ai_source(
    registry: &Registry,
    approval: &AiSourceApproval,
    source: &quant_core::research::SourceRecord,
    at: i64,
) -> Result<Value> {
    use quant_core::identity::{canonical, digest};
    source.validate(at).map_err(anyhow::Error::msg)?;
    if approval.schema != "operator-ai-source-approval/1"
        || approval.source_id
            != identity("research-source/1", source).map_err(anyhow::Error::msg)?
        || approval.source_record_digest != digest(&canonical(source).map_err(anyhow::Error::msg)?)
        || !valid_digest(&approval.evidence_hash)
        || !source.license.ai_use_permitted
        || approval.approved_at.abs_diff(at) > 60
        || approval.expires_at <= at
        || approval.expires_at <= approval.approved_at
        || approval
            .expires_at
            .checked_sub(approval.approved_at)
            .is_none_or(|n| n > 31 * 86400)
        || source
            .license
            .expires_at
            .is_some_and(|end| approval.expires_at > end)
        || approval.review_reference.trim().is_empty()
        || approval.review_reference.len() > 2048
    {
        bail!("invalid exact operator AI source approval or license horizon")
    }
    let id = identity("operator-ai-source-approval/1", approval).map_err(anyhow::Error::msg)?;
    Ok(
        sqlx::query_scalar("SELECT quant.approve_ai_source($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(id)
            .bind(&approval.source_id)
            .bind(serde_json::to_value(source)?)
            .bind(&approval.source_record_digest)
            .bind(&approval.evidence_hash)
            .bind(approval.approved_at)
            .bind(approval.expires_at)
            .bind(&approval.review_reference)
            .fetch_one(registry.pool())
            .await?,
    )
}
pub async fn revoke_ai_source(
    registry: &Registry,
    approval: &str,
    evidence: &str,
    reason: &str,
) -> Result<Value> {
    if !valid_digest(approval)
        || !valid_digest(evidence)
        || reason.trim().is_empty()
        || reason.len() > 2048
    {
        bail!("invalid exact AI source revocation")
    }
    let id = identity(
        "operator-ai-source-revocation/1",
        &(approval, evidence, reason),
    )
    .map_err(anyhow::Error::msg)?;
    Ok(
        sqlx::query_scalar("SELECT quant.revoke_ai_source($1,$2,$3,$4)")
            .bind(id)
            .bind(approval)
            .bind(evidence)
            .bind(reason)
            .fetch_one(registry.pool())
            .await?,
    )
}

/// Session lock closes on drop, including cancellation/panic. It prevents a
/// committed revocation racing the finite source-to-provider disclosure step.
pub struct ModelSourceFence {
    connection: sqlx::pool::PoolConnection<sqlx::Postgres>,
}
impl ModelSourceFence {
    pub async fn acquire(registry: &Registry) -> Result<Self> {
        let mut connection = registry.pool().acquire().await?;
        connection.close_on_drop();
        sqlx::query("SELECT pg_advisory_lock(71715561298373)")
            .execute(&mut *connection)
            .await?;
        Ok(Self { connection })
    }
    pub async fn source(&mut self, id: &str, until: i64) -> Result<Value> {
        Ok(sqlx::query_scalar("SELECT quant.model_source($1,$2)")
            .bind(id)
            .bind(until)
            .fetch_one(&mut *self.connection)
            .await?)
    }
    pub async fn authorize_request(
        &mut self,
        request: &ModelRequest,
        runner: &str,
        until: i64,
    ) -> Result<Value> {
        let digest = quant_core::identity::digest(
            &quant_core::identity::canonical(request).map_err(anyhow::Error::msg)?,
        );
        Ok(
            sqlx::query_scalar("SELECT quant.approved_model_request($1,$2,$3,$4)")
                .bind(digest)
                .bind(serde_json::to_value(request)?)
                .bind(runner)
                .bind(until)
                .fetch_one(&mut *self.connection)
                .await?,
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelRequestApproval {
    pub schema: String,
    pub request_digest: String,
    pub runner_digest: String,
    pub evidence_hash: String,
    pub approved_at: i64,
    pub expires_at: i64,
    pub review_reference: String,
}
pub async fn approve_model_request(
    registry: &Registry,
    approval: &ModelRequestApproval,
    request: &ModelRequest,
    at: i64,
) -> Result<Value> {
    request.validate(at).map_err(anyhow::Error::msg)?;
    let digest = quant_core::identity::digest(
        &quant_core::identity::canonical(request).map_err(anyhow::Error::msg)?,
    );
    if approval.schema != "operator-model-request-approval/1"
        || approval.request_digest != digest
        || !valid_digest(&approval.runner_digest)
        || !valid_digest(&approval.evidence_hash)
        || approval.approved_at.abs_diff(at) > 60
        || approval.expires_at <= at
        || approval.expires_at <= approval.approved_at
        || approval
            .expires_at
            .checked_sub(approval.approved_at)
            .is_none_or(|n| n > 31 * 86400)
        || approval.expires_at > request.price.valid_until
        || approval.review_reference.trim().is_empty()
        || approval.review_reference.len() > 2048
    {
        bail!("invalid exact model request approval, runner or lifetime")
    }
    let id = identity("operator-model-request-approval/1", approval).map_err(anyhow::Error::msg)?;
    Ok(
        sqlx::query_scalar("SELECT quant.approve_model_request($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(id)
            .bind(&approval.request_digest)
            .bind(serde_json::to_value(request)?)
            .bind(&approval.runner_digest)
            .bind(&approval.evidence_hash)
            .bind(approval.approved_at)
            .bind(approval.expires_at)
            .bind(&approval.review_reference)
            .fetch_one(registry.pool())
            .await?,
    )
}
pub async fn revoke_model_request(
    registry: &Registry,
    approval: &str,
    evidence: &str,
    reason: &str,
) -> Result<Value> {
    if !valid_digest(approval)
        || !valid_digest(evidence)
        || reason.trim().is_empty()
        || reason.len() > 2048
    {
        bail!("invalid exact model request revocation")
    }
    let id = identity(
        "operator-model-request-revocation/1",
        &(approval, evidence, reason),
    )
    .map_err(anyhow::Error::msg)?;
    Ok(
        sqlx::query_scalar("SELECT quant.revoke_model_request($1,$2,$3,$4)")
            .bind(id)
            .bind(approval)
            .bind(evidence)
            .bind(reason)
            .fetch_one(registry.pool())
            .await?,
    )
}
pub async fn status(registry: &Registry, id: Option<&str>) -> Result<Value> {
    let campaigns:Vec<Value>=sqlx::query_scalar("SELECT record FROM quant_public.research_campaigns WHERE($1::text IS NULL OR id=$1)ORDER BY created_at DESC,id LIMIT 100").bind(id).fetch_all(registry.pool()).await?;
    let schedules:Vec<Value>=sqlx::query_scalar("SELECT record FROM quant_public.research_schedules WHERE($1::text IS NULL OR campaign_id=$1)LIMIT 100").bind(id).fetch_all(registry.pool()).await?;
    Ok(
        json!({"schema":"research-orchestration-status/1","campaigns":campaigns,"schedules":schedules,"qualified":false,"live_eligible":false}),
    )
}

/// Reserve all six configured ceilings atomically, before network access. A logical
/// request has at most one transport attempt; crashes never reset its call quota.
pub async fn reserve_model(
    registry: &Registry,
    request: &ModelRequest,
    now: i64,
) -> Result<String> {
    let principal = sqlx::query("SELECT current_database() AS database,session_user AS principal")
        .fetch_one(registry.pool())
        .await?;
    let actor: String = principal.try_get("principal")?;
    if actor != "kerrco_model"
        && !(principal.try_get::<String, _>("database")? == "kerrco_quant_test"
            && actor == "kerrco_admin")
    {
        bail!("model calls require the separate model database principal")
    }
    request.validate(now).map_err(anyhow::Error::msg)?;
    let id = request.id().map_err(anyhow::Error::msg)?;
    let amount = request
        .price
        .cost(
            request.max_input_tokens as u64,
            request.max_output_tokens as u64,
        )
        .map_err(anyhow::Error::msg)?;
    let mut accounts = request.budget_accounts.clone();
    accounts.sort();
    let mut tx = registry.pool().begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(71715561298333)")
        .execute(&mut *tx)
        .await?;
    let provider = serde_json::to_value(&request.provider)?
        .as_str()
        .unwrap_or("")
        .to_string();
    let periods=sqlx::query("SELECT to_char(clock_timestamp()AT TIME ZONE 'UTC','YYYY-MM-DD') AS day,to_char(clock_timestamp()AT TIME ZONE 'UTC','YYYY-MM') AS month").fetch_one(&mut *tx).await?;
    let mut required = vec![
        format!("model:task:{}", request.task_id),
        "model:seat:alpha_researcher".into(),
        format!("model:campaign:{}", request.campaign_id),
        format!("model:provider:{provider}"),
        format!("model:day:{}", periods.try_get::<String, _>("day")?),
        format!("model:month:{}", periods.try_get::<String, _>("month")?),
    ];
    required.sort();
    if accounts != required {
        bail!("model budget scopes must be server-derived task/seat/campaign/provider/UTC-day/UTC-month")
    }
    let campaign_exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.research_campaigns WHERE id=$1 AND state NOT IN('failed','cancelled'))")
        .bind(&request.campaign_id)
        .fetch_one(&mut *tx)
        .await?;
    if !campaign_exists {
        bail!("model request requires an existing public research campaign")
    }
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.research_model_calls WHERE id=$1)")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
    if exists {
        bail!("logical model request already reserved or attempted; no automatic retry")
    }
    let counts=sqlx::query("SELECT count(*)FILTER(WHERE task_id=$1)AS task,count(*)FILTER(WHERE created_at>=date_trunc('day',clock_timestamp()AT TIME ZONE 'UTC')AT TIME ZONE 'UTC')AS day,count(*)FILTER(WHERE created_at>=date_trunc('month',clock_timestamp()AT TIME ZONE 'UTC')AT TIME ZONE 'UTC')AS month FROM quant.research_model_calls").bind(&request.task_id).fetch_one(&mut *tx).await?;
    if counts.try_get::<i64, _>("task")? >= 16
        || counts.try_get::<i64, _>("day")? >= 64
        || counts.try_get::<i64, _>("month")? >= 1000
    {
        bail!("permanent model-call quota exhausted")
    }
    let mut reservations = Vec::new();
    for account in accounts {
        let reservation = identity("research-model-reservation/1", &(&id, &account))
            .map_err(anyhow::Error::msg)?;
        let n=sqlx::query("UPDATE quant.budget_accounts SET reserved_microusd=reserved_microusd+$2 WHERE id=$1 AND $2<=limit_microusd-spent_microusd-reserved_microusd").bind(&account).bind(amount).execute(&mut *tx).await?.rows_affected();
        if n != 1 {
            bail!("one of six configured provider budget ceilings is absent/exhausted")
        }
        sqlx::query(
            "INSERT INTO quant.budget_reservations(id,budget_id,amount_microusd)VALUES($1,$2,$3)",
        )
        .bind(&reservation)
        .bind(account)
        .bind(amount)
        .execute(&mut *tx)
        .await?;
        reservations.push(reservation);
    }
    sqlx::query("INSERT INTO quant.research_model_calls(id,task_id,definition,reservation_ids,reserved_microusd)VALUES($1,$2,$3,$4,$5)").bind(&id).bind(&request.task_id).bind(serde_json::to_value(request)?).bind(json!(reservations)).bind(amount).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(id)
}
pub async fn settle_model(
    registry: &Registry,
    id: &str,
    response: &Value,
    actual: Option<i64>,
    accepted: bool,
) -> Result<()> {
    let mut tx = registry.pool().begin().await?;
    let row=sqlx::query("SELECT state,reservation_ids,reserved_microusd FROM quant.research_model_calls WHERE id=$1 FOR UPDATE").bind(id).fetch_one(&mut *tx).await?;
    let state: String = row.try_get("state")?;
    if state != "reserved" {
        bail!("model call already settled/unknown; no automatic second settlement")
    }
    let maximum: i64 = row.try_get("reserved_microusd")?;
    if actual.is_some_and(|x| x < 0 || x > maximum) {
        bail!("usage exceeded reserved cost; retain unknown spend")
    }
    let reservations: Vec<String> = serde_json::from_value(row.try_get("reservation_ids")?)?;
    for reservation in reservations {
        if let Some(cost) = actual {
            let account: String = sqlx::query_scalar(
                "SELECT budget_id FROM quant.budget_reservations WHERE id=$1 AND state='active'",
            )
            .bind(&reservation)
            .fetch_one(&mut *tx)
            .await?;
            let n=sqlx::query("UPDATE quant.budget_accounts SET reserved_microusd=reserved_microusd-$2,spent_microusd=spent_microusd+$3 WHERE id=$1 AND reserved_microusd>=$2").bind(account).bind(maximum).bind(cost).execute(&mut *tx).await?.rows_affected();
            if n != 1 {
                bail!("provider budget settlement invariant")
            }
            sqlx::query("UPDATE quant.budget_reservations SET state='settled',actual_microusd=$2 WHERE id=$1 AND state='active'").bind(reservation).bind(cost).execute(&mut *tx).await?;
        } else {
            sqlx::query("UPDATE quant.budget_reservations SET state='unknown'WHERE id=$1 AND state='active'").bind(reservation).execute(&mut *tx).await?;
        }
    }
    sqlx::query("UPDATE quant.research_model_calls SET state=$2,actual_microusd=$3,response=$4,ended_at=clock_timestamp()WHERE id=$1").bind(id).bind(if actual.is_none(){"unknown"}else if accepted{"completed"}else{"rejected"}).bind(actual).bind(response).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
