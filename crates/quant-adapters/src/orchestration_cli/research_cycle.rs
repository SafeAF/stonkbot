//! One finite deterministic opportunity template. Never an adaptive oracle.
use super::{app, now, Service};
use anyhow::{bail, Context, Result};
use quant_core::{
    catalog::InstrumentKind,
    confirmation::{FrozenCandidate, FrozenConfirmation},
    identity::{canonical, identity, valid_digest},
    orchestration::{CampaignPlan, ResearchBudget, SchedulePolicy},
    research::{Citation, Hypothesis},
    simulation::ExecutionConfig,
    strategy::{Condition, Expr, Strategy, Unit},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CycleInput {
    pub schema: String,
    pub template: String,
    pub title: String,
    pub mechanism: String,
    pub failure_conditions: Vec<String>,
    pub dataset: String,
    pub action_evidence: Option<String>,
    pub catalog: String,
    pub windows: Vec<usize>,
    pub exposure_bps: u32,
    pub execution: ExecutionConfig,
    pub citations: Vec<Citation>,
    pub hypothesis_parents: Vec<String>,
    pub campaign_parents: Vec<String>,
    pub budget: ResearchBudget,
    /// Optional independently frozen metadata only; never a private partition.
    pub validation: Option<FrozenConfirmation>,
}
impl CycleInput {
    fn validate(&self) -> Result<()> {
        if self.schema != "deterministic-research-cycle/1"
            || self.template != "lagged-trend/1"
            || self.title.trim().is_empty()
            || self.title.len() > 256
            || self.mechanism.trim().is_empty()
            || self.mechanism.len() > 8192
            || !valid_digest(&self.dataset)
            || !valid_digest(&self.catalog)
            || self
                .action_evidence
                .as_ref()
                .is_some_and(|id| !valid_digest(id))
            || self.windows.is_empty()
            || self.windows.len() > 7
            || self.windows.iter().any(|n| !(2..=252).contains(n))
            || self.windows.windows(2).any(|w| w[0] >= w[1])
            || !(1..=10000).contains(&self.exposure_bps)
            || self.budget.max_wall_seconds > 120
            || self.budget.max_trials as usize != self.windows.len() + 1
            || self.citations.len() > 16
            || self.failure_conditions.is_empty()
            || self.failure_conditions.len() > 16
            || self
                .failure_conditions
                .iter()
                .any(|s| s.trim().is_empty() || s.len() > 2048)
            || self.citations.iter().any(|c| {
                !valid_digest(&c.source_id)
                    || c.excerpt.trim().is_empty()
                    || c.interpretation.trim().is_empty()
                    || c.excerpt.len() > 8192
                    || c.interpretation.len() > 4096
            })
            || self.hypothesis_parents.len() > 16
            || self.campaign_parents.len() > 16
            || self
                .hypothesis_parents
                .iter()
                .chain(&self.campaign_parents)
                .any(|id| !valid_digest(id))
        {
            bail!("invalid bounded lagged-trend opportunity cycle")
        }
        self.budget
            .validate(self.windows.len() + 1)
            .map_err(anyhow::Error::msg)?;
        Ok(())
    }
    fn cycle_id(&self, build: &str) -> Result<String> {
        let mut discovery = serde_json::to_value(self)?;
        discovery.as_object_mut().unwrap().remove("validation");
        identity("deterministic-research-cycle/1", &(discovery, build)).map_err(anyhow::Error::msg)
    }
}

pub fn schedule_template(not_before: i64, wall_seconds: u32) -> Result<SchedulePolicy> {
    if not_before < 0 || !(1..=120).contains(&wall_seconds) {
        bail!("invalid finite schedule template window")
    }
    let policy = SchedulePolicy {
        schema: "research-schedule/1".into(),
        not_before,
        deadline: not_before
            .checked_add(i64::from(wall_seconds))
            .context("schedule deadline overflow")?,
        max_attempts: 1,
        max_pending_jobs: 1000,
        max_store_bytes: 1_099_511_627_776,
    };
    policy.validate().map_err(anyhow::Error::msg)?;
    Ok(policy)
}

fn strategies(
    input: &CycleInput,
    universe: Vec<String>,
    frequency: quant_core::data::Frequency,
) -> Result<Vec<Strategy>> {
    let signal_symbol = universe.first().context("empty opportunity universe")?;
    let mut variants = vec![Strategy {
        schema: "strategy/1".into(),
        name: format!("{} baseline", input.title),
        frequency,
        universe: universe.clone(),
        signal: Condition::Gt {
            left: Expr::Constant {
                value: "1".into(),
                unit: Unit::Ratio,
            },
            right: Expr::Constant {
                value: "0".into(),
                unit: Unit::Ratio,
            },
        },
        on_true_bps: input.exposure_bps,
        on_false_bps: 0,
        max_holding_bars: None,
    }];
    for window in &input.windows {
        variants.push(Strategy {
            schema: "strategy/1".into(),
            name: format!("{} window {}", input.title, window),
            frequency,
            universe: universe.clone(),
            signal: Condition::Gt {
                left: Expr::Close {
                    symbol: signal_symbol.clone(),
                    lag: 0,
                },
                right: Expr::Sma {
                    symbol: signal_symbol.clone(),
                    window: *window,
                },
            },
            on_true_bps: input.exposure_bps,
            on_false_bps: 0,
            max_holding_bars: None,
        });
    }
    for s in &variants {
        s.validate().map_err(anyhow::Error::msg)?;
    }
    Ok(variants)
}

fn frozen_candidates(
    strategies: &[Strategy],
    execution: &ExecutionConfig,
) -> Result<Vec<FrozenCandidate>> {
    let execution_id = identity("execution/1", execution).map_err(anyhow::Error::msg)?;
    let mut candidates = Vec::new();
    for strategy in strategies.iter().skip(1) {
        let strategy_id = identity("strategy/1", strategy).map_err(anyhow::Error::msg)?;
        let candidate_id = identity("confirmation-candidate/1", &(&strategy_id, &execution_id))
            .map_err(anyhow::Error::msg)?;
        candidates.push(FrozenCandidate {
            candidate_id,
            strategy_id,
            execution_id: execution_id.clone(),
        });
    }
    candidates.sort_by(|a, b| a.candidate_id.cmp(&b.candidate_id));
    Ok(candidates)
}

async fn submit(
    s: &Service,
    input: &CycleInput,
    packet: &Value,
    packet_hash: &str,
    review: Option<&str>,
    enabled: bool,
    perform: bool,
) -> Result<Value> {
    if !enabled {
        if review.is_some() {
            bail!("submission review requires explicit submit flag")
        }
        return Ok(json!({"state":"prepared_only","private_disclosures":0,"approvals_issued":0}));
    }
    let review = review
        .filter(|v| valid_digest(v))
        .context("explicit exact independent submission review required")?;
    let request = input
        .validation
        .as_ref()
        .context("explicit frozen confirmation metadata required")?;
    check_confirmation(request, packet, &s.build_digest)?;
    let request_id = request.id().map_err(anyhow::Error::msg)?;
    let approved:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.gate_reviews r JOIN quant.gate_proposals p ON p.id=r.proposal_id WHERE r.id=$1 AND r.actor='kerrco_validation_operator' AND r.outcome='approved' AND p.scope='software' AND p.phase=4 AND p.definition->>'component'='research-cycle-submission' AND p.definition->>'build_digest'=$2 AND p.definition->'evidence' @> $3::jsonb)")
        .bind(review).bind(&s.build_digest).bind(json!([packet_hash,request_id])).fetch_one(s.registry.pool()).await?;
    if !approved {
        bail!("current exact packet/request has no independent software submission review")
    }
    if !perform {
        return Ok(
            json!({"state":"reviewed_preflight_no_submission","private_disclosures":0,"approvals_issued":0}),
        );
    }
    let validation =
        quant_app::validation::ValidationStore::from_pool(s.registry.pool().clone()).await?;
    let id = validation.submit(request).await?;
    Ok(
        json!({"state":"submitted_for_independent_review","request_id":id,"software_review":review,"private_disclosures":0,"approvals_issued":0,"validator_run":false}),
    )
}
fn check_confirmation(request: &FrozenConfirmation, packet: &Value, build: &str) -> Result<()> {
    request.validate().map_err(anyhow::Error::msg)?;
    if request.runner_id != build
        || request.search_manifest_id != packet["search_manifest_id"]
        || serde_json::to_value(&request.candidates)? != packet["candidates"]
        || serde_json::to_value(&request.complete_program_identity)?
            != packet["complete_program_identity"]
    {
        bail!("frozen confirmation differs from preregistered cycle candidates/runner/search manifest")
    }
    Ok(())
}
fn cached_report(s: &Service, finding: &Value, cycle_id: &str) -> Result<(Value, String)> {
    let hash = finding["report_hash"]
        .as_str()
        .filter(|v| valid_digest(v))
        .context("retained cycle report hash missing")?;
    let report: Value = serde_json::from_slice(&s.store.object(hash)?)?;
    if report["schema"] != "research-cycle-report/1"
        || report["cycle_id"] != cycle_id
        || report["qualified"] != false
        || report["live_eligible"] != false
        || ["campaign", "hypothesis"]
            .iter()
            .any(|field| report[*field].as_str().is_none_or(|v| !valid_digest(v)))
        || !matches!(
            report["registration_disposition"].as_str(),
            Some("registered" | "already_registered" | "structural_duplicate_rejected")
        )
    {
        bail!("retained cycle report identity/metadata mismatch")
    }
    Ok((report, hash.into()))
}

