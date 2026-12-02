//! Prospective internal modeling: immutable actual processing clocks, finite
//! observation prefixes, and atomic appends to the existing portfolio ledger.
use crate::{market_stream, service::Service, store};
use anyhow::{bail, Context, Result};
use clap::Subcommand;
use quant_app::{
    market_stream::StreamStore,
    observed::ObservedStore,
    portfolio::PortfolioDefinition,
    prospective::{ProspectiveStore, Tick},
};
use quant_core::{
    calendar::Calendar,
    data::Frequency,
    identity::{canonical, identity, valid_digest},
    internal_paper::{self, InternalPaperPlan, PaperFillModel},
    market_bars::FiveMinuteRequest,
    portfolio::PortfolioPolicy,
    strategy::Strategy,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Subcommand)]
pub enum Command {
    Register {
        input: PathBuf,
    },
    Step {
        plan: String,
    },
    Run {
        plan: String,
        #[arg(long)]
        max_ticks: u32,
        #[arg(long)]
        max_wall_seconds: u64,
        #[arg(long, default_value_t = 5)]
        poll_seconds: u64,
    },
    Status {
        plan: String,
    },
    Stop {
        plan: String,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    stream_plan_id: String,
    calendar: Calendar,
    strategy: Strategy,
    decisions: Vec<i64>,
    expires_at: i64,
    maximum_look_delay_seconds: i64,
    maximum_bar_age_seconds: i64,
    maximum_processing_seconds: i64,
    #[serde(with = "quant_core::ledger::wire")]
    initial_cash_micros: i128,
    #[serde(with = "quant_core::ledger::wire")]
    sleeve_capital_micros: i128,
    portfolio_policy: PortfolioPolicy,
    model: PaperFillModel,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Freeze {
    schema: String,
    stream_plan_id: String,
    stream_definition: market_stream::Plan,
    calendar: Calendar,
    strategy: Strategy,
    paper: InternalPaperPlan,
    maximum_processing_seconds: i64,
    portfolio_id: String,
    portfolio_definition: PortfolioDefinition,
    build_hash: String,
}
impl Freeze {
    fn validate(&self, at: i64) -> Result<()> {
        self.stream_definition.validate(at, false)?;
        FiveMinuteRequest {
            schema: "observed-five-minute-request/1".into(),
            symbols: self.stream_definition.symbols.clone(),
            calendar: self.calendar.clone(),
        }
        .validate(at)
        .map_err(anyhow::Error::msg)?;
        self.paper.validate().map_err(anyhow::Error::msg)?;
        self.strategy
            .check_evaluation_budget(self.paper.decisions.len())
            .map_err(anyhow::Error::msg)?;
        if self.schema != "prospective-paper-session/1"
            || !valid_digest(&self.build_hash)
            || self.stream_plan_id
                != identity("market-stream-plan/1", &self.stream_definition)
                    .map_err(anyhow::Error::msg)?
            || self.paper.strategy_id
                != identity("strategy/1", &self.strategy).map_err(anyhow::Error::msg)?
            || self.paper.calendar_id
                != identity("session-calendar/1", &self.calendar).map_err(anyhow::Error::msg)?
            || self.paper.registered_at > at
            || !(1..=30).contains(&self.maximum_processing_seconds)
            || self.portfolio_id != self.portfolio_definition.id()?
            || self.portfolio_definition.initial_cash != self.paper.initial_cash_micros
            || self.portfolio_definition.policy != self.paper.portfolio_policy
            || self.stream_definition.license.ai_use_permitted
            || self.calendar.license.ai_use_permitted
            || self.strategy.frequency != Frequency::FiveMinute
            || self.strategy.max_holding_bars.is_some()
            || self
                .strategy
                .universe
                .iter()
                .any(|s| !self.stream_definition.symbols.contains(s))
            || self.paper.expires_at > self.stream_definition.expires_at
            || self
                .stream_definition
                .license
                .expires_at
                .is_none_or(|e| e < self.paper.expires_at + self.maximum_processing_seconds)
            || self
                .calendar
                .license
                .expires_at
                .is_none_or(|e| e < self.paper.expires_at + self.maximum_processing_seconds)
        {
            bail!("invalid bounded prospective internal-paper session");
        }
        Ok(())
    }
}
async fn step(id: &str, s: &Service) -> Result<Value> {
    let db = ProspectiveStore::new(s.registry.pool());
    let gate = db.gate(id).await?;
    let result = step_locked(id, s, &db).await;
    gate.close().await?;
    result
}
async fn step_locked(id: &str, s: &Service, db: &ProspectiveStore<'_>) -> Result<Value> {
    if db.ended(id).await? {
        bail!("prospective session is stopped");
    }
    let f: Freeze = serde_json::from_value(db.plan(id).await?)?;
    if f.build_hash != s.build_digest {
        bail!("prospective session requires its exact registered build");
    }
    let before = db.clock().await? / 1_000_000_000;
    f.validate(before)?;
    let ticks = db.ticks(id).await?;
    if ticks.len() >= 100 {
        db.stop(id, "tick_allowance_exhausted").await?;
        bail!("prospective permanent tick allowance exhausted");
    }
    let frames = ObservedStore::new(s.registry.pool())
        .frames(&f.stream_plan_id, 10001)
        .await?;
    if frames.len() > 10000 {
        bail!("prospective retained frame bound");
    }
    if let Some(last) = ticks.last() {
        if frames.len() < last.frames.len() || frames[..last.frames.len()] != last.frames {
            bail!("prospective source prefix was rewritten");
        }
    }
    let total = frames.iter().try_fold(0usize, |n, f| {
        n.checked_add(usize::try_from(f.observations)?)
            .context("prospective observation overflow")
    })?;
    if total > 10000 {
        bail!("prospective observation bound");
    }
    let mut minutes = vec![];
    for frame in &frames {
        if let Some(normalized) = &frame.normalized_hash {
            minutes.extend(
                market_stream::verified_frame(
                    s,
                    &f.stream_definition,
                    normalized,
                    &frame.raw_hash,
                    frame.received_at_ns,
                    i64::from(frame.observations),
                    i64::from(frame.bytes),
                )
                .map_err(|_| anyhow::anyhow!("prospective retained frame verification failed"))?,
            );
        }
    }
    if minutes.len() != total {
        bail!("prospective source observation count differs");
    }
    let at_ns = db.clock().await?;
    let at = at_ns / 1_000_000_000;
    f.validate(at)?;
    if ticks.last().is_some_and(|t| t.core().at >= at) {
        bail!("prospective ticks must advance by at least one second");
    }
    if frames.iter().any(|f| f.received_at_ns > at_ns) {
        bail!("prospective source capture is after processing clock");
    }
    let mut core_ticks: Vec<_> = ticks.iter().map(Tick::core).collect();
    core_ticks.push(internal_paper::PaperTick {
        at,
        observation_prefix_len: minutes.len(),
    });
    let report = internal_paper::run(&f.paper, &f.strategy, &f.calendar, &minutes, &core_ticks)
        .map_err(anyhow::Error::msg)?;
    // Publish privately before the transaction; a failed commit may leave an
    // unreferenced object, never a booked financial effect or accepted receipt.
    let artifact = json!({"schema":"prospective-paper-result/1","session_id":id,"report":report,"source_license":f.stream_definition.license,"calendar_license":f.calendar.license,"inferred_fills":true,"corporate_actions_applied":false,"known_coverage_gaps":true,"native_fill_parity_established":false,"qualified":false,"broker_authority":false,"live_eligible":false});
    let report_hash = s
        .store
        .publish(&canonical(&artifact).map_err(anyhow::Error::msg)?)?;
    f.validate(db.clock().await? / 1_000_000_000)?;
    let mut tick = Tick {
        schema: "prospective-paper-tick/1".into(),
        plan_id: id.into(),
        ordinal: ticks.len() as i32 + 1,
        at_ns,
        observation_prefix_len: minutes.len(),
        frames,
        report_hash,
        portfolio_version: 0,
        portfolio_snapshot_hash: "0".repeat(64),
        previous_tick_id: ticks.last().map(Tick::id).transpose()?,
    };
    db.record(&f.portfolio_id, &mut tick, &report).await?;
    if report.expired {
        db.stop(id, "expired").await?;
    }
    db.status(id).await
}
pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    let db = ProspectiveStore::new(s.registry.pool());
    match command {
        Command::Register { input } => {
            let request: Request = store::json(&store::read_bounded_limit(&input, 262144)?)?;
            if request.schema != "prospective-paper-request/1"
                || !valid_digest(&request.stream_plan_id)
            {
                bail!("invalid prospective request identity");
            }
            let stream_definition = serde_json::from_value(
                StreamStore::new(s.registry.pool())
                    .plan(&request.stream_plan_id)
                    .await?,
            )?;
            let registered_at = db.clock().await? / 1_000_000_000;
            let paper = InternalPaperPlan {
                schema: "internal-paper-plan/1".into(),
                strategy_id: identity("strategy/1", &request.strategy)
                    .map_err(anyhow::Error::msg)?,
                calendar_id: identity("session-calendar/1", &request.calendar)
                    .map_err(anyhow::Error::msg)?,
                registered_at,
                decisions: request.decisions,
                expires_at: request.expires_at,
                maximum_look_delay_seconds: request.maximum_look_delay_seconds,
                maximum_bar_age_seconds: request.maximum_bar_age_seconds,
                initial_cash_micros: request.initial_cash_micros,
                sleeve_capital_micros: request.sleeve_capital_micros,
                portfolio_policy: request.portfolio_policy,
                model: request.model,
            };
            let seed = identity(
                "prospective-paper-seed/1",
                &json!({"stream":request.stream_plan_id,"paper":paper,"build":s.build_digest}),
            )
            .map_err(anyhow::Error::msg)?;
            let definition = PortfolioDefinition {
                schema: "internal-paper-portfolio/1".into(),
                name: format!("prospective:{seed}"),
                initial_cash: paper.initial_cash_micros,
                policy: paper.portfolio_policy.clone(),
            };
            let f = Freeze {
                schema: "prospective-paper-session/1".into(),
                stream_plan_id: request.stream_plan_id,
                stream_definition,
                calendar: request.calendar,
                strategy: request.strategy,
                paper,
                maximum_processing_seconds: request.maximum_processing_seconds,
                portfolio_id: definition.id()?,
                portfolio_definition: definition.clone(),
                build_hash: s.build_digest.clone(),
            };
            f.validate(registered_at)?;
            // Empty replay validates the full strategy and model before any
            // portfolio or plan is admitted. The first scheduled look is future.
            internal_paper::run(
                &f.paper,
                &f.strategy,
                &f.calendar,
                &[],
                &[internal_paper::PaperTick {
                    at: registered_at,
                    observation_prefix_len: 0,
                }],
            )
            .map_err(anyhow::Error::msg)?;
            let id = db.register(&serde_json::to_value(&f)?, definition).await?;
            db.status(&id).await
        }
        Command::Step { plan } => step(&plan, s).await,
        Command::Status { plan } => db.status(&plan).await,
        Command::Stop { plan } => {
            let gate = db.gate(&plan).await?;
            let result = db.stop(&plan, "operator_stopped").await;
            gate.close().await?;
            result?;
            db.status(&plan).await
        }
        Command::Run {
            plan,
            max_ticks,
            max_wall_seconds,
            poll_seconds,
        } => {
            if !(1..=100).contains(&max_ticks)
                || !(1..=3600).contains(&max_wall_seconds)
                || !(1..=60).contains(&poll_seconds)
            {
                bail!("prospective run requires finite tick, wall and polling bounds");
            }
            let started = Instant::now();
            let prior = db.ticks(&plan).await?;
            let registered: Freeze = serde_json::from_value(db.plan(&plan).await?)?;
            let last_second = prior
                .last()
                .map(|t| t.core().at)
                .unwrap_or(registered.paper.registered_at);
            if db.clock().await? / 1_000_000_000 <= last_second {
                tokio::time::sleep(
                    Duration::from_secs(1).min(Duration::from_secs(max_wall_seconds)),
                )
                .await;
            }
            let mut completed = 0;
            while completed < max_ticks && started.elapsed() < Duration::from_secs(max_wall_seconds)
            {
                if db.ended(&plan).await? {
                    break;
                }
                step(&plan, s).await?;
                completed += 1;
                if db.ended(&plan).await? || completed >= max_ticks {
                    break;
                }
                let remaining =
                    Duration::from_secs(max_wall_seconds).saturating_sub(started.elapsed());
                if remaining.is_zero() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(poll_seconds).min(remaining)).await;
            }
            let mut status = db.status(&plan).await?;
            status["process_ticks"] = json!(completed);
            status["process_bound_reached"] = json!(
                completed >= max_ticks
                    || started.elapsed() >= Duration::from_secs(max_wall_seconds)
            );
            Ok(status)
        }
    }
}
