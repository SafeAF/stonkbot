//! Frozen, retrospective observation-to-signal replay; metadata-only stdout.
use crate::{market_stream, service::Service, store};
use anyhow::{bail, Context, Result};
use clap::Subcommand;
use quant_app::{
    market_stream::StreamStore,
    observed::{FrozenFrame, ObservedStore},
};
use quant_core::{
    calendar::Calendar,
    identity::{canonical, identity, valid_digest},
    market_bars::{reduce, FiveMinuteRequest},
    observed_strategy::{run, DecisionStatus, ObservedReplayPlan},
    strategy::Strategy,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Subcommand)]
pub enum Command {
    Register { input: PathBuf },
    Run { plan: String },
    Show { plan: String },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    stream_plan_id: String,
    calendar: Calendar,
    strategy: Strategy,
    decisions: Vec<i64>,
    maximum_bar_age_seconds: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Freeze {
    schema: String,
    stream_plan_id: String,
    stream_definition: market_stream::Plan,
    request: Request,
    replay: ObservedReplayPlan,
    frozen_at_ns: i64,
    build_hash: String,
    frames: Vec<FrozenFrame>,
}
fn clock_ns() -> Result<i64> {
    i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos())
        .context("observation replay clock overflow")
}
fn replay_plan(request: &Request, frozen_at: i64) -> Result<ObservedReplayPlan> {
    Ok(ObservedReplayPlan {
        schema: "observed-strategy-plan/1".into(),
        strategy_id: identity("strategy/1", &request.strategy).map_err(anyhow::Error::msg)?,
        calendar_id: identity("session-calendar/1", &request.calendar)
            .map_err(anyhow::Error::msg)?,
        frozen_at,
        decisions: request.decisions.clone(),
        maximum_bar_age_seconds: request.maximum_bar_age_seconds,
    })
}
impl Freeze {
    fn reduction_request(&self) -> FiveMinuteRequest {
        FiveMinuteRequest {
            schema: "observed-five-minute-request/1".into(),
            symbols: self.stream_definition.symbols.clone(),
            calendar: self.request.calendar.clone(),
        }
    }
    fn validate(&self, now: i64) -> Result<()> {
        // Check current rights before any source-object read, even on repeats.
        self.stream_definition.validate(now, false)?;
        self.reduction_request()
            .validate(now)
            .map_err(anyhow::Error::msg)?;
        self.request
            .strategy
            .check_evaluation_budget(self.request.decisions.len())
            .map_err(anyhow::Error::msg)?;
        self.replay.validate().map_err(anyhow::Error::msg)?;
        if self.schema != "observed-replay-freeze/1"
            || self.request.schema != "observed-replay-request/1"
            || !valid_digest(&self.build_hash)
            || !valid_digest(&self.stream_plan_id)
            || self.stream_plan_id != self.request.stream_plan_id
            || identity("market-stream-plan/1", &self.stream_definition)
                .map_err(anyhow::Error::msg)?
                != self.stream_plan_id
            || self.frozen_at_ns < 0
            || self.frozen_at_ns / 1_000_000_000 != self.replay.frozen_at
            || self.replay.frozen_at > now
            || canonical(&self.replay).map_err(anyhow::Error::msg)?
                != canonical(&replay_plan(&self.request, self.replay.frozen_at)?)
                    .map_err(anyhow::Error::msg)?
            || self.request.calendar.sessions.len() > 32
            || self.request.strategy.frequency != quant_core::data::Frequency::FiveMinute
            || self
                .request
                .strategy
                .universe
                .iter()
                .any(|s| !self.stream_definition.symbols.contains(s))
            || self.frames.is_empty()
            || self.frames.len() > 10000
        {
            bail!("invalid bounded frozen observation replay plan");
        }
        let mut observations = 0usize;
        let mut bytes = 0usize;
        let mut previous: Option<&FrozenFrame> = None;
        for f in &self.frames {
            if !valid_digest(&f.attempt_id)
                || !valid_digest(&f.raw_hash)
                || f.ordinal < 1
                || f.ordinal > 8
                || f.sequence < 1
                || f.received_at_ns < 0
                || f.received_at_ns > self.frozen_at_ns
                || f.received_at_ns / 1_000_000_000 < self.stream_definition.not_before
                || f.received_at_ns / 1_000_000_000 >= self.stream_definition.expires_at
                || f.bytes < 0
                || f.bytes as usize > self.stream_definition.max_frame_bytes
                || f.observations < 0
                || f.observations > 1024
                || (f.observations > 0
                    && (f.disposition != "observations"
                        || !f.normalized_hash.as_deref().is_some_and(valid_digest)))
                || (f.observations == 0
                    && (f.normalized_hash.is_some()
                        || !["control", "rejected"].contains(&f.disposition.as_str())))
            {
                bail!("invalid frozen observation frame receipt");
            }
            if let Some(p) = previous {
                if f.received_at_ns < p.received_at_ns
                    || (f.ordinal == p.ordinal
                        && (f.attempt_id != p.attempt_id || f.sequence != p.sequence + 1))
                    || (f.ordinal != p.ordinal && (f.ordinal <= p.ordinal || f.sequence != 1))
                {
                    bail!("frozen observation receipts are not a monotonic prefix");
                }
            } else if f.sequence != 1 {
                bail!("frozen observation receipt prefix starts late");
            }
            observations = observations
                .checked_add(f.observations as usize)
                .context("observation count overflow")?;
            bytes = bytes
                .checked_add(f.bytes as usize)
                .context("frame byte count overflow")?;
            previous = Some(f);
        }
        if observations == 0
            || observations > 100000
            || observations > self.stream_definition.max_observations as usize
            || bytes > self.stream_definition.max_total_bytes as usize
            || self.frames.len() > self.stream_definition.max_frames as usize
        {
            bail!("frozen observation replay exceeds source resource bounds");
        }
        Ok(())
    }
}

pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    let registry = ObservedStore::new(s.registry.pool());
    match command {
        Command::Register { input } => {
            let bytes = store::read_bounded_limit(&input, 262144)?;
            let request: Request = store::json(&bytes)?;
            if !valid_digest(&request.stream_plan_id) {
                bail!("invalid observed source plan identity");
            }
            let stream_definition = serde_json::from_value(
                StreamStore::new(s.registry.pool())
                    .plan(&request.stream_plan_id)
                    .await?,
            )?;
            let frames = registry.frames(&request.stream_plan_id, 10001).await?;
            let frozen_at_ns = clock_ns()?;
            let freeze = Freeze {
                schema: "observed-replay-freeze/1".into(),
                stream_plan_id: request.stream_plan_id.clone(),
                stream_definition,
                replay: replay_plan(&request, frozen_at_ns / 1_000_000_000)?,
                request,
                frozen_at_ns,
                build_hash: s.build_digest.clone(),
                frames,
            };
            freeze.validate(store::now())?;
            let id = registry.register(&serde_json::to_value(freeze)?).await?;
            registry.show(&id).await
        }
        Command::Show { plan } => registry.show(&plan).await,
        Command::Run { plan } => {
            let freeze: Freeze = serde_json::from_value(registry.plan(&plan).await?)?;
            freeze.validate(store::now())?;
            if freeze.build_hash != s.build_digest {
                bail!("frozen replay requires the exact registration binary; register new inputs for another build");
            }
            registry
                .verify_prefix(&freeze.stream_plan_id, &freeze.frames)
                .await?;
            let mut minutes = Vec::new();
            for frame in &freeze.frames {
                if let Some(normalized) = &frame.normalized_hash {
                    minutes.extend(
                        market_stream::verified_frame(
                            s,
                            &freeze.stream_definition,
                            normalized,
                            &frame.raw_hash,
                            frame.received_at_ns,
                            i64::from(frame.observations),
                            i64::from(frame.bytes),
                        )
                        .map_err(|_| {
                            anyhow::anyhow!("retained observation frame verification failed")
                        })?,
                    );
                }
            }
            let request = freeze.reduction_request();
            let timeline = reduce(&request, &minutes, store::now()).map_err(anyhow::Error::msg)?;
            let report = run(
                &freeze.replay,
                &freeze.request.strategy,
                &freeze.request.calendar,
                &timeline,
            )
            .map_err(anyhow::Error::msg)?;
            let ready = report
                .decisions
                .iter()
                .filter(|d| d.status == DecisionStatus::Ready)
                .count();
            freeze.validate(store::now())?;
            let timeline_hash = s
                .store
                .publish(&canonical(&timeline).map_err(anyhow::Error::msg)?)?;
            let result = json!({"schema":"observed-replay-result/1","frozen_plan_id":plan,"timeline_hash":timeline_hash,"report":report,"source_license":freeze.stream_definition.license,"calendar_license":freeze.request.calendar.license,"retrospective":true,"prospective_evidence":false,"price_adjustment":"unadjusted","corporate_actions_applied":false,"known_coverage_gaps":true,"continuous_transport_established":false,"qualified":false,"live_eligible":false});
            freeze.validate(store::now())?;
            let result_hash = s
                .store
                .publish(&canonical(&result).map_err(anyhow::Error::msg)?)?;
            freeze.validate(store::now())?;
            registry
                .record(
                    &plan,
                    &result_hash,
                    &timeline_hash,
                    &s.build_digest,
                    (freeze.replay.decisions.len(), ready),
                )
                .await
        }
    }
}