pub async fn execute(
    s: &Service,
    input: &CycleInput,
    worker: &str,
    submit_request: bool,
    review: Option<&str>,
) -> Result<Value> {
    input.validate()?;
    let cycle_id = input.cycle_id(&s.build_digest)?;
    let mut cycle_lock = s.registry.pool().acquire().await?;
    cycle_lock.close_on_drop();
    sqlx::query("SELECT pg_advisory_lock(hashtextextended($1,15))")
        .bind(&cycle_id)
        .execute(&mut *cycle_lock)
        .await?;
    match execute_locked(s, input, worker, submit_request, review, &cycle_id).await {
        Ok(value) => Ok(value),
        Err(error) => {
            let detail = json!({"schema":"research-cycle-failure/1","cycle_id":cycle_id,"outcome":"cycle_preflight_or_execution_failure","reason":error.to_string().chars().take(2048).collect::<String>(),"qualified":false,"live_eligible":false});
            let finding =
                identity("research-cycle-failure/1", &detail).map_err(anyhow::Error::msg)?;
            s.registry.save_finding(&finding, None, &detail).await?;
            sqlx::query("INSERT INTO quant.research_events(kind,detail) SELECT 'research_cycle_failure',$1 WHERE NOT EXISTS(SELECT 1 FROM quant.research_events WHERE kind='research_cycle_failure' AND detail=$1)").bind(&detail).execute(s.registry.pool()).await?;
            Err(error)
        }
    }
}
async fn execute_locked(
    s: &Service,
    input: &CycleInput,
    worker: &str,
    submit_request: bool,
    review: Option<&str>,
    cycle_id: &str,
) -> Result<Value> {
    if worker.trim().is_empty() || worker.len() > 128 {
        bail!("invalid finite cycle worker")
    }
    if submit_request != review.is_some() {
        bail!("submission requires both explicit flag and exact independent review identity")
    }
    let (manifest, bars) = s.store.dataset(&input.dataset)?;
    manifest
        .license
        .validate(now())
        .map_err(anyhow::Error::msg)?;
    if bars.is_empty() || bars.len() > 512 {
        bail!("cycle supports 1..512 input bars only")
    }
    let catalog = quant_app::catalog::CatalogStore::new(s.registry.pool().clone())
        .load(&input.catalog, now())
        .await?;
    let universe: BTreeSet<String> = bars.iter().map(|b| b.symbol.clone()).collect();
    if universe.is_empty() || universe.len() > 8 {
        bail!("cycle universe exceeds eight instruments")
    }
    let mut identities = BTreeMap::new();
    for bar in &bars {
        let instrument = catalog
            .resolve(&bar.symbol, bar.start, bar.available_at, now())
            .map_err(anyhow::Error::msg)?;
        if !matches!(
            instrument.kind,
            InstrumentKind::Equity | InstrumentKind::Etf
        ) || instrument.currency != "USD"
            || instrument.lot_size != 1
        {
            bail!("cycle template supports whole-share USD cash equities/ETFs only")
        }
        if identities
            .insert(bar.symbol.clone(), instrument.permanent_id.clone())
            .is_some_and(|old| old != instrument.permanent_id)
        {
            bail!("cycle cannot span ticker identity reuse")
        }
    }
    let variants = strategies(input, universe.into_iter().collect(), manifest.frequency)?;
    let candidates = frozen_candidates(&variants, &input.execution)?;
    let search_manifest_id = identity("research-cycle-search-manifest/1", &(&cycle_id, &variants))
        .map_err(anyhow::Error::msg)?;
    let complete_program_identity = identity(
        "research-cycle-complete-program/1",
        &(cycle_id, &variants, &input.execution),
    )
    .map_err(anyhow::Error::msg)?;
    let packet = json!({"schema":"research-cycle-submission-packet/1","cycle_id":cycle_id,"dataset":input.dataset,"action_evidence":input.action_evidence,"catalog":input.catalog,"permanent_instruments":identities,
        "search_manifest_id":search_manifest_id,"complete_program_identity":complete_program_identity,"runner_id":s.build_digest,"baseline":variants[0],"strategies":variants,"execution":input.execution,"candidates":candidates,
        "calibration_scope":"not covered merely by the simplified return-world calibration","qualified":false,"live_eligible":false});
    let packet_hash = s
        .store
        .publish(&canonical(&packet).map_err(anyhow::Error::msg)?)?;
    // Validate any explicit submission before creating or running new research.
    submit(
        s,
        input,
        &packet,
        &packet_hash,
        review,
        submit_request,
        false,
    )
    .await?;
    if let Some(existing)=sqlx::query_scalar::<_,Value>("SELECT record FROM quant.findings WHERE record->>'schema'='research-cycle-report/1' AND record->>'cycle_id'=$1 ORDER BY id LIMIT 1")
        .bind(cycle_id).fetch_optional(s.registry.pool()).await?{
        let (existing,report_hash)=cached_report(s,&existing,cycle_id)?;
        if existing["packet_hash"]!=packet_hash || existing["search_manifest_id"]!=search_manifest_id{bail!("retained cycle packet mismatch")}
        let submission=submit(s,input,&packet,&packet_hash,review,submit_request,true).await?;
        return Ok(json!({"cycle_id":cycle_id,"reused":true,"report_hash":report_hash,"campaign":existing["campaign"],"hypothesis":existing["hypothesis"],"packet_hash":packet_hash,"search_manifest_id":search_manifest_id,"complete_program_identity":complete_program_identity,"registration_disposition":existing["registration_disposition"],"campaign_evidence_reused":true,"new_attempts":0,"submission":submission,"provider_calls":0,"qualified":false,"live_eligible":false}));
    }
    let hypothesis=Hypothesis{schema:"hypothesis/1".into(),title:input.title.clone(),mechanism:input.mechanism.clone(),
        speculation:"A deterministic lagged-trend template operationalizes this declared mechanism; the mechanism is unverified and the template does not establish an economic explanation.".into(),
        citations:input.citations.clone(),required_data:vec![format!("Exact dataset {} and catalog {}",input.dataset,input.catalog)],
        expected_holding_period:"Frozen bar-to-bar target exposure; no optimized holding horizon".into(),applicable_regimes:vec!["Declared historical window only; external validity unresolved".into()],
        expected_transaction_frequency:"At most one target change per completed bar; realized fills and costs remain measured outputs".into(),
        failure_conditions:input.failure_conditions.clone(),experimental_design:format!("Preregister baseline and every declared SMA window {:?}; no result-ranked next trials or parameter changes",input.windows),parents:input.hypothesis_parents.clone()};
    let hypothesis = s.register_hypothesis(&hypothesis).await?;
    let plan=CampaignPlan{schema:"research-campaign-plan/1".into(),question:format!("Bounded template test: {}",input.title),mechanism:input.mechanism.clone(),
        discriminating_result:"Retain every baseline/variant receipt, cost and negative/incomplete finding; no automatic scientific conclusion".into(),failure_conditions:input.failure_conditions.clone(),
        dataset:input.dataset.clone(),action_evidence:input.action_evidence.clone(),strategies:variants,execution:input.execution.clone(),citations:input.citations.clone(),parents:input.campaign_parents.clone(),budget:input.budget.clone(),
        stop_rule:"all_registered_trials_terminal_or_budget_or_deadline".into(),mode:"deterministic_only".into()};
    let registration = super::register(s, &plan).await?;
    let preregistration = json!({"schema":"research-cycle-preregistration/1","cycle_id":cycle_id,"hypothesis":hypothesis["hypothesis"],"campaign":registration.campaign,
        "packet_hash":packet_hash,"search_manifest_id":search_manifest_id,"all_trials_registered":true,"template":"lagged-trend/1","qualified":false,"live_eligible":false});
    let id = identity("research-cycle-preregistration/1", &preregistration)
        .map_err(anyhow::Error::msg)?;
    s.registry.save_finding(&id, None, &preregistration).await?;
    sqlx::query("INSERT INTO quant.research_events(campaign_id,kind,detail) SELECT $1,'research_cycle_preregistered',$2 WHERE NOT EXISTS(SELECT 1 FROM quant.research_events WHERE campaign_id=$1 AND kind='research_cycle_preregistered' AND detail=$2)")
        .bind(&registration.campaign).bind(&preregistration).execute(s.registry.pool()).await?;
    let state: String =
        sqlx::query_scalar("SELECT state FROM quant.research_campaigns WHERE id=$1")
            .bind(&registration.campaign)
            .fetch_one(s.registry.pool())
            .await?;
    let campaign_evidence_reused = ["completed", "failed", "cancelled"].contains(&state.as_str());
    let attempts_before:i64=sqlx::query_scalar("SELECT count(*) FROM quant.attempts a JOIN quant.research_trial_owners o ON o.experiment_id=a.experiment_id WHERE o.campaign_id=$1").bind(&registration.campaign).fetch_one(s.registry.pool()).await?;
    let campaign_report = if campaign_evidence_reused {
        sqlx::query_scalar::<_, Value>(
            "SELECT COALESCE(report,'{}'::jsonb) FROM quant.research_campaigns WHERE id=$1",
        )
        .bind(&registration.campaign)
        .fetch_one(s.registry.pool())
        .await?
    } else {
        if state == "registered" {
            app::schedule(
                &s.registry,
                &registration.campaign,
                &schedule_template(now(), input.budget.max_wall_seconds)?,
            )
            .await?;
        }
        let Some(claim) = app::claim_campaign(
            &s.registry,
            worker,
            super::store_size(&s.store.root)?,
            &registration.campaign,
        )
        .await?
        else {
            let submission = json!({"state":"prepared_only_waiting_for_campaign","private_disclosures":0,"approvals_issued":0});
            return Ok(
                json!({"cycle_id":cycle_id,"campaign":registration.campaign,"packet_hash":packet_hash,"search_manifest_id":search_manifest_id,"complete_program_identity":complete_program_identity,"outcome":"registered_waiting_for_existing_scheduler_capacity","submission":submission,"provider_calls":0,"qualified":false,"live_eligible":false}),
            );
        };
        super::complete_claim(s, claim).await?
    };
    let attempts_after:i64=sqlx::query_scalar("SELECT count(*) FROM quant.attempts a JOIN quant.research_trial_owners o ON o.experiment_id=a.experiment_id WHERE o.campaign_id=$1").bind(&registration.campaign).fetch_one(s.registry.pool()).await?;
    let new_attempts = attempts_after - attempts_before;
    let report = json!({"schema":"research-cycle-report/1","cycle_id":cycle_id,"hypothesis":hypothesis["hypothesis"],"campaign":registration.campaign,"packet_hash":packet_hash,"search_manifest_id":search_manifest_id,
        "template":"lagged-trend/1","registration_disposition":registration.disposition,"campaign_evidence_reused":campaign_evidence_reused,"new_attempts":new_attempts,"campaign_report":campaign_report,"all_trials_preregistered":true,"adaptive_selection":false,"provider_calls":0,"qualified":false,"live_eligible":false});
    let hash = s
        .store
        .publish(&canonical(&report).map_err(anyhow::Error::msg)?)?;
    s.store.index(
        "reports",
        &hash,
        &canonical(&report).map_err(anyhow::Error::msg)?,
    )?;
    let finding = identity("research-cycle-report/1", &report).map_err(anyhow::Error::msg)?;
    let mut finding_record = report.clone();
    finding_record["report_hash"] = json!(hash);
    s.registry
        .save_finding(&finding, None, &finding_record)
        .await?;
    let submission = submit(
        s,
        input,
        &packet,
        &packet_hash,
        review,
        submit_request,
        true,
    )
    .await?;
    Ok(
        json!({"cycle_id":cycle_id,"reused":false,"report_hash":hash,"campaign":registration.campaign,"hypothesis":hypothesis["hypothesis"],"packet_hash":packet_hash,"search_manifest_id":search_manifest_id,"complete_program_identity":complete_program_identity,"registration_disposition":registration.disposition,"campaign_evidence_reused":campaign_evidence_reused,"new_attempts":new_attempts,"submission":submission,"provider_calls":0,"qualified":false,"live_eligible":false}),
    )
}

