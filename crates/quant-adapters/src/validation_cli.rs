//! Fixed protected runner: sealed bars and specifications are read from PostgreSQL
//! after the irreversible disclosure debit. No research supplied return vectors,
//! filesystem callbacks, plugins, or arbitrary executable paths are accepted.
use crate::store::{self, read_bounded};
use anyhow::{bail, Context, Result};
use clap::Subcommand;
use quant_app::validation::{FamilyDefinition, PrivatePartition, SealedInput, ValidationStore};
use quant_core::{
    calendar::Calendar,
    confirmation::{
        self, AlignedReturns, ConfirmationOutcome, ConfirmationPolicy, FrozenConfirmation,
        ReviewedCalibration,
    },
    data::{DatasetInput, Frequency},
    identity::{digest, identity},
    simulation::{self, ExecutionConfig},
    strategy::Strategy,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Subcommand)]
pub enum Command {
    RunnerIdentity,
    ProposePolicy { input: PathBuf },
    Submit { input: PathBuf },
    Status { request: String },
    RegisterFamily { input: PathBuf },
    RegisterPartition { input: PathBuf },
    RegisterAlias { alias: String, partition: String },
    ReviewRequest { request: String },
    ApprovePolicy { policy: String, review: String },
    ApproveRequest { request: String, review: String },
    ApproveCalibration { input: PathBuf, review: String },
    Cancel { request: String, reason: String },
    Run { request: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplaySpec {
    pub strategy: Strategy,
    pub execution: ExecutionConfig,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SealedReplayBundle {
    pub schema: String,
    pub dataset: DatasetInput,
    pub calendar: Calendar,
    pub benchmark: ReplaySpec,
    pub candidates: BTreeMap<String, ReplaySpec>,
}
impl SealedReplayBundle {
    fn validate(&self, now: i64) -> Result<DatasetInput> {
        if self.schema != "sealed-replay-bundle/1"
            || self.candidates.is_empty()
            || self.candidates.len() > 64
        {
            bail!("invalid sealed replay bundle");
        }
        let mut dataset = self.dataset.clone();
        dataset.normalize(now).map_err(anyhow::Error::msg)?;
        if dataset.price_adjustment != "unadjusted"
            || !["synthetic_no_actions", "operator_asserted_action_free"]
                .contains(&dataset.corporate_action_basis.as_str())
            || (dataset.corporate_action_basis == "synthetic_no_actions"
                && dataset.availability_basis != "synthetic_fixture")
        {
            bail!("sealed replay requires unadjusted, explicitly action-free intervals");
        }
        let coverage = self
            .calendar
            .coverage(&dataset.bars, dataset.frequency, now)
            .map_err(anyhow::Error::msg)?;
        if coverage.missing_bars != 0 {
            bail!("sealed confirmation requires a complete declared session grid");
        }
        self.benchmark
            .strategy
            .validate()
            .map_err(anyhow::Error::msg)?;
        let mut universe = self.benchmark.strategy.universe.clone();
        universe.sort();
        let observed: std::collections::BTreeSet<_> =
            dataset.bars.iter().map(|b| b.symbol.clone()).collect();
        if universe
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            != observed
        {
            bail!("benchmark universe must equal sealed universe");
        }
        // A daily/hourly policy requires exactly one synchronous valuation per
        // nominal interval. Merely aligning two simulator outputs would allow
        // asynchronous symbol deliveries to create extra within-period returns.
        let mut deliveries = BTreeMap::new();
        for bar in &dataset.bars {
            if dataset.frequency != Frequency::Daily
                && bar.end - bar.start != dataset.frequency.seconds()
            {
                bail!("protected intraday confirmation requires full nominal intervals");
            }
            if bar.available_at > now {
                bail!("sealed observations are not yet available");
            }
            let group = deliveries
                .entry((bar.start, bar.end))
                .or_insert((bar.available_at, 0usize));
            if group.0 != bar.available_at {
                bail!("protected confirmation requires synchronous interval deliveries");
            }
            group.1 += 1;
        }
        let mut previous = None;
        for (available_at, count) in deliveries.values() {
            if *count != universe.len() || previous.is_some_and(|p| p >= *available_at) {
                bail!("sealed observation grid differs from sampling interval");
            }
            previous = Some(*available_at);
        }
        for spec in std::iter::once(&self.benchmark).chain(self.candidates.values()) {
            spec.strategy.validate().map_err(anyhow::Error::msg)?;
            spec.execution.risk.validate().map_err(anyhow::Error::msg)?;
            let mut candidate_universe = spec.strategy.universe.clone();
            candidate_universe.sort();
            if spec.strategy.frequency != dataset.frequency
                || candidate_universe != universe
                || spec.execution.initial_cash != self.benchmark.execution.initial_cash
            {
                bail!("sealed strategies require identical observation grid, universe and starting capital");
            }
        }
        // Bound aggregate work before executing any candidate.
        if dataset
            .bars
            .len()
            .checked_mul(self.candidates.len() + 1)
            .is_none_or(|x| x > 2_000_000)
        {
            bail!("sealed replay aggregate work bound");
        }
        Ok(dataset)
    }
}
fn load<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    store::json(&read_bounded(path)?)
}
fn runner_id() -> Result<String> {
    Ok(digest(&std::fs::read(std::env::current_exe()?)?))
}
fn measure(input: &SealedInput, runner: &str) -> Result<confirmation::ConfirmationReport> {
    if input.request.runner_id != runner {
        bail!("frozen runner differs from installed binary");
    }
    let bundle: SealedReplayBundle =
        serde_json::from_value(input.private_payload.private_payload.clone())?;
    let dataset = bundle.validate(store::now())?;
    // Source identity is over the exact sealed DatasetInput, before normalization.
    if identity("sealed-dataset-input/1", &bundle.dataset).map_err(anyhow::Error::msg)?
        != input.private_payload.source_snapshot_id
    {
        bail!("sealed source identity mismatch");
    }
    let interval = match dataset.frequency {
        Frequency::Daily => "daily",
        Frequency::Hourly => "hourly",
        Frequency::FiveMinute => "five_minute",
    };
    if input.policy.sampling_interval != interval
        || input.policy.estimand != "mean paired net simple return"
        || input.policy.benchmark_id
            != identity("strategy/1", &bundle.benchmark.strategy).map_err(anyhow::Error::msg)?
        || input.request.candidates.len() != bundle.candidates.len()
    {
        bail!("frozen measurement contract mismatch");
    }
    let baseline = simulation::run(
        &bundle.benchmark.strategy,
        &dataset.bars,
        &bundle.benchmark.execution,
    )
    .map_err(anyhow::Error::msg)?;
    let timestamps: Vec<_> = baseline.equity.iter().map(|p| p.at).collect();
    let mut candidates = BTreeMap::new();
    for frozen in &input.request.candidates {
        let spec = bundle
            .candidates
            .get(&frozen.candidate_id)
            .context("sealed candidate unavailable")?;
        if identity("strategy/1", &spec.strategy).map_err(anyhow::Error::msg)? != frozen.strategy_id
            || identity("execution/1", &spec.execution).map_err(anyhow::Error::msg)?
                != frozen.execution_id
            || identity(
                "confirmation-candidate/1",
                &(&frozen.strategy_id, &frozen.execution_id),
            )
            .map_err(anyhow::Error::msg)?
                != frozen.candidate_id
        {
            bail!("sealed candidate differs from frozen specification");
        }
        let result = simulation::run(&spec.strategy, &dataset.bars, &spec.execution)
            .map_err(anyhow::Error::msg)?;
        if result
            .equity
            .iter()
            .map(|p| p.at)
            .ne(timestamps.iter().copied())
        {
            bail!("sealed return observations do not align");
        }
        candidates.insert(frozen.candidate_id.clone(), result.returns);
    }
    let data = AlignedReturns {
        timestamps,
        benchmark: baseline.returns,
        candidates,
    };
    let mut report = confirmation::confirm(
        &input.policy,
        &input.request,
        &data,
        input.calibration.as_ref(),
    )
    .map_err(anyhow::Error::msg)?;
    if dataset.availability_basis == "synthetic_fixture" {
        report.outcome = ConfirmationOutcome::Inconclusive;
        report.qualified_for_bounded_research_claim = false;
        report.calibration_qualified = false;
        report.reason =
            "synthetic source is software evidence only; no market claim qualified".into();
    }
    Ok(report)
}

pub async fn execute(command: Command, url: Option<String>) -> Result<Value> {
    if matches!(command, Command::RunnerIdentity) {
        return Ok(
            json!({"runner_id":runner_id()?,"contract":"sealed-replay-bundle/1","live_eligible":false}),
        );
    }
    let url = url.context("set KERRCO_DATABASE_URL for protected confirmation")?;
    let control = ValidationStore::connect(&url).await?;
    Ok(match command {
        Command::ProposePolicy { input } => {
            json!({"policy":control.propose_policy(&load::<ConfirmationPolicy>(&input)?).await?})
        }
        Command::Submit { input } => {
            json!({"request":control.submit(&load::<FrozenConfirmation>(&input)?).await?})
        }
        Command::Status { request } => control.status(&request).await?,
        Command::RegisterFamily { input } => {
            json!({"family":control.register_family(&load::<FamilyDefinition>(&input)?).await?})
        }
        Command::RegisterPartition { input } => {
            let partition = load::<PrivatePartition>(&input)?;
            let bundle: SealedReplayBundle =
                serde_json::from_value(partition.private_payload.clone())?;
            bundle.validate(store::now())?;
            if identity("sealed-dataset-input/1", &bundle.dataset).map_err(anyhow::Error::msg)?
                != partition.source_snapshot_id
            {
                bail!("sealed source identity mismatch");
            }
            json!({"partition":control.register_partition(&partition).await?})
        }
        Command::RegisterAlias { alias, partition } => {
            control.register_alias(&alias, &partition).await?;
            json!({"registered":true})
        }
        Command::ReviewRequest { request } => control.review_request(&request).await?,
        Command::ApprovePolicy { policy, review } => {
            control.approve_policy(&policy, &review).await?;
            json!({"approved_policy":policy})
        }
        Command::ApproveRequest { request, review } => {
            control.approve_request(&request, &review).await?;
            json!({"approved_request":request})
        }
        Command::ApproveCalibration { input, review } => {
            json!({"calibration":control.approve_calibration(&load::<ReviewedCalibration>(&input)?,&review).await?})
        }
        Command::Cancel { request, reason } => {
            control.cancel(&request, &reason).await?;
            json!({"cancelled":request,"disclosure_budget_released":false})
        }
        Command::Run { request } => {
            let installed_runner = runner_id()?;
            control
                .preflight_runner(&request, &installed_runner)
                .await?;
            let reservation = control.reserve(&request, 900).await?;
            if reservation.state == "completed" {
                return reservation
                    .report
                    .context("completed reservation lacks report");
            }
            let fence = reservation.fence.context("reservation lacks fence")?;
            // The committed reserve precedes private source release. Parsing or
            // a killed runner can never authorize a second read.
            let input = match control.read_reserved(&request, fence).await {
                Ok(input) => input,
                Err(_) => {
                    return Ok(
                        json!({"request_id":request,"state":"spent_unfinished","live_eligible":false,"reason":"protected input unavailable; disclosure cannot retry"}),
                    )
                }
            };
            match measure(&input, &installed_runner) {
                Ok(report) => control.finish(&report, fence).await?,
                Err(_) => control.finish_invalid(&input, fence).await?,
            }
        }
        Command::RunnerIdentity => unreachable!(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_payload_accepts_bars_and_specs_only() {
        assert!(serde_json::from_value::<SealedReplayBundle>(
            json!({"schema":"sealed-replay-bundle/1","returns":[0.1],"program":"/bin/sh"})
        )
        .is_err());
    }
    #[test]
    fn hourly_closing_stubs_cannot_be_claimed_as_hourly_samples() {
        let mut dataset: DatasetInput = serde_json::from_str(include_str!(
            "../../../tests/fixtures/reference-dataset.json"
        ))
        .unwrap();
        let mut calendar: Calendar =
            serde_json::from_str(include_str!("../../../tests/fixtures/calendar.json")).unwrap();
        let mut benchmark: Strategy =
            serde_json::from_str(include_str!("../../../tests/fixtures/buy-hold.json")).unwrap();
        benchmark.frequency = Frequency::Hourly;
        calendar.sessions.truncate(1);
        let start = calendar.sessions[0].open;
        calendar.sessions[0].close = start + 5400;
        let mut bars = vec![];
        for source in dataset.bars.iter().take(2) {
            for (from, to) in [(start, start + 3600), (start + 3600, start + 5400)] {
                let mut bar = source.clone();
                bar.start = from;
                bar.end = to;
                bar.available_at = to + 60;
                bars.push(bar);
            }
        }
        dataset.bars = bars;
        dataset.frequency = Frequency::Hourly;
        assert_eq!(
            calendar
                .coverage(&dataset.bars, dataset.frequency, store::now())
                .unwrap()
                .missing_bars,
            0
        );
        let spec = ReplaySpec {
            strategy: benchmark,
            execution: ExecutionConfig::default(),
        };
        let bundle = SealedReplayBundle {
            schema: "sealed-replay-bundle/1".into(),
            dataset,
            calendar,
            benchmark: spec.clone(),
            candidates: BTreeMap::from([("a".repeat(64), spec)]),
        };
        assert!(bundle
            .validate(store::now())
            .unwrap_err()
            .to_string()
            .contains("full nominal intervals"));
    }
}
