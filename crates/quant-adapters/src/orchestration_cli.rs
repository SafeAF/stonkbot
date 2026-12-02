use crate::{
    model_adapters,
    service::Service,
    store::{self, now},
};
use anyhow::{bail, Result};
use clap::Subcommand;
use quant_app::orchestration::{self as app, Claim};
use quant_core::{
    identity::{canonical, digest, identity},
    orchestration::{CampaignPlan, ModelRequest, Provider, SchedulePolicy, Seat},
    research::SourceRecord,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Instant,
};
mod research_cycle;

#[derive(Subcommand)]
pub enum Command {
    /// One fixed opportunity template, preregistered DSL variants and finite execution.
    ResearchCycle {
        input: PathBuf,
        #[arg(long, default_value = "research-cycle")]
        worker: String,
        #[arg(long)]
        submit_frozen_request: bool,
        #[arg(long)]
        submission_review: Option<String>,
    },
    WeeklySynthesis {
        #[arg(long)]
        as_of: i64,
    },
    ScheduleTemplate {
        campaign: String,
        #[arg(long)]
        not_before: i64,
        #[arg(long, default_value_t = 120)]
        wall_seconds: u32,
    },
    Mandates,
    Register {
        plan: PathBuf,
    },
    Schedule {
        campaign: String,
        policy: PathBuf,
    },
    /// Register, schedule and execute one finite deterministic campaign.
    Run {
        plan: PathBuf,
        #[arg(long, default_value = "research-local")]
        worker: String,
    },
    /// At most one due claim; no idle loop and no provider calls.
    Step {
        #[arg(long, default_value = "research-scheduler")]
        worker: String,
    },
    Status {
        campaign: Option<String>,
    },
    Cancel {
        campaign: String,
        reason: String,
    },
    /// Optional explicit one-shot adapter. Default providers remain disabled.
    ModelPropose {
        request: PathBuf,
        #[arg(long)]
        enable_provider_call: bool,
    },
    /// Research-side import of a completed grounded proposal; never executes it.
    ImportProposal {
        request: String,
    },
    /// Operator-only one-time ceiling; repeats must match the exact limit.
    ConfigureModelBudget {
        id: String,
        #[arg(long)]
        limit_microusd: i64,
    },
    /// Independent operator review of exact source bytes and retained rights evidence.
    ApproveAiSource {
        source: String,
        #[arg(long)]
        evidence: String,
        #[arg(long)]
        expires_at: i64,
        #[arg(long)]
        review_reference: String,
        #[arg(long, default_value = "/research-state")]
        research_state: PathBuf,
    },
    /// Irreversibly revoke one exact approval; renewal requires a new approval.
    RevokeAiSource {
        approval: String,
        #[arg(long)]
        evidence: String,
        #[arg(long)]
        reason: String,
        #[arg(long, default_value = "/research-state")]
        research_state: PathBuf,
    },
    /// Approve all exact request text/metadata for the currently loaded binary.
    ApproveModelRequest {
        request: PathBuf,
        #[arg(long)]
        evidence: String,
        #[arg(long)]
        expires_at: i64,
        #[arg(long)]
        review_reference: String,
        #[arg(long, default_value = "/research-state")]
        research_state: PathBuf,
    },
    RevokeModelRequest {
        approval: String,
        #[arg(long)]
        evidence: String,
        #[arg(long)]
        reason: String,
        #[arg(long, default_value = "/research-state")]
        research_state: PathBuf,
    },
}
fn parse<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    store::json(&store::read_bounded(path)?)
}
fn store_size(path: &Path) -> Result<u64> {
    fn walk(path: &Path, count: &mut usize) -> Result<u64> {
        *count += 1;
        if *count > 100_000 {
            bail!("store inventory exceeds backpressure scan bound")
        }
        let m = std::fs::symlink_metadata(path)?;
        if m.file_type().is_symlink() {
            bail!("symlink in public research store")
        }
        if m.is_file() {
            return Ok(m.len());
        }
        if !m.is_dir() {
            bail!("unsupported public research store entry")
        }
        let mut size = 0u64;
        for e in std::fs::read_dir(path)? {
            size = size
                .checked_add(walk(&e?.path(), count)?)
                .ok_or_else(|| anyhow::anyhow!("store size overflow"))?
        }
        Ok(size)
    }
    walk(path, &mut 0)
}
async fn citations(s: &Service, plan: &CampaignPlan) -> Result<()> {
    for citation in &plan.citations {
        let source: SourceRecord =
            serde_json::from_value(s.registry.source(&citation.source_id).await?)?;
        source.validate(now()).map_err(anyhow::Error::msg)?;
        if !source.content.contains(&citation.excerpt) {
            bail!("campaign citation does not match captured source")
        }
    }
    for parent in &plan.parents {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.research_campaigns WHERE id=$1)")
                .bind(parent)
                .fetch_one(s.registry.pool())
                .await?;
        if !exists {
            bail!("campaign parent is unavailable")
        }
    }
    Ok(())
}
async fn register(s: &Service, plan: &CampaignPlan) -> Result<app::Registration> {
    plan.validate().map_err(anyhow::Error::msg)?;
    citations(s, plan).await?;
    let (manifest, bars) = s.store.dataset(&plan.dataset)?;
    manifest
        .license
        .validate(now())
        .map_err(anyhow::Error::msg)?;
    // Conservative capacity reservation, independent of observed returns.
    let upper = (bars.len() as u64)
        .checked_mul(65536)
        .and_then(|n| n.checked_add(1_048_576))
        .ok_or_else(|| anyhow::anyhow!("artifact estimate overflow"))?;
    if bars.len() > 4096
        || upper
            .checked_mul(plan.strategies.len() as u64)
            .is_none_or(|n| n > plan.budget.max_artifact_bytes)
    {
        bail!("campaign input exceeds conservative artifact/compute reservation")
    }
    let mut experiments = Vec::new();
    for strategy in &plan.strategies {
        let id = match &plan.action_evidence {
            Some(a) => {
                s.register_action_replay(&plan.dataset, strategy, &plan.execution, a)
                    .await?
            }
            None => s.register(&plan.dataset, strategy, &plan.execution).await?,
        };
        experiments.push(id);
    }
    app::register(&s.registry, plan, &s.build_digest, &experiments).await
}
pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    match command {
        Command::ResearchCycle {
            input,
            worker,
            submit_frozen_request,
            submission_review,
        } => {
            research_cycle::execute(
                s,
                &parse(&input)?,
                &worker,
                submit_frozen_request,
                submission_review.as_deref(),
            )
            .await
        }
        Command::WeeklySynthesis { as_of } => research_cycle::weekly(s, as_of).await,
        Command::ScheduleTemplate {
            campaign,
            not_before,
            wall_seconds,
        } => {
            if !quant_core::identity::valid_digest(&campaign) {
                bail!("invalid campaign identity")
            }
            let policy = research_cycle::schedule_template(not_before, wall_seconds)?;
            Ok(
                json!({"schema":"research-schedule-template/1","campaign":campaign,"policy":policy,"persisted":false,"provider_calls":0,"qualified":false,"live_eligible":false}),
            )
        }
        Command::Mandates => {
            let mandates = [
                Seat::ChiefOfStaff,
                Seat::AlphaResearcher,
                Seat::QuantDeveloper,
                Seat::IndependentValidator,
                Seat::RiskManager,
                Seat::ExecutionTrader,
            ]
            .into_iter()
            .map(quant_core::orchestration::mandate)
            .collect::<Vec<_>>();
            Ok(
                json!({"schema":"research-mandates/1","mandates":mandates,"provider_default":"disabled","qualified":false,"live_eligible":false}),
            )
        }
        Command::Register { plan } => Ok(serde_json::to_value(register(s, &parse(&plan)?).await?)?),
        Command::Schedule { campaign, policy } => {
            app::schedule(&s.registry, &campaign, &parse(&policy)?).await?;
            Ok(json!({"campaign":campaign,"state":"scheduled","finite":true}))
        }
        Command::Status { campaign } => app::status(&s.registry, campaign.as_deref()).await,
        Command::Cancel { campaign, reason } => {
            app::cancel(&s.registry, &campaign, &reason).await?;
            Ok(
                json!({"campaign":campaign,"state":"cancelled","reserved_trial_slots_retained":true}),
            )
        }
        Command::Step { worker } => step(s, &worker).await,
        Command::Run { plan, worker } => {
            let plan: CampaignPlan = parse(&plan)?;
            let registered = register(s, &plan).await?;
            if registered.disposition != "registered" {
                return Ok(
                    json!({"registration":registered,"execution":"not_repeated","status":app::status(&s.registry,Some(&registered.campaign)).await?}),
                );
            }
            let clock = now();
            app::schedule(
                &s.registry,
                &registered.campaign,
                &SchedulePolicy {
                    schema: "research-schedule/1".into(),
                    not_before: clock,
                    deadline: clock + plan.budget.max_wall_seconds as i64,
                    max_attempts: 1,
                    max_pending_jobs: 1000,
                    max_store_bytes: 1_099_511_627_776,
                },
            )
            .await?;
            step(s, &worker).await
        }
        Command::ModelPropose {
            request,
            enable_provider_call,
        } => model(s, &parse(&request)?, enable_provider_call).await,
        Command::ImportProposal { request } => import_proposal(s, &request).await,
        Command::ConfigureModelBudget { id, limit_microusd } => {
            app::configure_model_budget(&s.registry, &id, limit_microusd).await?;
            Ok(
                json!({"budget":id,"limit_microusd":limit_microusd,"configuration":"immutable","provider_call":"not_requested"}),
            )
        }
        Command::ApproveAiSource {
            source,
            evidence,
            expires_at,
            review_reference,
            research_state,
        } => {
            let public = store::Store::open_readonly(&research_state)?;
            public.object(&evidence)?;
            let record: SourceRecord =
                serde_json::from_value(app::ai_source_for_review(&s.registry, &source).await?)?;
            let approval = app::AiSourceApproval {
                schema: "operator-ai-source-approval/1".into(),
                source_id: source,
                source_record_digest: digest(&canonical(&record).map_err(anyhow::Error::msg)?),
                evidence_hash: evidence,
                approved_at: now(),
                expires_at,
                review_reference,
            };
            Ok(
                json!({"authority":app::approve_ai_source(&s.registry, &approval, &record, now()).await?,"evidence_object_verified":true,"provider_calls":0,"qualified":false,"live_eligible":false}),
            )
        }
        Command::RevokeAiSource {
            approval,
            evidence,
            reason,
            research_state,
        } => {
            let public = store::Store::open_readonly(&research_state)?;
            public.object(&evidence)?;
            Ok(
                json!({"authority":app::revoke_ai_source(&s.registry, &approval, &evidence, &reason).await?,"evidence_object_verified":true,"provider_calls":0,"qualified":false,"live_eligible":false}),
            )
        }
        Command::ApproveModelRequest {
            request,
            evidence,
            expires_at,
            review_reference,
            research_state,
        } => {
            let public = store::Store::open_readonly(&research_state)?;
            public.object(&evidence)?;
            let request: ModelRequest = parse(&request)?;
            let approval = app::ModelRequestApproval {
                schema: "operator-model-request-approval/1".into(),
                request_digest: digest(&canonical(&request).map_err(anyhow::Error::msg)?),
                runner_digest: s.build_digest.clone(),
                evidence_hash: evidence,
                approved_at: now(),
                expires_at,
                review_reference,
            };
            Ok(
                json!({"authority":app::approve_model_request(&s.registry,&approval,&request,now()).await?,"evidence_object_verified":true,"provider_calls":0,"qualified":false,"live_eligible":false}),
            )
        }
        Command::RevokeModelRequest {
            approval,
            evidence,
            reason,
            research_state,
        } => {
            let public = store::Store::open_readonly(&research_state)?;
            public.object(&evidence)?;
            Ok(
                json!({"authority":app::revoke_model_request(&s.registry,&approval,&evidence,&reason).await?,"evidence_object_verified":true,"provider_calls":0,"qualified":false,"live_eligible":false}),
            )
        }
    }
}
async fn step(s: &Service, worker: &str) -> Result<Value> {
    let size = store_size(&s.store.root)?;
    let Some(claim) = app::claim(&s.registry, worker, size).await? else {
        let pending: i64 =
            sqlx::query_scalar("SELECT count(*)FROM quant.jobs WHERE state IN('queued','running')")
                .fetch_one(s.registry.pool())
                .await?;
        return Ok(
            json!({"schema":"research-scheduler-step/1","outcome":"idle_or_backpressure","claimed":0,"pending_jobs":pending,"store_bytes":size,"provider_calls":0}),
        );
    };
    complete_claim(s, claim).await
}
async fn complete_claim(s: &Service, claim: Claim) -> Result<Value> {
    let result = run_claim(s, &claim).await;
    let report = match result {
        Ok(v) => v,
        Err(e) => {
            json!({"schema":"research-campaign-report/1","campaign":claim.campaign,"outcome":"infrastructure_failure","negative_findings":[e.to_string()],"qualified":false,"live_eligible":false,"provider_calls":0,"trial_slots_refunded":0})
        }
    };
    let failed = report["outcome"] == "infrastructure_failure";
    let bytes = canonical(&report).map_err(anyhow::Error::msg)?;
    let hash = s.store.publish(&bytes)?;
    let mut accepted = report.clone();
    accepted["report_hash"] = json!(hash);
    app::finish(&s.registry, &claim, &accepted, failed).await?;
    s.store.index("reports", &hash, &bytes)?;
    let finding = json!({"schema":"research-campaign-finding/1","campaign":claim.campaign,"report_hash":hash,"outcome":report["outcome"],"claim":"Finite deterministic research completed or stopped; no alpha, qualification or capital recommendation is implied.","negative_findings":report["negative_findings"],"qualified":false,"live_eligible":false});
    let id = identity("research-campaign-finding/1", &finding).map_err(anyhow::Error::msg)?;
    s.registry.save_finding(&id, None, &finding).await?;
    Ok(accepted)
}
async fn run_claim(s: &Service, c: &Claim) -> Result<Value> {
    if c.definition["build_digest"] != s.build_digest {
        bail!("scheduled campaign build differs from executing binary")
    }
    let plan: CampaignPlan = serde_json::from_value(c.definition["plan"].clone())?;
    plan.validate().map_err(anyhow::Error::msg)?;
    citations(s, &plan).await?;
    app::heartbeat(&s.registry, c).await?;
    let started = Instant::now();
    let mut pending = Vec::new();
    let mut expected = Vec::new();
    for (experiment, strategy) in c.experiments.iter().zip(&plan.strategies) {
        let completed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.attempts WHERE experiment_id=$1 AND state='completed')").bind(experiment).fetch_one(s.registry.pool()).await?;
        if !completed {
            pending.push(strategy.clone());
            expected.push(experiment.clone());
        }
    }
    let queued = if pending.is_empty() {
        Vec::new()
    } else {
        match &plan.action_evidence {
            Some(a) => {
                s.queue_actions(&plan.dataset, &pending, &plan.execution, a)
                    .await?
            }
            None => s.queue(&plan.dataset, &pending, &plan.execution).await?,
        }
    };
    if queued != expected {
        bail!("frozen campaign experiment list changed")
    }
    app::bound_trial_deadline(&s.registry, c, plan.budget.max_wall_seconds).await?;
    let initial_bytes = store_size(&s.store.root)?;
    let mut outcomes = Vec::new();
    let mut negatives = Vec::new();
    for (experiment, strategy) in c.experiments.iter().zip(&plan.strategies) {
        app::heartbeat(&s.registry, c).await?;
        if started.elapsed().as_secs() >= plan.budget.max_wall_seconds as u64 {
            bail!("campaign wall budget exhausted before next trial")
        }
        let previous:Option<Value>=sqlx::query_scalar("SELECT result FROM quant.attempts WHERE experiment_id=$1 AND state='completed'ORDER BY ended_at DESC,id DESC LIMIT 1").bind(experiment).fetch_optional(s.registry.pool()).await?;
        if let Some(receipt) = previous {
            outcomes.push(json!({"experiment":experiment,"outcome":"reused_completed_evidence","result_hash":receipt["result_hash"]}));
            continue;
        }
        let Some(job) = app::claim_trial(&s.registry, c, experiment).await? else {
            let state: Option<String> =
                sqlx::query_scalar("SELECT state FROM quant.jobs WHERE id=$1")
                    .bind(experiment)
                    .fetch_optional(s.registry.pool())
                    .await?;
            if matches!(state.as_deref(), Some("queued" | "running")) {
                bail!("trial remains pending/running under retained ownership; campaign stopped rather than claiming completion")
            }
            negatives.push(format!(
                "Trial {experiment}: no claim available; retained state {}",
                state.as_deref().unwrap_or("absent")
            ));
            outcomes
                .push(json!({"experiment":experiment,"outcome":"not_executed","job_state":state}));
            continue;
        };
        if job.payload["build_digest"] != s.build_digest || job.payload["experiment"] != *experiment
        {
            bail!("trial payload/build changed")
        }
        let owner = Some((job.id.as_str(), c.worker.as_str(), job.fence));
        let result = match &plan.action_evidence {
            Some(a) => {
                s.execute_registered_actions(
                    experiment,
                    &plan.dataset,
                    strategy,
                    &plan.execution,
                    a,
                    owner,
                )
                .await
            }
            None => {
                s.execute_registered(experiment, &plan.dataset, strategy, &plan.execution, owner)
                    .await
            }
        };
        match result {
            Ok(receipt) => {
                if receipt["fills"].as_u64() == Some(0) {
                    negatives.push(format!("Trial {experiment}: no fills; no evidence of an implemented tradable effect."))
                }
                outcomes.push(json!({"experiment":experiment,"outcome":"fresh_exploratory_evidence","result_hash":receipt["result_hash"],"action_result_hash":receipt["action_result_hash"]}));
            }
            Err(e) => {
                negatives.push(format!("Trial {experiment}: {e}"));
                outcomes.push(
                    json!({"experiment":experiment,"outcome":"failed","error":e.to_string()}),
                );
            }
        }
        let bytes = store_size(&s.store.root)?.saturating_sub(initial_bytes);
        if bytes > plan.budget.max_artifact_bytes {
            bail!("campaign artifact byte reservation exceeded; remaining work stopped")
        }
    }
    negatives.push("All observations remain exploratory. Mechanism, net economic effect, independent confirmation and forward execution quality are unestablished.".into());
    Ok(
        json!({"schema":"research-campaign-report/1","campaign":c.campaign,"outcome":"exploratory_complete","dataset":plan.dataset,"action_evidence":plan.action_evidence,"trials":outcomes,"negative_findings":negatives,"question":plan.question,"discriminating_result":plan.discriminating_result,"citations":plan.citations,"elapsed_seconds":started.elapsed().as_secs(),"provider_calls":0,"trial_slots_reserved":plan.strategies.len(),"job_attempt_slots_reserved":plan.strategies.len()*3,"trial_slots_refunded":0,"qualified":false,"live_eligible":false}),
    )
}
async fn model(s: &Service, request: &ModelRequest, enabled: bool) -> Result<Value> {
    use sqlx::Row;
    request.validate(now()).map_err(anyhow::Error::msg)?;
    let actor = sqlx::query("SELECT current_database()AS database,session_user AS principal")
        .fetch_one(s.registry.pool())
        .await?;
    let principal: String = actor.try_get("principal")?;
    if principal != "kerrco_model"
        && !(actor.try_get::<String, _>("database")? == "kerrco_quant_test"
            && principal == "kerrco_admin")
    {
        bail!("model proposals require the separate model process principal")
    }
    let mut source_fence = app::ModelSourceFence::acquire(&s.registry).await?;
    source_fence
        .authorize_request(
            request,
            &s.build_digest,
            now() + i64::from(request.timeout_seconds) + 1,
        )
        .await?;
    let mut sources = BTreeMap::new();
    for id in &request.source_ids {
        let record = source_fence
            .source(id, now() + i64::from(request.timeout_seconds) + 1)
            .await?;
        sources.insert(id.clone(), serde_json::from_value(record)?);
    }
    let prepared = model_adapters::prepare(request, sources, now())?;
    let prompt_digest = digest(&canonical(&prepared.body).map_err(anyhow::Error::msg)?);
    let mandate_digest = identity(
        "research-mandate/1",
        &quant_core::orchestration::mandate(Seat::AlphaResearcher),
    )
    .map_err(anyhow::Error::msg)?;
    if request.provider != Provider::Fixture {
        let p = serde_json::to_value(&request.provider)?
            .as_str()
            .unwrap_or("")
            .to_string();
        if !enabled
            || std::env::var("KERRCO_ENABLE_MODEL_PROVIDER")
                .ok()
                .as_deref()
                != Some(&p)
        {
            bail!("model provider disabled; no reservation or network call made")
        }
    }
    let id = app::reserve_model(&s.registry, request, now()).await?;
    // One monotonic deadline covers final source checks AND transport. Ceil UTC
    // accounts for fractional seconds without renewing each source's timeout.
    let deadline = tokio::time::Instant::now()
        + std::time::Duration::from_secs(u64::from(request.timeout_seconds));
    let horizon = now() + i64::from(request.timeout_seconds) + 1;
    let mut transport_started = false;
    let call = tokio::time::timeout_at(deadline, async {
        source_fence
            .authorize_request(request, &s.build_digest, horizon)
            .await?;
        for source in &request.source_ids {
            source_fence.source(source, horizon).await?;
        }
        transport_started = true;
        model_adapters::send(request, &prepared, enabled).await
    })
    .await;
    if !transport_started {
        let receipt = json!({"schema":"research-model-receipt/1","request":id,"build_digest":s.build_digest,"prompt_digest":prompt_digest,"mandate_digest":mandate_digest,"outcome":"source_permission_expired_no_transport","billing":"no_transport_attempted","provider_calls":0,"qualified":false,"live_eligible":false});
        app::settle_model(&s.registry, &id, &receipt, Some(0), false).await?;
        return Ok(receipt);
    }
    let raw_bytes = match call
        .unwrap_or_else(|_| Err(anyhow::anyhow!("bounded model disclosure deadline elapsed")))
    {
        Ok(raw) => raw,
        Err(error) => {
            let receipt = json!({"schema":"research-model-receipt/1","request":id,"build_digest":s.build_digest,"prompt_digest":prompt_digest,"mandate_digest":mandate_digest,"outcome":"transport_unknown","error":error.to_string(),"billing":"unknown_full_reservation_retained","qualified":false,"live_eligible":false});
            app::settle_model(&s.registry, &id, &receipt, None, false).await?;
            return Ok(receipt);
        }
    };
    if raw_bytes.len() > request.max_response_bytes as usize {
        let receipt = json!({"schema":"research-model-receipt/1","request":id,"outcome":"response_size_rejected","billing":"unreconciled","qualified":false,"live_eligible":false});
        app::settle_model(
            &s.registry,
            &id,
            &receipt,
            if request.provider == Provider::Fixture {
                Some(0)
            } else {
                None
            },
            false,
        )
        .await?;
        return Ok(receipt);
    }
    let raw_hash = s.store.publish(&raw_bytes)?;
    let raw: Value = match store::json(&raw_bytes) {
        Ok(value) => value,
        Err(_) => {
            let receipt = json!({"schema":"research-model-receipt/1","request":id,"outcome":"malformed_response_rejected","raw_response_hash":raw_hash,"raw_response_bytes":raw_bytes.len(),"billing":"unknown_full_reservation_retained","qualified":false,"live_eligible":false});
            app::settle_model(&s.registry, &id, &receipt, None, false).await?;
            return Ok(receipt);
        }
    };
    let extracted = model_adapters::extract(request, &raw);
    let (proposal, usage, cost, error) = match extracted {
        Ok((value, input, output)) => {
            let bounded = input <= request.max_input_tokens as u64
                && output <= request.max_output_tokens as u64;
            let cost = if bounded {
                Some(
                    request
                        .price
                        .cost(input, output)
                        .map_err(anyhow::Error::msg)?,
                )
            } else {
                None
            };
            match model_adapters::validate_proposal(&value, &prepared.sources) {
                Ok(proposal) => (
                    Some(proposal),
                    json!({"input_tokens":input,"output_tokens":output}),
                    cost,
                    None,
                ),
                Err(e) => (
                    None,
                    json!({"input_tokens":input,"output_tokens":output}),
                    cost,
                    Some(e.to_string()),
                ),
            }
        }
        Err(e) => (None, Value::Null, None, Some(e.to_string())),
    };
    let proposal_id = proposal
        .as_ref()
        .map(|p| identity("hypothesis/1", &p.hypothesis))
        .transpose()
        .map_err(anyhow::Error::msg)?;
    let proposal_hash = proposal
        .as_ref()
        .map(|p| {
            canonical(p)
                .map_err(anyhow::Error::msg)
                .and_then(|bytes| s.store.publish(&bytes))
        })
        .transpose()?;
    let receipt = json!({"schema":"research-model-receipt/1","request":id,"build_digest":s.build_digest,"prompt_digest":prompt_digest,"mandate_digest":mandate_digest,"provider":request.provider,"requested_model":request.model,"resolved_model":raw["model"],"raw_response_hash":raw_hash,"raw_response_bytes":raw_bytes.len(),"raw_response_digest":digest(&raw_bytes),"proposal":proposal_id,"proposal_hash":proposal_hash,"proposal_record":proposal,"outcome":if proposal.is_some(){"unapproved_proposal"}else{"rejected"},"usage":usage,"estimated_cost_microusd":cost,"billed_cost":"unreconciled","error":error,"quality_measured":false,"qualified":false,"live_eligible":false});
    app::settle_model(&s.registry, &id, &receipt, cost, proposal.is_some()).await?;
    Ok(receipt)
}
async fn import_proposal(s: &Service, request: &str) -> Result<Value> {
    if !quant_core::identity::valid_digest(request) {
        bail!("invalid model request identity")
    }
    let principal: String = sqlx::query_scalar("SELECT session_user::text")
        .fetch_one(s.registry.pool())
        .await?;
    if principal == "kerrco_model" {
        bail!("model process cannot import its own proposal into the research catalog")
    }
    let receipt: Value = sqlx::query_scalar(
        "SELECT response FROM quant.research_model_calls WHERE id=$1 AND state='completed'",
    )
    .bind(request)
    .fetch_one(s.registry.pool())
    .await?;
    let proposal: quant_core::orchestration::ModelProposal =
        serde_json::from_value(receipt["proposal_record"].clone())?;
    proposal.validate().map_err(anyhow::Error::msg)?;
    if receipt["proposal_hash"] != digest(&canonical(&proposal).map_err(anyhow::Error::msg)?)
        || receipt["proposal"]
            != identity("hypothesis/1", &proposal.hypothesis).map_err(anyhow::Error::msg)?
    {
        bail!("stored proposal content identity mismatch")
    }
    let mut sources = BTreeMap::new();
    for citation in &proposal.hypothesis.citations {
        let source: SourceRecord =
            serde_json::from_value(s.registry.source(&citation.source_id).await?)?;
        source.validate(now()).map_err(anyhow::Error::msg)?;
        if !source.license.ai_use_permitted {
            bail!("proposal source no longer has declared AI permission")
        }
        sources.insert(citation.source_id.clone(), source);
    }
    model_adapters::validate_proposal(&serde_json::to_value(&proposal)?, &sources)?;
    let h = &proposal.hypothesis;
    let hypothesis = identity("hypothesis/1", h).map_err(anyhow::Error::msg)?;
    let mechanism = h.normalized_mechanism();
    let related:Vec<String>=sqlx::query_scalar("SELECT id FROM quant.hypotheses WHERE evidence->>'normalized_mechanism'=$1 ORDER BY id LIMIT 100").bind(&mechanism).fetch_all(s.registry.pool()).await?;
    let previous: Option<Value> =
        sqlx::query_scalar("SELECT evidence FROM quant.hypotheses WHERE id=$1")
            .bind(&hypothesis)
            .fetch_optional(s.registry.pool())
            .await?;
    let reused = previous.is_some();
    if let Some(previous) = previous {
        if previous["hypothesis"] != serde_json::to_value(h)? {
            bail!("hypothesis identity collision")
        }
    } else {
        s.registry.save_hypothesis(&hypothesis,&h.mechanism,&json!({"hypothesis":h,"normalized_mechanism":mechanism,"evidence_claim":"model_authored_unverified","live_eligible":false})).await?;
    }
    let finding = json!({"schema":"model-proposal-import-finding/1","request":request,"hypothesis":hypothesis,"proposal_hash":receipt["proposal_hash"],"qualified":false,"live_eligible":false});
    let finding_id =
        identity("model-proposal-import-finding/1", &finding).map_err(anyhow::Error::msg)?;
    s.registry.save_finding(&finding_id, None, &finding).await?;
    let imported = json!({"hypothesis":hypothesis,"exact_mechanism_matches":related,"reused":reused,"evidence_claim":"model_authored_unverified"});
    Ok(
        json!({"schema":"model-proposal-import/1","request":request,"proposal_hash":receipt["proposal_hash"],"imported":imported,"execution":"not_requested","qualified":false,"live_eligible":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn store_scan_denies_symlinks() {
        let p = std::env::temp_dir().join(format!("quant-scan-{}", store::unique()));
        std::fs::create_dir(&p).unwrap();
        std::fs::write(p.join("a"), b"abc").unwrap();
        assert_eq!(store_size(&p).unwrap(), 3);
        std::os::unix::fs::symlink("/etc/passwd", p.join("outside")).unwrap();
        assert!(store_size(&p).is_err());
        std::fs::remove_dir_all(p).unwrap();
    }
    #[tokio::test]
    #[ignore = "requires dedicated kerrco_quant_test PostgreSQL"]
    async fn postgres_campaign_executes_frozen_trials_deduplicates_and_fences_cancel() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").expect("dedicated test URL");
        let registry = quant_app::registry::Registry::connect(&url).await.unwrap();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(registry.pool())
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        let root = std::env::temp_dir().join(format!("quant-orchestration-{}", store::unique()));
        let s = Service::new(crate::store::Store::open(&root).unwrap(), &url)
            .await
            .unwrap();
        let mut data: Value = serde_json::from_slice(include_bytes!(
            "../../../tests/fixtures/reference-dataset.json"
        ))
        .unwrap();
        data["license"]["reference"] = json!(format!("orchestration-fixture-{}", store::unique()));
        let dataset = s.import(&canonical(&data).unwrap()).await.unwrap();
        let strategy =
            serde_json::from_slice(include_bytes!("../../../tests/fixtures/trend.json")).unwrap();
        let plan = CampaignPlan {
            schema: "research-campaign-plan/1".into(),
            question: "Does the bounded reference specification execute reproducibly?".into(),
            mechanism: "Synthetic engineering fixture only; no economic claim.".into(),
            discriminating_result: "All frozen trials have durable receipts or retained failures."
                .into(),
            failure_conditions: vec!["Interpreter or provenance disagreement.".into()],
            dataset,
            action_evidence: None,
            strategies: vec![strategy],
            execution: quant_core::simulation::ExecutionConfig::default(),
            citations: vec![],
            parents: vec![],
            budget: quant_core::orchestration::ResearchBudget {
                max_trials: 1,
                max_job_attempts: 3,
                max_wall_seconds: 60,
                max_artifact_bytes: 268_435_456,
            },
            stop_rule: "all_registered_trials_terminal_or_budget_or_deadline".into(),
            mode: "deterministic_only".into(),
        };
        let first = register(&s, &plan).await.unwrap();
        assert_eq!(first.disposition, "registered");
        let mut renamed = plan.clone();
        renamed.question = "A renamed identical proposal".into();
        renamed.strategies[0].name = "Renamed identical strategy".into();
        let duplicate = register(&s, &renamed).await.unwrap();
        assert_eq!(duplicate.disposition, "structural_duplicate_rejected");
        assert_eq!(first.campaign, duplicate.campaign);
        let t = now();
        let policy = SchedulePolicy {
            schema: "research-schedule/1".into(),
            not_before: t - 1,
            deadline: t + 60,
            max_attempts: 1,
            max_pending_jobs: 1000,
            max_store_bytes: 1_099_511_627_776,
        };
        app::schedule(&s.registry, &first.campaign, &policy)
            .await
            .unwrap();
        let report = step(&s, "orchestration-test").await.unwrap();
        assert_eq!(report["campaign"], first.campaign);
        assert_eq!(report["outcome"], "exploratory_complete");
        assert_eq!(report["trials"][0]["outcome"], "fresh_exploratory_evidence");
        assert_eq!(report["qualified"], false);
        assert_eq!(report["provider_calls"], 0);
        let queued_again = s
            .queue(&plan.dataset, &plan.strategies, &plan.execution)
            .await
            .unwrap();
        assert_eq!(queued_again.len(), 1);
        assert_eq!(report["trials"][0]["experiment"], queued_again[0]);
        let repeat = register(&s, &plan).await.unwrap();
        assert_eq!(repeat.disposition, "already_registered");
        let slots: i32 = sqlx::query_scalar(
            "SELECT trial_slots_reserved FROM quant.research_campaigns WHERE id=$1",
        )
        .bind(&first.campaign)
        .fetch_one(s.registry.pool())
        .await
        .unwrap();
        assert_eq!(slots, 1);
        assert!(sqlx::query(
            "UPDATE quant.research_campaigns SET trial_slots_reserved=2 WHERE id=$1"
        )
        .bind(&first.campaign)
        .execute(s.registry.pool())
        .await
        .is_err());
        let mut mixed = plan.clone();
        let mut extra = mixed.strategies[0].clone();
        extra.on_true_bps = 250;
        extra.name = "New variant beside reused evidence".into();
        mixed.strategies.push(extra);
        mixed.budget.max_trials = 2;
        mixed.budget.max_job_attempts = 6;
        let mixed_registration = register(&s, &mixed).await.unwrap();
        app::schedule(&s.registry, &mixed_registration.campaign, &policy)
            .await
            .unwrap();
        let mixed_report = step(&s, "reuse-test").await.unwrap();
        assert_eq!(
            mixed_report["trials"][0]["outcome"],
            "reused_completed_evidence"
        );
        assert_eq!(
            mixed_report["trials"][1]["outcome"],
            "fresh_exploratory_evidence"
        );
        let mut cancelled = plan.clone();
        cancelled.strategies[0].on_true_bps = 500;
        cancelled.strategies[0].name = "Cancellation fixture".into();
        let second = register(&s, &cancelled).await.unwrap();
        app::schedule(&s.registry, &second.campaign, &policy)
            .await
            .unwrap();
        let c = app::claim(&s.registry, "cancel-test", 0)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(c.campaign, second.campaign);
        let jobs = s
            .queue(
                &cancelled.dataset,
                &cancelled.strategies,
                &cancelled.execution,
            )
            .await
            .unwrap();
        let job = app::claim_trial(&s.registry, &c, &jobs[0])
            .await
            .unwrap()
            .unwrap();
        app::cancel(&s.registry, &second.campaign, "test cancellation")
            .await
            .unwrap();
        assert!(s
            .registry
            .start_job_attempt("cancelled-attempt", &job.id, &c.worker, job.fence)
            .await
            .is_err());
        assert!(app::heartbeat(&s.registry, &c).await.is_err());
        assert!(app::finish(
            &s.registry,
            &c,
            &json!({"qualified":false,"live_eligible":false}),
            false
        )
        .await
        .is_err());
        let state: String = sqlx::query_scalar("SELECT state FROM quant.jobs WHERE id=$1")
            .bind(&job.id)
            .fetch_one(s.registry.pool())
            .await
            .unwrap();
        assert_eq!(state, "cancelled");
        assert!(sqlx::query(
            "UPDATE quant.research_schedules SET max_attempts=2 WHERE campaign_id=$1"
        )
        .bind(&second.campaign)
        .execute(s.registry.pool())
        .await
        .is_err());
        // This reserves money in test PostgreSQL only. No provider or key is used.
        let task = identity("test-model-task/1", &store::unique()).unwrap();
        let date = chrono::DateTime::from_timestamp(now(), 0).unwrap();
        let accounts = vec![
            format!("model:task:{task}"),
            "model:seat:alpha_researcher".into(),
            format!("model:campaign:{}", first.campaign),
            "model:provider:openai".into(),
            format!("model:day:{}", date.format("%Y-%m-%d")),
            format!("model:month:{}", date.format("%Y-%m")),
        ];
        let configured = format!("model:test-config:{}", store::unique());
        app::configure_model_budget(&s.registry, &configured, 0)
            .await
            .unwrap();
        app::configure_model_budget(&s.registry, &configured, 0)
            .await
            .unwrap();
        assert!(app::configure_model_budget(&s.registry, &configured, 1)
            .await
            .is_err());
        for a in &accounts {
            s.registry.configure_budget(a, 1_000_000).await.unwrap();
        }
        let request = ModelRequest {
            schema: "research-model-request/1".into(),
            task_id: task,
            campaign_id: first.campaign,
            seat: Seat::AlphaResearcher,
            provider: Provider::Openai,
            model: "explicit-test-snapshot".into(),
            local_only_attested: false,
            question: "Bounded test only".into(),
            source_ids: vec!["a".repeat(64)],
            budget_accounts: accounts.clone(),
            max_input_tokens: 4096,
            max_output_tokens: 512,
            timeout_seconds: 1,
            max_response_bytes: 1024,
            price: quant_core::orchestration::PriceSchedule {
                schema: "model-price-schedule/1".into(),
                provider: Provider::Openai,
                model: "explicit-test-snapshot".into(),
                reference: "synthetic price; no real provider use".into(),
                valid_until: now() + 60,
                input_nanousd_per_token: 1000,
                output_nanousd_per_token: 1000,
            },
        };
        let call = app::reserve_model(&s.registry, &request, now())
            .await
            .unwrap();
        app::settle_model(
            &s.registry,
            &call,
            &json!({"outcome":"synthetic timeout"}),
            None,
            false,
        )
        .await
        .unwrap();
        assert!(app::reserve_model(&s.registry, &request, now())
            .await
            .is_err());
        let retained: i64 =
            sqlx::query_scalar("SELECT reserved_microusd FROM quant.budget_accounts WHERE id=$1")
                .bind(&accounts[0])
                .fetch_one(s.registry.pool())
                .await
                .unwrap();
        assert_eq!(retained, 4608);
        assert!(
            app::settle_model(&s.registry, &call, &json!({}), Some(0), false)
                .await
                .is_err()
        );
        let source:SourceRecord=serde_json::from_value(json!({"schema":"research-source/1","title":"Orchestration source fixture","uri":"fixture:orchestration","content":"This synthetic engineering source supplies no evidence of a financial effect.","license":{"source":"synthetic fixture","reference":store::unique(),"permitted_use":"synthetic test only","storage_permitted":true,"research_permitted":true,"ai_use_permitted":true,"redistribution_permitted":false,"expires_at":now()+600}})).unwrap();
        let source_id = s.register_source(&source).await.unwrap();
        let approval = app::AiSourceApproval {
            schema: "operator-ai-source-approval/1".into(),
            source_id: source_id.clone(),
            source_record_digest: digest(&canonical(&source).unwrap()),
            evidence_hash: s
                .store
                .publish(b"synthetic operator rights fixture only")
                .unwrap(),
            approved_at: now(),
            expires_at: now() + 300,
            review_reference: "Synthetic dedicated-test approval; no actual provider use".into(),
        };
        app::approve_ai_source(&s.registry, &approval, &source, now())
            .await
            .unwrap();
        let mut fixture = request.clone();
        fixture.task_id = identity("test-fixture-task/1", &store::unique()).unwrap();
        fixture.provider = Provider::Fixture;
        fixture.model = "deterministic-fixture/1".into();
        fixture.source_ids = vec![source_id];
        fixture.max_input_tokens = 32768;
        fixture.max_output_tokens = 4096;
        fixture.max_response_bytes = 65536;
        fixture.price.provider = Provider::Fixture;
        fixture.price.model = fixture.model.clone();
        fixture.price.input_nanousd_per_token = 0;
        fixture.price.output_nanousd_per_token = 0;
        fixture.budget_accounts[0] = format!("model:task:{}", fixture.task_id);
        fixture.budget_accounts[3] = "model:provider:fixture".into();
        for a in &fixture.budget_accounts {
            s.registry.configure_budget(a, 1_000_000).await.unwrap();
        }
        assert!(
            model(&s, &fixture, false).await.is_err(),
            "source approval cannot approve arbitrary question/model metadata"
        );
        let request_approval = app::ModelRequestApproval {
            schema: "operator-model-request-approval/1".into(),
            request_digest: digest(&canonical(&fixture).unwrap()),
            runner_digest: s.build_digest.clone(),
            evidence_hash: approval.evidence_hash.clone(),
            approved_at: now(),
            expires_at: now() + 30,
            review_reference: "Synthetic exact fixture request approval; no native model calls"
                .into(),
        };
        let approved_request =
            app::approve_model_request(&s.registry, &request_approval, &fixture, now())
                .await
                .unwrap();
        let research =
            quant_app::registry::Registry::connect(&url.replace("kerrco_admin", "kerrco_research"))
                .await
                .unwrap();
        assert!(
            app::approve_model_request(&research, &request_approval, &fixture, now())
                .await
                .is_err()
        );
        let mut envelope = app::ModelSourceFence::acquire(&s.registry).await.unwrap();
        assert!(
            envelope
                .authorize_request(&fixture, &"f".repeat(64), now() + 2)
                .await
                .is_err(),
            "approval binds exact loaded executable"
        );
        drop(envelope);
        let mut forged = fixture.clone();
        forged.question.push_str(" unapproved appended text");
        assert!(model(&s, &forged, false).await.is_err());
        forged = fixture.clone();
        forged.model = "other-model".into();
        forged.price.model = forged.model.clone();
        assert!(model(&s, &forged, false).await.is_err());
        forged = fixture.clone();
        forged.source_ids = vec!["d".repeat(64)];
        assert!(model(&s, &forged, false).await.is_err());
        let mut expired = fixture.clone();
        expired.question.push_str(" expired fixture");
        let expired_id = identity("expired-request-approval-fixture/1", &store::unique()).unwrap();
        sqlx::query("INSERT INTO quant.model_request_approvals(id,request_digest,definition,runner_digest,evidence_hash,approved_at,expires_at,review_reference)VALUES($1,$2,$3,$4,$5,$6,$7,'dedicated test expired approval fixture')")
            .bind(expired_id).bind(digest(&canonical(&expired).unwrap())).bind(serde_json::to_value(&expired).unwrap()).bind(&s.build_digest)
            .bind(&approval.evidence_hash).bind(now()-10).bind(now()-1).execute(s.registry.pool()).await.unwrap();
        assert!(model(&s, &expired, false).await.is_err());
        let receipt = model(&s, &fixture, false).await.unwrap();
        assert_eq!(receipt["outcome"], "unapproved_proposal");
        let hypothesis = receipt["proposal"].as_str().unwrap();
        let persisted: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.hypotheses WHERE id=$1)")
                .bind(hypothesis)
                .fetch_one(s.registry.pool())
                .await
                .unwrap();
        assert!(!persisted);
        let imported = import_proposal(&s, receipt["request"].as_str().unwrap())
            .await
            .unwrap();
        assert_eq!(imported["qualified"], false);
        assert_eq!(
            imported["imported"]["evidence_claim"],
            "model_authored_unverified"
        );
        let again = import_proposal(&s, receipt["request"].as_str().unwrap())
            .await
            .unwrap();
        assert_eq!(again["imported"]["reused"], true);
        let approval_id = approved_request["approval_id"].as_str().unwrap();
        app::revoke_model_request(
            &s.registry,
            approval_id,
            &approval.evidence_hash,
            "synthetic withdrawal",
        )
        .await
        .unwrap();
        assert!(
            model(&s, &fixture, false).await.is_err(),
            "revoked exact request cannot be reused"
        );
        assert!(
            sqlx::query("DELETE FROM quant.model_request_revocations WHERE approval_id=$1")
                .bind(approval_id)
                .execute(s.registry.pool())
                .await
                .is_err()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    #[ignore = "requires dedicated kerrco_quant_test PostgreSQL with migrations0023/0025 and roles"]
    async fn postgres_ai_sources_require_operator_evidence_and_irreversible_current_approval() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
        let root = std::env::temp_dir().join(format!("quant-ai-source-{}", store::unique()));
        let s = Service::new(store::Store::open(&root).unwrap(), &url)
            .await
            .unwrap();
        let database: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(s.registry.pool())
            .await
            .unwrap();
        assert_eq!(database, "kerrco_quant_test");
        s.registry.migrate().await.unwrap();
        let source: SourceRecord = serde_json::from_value(json!({
            "schema":"research-source/1","title":"Synthetic AI rights boundary", "uri":"fixture:ai-rights",
            "content":"Synthetic test source, no market prices or external information.",
            "license":{"source":"synthetic", "reference":store::unique(),"permitted_use":"test only",
                "storage_permitted":true,"research_permitted":true,"ai_use_permitted":true,
                "redistribution_permitted":false,"expires_at":now()+600}
        })).unwrap();
        let id = s.register_source(&source).await.unwrap();
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM quant_public.ai_sources WHERE id=$1")
                .bind(&id)
                .fetch_one(s.registry.pool())
                .await
                .unwrap();
        assert_eq!(
            count, 0,
            "research AI=true declaration cannot self-approve disclosure"
        );
        let evidence = s
            .store
            .publish(b"Synthetic retained operator-review evidence; not real provider rights")
            .unwrap();
        let approved = execute(
            Command::ApproveAiSource {
                source: id.clone(),
                evidence: "a".repeat(64),
                expires_at: now() + 30,
                review_reference: "synthetic".into(),
                research_state: root.clone(),
            },
            &s,
        )
        .await;
        assert!(
            approved.is_err(),
            "missing actual evidence bytes cannot approve a source"
        );
        let approved = execute(
            Command::ApproveAiSource {
                source: id.clone(),
                evidence: evidence.clone(),
                expires_at: now() + 30,
                review_reference: "synthetic independent rights boundary".into(),
                research_state: root.clone(),
            },
            &s,
        )
        .await
        .unwrap();
        let approval = approved["authority"]["approval_id"]
            .as_str()
            .unwrap()
            .to_string();
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM quant_public.ai_sources WHERE id=$1")
                .bind(&id)
                .fetch_one(s.registry.pool())
                .await
                .unwrap();
        assert_eq!(count, 1);
        assert!(sqlx::query(
            "UPDATE quant.ai_source_approvals SET expires_at=expires_at+1 WHERE id=$1"
        )
        .bind(&approval)
        .execute(s.registry.pool())
        .await
        .is_err());
        let research =
            quant_app::registry::Registry::connect(&url.replace("kerrco_admin", "kerrco_research"))
                .await
                .unwrap();
        assert!(app::ai_source_for_review(&research, &id).await.is_err());
        assert!(
            app::revoke_ai_source(&research, &approval, &evidence, "self-revoke")
                .await
                .is_err()
        );
        let mut fence = app::ModelSourceFence::acquire(&s.registry).await.unwrap();
        assert!(
            fence.source(&id, now() + 60).await.is_err(),
            "approval must cover the entire request timeout"
        );
        assert!(fence.source(&id, now() + 10).await.is_ok());
        let registry = s.registry.clone();
        let revoked_approval = approval.clone();
        let revoked_evidence = evidence.clone();
        let mut revoke = tokio::spawn(async move {
            app::revoke_ai_source(
                &registry,
                &revoked_approval,
                &revoked_evidence,
                "synthetic permanent withdrawal",
            )
            .await
        });
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), &mut revoke)
                .await
                .is_err(),
            "revocation cannot acknowledge across an admitted disclosure fence"
        );
        drop(fence);
        tokio::time::timeout(std::time::Duration::from_secs(5), &mut revoke)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM quant_public.ai_sources WHERE id=$1")
                .bind(&id)
                .fetch_one(s.registry.pool())
                .await
                .unwrap();
        assert_eq!(count, 0);
        assert!(
            sqlx::query("DELETE FROM quant.ai_source_revocations WHERE approval_id=$1")
                .bind(&approval)
                .execute(s.registry.pool())
                .await
                .is_err()
        );
        let mut denied = app::ModelSourceFence::acquire(&s.registry).await.unwrap();
        assert!(denied.source(&id, now() + 1).await.is_err());
        drop(denied);
        let proposed = app::AiSourceApproval {
            schema: "operator-ai-source-approval/1".into(),
            source_id: id.clone(),
            source_record_digest: digest(&canonical(&source).unwrap()),
            evidence_hash: evidence.clone(),
            approved_at: now(),
            expires_at: now() + 601,
            review_reference: "synthetic beyond license".into(),
        };
        assert!(
            app::approve_ai_source(&s.registry, &proposed, &source, now())
                .await
                .is_err()
        );
        let mut renewal = proposed;
        renewal.expires_at = now() + 90;
        let renewed = app::approve_ai_source(&s.registry, &renewal, &source, now())
            .await
            .unwrap();
        assert_ne!(renewed["approval_id"], approval);
        let revoked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM quant.ai_source_revocations WHERE approval_id=$1)",
        )
        .bind(approval)
        .fetch_one(s.registry.pool())
        .await
        .unwrap();
        assert!(revoked, "new approval does not erase historical withdrawal");
        std::fs::remove_dir_all(root).unwrap();
    }
}