pub async fn weekly(s: &Service, as_of: i64) -> Result<Value> {
    if as_of < 7 * 86400 || as_of > now() {
        bail!("synthesis requires one completed seven-day UTC window")
    }
    let start = as_of - 7 * 86400;
    let mut tx = s.registry.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout='5s'")
        .execute(&mut *tx)
        .await?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM quant.findings WHERE created_at>to_timestamp($1) AND created_at<=to_timestamp($2)").bind(start).bind(as_of).fetch_one(&mut *tx).await?;
    let findings:Vec<Value>=sqlx::query_scalar("SELECT CASE WHEN pg_column_size(record)>131072 THEN jsonb_build_object('finding_id',CASE WHEN id~'^[0-9a-f]{64}$' THEN id ELSE NULL END,'oversized_record_omitted',true) ELSE jsonb_build_object('finding_id',CASE WHEN id~'^[0-9a-f]{64}$' THEN id ELSE NULL END,'experiment_id',CASE WHEN experiment_id~'^[0-9a-f]{64}$' THEN experiment_id ELSE NULL END,'schema',CASE WHEN record->>'schema'~'^[a-z0-9_-]{1,96}/[0-9]{1,3}$' THEN record->>'schema' ELSE NULL END,'outcome',CASE WHEN record->>'outcome'~'^[a-z_]{1,96}$' THEN record->>'outcome' ELSE NULL END,'campaign',CASE WHEN record->>'campaign'~'^[0-9a-f]{64}$' THEN record->>'campaign' ELSE NULL END,'report_hash',CASE WHEN record->>'report_hash'~'^[0-9a-f]{64}$' THEN record->>'report_hash' ELSE NULL END,'negative_finding_count',CASE WHEN jsonb_typeof(record->'negative_findings')='array' THEN jsonb_array_length(record->'negative_findings') ELSE 0 END,'untrusted_text_fields_omitted',true) END FROM quant.findings WHERE created_at>to_timestamp($1) AND created_at<=to_timestamp($2) ORDER BY created_at,id LIMIT 200").bind(start).bind(as_of).fetch_all(&mut *tx).await?;
    let event_total:i64=sqlx::query_scalar("SELECT count(*) FROM quant.research_events WHERE occurred_at>to_timestamp($1) AND occurred_at<=to_timestamp($2)").bind(start).bind(as_of).fetch_one(&mut *tx).await?;
    let events:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('campaign',CASE WHEN campaign_id~'^[0-9a-f]{64}$' THEN campaign_id ELSE NULL END,'kind',CASE WHEN kind~'^[a-z_]{1,96}$' THEN kind ELSE NULL END,'occurred_at',floor(extract(epoch FROM occurred_at))::bigint) FROM quant.research_events WHERE occurred_at>to_timestamp($1) AND occurred_at<=to_timestamp($2) ORDER BY occurred_at,id LIMIT 200").bind(start).bind(as_of).fetch_all(&mut *tx).await?;
    let trial_outcomes:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('outcome',outcome,'count',count(*)) FROM(SELECT CASE WHEN item->>'outcome' IN('fresh_exploratory_evidence','reused_completed_evidence','not_executed','failed') THEN item->>'outcome' ELSE 'other_or_failed' END AS outcome FROM quant.research_events e CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN pg_column_size(e.detail)<=1048576 AND jsonb_typeof(e.detail->'trials')='array' THEN CASE WHEN jsonb_array_length(e.detail->'trials')<=32 THEN e.detail->'trials' ELSE '[]'::jsonb END ELSE '[]'::jsonb END)item WHERE e.kind IN('bounded_research_complete','negative_infrastructure_finding') AND e.occurred_at>to_timestamp($1) AND e.occurred_at<=to_timestamp($2))x GROUP BY outcome ORDER BY outcome").bind(start).bind(as_of).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let report = json!({"schema":"weekly-research-synthesis/1","window_start_exclusive":start,"as_of_inclusive":as_of,"findings_total":total,"findings_omitted":total-findings.len()as i64,"finding_metadata":findings,"campaign_events":events,"campaign_events_omitted":event_total-events.len()as i64,"trial_outcome_counts":trial_outcomes,
        "synthesis":"Durable findings/events and separate fresh/reused/unexecuted/failure counts; no profit ranking, adapted trials or inferred alpha.","raw_source_bodies_included":false,"private_validation_queries":0,"provider_calls":0,"qualified":false,"live_eligible":false});
    let bytes = canonical(&report).map_err(anyhow::Error::msg)?;
    if bytes.len() > 1_048_576 {
        bail!("weekly synthesis output exceeds one MiB bound")
    }
    let hash = s.store.publish(&bytes)?;
    s.store.index("reports", &hash, &bytes)?;
    let finding = identity("weekly-research-synthesis/1", &report).map_err(anyhow::Error::msg)?;
    s.registry.save_finding(&finding,None,&json!({"schema":"weekly-research-synthesis-finding/1","as_of":as_of,"report_hash":hash,"qualified":false,"live_eligible":false})).await?;
    Ok(json!({"report_hash":hash,"report":report,"qualified":false,"live_eligible":false}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> CycleInput {
        CycleInput {
            schema: "deterministic-research-cycle/1".into(),
            template: "lagged-trend/1".into(),
            title: "Owned fixture".into(),
            mechanism: "Unverified software example".into(),
            failure_conditions: vec!["Replay disagrees".into()],
            dataset: "a".repeat(64),
            action_evidence: None,
            catalog: "b".repeat(64),
            windows: vec![3, 5],
            exposure_bps: 5000,
            execution: ExecutionConfig::default(),
            citations: vec![],
            hypothesis_parents: vec![],
            campaign_parents: vec![],
            budget: ResearchBudget {
                max_trials: 3,
                max_job_attempts: 9,
                max_wall_seconds: 60,
                max_artifact_bytes: 268435456,
            },
            validation: None,
        }
    }
    #[test]
    fn finite_template_freezes_baseline_and_every_variant_before_outcomes() {
        let mut i = input();
        i.validate().unwrap();
        let v = strategies(
            &i,
            vec!["AAA".into(), "BBB".into()],
            quant_core::data::Frequency::Daily,
        )
        .unwrap();
        assert_eq!(v.len(), 3);
        assert!(matches!(
            v[0].signal,
            Condition::Gt {
                left: Expr::Constant { .. },
                ..
            }
        ));
        assert!(
            matches!(&v[1].signal,Condition::Gt{right:Expr::Sma{symbol,window:3},..} if symbol=="AAA")
        );
        assert_eq!(frozen_candidates(&v, &i.execution).unwrap().len(), 2);
        assert!(schedule_template(100, 120).is_ok());
        assert!(schedule_template(100, 121).is_err());
        assert!(schedule_template(i64::MAX, 1).is_err());
        i.windows = vec![5, 3];
        assert!(i.validate().is_err());
        i.windows = vec![3, 5];
        i.budget.max_trials = 4;
        assert!(i.validate().is_err());
    }
    #[test]
    fn confirmation_must_bind_derived_program_and_exact_candidates() {
        let i = input();
        let v = strategies(&i, vec!["AAA".into()], quant_core::data::Frequency::Daily).unwrap();
        let candidates = frozen_candidates(&v, &i.execution).unwrap();
        let mut r = FrozenConfirmation {
            schema: "frozen-confirmation/1".into(),
            family_id: "1".repeat(64),
            partition_id: "2".repeat(64),
            policy_id: "3".repeat(64),
            runner_id: "4".repeat(64),
            complete_program_identity: Some("5".repeat(64)),
            search_manifest_id: "6".repeat(64),
            declared_external_history_id: "7".repeat(64),
            candidates,
        };
        let packet = json!({"complete_program_identity":r.complete_program_identity,"search_manifest_id":r.search_manifest_id,"candidates":r.candidates});
        check_confirmation(&r, &packet, &"4".repeat(64)).unwrap();
        r.complete_program_identity = Some("8".repeat(64));
        assert!(check_confirmation(&r, &packet, &"4".repeat(64)).is_err());
        r.complete_program_identity = None;
        assert!(check_confirmation(&r, &packet, &"4".repeat(64)).is_err());
    }
    #[tokio::test]
    #[ignore = "requires dedicated kerrco_quant_test PostgreSQL"]
    async fn postgres_research_cycle_preregisters_reuses_and_retains_safe_synthesis() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").expect("dedicated test URL");
        let root = std::env::temp_dir().join(format!("quant-cycle-{}", crate::store::unique()));
        let s = Service::new(crate::store::Store::open(&root).unwrap(), &url)
            .await
            .unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT current_database()")
                .fetch_one(s.registry.pool())
                .await
                .unwrap(),
            "kerrco_quant_test"
        );
        s.registry.migrate().await.unwrap();
        let fixture = root.join("fixture");
        let status = std::process::Command::new("/usr/bin/python3")
            .env_clear()
            .args([
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../tests/reference/write_research_cycle_fixture.py"
                ),
                fixture.to_str().unwrap(),
                "--namespace",
                &crate::store::unique(),
            ])
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "{}",
            String::from_utf8_lossy(&status.stderr)
        );
        let dataset = s
            .import(&std::fs::read(fixture.join("dataset.json")).unwrap())
            .await
            .unwrap();
        let catalog: quant_core::catalog::CatalogSnapshot =
            serde_json::from_slice(&std::fs::read(fixture.join("catalog.json")).unwrap()).unwrap();
        let catalog_id = quant_app::catalog::CatalogStore::new(s.registry.pool().clone())
            .publish(&catalog, now())
            .await
            .unwrap();
        let mut i: CycleInput =
            serde_json::from_slice(&std::fs::read(fixture.join("cycle.json")).unwrap()).unwrap();
        i.dataset = dataset;
        i.catalog = catalog_id;
        let first = execute(&s, &i, "cycle-test", false, None).await.unwrap();
        assert_eq!(first["qualified"], false);
        assert_eq!(first["provider_calls"], 0);
        assert_eq!(first["new_attempts"], 3);
        assert_eq!(first["campaign_evidence_reused"], false);
        assert!(first.get("campaign_report").is_none());
        let campaign = first["campaign"].as_str().unwrap();
        let preregistered:bool=sqlx::query_scalar("SELECT (SELECT count(*)=3 FROM quant.research_trial_owners WHERE campaign_id=$1) AND (SELECT min(occurred_at) FROM quant.research_events WHERE campaign_id=$1 AND kind='research_cycle_preregistered') < (SELECT min(a.started_at) FROM quant.attempts a JOIN quant.research_trial_owners o ON o.experiment_id=a.experiment_id WHERE o.campaign_id=$1)").bind(campaign).fetch_one(s.registry.pool()).await.unwrap();
        assert!(preregistered);
        let attempts = || {
            sqlx::query_scalar::<_,i64>("SELECT count(*) FROM quant.attempts a JOIN quant.research_trial_owners o ON o.experiment_id=a.experiment_id WHERE o.campaign_id=$1").bind(campaign).fetch_one(s.registry.pool())
        };
        let before = attempts().await.unwrap();
        let again = execute(&s, &i, "cycle-test", false, None).await.unwrap();
        assert_eq!(again["reused"], true);
        assert_eq!(again["new_attempts"], 0);
        assert_eq!(first["report_hash"], again["report_hash"]);
        assert_eq!(attempts().await.unwrap(), before);
        let mut renamed = i.clone();
        renamed.title.push_str(" renamed");
        let duplicate = execute(&s, &renamed, "cycle-test", false, None)
            .await
            .unwrap();
        assert_eq!(duplicate["campaign"], first["campaign"]);
        assert_eq!(
            duplicate["registration_disposition"],
            "structural_duplicate_rejected"
        );
        assert_eq!(duplicate["campaign_evidence_reused"], true);
        assert_eq!(duplicate["new_attempts"], 0);
        assert_eq!(attempts().await.unwrap(), before);
        let mut broken = i.clone();
        broken.catalog = "f".repeat(64);
        let broken_id = broken.cycle_id(&s.build_digest).unwrap();
        for _ in 0..2 {
            assert!(execute(&s, &broken, "cycle-test", false, None)
                .await
                .is_err());
        }
        let failures:i64=sqlx::query_scalar("SELECT count(*) FROM quant.research_events WHERE kind='research_cycle_failure' AND detail->>'cycle_id'=$1").bind(broken_id).fetch_one(s.registry.pool()).await.unwrap();
        assert_eq!(failures, 1);
        let mut observed = catalog.clone();
        observed.known_at = now();
        observed.observed_at = now();
        observed.availability_basis = "observed_snapshot".into();
        for instrument in &mut observed.instruments {
            for symbol in &mut instrument.symbols {
                symbol.known_at = observed.known_at;
            }
        }
        let observed_id = quant_app::catalog::CatalogStore::new(s.registry.pool().clone())
            .publish(&observed, now())
            .await
            .unwrap();
        let mut not_pit = i.clone();
        not_pit.catalog = observed_id;
        assert!(execute(&s, &not_pit, "cycle-test", false, None)
            .await
            .unwrap_err()
            .to_string()
            .contains("catalog was not available"));
        assert_eq!(attempts().await.unwrap(), before);
        let mut expired: quant_core::research::SourceRecord =
            serde_json::from_slice(include_bytes!("../../../../tests/fixtures/source.json"))
                .unwrap();
        expired.license.expires_at = Some(now() - 1);
        let source_id = identity("research-source/1", &expired).unwrap();
        s.registry
            .save_source(&source_id, &serde_json::to_value(&expired).unwrap())
            .await
            .unwrap();
        let mut cited = i.clone();
        cited.title.push_str(" expired citation");
        cited.citations = vec![Citation {
            source_id,
            excerpt: expired.content.chars().take(12).collect(),
            stance: quant_core::research::Stance::Context,
            interpretation: "Unverified software citation".into(),
        }];
        let count_before: i64 = sqlx::query_scalar("SELECT count(*) FROM quant.hypotheses")
            .fetch_one(s.registry.pool())
            .await
            .unwrap();
        assert!(execute(&s, &cited, "cycle-test", false, None)
            .await
            .unwrap_err()
            .to_string()
            .contains("expired"));
        let count_after: i64 = sqlx::query_scalar("SELECT count(*) FROM quant.hypotheses")
            .fetch_one(s.registry.pool())
            .await
            .unwrap();
        assert_eq!(count_before, count_after);
        let raw = "AI_FORBIDDEN_RAW_SOURCE ".repeat(2000);
        let id = identity("malicious-weekly-fixture/1", &raw).unwrap();
        s.registry
            .save_finding(
                &id,
                None,
                &json!({"schema":raw,"outcome":raw,"campaign":raw,"report_hash":raw}),
            )
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        let as_of = now();
        let synthesis = weekly(&s, as_of).await.unwrap();
        let bytes = canonical(&synthesis).unwrap();
        assert!(bytes.len() < 1_048_576);
        assert!(!String::from_utf8_lossy(&bytes).contains("AI_FORBIDDEN_RAW_SOURCE"));
        assert_eq!(synthesis["report"]["raw_source_bodies_included"], false);
        assert_eq!(synthesis["report"]["private_validation_queries"], 0);
        assert_eq!(
            weekly(&s, as_of).await.unwrap()["report_hash"],
            synthesis["report_hash"]
        );
        // Artifact reuse keeps original bytes despite PostgreSQL numeric lexeme normalization.
        let mut numeric: Value = serde_json::from_slice(
            &s.store
                .object(first["report_hash"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        numeric["numeric_roundtrip_regression"] = json!(1e18);
        let numeric_hash = s.store.publish(&canonical(&numeric).unwrap()).unwrap();
        numeric["report_hash"] = json!(numeric_hash);
        let normalized: Value = sqlx::query_scalar("SELECT $1::jsonb")
            .bind(&numeric)
            .fetch_one(s.registry.pool())
            .await
            .unwrap();
        assert_eq!(
            cached_report(&s, &normalized, first["cycle_id"].as_str().unwrap())
                .unwrap()
                .1,
            numeric_hash
        );
        let packet: Value = serde_json::from_slice(
            &s.store
                .object(first["packet_hash"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        let mut submission = i.clone();
        submission.validation = Some(FrozenConfirmation {
            schema: "frozen-confirmation/1".into(),
            family_id: "1".repeat(64),
            partition_id: "2".repeat(64),
            policy_id: "3".repeat(64),
            runner_id: s.build_digest.clone(),
            complete_program_identity: Some("4".repeat(64)),
            search_manifest_id: packet["search_manifest_id"].as_str().unwrap().into(),
            declared_external_history_id: "5".repeat(64),
            candidates: serde_json::from_value(packet["candidates"].clone()).unwrap(),
        });
        assert!(
            execute(&s, &submission, "cycle-test", true, Some(&"6".repeat(64)))
                .await
                .unwrap_err()
                .to_string()
                .contains("differs")
        );
        assert_eq!(attempts().await.unwrap(), before);
        std::fs::remove_dir_all(root).unwrap();
    }
}
