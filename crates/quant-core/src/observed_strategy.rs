//! Retrospective, causal signal replay. Allocation records are metadata only.
//! This module has no financial ledger, holdings, order, or broker capability.
use crate::{
    calendar::Calendar,
    data::{Bar, Frequency},
    identity::{identity, valid_digest},
    market_bars::{snapshot_as_of, FiveMinuteTimeline},
    strategy::{AsOf, Condition, Expr, Strategy, Truth},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const SECOND_NS: i64 = 1_000_000_000;
const BAR_SECONDS: i64 = 300;
const MAX_DECISIONS: usize = 1_000;
const MAX_SELECTED_REFERENCES: usize = 1_000_000;
const MAX_TIMELINE_DECISION_WORK: usize = 5_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedReplayPlan {
    pub schema: String,
    pub strategy_id: String,
    pub calendar_id: String,
    /// Registration of immutable retrospective inputs, not preregistration.
    pub frozen_at: i64,
    /// UTC seconds. The schedule is independent of observation arrivals.
    pub decisions: Vec<i64>,
    pub maximum_bar_age_seconds: i64,
}
impl ObservedReplayPlan {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "observed-strategy-plan/1"
            || !valid_digest(&self.strategy_id)
            || !valid_digest(&self.calendar_id)
            || self.frozen_at < 0
            || self.frozen_at.checked_mul(SECOND_NS).is_none()
            || self.decisions.is_empty()
            || self.decisions.len() > MAX_DECISIONS
            || self
                .decisions
                .iter()
                .any(|at| *at < 0 || *at > self.frozen_at)
            || self.decisions.windows(2).any(|w| w[0] >= w[1])
            || !(1..=86_400).contains(&self.maximum_bar_age_seconds)
        {
            return Err("invalid bounded retrospective decision schedule or identities".into());
        }
        Ok(())
    }
    pub fn id(&self) -> Result<String, String> {
        self.validate()?;
        identity("observed-strategy-plan/1", self)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DecisionStatus {
    Ready,
    Blocked,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SignalTruth {
    True,
    False,
    Missing,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DecisionBlocker {
    pub code: String,
    pub symbol: Option<String>,
    pub expected_end: Option<i64>,
    pub detail: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SelectedVersion {
    pub version_id: String,
    pub symbol: String,
    pub start: i64,
    pub end: i64,
    /// Exact receipt of the complete causal aggregate.
    pub captured_at_ns: i64,
    /// Conservative second-resolution projection, floor(receipt / 1e9) + 1.
    pub available_at: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AllocationIntent {
    pub schema: String,
    pub symbol: String,
    pub target_bps: u32,
    pub metadata_only: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DecisionReplay {
    pub id: String,
    pub plan_id: String,
    pub strategy_id: String,
    pub calendar_id: String,
    pub at: i64,
    pub status: DecisionStatus,
    pub truth: SignalTruth,
    pub target_bps: Option<u32>,
    pub blockers: Vec<DecisionBlocker>,
    pub selected_versions: Vec<SelectedVersion>,
    pub allocation_intents: Vec<AllocationIntent>,
    pub previous_decision_id: Option<String>,
}
impl DecisionReplay {
    /// Deliberately excludes future timeline rows and whole-report identity.
    pub fn content_id(&self) -> Result<String, String> {
        identity(
            "observed-strategy-decision/1",
            &(
                &self.plan_id,
                &self.strategy_id,
                &self.calendar_id,
                self.at,
                self.status,
                self.truth,
                self.target_bps,
                &self.blockers,
                &self.selected_versions,
                &self.allocation_intents,
                &self.previous_decision_id,
            ),
        )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedReplayReport {
    pub schema: String,
    pub scope: String,
    pub plan_id: String,
    pub strategy_id: String,
    pub calendar_id: String,
    pub source_request_id: String,
    pub source_timeline_id: String,
    pub decisions: Vec<DecisionReplay>,
    pub holdings_simulated: bool,
    pub max_holding_bars_simulated: bool,
    pub broker_authority: bool,
    pub qualified: bool,
    pub live_eligible: bool,
}
impl ObservedReplayReport {
    pub fn id(&self) -> Result<String, String> {
        identity("observed-strategy-replay/1", self)
    }
}

fn expression_warmup(expr: &Expr, required: &mut BTreeMap<String, usize>) {
    let value = match expr {
        Expr::Close { symbol, lag } => Some((symbol, lag + 1)),
        Expr::Sma { symbol, window } => Some((symbol, *window)),
        Expr::Return { symbol, window } | Expr::Volatility { symbol, window } => {
            Some((symbol, window + 1))
        }
        Expr::Constant { .. } => None,
        Expr::Add { left, right }
        | Expr::Subtract { left, right }
        | Expr::Multiply { left, right }
        | Expr::Divide { left, right } => {
            expression_warmup(left, required);
            expression_warmup(right, required);
            None
        }
    };
    if let Some((symbol, count)) = value {
        required
            .entry(symbol.clone())
            .and_modify(|old| *old = (*old).max(count))
            .or_insert(count);
    }
}
fn condition_warmup(condition: &Condition, required: &mut BTreeMap<String, usize>) {
    match condition {
        Condition::Gt { left, right } | Condition::Lt { left, right } => {
            expression_warmup(left, required);
            expression_warmup(right, required);
        }
        Condition::And { left, right } | Condition::Or { left, right } => {
            condition_warmup(left, required);
            condition_warmup(right, required);
        }
        Condition::Not { value } => condition_warmup(value, required),
    }
}
fn blocker(code: &str, symbol: Option<&str>, end: Option<i64>, detail: &str) -> DecisionBlocker {
    DecisionBlocker {
        code: code.into(),
        symbol: symbol.map(str::to_owned),
        expected_end: end,
        detail: detail.into(),
    }
}

/// Evaluate each immutable scheduled decision against its own strict receipt
/// prefix. An unavailable input emits no allocation metadata and never means
/// target zero, liquidation, or an instruction to change existing holdings.
pub fn run(
    plan: &ObservedReplayPlan,
    strategy: &Strategy,
    calendar: &Calendar,
    timeline: &FiveMinuteTimeline,
) -> Result<ObservedReplayReport, String> {
    let plan_id = plan.id()?;
    strategy.check_evaluation_budget(plan.decisions.len())?;
    // Snapshot selection reconstructs every declared calendar bucket even
    // when the timeline is sparse. Count those buckets before allocating one
    // snapshot, including each partial final interval in the source grid.
    let intervals = timeline.request.calendar.sessions.iter().try_fold(
        0usize,
        |total, session| -> Result<usize, String> {
            let duration = session
                .close
                .checked_sub(session.open)
                .filter(|duration| *duration > 0)
                .ok_or("invalid or overflowing replay calendar duration")?;
            let count = duration
                .checked_add(BAR_SECONDS - 1)
                .ok_or("replay calendar grid count overflow")?
                / BAR_SECONDS;
            total
                .checked_add(usize::try_from(count).map_err(|_| "replay grid count overflow")?)
                .ok_or_else(|| "replay grid count overflow".into())
        },
    )?;
    let per_decision = intervals
        .checked_mul(timeline.request.symbols.len())
        .and_then(|grid| grid.checked_add(timeline.versions.len()));
    if per_decision
        .and_then(|work| work.checked_mul(plan.decisions.len()))
        .is_none_or(|work| work > MAX_TIMELINE_DECISION_WORK)
    {
        return Err("replay exceeds five million grid/timeline/decision validation steps".into());
    }
    calendar.validate(plan.frozen_at)?;
    if strategy.frequency != Frequency::FiveMinute
        || identity("strategy/1", strategy)? != plan.strategy_id
        || identity("session-calendar/1", calendar)? != plan.calendar_id
        || identity("session-calendar/1", &timeline.request.calendar)? != plan.calendar_id
    {
        return Err("replay requires the exact five-minute strategy and frozen calendar".into());
    }
    let mut required: BTreeMap<String, usize> = strategy
        .universe
        .iter()
        .map(|symbol| (symbol.clone(), 1))
        .collect();
    condition_warmup(&strategy.signal, &mut required);
    let mut decisions = Vec::<DecisionReplay>::new();
    let mut selected_count = 0usize;
    for at in &plan.decisions {
        let decision_ns = at
            .checked_mul(SECOND_NS)
            .ok_or("decision nanosecond conversion overflow")?;
        let snapshot = snapshot_as_of(timeline, decision_ns)?;
        let mut decision = DecisionReplay {
            id: String::new(),
            plan_id: plan_id.clone(),
            strategy_id: plan.strategy_id.clone(),
            calendar_id: plan.calendar_id.clone(),
            at: *at,
            status: DecisionStatus::Blocked,
            truth: SignalTruth::Missing,
            target_bps: None,
            blockers: vec![],
            selected_versions: vec![],
            allocation_intents: vec![],
            previous_decision_id: decisions.last().map(|d| d.id.clone()),
        };
        let mut history = BTreeMap::<String, Vec<Bar>>::new();
        if let Some(session) = calendar
            .sessions
            .iter()
            // Adjacent sessions can share a close/open instant. The new
            // session's opening boundary takes precedence and resets warmup.
            .rev()
            .find(|s| s.open <= *at && *at <= s.close)
        {
            let expected_end = session.open + (*at - session.open) / BAR_SECONDS * BAR_SECONDS;
            if expected_end == session.open {
                decision.blockers.push(blocker(
                    "no_completed_full_bucket",
                    None,
                    None,
                    "the session has not completed its first full five-minute interval",
                ));
            } else {
                let visible: BTreeMap<_, _> = snapshot
                    .versions
                    .iter()
                    .map(|version| ((version.bar.symbol.as_str(), version.bar.end), version))
                    .collect();
                for (symbol, needed) in &required {
                    if *at - expected_end > plan.maximum_bar_age_seconds {
                        decision.blockers.push(blocker(
                            "stale_latest_expected_bucket",
                            Some(symbol),
                            Some(expected_end),
                            "the latest completed session grid exceeds the frozen age bound",
                        ));
                    }
                    let available_slots = ((expected_end - session.open) / BAR_SECONDS) as usize;
                    if *needed > available_slots {
                        decision.blockers.push(blocker(
                            "insufficient_same_session_warmup",
                            Some(symbol),
                            Some(expected_end),
                            "indicator warmup cannot cross the session opening boundary",
                        ));
                    }
                    // Do not loop over imaginary bars preceding this session.
                    let selected_slots = (*needed).min(available_slots);
                    let first_end = expected_end - (selected_slots as i64 - 1) * BAR_SECONDS;
                    for slot in 0..selected_slots {
                        let end = first_end + slot as i64 * BAR_SECONDS;
                        let Some(version) = visible.get(&(symbol.as_str(), end)) else {
                            decision.blockers.push(blocker(
                                if end == expected_end {
                                    "missing_latest_expected_bucket"
                                } else {
                                    "missing_warmup_bucket"
                                },
                                Some(symbol),
                                Some(end),
                                "no complete causal version exists at this scheduled decision",
                            ));
                            continue;
                        };
                        let available_at = version
                            .available_at_ns
                            .checked_div(SECOND_NS)
                            .and_then(|seconds| seconds.checked_add(1))
                            .ok_or("bar availability conversion overflow")?;
                        if version.available_at_ns >= decision_ns
                            || available_at > *at
                            || version.bar.start != end - BAR_SECONDS
                            || version.bar.session != session.date
                        {
                            return Err(
                                "snapshot violates strict capture or session grid chronology"
                                    .into(),
                            );
                        }
                        let mut bar = version.bar.clone();
                        bar.available_at = available_at;
                        bar.validate(Frequency::FiveMinute)?;
                        history.entry(symbol.clone()).or_default().push(bar);
                        decision.selected_versions.push(SelectedVersion {
                            version_id: version.id()?,
                            symbol: symbol.clone(),
                            start: version.bar.start,
                            end,
                            captured_at_ns: version.available_at_ns,
                            available_at,
                        });
                    }
                }
            }
        } else {
            decision.blockers.push(blocker(
                "outside_declared_session",
                None,
                None,
                "the decision is outside the exact frozen calendar sessions",
            ));
        }
        selected_count = selected_count
            .checked_add(decision.selected_versions.len())
            .ok_or("replay selected-reference count overflow")?;
        if selected_count > MAX_SELECTED_REFERENCES {
            return Err("replay exceeds one million selected version references".into());
        }
        if decision.blockers.is_empty() {
            // Use the common interpreter, including its explicit missing truth
            // table and finite arithmetic checks. No second signal evaluator.
            match strategy.signal.eval(&AsOf {
                cutoff: *at,
                history: &history,
            }) {
                Ok(Truth::True) => {
                    decision.truth = SignalTruth::True;
                    decision.target_bps = Some(strategy.on_true_bps);
                }
                Ok(Truth::False) => {
                    decision.truth = SignalTruth::False;
                    decision.target_bps = Some(strategy.on_false_bps);
                }
                Ok(Truth::Missing) => decision.blockers.push(blocker(
                    "missing_signal",
                    None,
                    None,
                    "the common strategy evaluator returned missing",
                )),
                Err(reason) => {
                    decision
                        .blockers
                        .push(blocker("signal_evaluation_failed", None, None, &reason))
                }
            }
        }
        if let Some(target) = decision.target_bps {
            decision.status = DecisionStatus::Ready;
            for symbol in &strategy.universe {
                decision.allocation_intents.push(AllocationIntent {
                    schema: "observed-allocation-intent/1".into(),
                    symbol: symbol.clone(),
                    target_bps: target / strategy.universe.len() as u32,
                    metadata_only: true,
                });
            }
        }
        decision.id = decision.content_id()?;
        decisions.push(decision);
    }
    Ok(ObservedReplayReport {
        schema: "observed-strategy-replay/1".into(),
        scope: "retrospective_signal_only".into(),
        plan_id,
        strategy_id: plan.strategy_id.clone(),
        calendar_id: plan.calendar_id.clone(),
        source_request_id: timeline.request_id.clone(),
        source_timeline_id: identity("observed-five-minute-timeline/1", timeline)?,
        decisions,
        holdings_simulated: false,
        max_holding_bars_simulated: false,
        broker_authority: false,
        qualified: false,
        live_eligible: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        calendar::Session,
        data::LicenseDeclaration,
        identity::canonical,
        market_bars::{reduce, FiveMinuteRequest},
        market_stream::{MinuteKind, MinuteObservation, MINUTE_NS},
        strategy::Unit,
    };

    fn calendar() -> Calendar {
        Calendar {
            schema: "session-calendar/1".into(),
            name: "synthetic non-UTC-five-minute-anchor".into(),
            timezone_reference: "UTC synthetic".into(),
            source_reference: "synthetic oracle fixture".into(),
            license: LicenseDeclaration {
                source: "synthetic".into(),
                reference: "test fixture".into(),
                permitted_use: "research".into(),
                storage_permitted: true,
                research_permitted: true,
                ai_use_permitted: false,
                redistribution_permitted: false,
                expires_at: None,
            },
            sessions: vec![Session {
                date: "1970-01-01".into(),
                open: 120,
                close: 2520,
            }],
        }
    }
    fn strategy() -> Strategy {
        Strategy {
            schema: "strategy/1".into(),
            name: "same common signal evaluator".into(),
            frequency: Frequency::FiveMinute,
            universe: vec!["AAA".into()],
            signal: Condition::Gt {
                left: Expr::Close {
                    symbol: "AAA".into(),
                    lag: 0,
                },
                right: Expr::Sma {
                    symbol: "AAA".into(),
                    window: 2,
                },
            },
            on_true_bps: 7000,
            on_false_bps: 0,
            max_holding_bars: Some(2),
        }
    }
    fn plan(strategy: &Strategy, calendar: &Calendar, decisions: Vec<i64>) -> ObservedReplayPlan {
        ObservedReplayPlan {
            schema: "observed-strategy-plan/1".into(),
            strategy_id: identity("strategy/1", strategy).unwrap(),
            calendar_id: identity("session-calendar/1", calendar).unwrap(),
            frozen_at: 100_000,
            decisions,
            maximum_bar_age_seconds: 300,
        }
    }
    fn minutes(bucket: usize, close: i128) -> Vec<MinuteObservation> {
        let start_seconds = 120 + bucket as i64 * BAR_SECONDS;
        (0..5)
            .map(|minute| {
                let start = start_seconds * SECOND_NS + minute * MINUTE_NS;
                MinuteObservation {
                    schema: "minute-observation/1".into(),
                    symbol: "AAA".into(),
                    event_at_ns: start,
                    captured_at_ns: start + MINUTE_NS + SECOND_NS / 2,
                    open_micros: close,
                    high_micros: close,
                    low_micros: close,
                    close_micros: close,
                    volume: 10,
                    kind: MinuteKind::Original,
                    raw_hash: format!("{:064x}", bucket * 5 + minute as usize + 1),
                }
            })
            .collect()
    }
    fn timeline(calendar: &Calendar, observations: &[MinuteObservation]) -> FiveMinuteTimeline {
        reduce(
            &FiveMinuteRequest {
                schema: "observed-five-minute-request/1".into(),
                symbols: vec!["AAA".into()],
                calendar: calendar.clone(),
            },
            observations,
            100_000,
        )
        .unwrap()
    }

    #[test]
    fn session_anchor_strict_capture_and_shared_signal_have_exact_decision_boundaries() {
        let calendar = calendar();
        let strategy = strategy();
        let mut observations = minutes(0, 10_000_000);
        observations.extend(minutes(1, 12_000_000));
        let p = plan(
            &strategy,
            &calendar,
            vec![119, 120, 420, 421, 720, 721, 2520, 2521],
        );
        let report = run(
            &p,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        assert_eq!(report.scope, "retrospective_signal_only");
        assert!(!report.holdings_simulated && !report.max_holding_bars_simulated);
        assert!(!report.broker_authority && !report.qualified && !report.live_eligible);
        for (index, code) in [
            (0, "outside_declared_session"),
            (1, "no_completed_full_bucket"),
            (2, "missing_latest_expected_bucket"),
            (3, "insufficient_same_session_warmup"),
            (4, "missing_latest_expected_bucket"),
            (6, "missing_latest_expected_bucket"),
            (7, "outside_declared_session"),
        ] {
            let decision = &report.decisions[index];
            assert_eq!(decision.status, DecisionStatus::Blocked);
            assert!(decision.blockers.iter().any(|b| b.code == code));
            assert_eq!(decision.target_bps, None);
            assert!(decision.allocation_intents.is_empty());
        }
        let ready = &report.decisions[5];
        assert_eq!(ready.status, DecisionStatus::Ready);
        assert_eq!(ready.truth, SignalTruth::True);
        assert_eq!(ready.target_bps, Some(7000));
        assert_eq!(ready.selected_versions.len(), 2);
        assert_eq!(ready.selected_versions[0].end, 420);
        assert_eq!(ready.selected_versions[1].end, 720);
        assert_eq!(ready.selected_versions[1].available_at, 721);
        assert_eq!(ready.allocation_intents[0].target_bps, 7000);
        assert!(ready.allocation_intents[0].metadata_only);
        for decision in &report.decisions {
            assert_eq!(decision.id, decision.content_id().unwrap());
        }
        assert_eq!(
            report.decisions[1].previous_decision_id,
            Some(report.decisions[0].id.clone())
        );
    }

    #[test]
    fn appended_revision_and_future_poison_cannot_rewrite_prior_decision_prefix() {
        let calendar = calendar();
        let strategy = strategy();
        let p = plan(&strategy, &calendar, vec![721, 800, 801, 1021]);
        let mut observations = minutes(0, 10_000_000);
        observations.extend(minutes(1, 12_000_000));
        let before = run(
            &p,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        let mut revision = observations.last().unwrap().clone();
        revision.kind = MinuteKind::Revision;
        revision.captured_at_ns = 800 * SECOND_NS;
        revision.low_micros = 8_000_000;
        revision.close_micros = 8_000_000;
        revision.raw_hash = "e".repeat(64);
        observations.push(revision);
        // A large, valid future value must not enter a past AsOf view.
        observations.extend(minutes(2, 1_000_000_000_000_000_000));
        observations.reverse();
        let after = run(
            &p,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        assert_eq!(before.decisions[..2], after.decisions[..2]);
        assert_eq!(after.decisions[2].truth, SignalTruth::False);
        assert_eq!(after.decisions[2].target_bps, Some(0));
        assert_eq!(after.decisions[2].allocation_intents[0].target_bps, 0);
        assert!(after.decisions[2].allocation_intents[0].metadata_only);
        assert_eq!(before.decisions[3].target_bps, None);
        assert_eq!(after.decisions[3].truth, SignalTruth::True);
        assert_ne!(before.source_timeline_id, after.source_timeline_id);
        assert_ne!(before.id().unwrap(), after.id().unwrap());
        // An input permutation and exact duplicate do not change the timeline
        // or signal metadata; receipt order is not supplied by vector order.
        let duplicate = observations[0].clone();
        observations.sort_by_key(|o| o.captured_at_ns);
        observations.push(duplicate);
        let permuted = run(
            &p,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        assert_eq!(
            canonical(&after.decisions).unwrap(),
            canonical(&permuted.decisions).unwrap()
        );
    }

    #[test]
    fn later_numerical_block_keeps_the_prior_prefix_and_cannot_reuse_an_obsolete_bar() {
        let calendar = calendar();
        let strategy = strategy();
        let p = plan(&strategy, &calendar, vec![721, 800, 801]);
        let mut observations = minutes(0, 10_000_000);
        observations.extend(minutes(1, 12_000_000));
        let before = run(
            &p,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        let mut overflow = observations[5].clone();
        overflow.kind = MinuteKind::Revision;
        overflow.captured_at_ns = 800 * SECOND_NS;
        overflow.volume = u64::MAX;
        overflow.raw_hash = "f".repeat(64);
        observations.push(overflow);
        let after = run(
            &p,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        assert_eq!(before.decisions[..2], after.decisions[..2]);
        let blocked = &after.decisions[2];
        assert_eq!(blocked.status, DecisionStatus::Blocked);
        assert!(blocked
            .blockers
            .iter()
            .any(|b| b.code == "missing_latest_expected_bucket"));
        assert_eq!(blocked.target_bps, None);
        assert!(blocked.allocation_intents.is_empty());
    }

    #[test]
    fn every_allocation_symbol_needs_observations_and_equal_weight_rounding_is_metadata() {
        let calendar = calendar();
        let mut strategy = strategy();
        strategy.universe = vec!["AAA".into(), "BBB".into()];
        strategy.on_true_bps = 7001;
        let p = plan(&strategy, &calendar, vec![721]);
        let mut observations = minutes(0, 10_000_000);
        observations.extend(minutes(1, 12_000_000));
        let request = FiveMinuteRequest {
            schema: "observed-five-minute-request/1".into(),
            symbols: strategy.universe.clone(),
            calendar: calendar.clone(),
        };
        let missing = reduce(&request, &observations, p.frozen_at).unwrap();
        let report = run(&p, &strategy, &calendar, &missing).unwrap();
        assert!(report.decisions[0]
            .blockers
            .iter()
            .any(|b| b.symbol.as_deref() == Some("BBB")));
        assert!(report.decisions[0].allocation_intents.is_empty());
        let mut bbb = minutes(1, 9_000_000);
        for observation in &mut bbb {
            observation.symbol = "BBB".into();
        }
        observations.extend(bbb);
        let complete = reduce(&request, &observations, p.frozen_at).unwrap();
        let report = run(&p, &strategy, &calendar, &complete).unwrap();
        let ready = &report.decisions[0];
        assert_eq!(ready.target_bps, Some(7001));
        assert_eq!(ready.allocation_intents.len(), 2);
        assert_eq!(
            ready
                .allocation_intents
                .iter()
                .map(|i| i.target_bps)
                .sum::<u32>(),
            7000
        );
        assert!(ready.allocation_intents.iter().all(|i| i.metadata_only));
    }

    #[test]
    fn missing_latest_grid_and_gapped_warmup_override_boolean_short_circuit() {
        let calendar = calendar();
        let mut strategy = strategy();
        strategy.signal = Condition::Or {
            left: Box::new(Condition::Gt {
                left: Expr::Constant {
                    value: "2".into(),
                    unit: Unit::Ratio,
                },
                right: Expr::Constant {
                    value: "1".into(),
                    unit: Unit::Ratio,
                },
            }),
            right: Box::new(strategy.signal.clone()),
        };
        let mut observations = minutes(0, 10_000_000);
        observations.extend(minutes(2, 12_000_000));
        let p = plan(&strategy, &calendar, vec![1021, 1321]);
        let report = run(
            &p,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        assert!(report.decisions[0]
            .blockers
            .iter()
            .any(|b| b.code == "missing_warmup_bucket"));
        assert!(report.decisions[1]
            .blockers
            .iter()
            .any(|b| b.code == "missing_latest_expected_bucket"));
        assert!(report
            .decisions
            .iter()
            .all(|d| d.target_bps.is_none() && d.allocation_intents.is_empty()));
    }

    #[test]
    fn exact_second_receipt_is_not_visible_until_the_following_second() {
        let calendar = calendar();
        let mut strategy = strategy();
        strategy.signal = Condition::Gt {
            left: Expr::Close {
                symbol: "AAA".into(),
                lag: 0,
            },
            right: Expr::Constant {
                value: "1".into(),
                unit: Unit::Price,
            },
        };
        let mut observations = minutes(0, 10_000_000);
        observations.last_mut().unwrap().captured_at_ns = 421 * SECOND_NS;
        let p = plan(&strategy, &calendar, vec![421, 422]);
        let report = run(
            &p,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        assert_eq!(report.decisions[0].target_bps, None);
        assert_eq!(report.decisions[1].target_bps, Some(7000));
        assert_eq!(report.decisions[1].selected_versions[0].available_at, 422);
    }

    #[test]
    fn next_session_resets_warmup_and_stale_or_failed_signal_emits_no_intent() {
        let mut calendar = calendar();
        calendar.sessions.push(Session {
            date: "1970-01-02".into(),
            open: 86_520,
            close: 88_920,
        });
        let strategy = strategy();
        let mut observations = minutes(0, 10_000_000);
        observations.extend(minutes(1, 12_000_000));
        let mut next = minutes(0, 15_000_000);
        for minute in &mut next {
            minute.event_at_ns += 86_400 * SECOND_NS;
            minute.captured_at_ns += 86_400 * SECOND_NS;
        }
        observations.extend(next);
        let p = plan(&strategy, &calendar, vec![86_821]);
        let report = run(
            &p,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        assert!(report.decisions[0]
            .blockers
            .iter()
            .any(|b| b.code == "insufficient_same_session_warmup"));
        assert!(report.decisions[0].allocation_intents.is_empty());

        let mut adjacent = calendar.clone();
        adjacent.sessions[0].close = 86_400;
        adjacent.sessions[1].open = 86_400;
        let p = plan(&strategy, &adjacent, vec![86_400]);
        let report = run(
            &p,
            &strategy,
            &adjacent,
            &timeline(&adjacent, &observations),
        )
        .unwrap();
        assert_eq!(
            report.decisions[0].blockers[0].code,
            "no_completed_full_bucket"
        );
        assert!(report.decisions[0].allocation_intents.is_empty());

        let mut stale = plan(&strategy, &calendar, vec![850]);
        stale.maximum_bar_age_seconds = 100;
        let report = run(
            &stale,
            &strategy,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        assert!(report.decisions[0]
            .blockers
            .iter()
            .any(|b| b.code == "stale_latest_expected_bucket"));

        let mut invalid_signal = strategy.clone();
        invalid_signal.signal = Condition::Gt {
            left: Expr::Divide {
                left: Box::new(Expr::Constant {
                    value: "1".into(),
                    unit: Unit::Ratio,
                }),
                right: Box::new(Expr::Constant {
                    value: "0".into(),
                    unit: Unit::Ratio,
                }),
            },
            right: Expr::Constant {
                value: "0".into(),
                unit: Unit::Ratio,
            },
        };
        let p = plan(&invalid_signal, &calendar, vec![721]);
        let report = run(
            &p,
            &invalid_signal,
            &calendar,
            &timeline(&calendar, &observations),
        )
        .unwrap();
        assert_eq!(
            report.decisions[0].blockers[0].code,
            "signal_evaluation_failed"
        );
        assert_eq!(report.decisions[0].target_bps, None);
        assert!(report.decisions[0].allocation_intents.is_empty());
    }

    #[test]
    fn invalid_schedule_identity_frequency_and_unbounded_timestamps_are_rejected() {
        let calendar = calendar();
        let strategy = strategy();
        let observations = minutes(0, 10_000_000);
        let timeline = timeline(&calendar, &observations);
        let mut p = plan(&strategy, &calendar, vec![421]);
        p.decisions = vec![421, 421];
        assert!(run(&p, &strategy, &calendar, &timeline).is_err());
        p.decisions = vec![p.frozen_at + 1];
        assert!(p.validate().is_err());
        p.decisions = vec![-1];
        assert!(p.validate().is_err());
        p.decisions = vec![421];
        p.frozen_at = i64::MAX;
        assert!(p.validate().is_err());
        p.frozen_at = 100_000;
        p.strategy_id = "a".repeat(64);
        assert!(run(&p, &strategy, &calendar, &timeline).is_err());
        let mut daily = strategy.clone();
        daily.frequency = Frequency::Daily;
        let p = plan(&daily, &calendar, vec![421]);
        assert!(run(&p, &daily, &calendar, &timeline).is_err());
    }

    #[test]
    fn sparse_timeline_with_large_legal_calendar_is_rejected_before_grid_reconstruction() {
        use crate::market_bars::BucketVersion;
        let fixture_calendar = calendar();
        let mut calendar = fixture_calendar.clone();
        calendar.sessions = (0..32)
            .map(|day| Session {
                date: if day < 31 {
                    format!("1970-01-{:02}", day + 1)
                } else {
                    "1970-02-01".into()
                },
                open: 120 + day * 86_400,
                close: 120 + (day + 1) * 86_400,
            })
            .collect();
        let request = FiveMinuteRequest {
            schema: "observed-five-minute-request/1".into(),
            symbols: (b'A'..=b'P').map(|c| format!("AA{}", c as char)).collect(),
            calendar: calendar.clone(),
        };
        request.validate(3_000_000).unwrap();
        // Construct only one complete version. In particular, this test does
        // not materialize the 147456-entry missing grid it asks replay to deny.
        let small = timeline(&fixture_calendar, &minutes(0, 10_000_000));
        let mut version = small
            .versions
            .into_iter()
            .find_map(|v| match v {
                BucketVersion::Complete(v) => Some(v),
                BucketVersion::Blocked(_) => None,
            })
            .unwrap();
        version.request_id = request.id().unwrap();
        version.previous_transition = None;
        version.validate().unwrap();
        let sparse = FiveMinuteTimeline {
            schema: "observed-five-minute-timeline/1".into(),
            request_id: request.id().unwrap(),
            request,
            versions: vec![BucketVersion::Complete(version)],
            missing_intervals: vec![],
            out_of_session_observation_ids: vec![],
            partial_bucket_observation_ids: vec![],
            exact_duplicates_reused: 0,
            qualified: false,
            live_eligible: false,
            continuous_coverage_established: false,
        };
        let strategy = strategy();
        let mut p = plan(&strategy, &calendar, (421..1421).collect());
        p.frozen_at = 3_000_000;
        let error = run(&p, &strategy, &calendar, &sparse).unwrap_err();
        assert!(error.contains("five million grid/timeline/decision"));
    }
}
