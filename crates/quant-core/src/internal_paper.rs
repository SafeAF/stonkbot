//! Bounded prospective internal-paper replay on the existing portfolio ledger.
//! Prices/fills are an explicit inferred model, never native broker executions.
use crate::{
    calendar::Calendar,
    data::Frequency,
    identity::{identity, valid_digest},
    ledger::parse_micros,
    market_bars::{reduce, snapshot_as_of, FiveMinuteRequest},
    market_stream::{MinuteKind, MinuteObservation},
    observed_strategy::{self, DecisionReplay, DecisionStatus, ObservedReplayPlan},
    portfolio::{
        ObservedMark, OrderAllocation, Portfolio, PortfolioEvent, PortfolioPolicy, SharedOrder,
        Target,
    },
    risk::OrderState,
    strategy::Strategy,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const NS: i64 = 1_000_000_000;
pub const STRATEGY_SLEEVE: &str = "strategy";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaperFillModel {
    pub latency_seconds: i64,
    pub order_lifetime_seconds: i64,
    pub spread_bps: u32,
    pub slippage_bps: u32,
    pub price_bound_bps: u32,
    #[serde(with = "crate::ledger::wire")]
    pub fee_micros: i128,
    pub max_participation_bps: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalPaperPlan {
    pub schema: String,
    pub strategy_id: String,
    pub calendar_id: String,
    pub registered_at: i64,
    pub decisions: Vec<i64>,
    pub expires_at: i64,
    pub maximum_look_delay_seconds: i64,
    pub maximum_bar_age_seconds: i64,
    #[serde(with = "crate::ledger::wire")]
    pub initial_cash_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub sleeve_capital_micros: i128,
    pub portfolio_policy: PortfolioPolicy,
    pub model: PaperFillModel,
}
impl InternalPaperPlan {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "internal-paper-plan/1"
            || !valid_digest(&self.strategy_id)
            || !valid_digest(&self.calendar_id)
            || self.registered_at < 0
            || self.expires_at <= self.registered_at
            || self.expires_at.checked_mul(NS).is_none()
            || self.expires_at - self.registered_at > 366 * 86400
            || self.decisions.is_empty()
            || self.decisions.len() > 100
            || self
                .decisions
                .iter()
                .any(|d| *d <= self.registered_at || *d >= self.expires_at)
            || self.decisions.windows(2).any(|w| w[0] >= w[1])
            || !(0..=300).contains(&self.maximum_look_delay_seconds)
            || !(1..=86400).contains(&self.maximum_bar_age_seconds)
            || self.initial_cash_micros <= 0
            || self.sleeve_capital_micros <= 0
            || self.sleeve_capital_micros > self.initial_cash_micros
            || !(0..=300).contains(&self.model.latency_seconds)
            || !(1..=86400).contains(&self.model.order_lifetime_seconds)
            || self.model.spread_bps > 1000
            || self.model.slippage_bps > 1000
            || self.model.price_bound_bps > 5000
            || self.model.price_bound_bps < self.model.spread_bps + self.model.slippage_bps
            || self.model.fee_micros < 0
            || !(1..=10000).contains(&self.model.max_participation_bps)
        {
            return Err("invalid bounded prospective internal-paper plan/model".into());
        }
        Portfolio::new(self.initial_cash_micros, self.portfolio_policy.clone())?;
        Ok(())
    }
    pub fn id(&self) -> Result<String, String> {
        self.validate()?;
        identity("internal-paper-plan/1", self)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PaperTick {
    pub at: i64,
    pub observation_prefix_len: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaperDecision {
    pub slot_id: String,
    pub decision_at: i64,
    pub evaluated_at: i64,
    pub tick_ordinal: usize,
    pub observation_prefix_len: usize,
    pub status: String,
    pub reason: String,
    pub signal: Option<DecisionReplay>,
    pub order_ids: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModeledFill {
    pub id: String,
    pub order_id: String,
    pub source_observation_id: String,
    pub symbol: String,
    pub buy: bool,
    pub quantity: u64,
    #[serde(with = "crate::ledger::wire")]
    pub price_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub fee_micros: i128,
    pub decision_at: i64,
    pub order_created_at: i64,
    pub booked_at: i64,
    pub inferred_interval_start: i64,
    pub inferred_interval_end: i64,
    pub inferred: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalOrder {
    pub id: String,
    pub decision_at: i64,
    pub created_at: i64,
    pub expires_at: i64,
    #[serde(with = "crate::ledger::wire")]
    pub price_limit_micros: i128,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TickReceipt {
    pub ordinal: usize,
    pub tick: PaperTick,
    pub observation_prefix_id: String,
    pub portfolio_snapshot_hash: String,
    pub journal_events: usize,
    pub decisions_processed: usize,
    pub fills: usize,
    pub reserved_cash_micros: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalPaperReport {
    pub schema: String,
    pub plan_id: String,
    pub scope: String,
    pub ticks: Vec<TickReceipt>,
    pub decisions: Vec<PaperDecision>,
    pub orders: BTreeMap<String, InternalOrder>,
    pub modeled_fills: Vec<ModeledFill>,
    pub portfolio: Portfolio,
    pub pending_decisions: Vec<i64>,
    pub expired: bool,
    pub native_fill_parity_established: bool,
    pub qualified: bool,
    pub broker_authority: bool,
    pub live_eligible: bool,
}
impl InternalPaperReport {
    pub fn id(&self) -> Result<String, String> {
        identity("internal-paper-report/1", self)
    }
}

fn add(a: i128, b: i128) -> Result<i128, String> {
    a.checked_add(b).ok_or("paper amount overflow".into())
}
fn adjusted(price: i128, bps: u32, buy: bool) -> Result<i128, String> {
    let numerator = price
        .checked_mul(if buy {
            10000 + bps as i128
        } else {
            10000 - bps as i128
        })
        .ok_or("paper price overflow")?;
    if buy {
        numerator
            .checked_add(9999)
            .map(|n| n / 10000)
            .ok_or("paper price overflow".into())
    } else {
        Ok(numerator / 10000)
    }
}
fn active(state: &OrderState) -> bool {
    matches!(state, OrderState::Acknowledged | OrderState::PartFilled)
}
fn apply(p: &mut Portfolio, id: &str, event: PortfolioEvent) -> Result<(), String> {
    if p.journals.len() >= 5000 {
        return Err("internal paper exceeds 5000 portfolio events".into());
    }
    p.apply(id, event)
}
fn cancel(p: &mut Portfolio, id: &str, base: &str) -> Result<(), String> {
    apply(
        p,
        &identity("paper-cancel-request/1", &(base, id))?,
        PortfolioEvent::RequestCancel {
            order_id: id.into(),
        },
    )?;
    apply(
        p,
        &identity("paper-cancel-confirm/1", &(base, id))?,
        PortfolioEvent::ConfirmCancel {
            order_id: id.into(),
        },
    )
}
fn cancel_due(
    p: &mut Portfolio,
    orders: &BTreeMap<String, InternalOrder>,
    at: i64,
    base: &str,
) -> Result<(), String> {
    let ids: Vec<_> = p
        .orders
        .values()
        .filter(|o| active(&o.state) && orders.get(&o.id).is_some_and(|m| m.expires_at <= at))
        .map(|o| o.id.clone())
        .collect();
    for id in ids {
        cancel(p, &id, base)?;
    }
    Ok(())
}
fn prefix_id(observations: &[MinuteObservation]) -> Result<String, String> {
    identity(
        "internal-paper-observation-prefix/1",
        &observations
            .iter()
            .map(MinuteObservation::id)
            .collect::<Result<Vec<_>, _>>()?,
    )
}

fn make_orders(
    plan: &InternalPaperPlan,
    p: &mut Portfolio,
    decision: &PaperDecision,
    marks: &BTreeMap<String, ObservedMark>,
) -> Result<Vec<InternalOrder>, String> {
    let signal = decision.signal.as_ref().ok_or("ready signal missing")?;
    let slot = &decision.slot_id;
    let at = decision.evaluated_at;
    let old: Vec<_> = p
        .orders
        .values()
        .filter(|o| active(&o.state))
        .map(|o| o.id.clone())
        .collect();
    for id in old {
        cancel(p, &id, slot)?;
    }
    let sleeve = p
        .sleeves
        .get(STRATEGY_SLEEVE)
        .ok_or("paper sleeve absent")?;
    let nav = sleeve.nav(marks, at, p.policy.max_mark_age_seconds)?;
    let mut targets = vec![];
    for intent in &signal.allocation_intents {
        let price = marks
            .get(&intent.symbol)
            .ok_or("decision mark absent")?
            .price;
        let value = nav
            .checked_mul(intent.target_bps as i128)
            .ok_or("target size overflow")?
            / 10000;
        let quantity = u64::try_from(value / price).map_err(|_| "target quantity overflow")?;
        targets.push(Target {
            sleeve: STRATEGY_SLEEVE.into(),
            symbol: intent.symbol.clone(),
            quantity,
            intent_id: identity("paper-target/1", &(slot, &intent.symbol))?,
        });
    }
    apply(
        p,
        &identity("paper-set-targets/1", slot)?,
        PortfolioEvent::SetTargets {
            sleeve: STRATEGY_SLEEVE.into(),
            targets,
        },
    )?;
    for symbol in marks.keys() {
        apply(
            p,
            &identity("paper-net-targets/1", &(slot, symbol))?,
            PortfolioEvent::NetTargets {
                symbol: symbol.clone(),
                mark: marks[symbol].clone(),
                at,
            },
        )?;
    }
    let mut demands = p.unsubmitted_demands()?;
    demands.sort_by(|a, b| (a.buy, &a.symbol, &a.sleeve).cmp(&(b.buy, &b.symbol, &b.sleeve)));
    let mut result = vec![];
    for demand in demands {
        let price = marks
            .get(&demand.symbol)
            .ok_or("reservation mark absent")?
            .price;
        let price_limit = adjusted(price, plan.model.price_bound_bps, demand.buy)?;
        let bound = if demand.buy {
            add(price_limit, plan.model.fee_micros)?
        } else {
            price_limit
        };
        let cash = p.sleeves[STRATEGY_SLEEVE]
            .cash
            .checked_sub(p.reserved_cash()?)
            .ok_or("paper cash reservation mismatch")?;
        let cash_cap = if demand.buy {
            u64::try_from((cash / bound).min(u64::MAX as i128))
                .map_err(|_| "paper cash unavailable")?
        } else if plan.model.fee_micros > 0 {
            u64::try_from((cash / plan.model.fee_micros).min(u64::MAX as i128))
                .map_err(|_| "paper sell fee unavailable")?
        } else {
            u64::MAX
        };
        let ceiling = u64::try_from((p.policy.max_order_micros / bound).min(u64::MAX as i128))
            .map_err(|_| "order ceiling overflow")?;
        let quantity = demand.quantity.min(cash_cap).min(ceiling);
        if quantity == 0 {
            continue;
        }
        let id = identity(
            "internal-paper-order/1",
            &(slot, &demand.symbol, demand.buy),
        )?;
        let order = SharedOrder {
            id: id.clone(),
            symbol: demand.symbol,
            buy: demand.buy,
            bound_micros: bound,
            fee_bound_micros: if demand.buy { 0 } else { plan.model.fee_micros },
            allocations: vec![OrderAllocation {
                sleeve: STRATEGY_SLEEVE.into(),
                intent_id: demand.intent_id,
                quantity,
                filled: 0,
            }],
            state: OrderState::Reserved,
        };
        apply(
            p,
            &identity("paper-reserve/1", &id)?,
            PortfolioEvent::Reserve {
                order,
                marks: marks.clone(),
                at,
            },
        )?;
        apply(
            p,
            &identity("paper-dispatch-model/1", &id)?,
            PortfolioEvent::Dispatch {
                order_id: id.clone(),
            },
        )?;
        apply(
            p,
            &identity("paper-ack-model/1", &id)?,
            PortfolioEvent::Acknowledge {
                order_id: id.clone(),
            },
        )?;
        result.push(InternalOrder {
            id,
            decision_at: decision.decision_at,
            created_at: at,
            expires_at: at
                .checked_add(plan.model.order_lifetime_seconds)
                .ok_or("paper order expiry overflow")?
                .min(plan.expires_at),
            price_limit_micros: price_limit,
        });
    }
    Ok(result)
}

/// Pure replay of the exact source prefixes admitted by actual processing
/// ticks. No appended-but-unadmitted minute can rewrite an earlier look/fill.
pub fn run(
    plan: &InternalPaperPlan,
    strategy: &Strategy,
    calendar: &Calendar,
    minutes: &[MinuteObservation],
    ticks: &[PaperTick],
) -> Result<InternalPaperReport, String> {
    let plan_id = plan.id()?;
    strategy.validate()?;
    calendar.validate(plan.registered_at)?;
    if strategy.frequency != Frequency::FiveMinute
        || strategy.max_holding_bars.is_some()
        || identity("strategy/1", strategy)? != plan.strategy_id
        || identity("session-calendar/1", calendar)? != plan.calendar_id
        || minutes.len() > 10000
        || ticks.is_empty()
        || ticks.len() > 100
        || ticks.iter().any(|t| {
            t.at < plan.registered_at
                || t.at
                    .checked_add(1)
                    .and_then(|a| a.checked_mul(NS))
                    .is_none()
                || t.observation_prefix_len > minutes.len()
        })
        || ticks.windows(2).any(|w| {
            w[0].at >= w[1].at || w[0].observation_prefix_len > w[1].observation_prefix_len
        })
    {
        return Err(
            "invalid bounded internal-paper strategy/clock/prefix or unsupported holding limit"
                .into(),
        );
    }
    let mut symbols = strategy.universe.clone();
    symbols.sort();
    let request = FiveMinuteRequest {
        schema: "observed-five-minute-request/1".into(),
        symbols,
        calendar: calendar.clone(),
    };
    request.validate(plan.registered_at)?;
    let grid_count: usize = calendar
        .sessions
        .iter()
        .map(|s| ((s.close - s.open + 299) / 300) as usize)
        .sum::<usize>()
        * strategy.universe.len();
    if grid_count
        .checked_add(minutes.len())
        .and_then(|w| w.checked_mul(plan.decisions.len()))
        .is_none_or(|w| w > 5_000_000)
    {
        return Err("internal-paper grid/timeline decision work bound".into());
    }
    let mut portfolio = Portfolio::new(plan.initial_cash_micros, plan.portfolio_policy.clone())?;
    apply(
        &mut portfolio,
        &identity("paper-create-sleeve/1", &plan_id)?,
        PortfolioEvent::CreateSleeve {
            sleeve: STRATEGY_SLEEVE.into(),
            capital_ceiling: plan.sleeve_capital_micros,
        },
    )?;
    apply(
        &mut portfolio,
        &identity("paper-allocate-capital/1", &plan_id)?,
        PortfolioEvent::AllocateCapital {
            sleeve: STRATEGY_SLEEVE.into(),
            amount: plan.sleeve_capital_micros,
        },
    )?;
    let mut report = InternalPaperReport {
        schema: "internal-paper-report/1".into(),
        plan_id: plan_id.clone(),
        scope: "prospective_internal_paper_inferred_minute_open_model".into(),
        ticks: vec![],
        decisions: vec![],
        orders: BTreeMap::new(),
        modeled_fills: vec![],
        portfolio: portfolio.clone(),
        pending_decisions: vec![],
        expired: false,
        native_fill_parity_established: false,
        qualified: false,
        broker_authority: false,
        live_eligible: false,
    };
    let (mut admitted, mut next_decision) = (0usize, 0usize);
    let mut first_seen = vec![];
    let mut processed = BTreeSet::new();
    let mut used_minutes = BTreeSet::new();
    let mut capture_identities = BTreeMap::new();
    let mut latest_marks = BTreeMap::<String, (i64, i64, ObservedMark)>::new();
    for (ordinal, tick) in ticks.iter().enumerate() {
        for o in &minutes[admitted..tick.observation_prefix_len] {
            o.validate()?;
            if !strategy.universe.contains(&o.symbol) || o.captured_at_ns >= (tick.at + 1) * NS {
                return Err(
                    "new paper observation outside universe or future processing second".into(),
                );
            }
            let capture_key = (o.symbol.clone(), o.event_at_ns, o.captured_at_ns);
            let observation_id = o.id()?;
            if capture_identities
                .insert(capture_key, observation_id.clone())
                .is_some_and(|old| old != observation_id)
            {
                return Err("conflicting paper observations share capture identity".into());
            }
            first_seen.push(tick.at);
        }
        admitted = tick.observation_prefix_len;
        let tick_key = identity(
            "internal-paper-tick/1",
            &(&plan_id, ordinal, tick, prefix_id(&minutes[..admitted])?),
        )?;
        cancel_due(&mut portfolio, &report.orders, tick.at, &tick_key)?;
        let mut eligible = vec![];
        for (i, o) in minutes[..admitted].iter().enumerate() {
            if !processed.contains(&i) && o.captured_at_ns / NS < tick.at {
                eligible.push((
                    o.captured_at_ns.max(first_seen[i] * NS),
                    o.captured_at_ns,
                    o.event_at_ns,
                    o.symbol.as_str(),
                    o.id()?,
                    i,
                ));
            }
        }
        eligible.sort();
        for (_, _, _, _, _, index) in eligible {
            processed.insert(index);
            let o = &minutes[index];
            let event_start = o.event_at_ns / NS;
            let event_end = event_start + 60;
            if !calendar
                .sessions
                .iter()
                .any(|s| s.open <= event_start && event_end <= s.close)
            {
                continue;
            }
            let mark = ObservedMark {
                price: o.close_micros,
                observed_at: event_end,
            };
            if latest_marks
                .get(&o.symbol)
                .is_none_or(|(end, capture, _)| (event_end, o.captured_at_ns) > (*end, *capture))
            {
                latest_marks.insert(o.symbol.clone(), (event_end, o.captured_at_ns, mark));
            }
            if tick.at >= plan.expires_at
                || o.kind != MinuteKind::Original
                || !used_minutes.insert((o.symbol.clone(), o.event_at_ns))
            {
                continue;
            }
            let mut capacity = u64::try_from(
                (o.volume as u128 * plan.model.max_participation_bps as u128 / 10000)
                    .min(u64::MAX as u128),
            )
            .map_err(|_| "paper capacity overflow")?;
            let marks: BTreeMap<_, _> = latest_marks
                .iter()
                .map(|(s, (_, _, m))| (s.clone(), m.clone()))
                .collect();
            let mut ids: Vec<_> = portfolio
                .orders
                .values()
                .filter(|order| active(&order.state) && order.symbol == o.symbol)
                .map(|order| (order.buy, order.id.clone()))
                .collect();
            ids.sort();
            for (_, id) in ids {
                if capacity == 0 {
                    break;
                }
                if report.modeled_fills.len() >= 1000 {
                    return Err("internal paper exceeds 1000 modeled fills".into());
                }
                let meta = &report.orders[&id];
                let order = &portfolio.orders[&id];
                if event_start
                    <= meta
                        .created_at
                        .checked_add(plan.model.latency_seconds)
                        .ok_or("paper eligibility overflow")?
                    || o.captured_at_ns <= meta.created_at * NS
                {
                    continue;
                }
                let price = adjusted(
                    o.open_micros,
                    plan.model.spread_bps + plan.model.slippage_bps,
                    order.buy,
                )?;
                if (order.buy && price > meta.price_limit_micros)
                    || (!order.buy && price < meta.price_limit_micros)
                {
                    continue;
                }
                let remaining = order.allocations.iter().try_fold(0u64, |sum, a| {
                    sum.checked_add(a.quantity - a.filled)
                        .ok_or("paper remaining overflow")
                })?;
                let quantity = remaining.min(capacity);
                let buy = order.buy;
                let fill_id = identity(
                    "internal-paper-modeled-fill/1",
                    &(&id, o.id()?, tick.at, quantity),
                )?;
                apply(
                    &mut portfolio,
                    &fill_id,
                    PortfolioEvent::Fill {
                        order_id: id.clone(),
                        quantity,
                        price,
                        fee: plan.model.fee_micros,
                        marks: marks.clone(),
                        at: tick.at,
                    },
                )?;
                report.modeled_fills.push(ModeledFill {
                    id: fill_id,
                    order_id: id,
                    source_observation_id: o.id()?,
                    symbol: o.symbol.clone(),
                    buy,
                    quantity,
                    price_micros: price,
                    fee_micros: plan.model.fee_micros,
                    decision_at: meta.decision_at,
                    order_created_at: meta.created_at,
                    booked_at: tick.at,
                    inferred_interval_start: event_start,
                    inferred_interval_end: event_end,
                    inferred: true,
                });
                capacity -= quantity;
            }
        }
        let due = plan.decisions[next_decision..]
            .iter()
            .take_while(|d| **d <= tick.at)
            .count();
        let timeline = if due > 0 && tick.at < plan.expires_at {
            Some(reduce(&request, &minutes[..admitted], tick.at)?)
        } else {
            None
        };
        for decision_at in &plan.decisions[next_decision..next_decision + due] {
            let slot_id = identity(
                "internal-paper-decision-slot/1",
                &(&plan_id, decision_at, ordinal, tick, &tick_key),
            )?;
            let mut decision = PaperDecision {
                slot_id,
                decision_at: *decision_at,
                evaluated_at: tick.at,
                tick_ordinal: ordinal,
                observation_prefix_len: admitted,
                status: "missed".into(),
                reason: "late_actual_processing_tick".into(),
                signal: None,
                order_ids: vec![],
            };
            if tick.at >= plan.expires_at {
                decision.reason = "plan_expired".into();
            } else if tick.at
                <= decision_at
                    .checked_add(plan.maximum_look_delay_seconds)
                    .ok_or("paper look deadline overflow")?
            {
                let replay_plan = ObservedReplayPlan {
                    schema: "observed-strategy-plan/1".into(),
                    strategy_id: plan.strategy_id.clone(),
                    calendar_id: plan.calendar_id.clone(),
                    frozen_at: tick.at,
                    decisions: vec![*decision_at],
                    maximum_bar_age_seconds: plan.maximum_bar_age_seconds,
                };
                let timeline = timeline.as_ref().ok_or("paper timeline absent")?;
                let signal = observed_strategy::run(&replay_plan, strategy, calendar, timeline)?
                    .decisions
                    .remove(0);
                decision.status = "blocked".into();
                decision.reason = "missing_or_invalid_causal_signal".into();
                decision.signal = Some(signal);
                if decision
                    .signal
                    .as_ref()
                    .is_some_and(|s| s.status == DecisionStatus::Ready)
                {
                    let snapshot = snapshot_as_of(timeline, decision_at * NS)?;
                    let marks: BTreeMap<_, _> = snapshot
                        .versions
                        .into_iter()
                        .filter(|v| strategy.universe.contains(&v.bar.symbol))
                        .map(|v| {
                            Ok((
                                v.bar.symbol,
                                ObservedMark {
                                    price: parse_micros(&v.bar.close)?,
                                    observed_at: v.bar.end,
                                },
                            ))
                        })
                        .collect::<Result<_, String>>()?;
                    // A decision's entire financial transition is atomic. A
                    // rejected replacement cannot cancel older reservations.
                    let mut next = portfolio.clone();
                    match make_orders(plan, &mut next, &decision, &marks) {
                        Ok(orders) => {
                            portfolio = next;
                            decision.status = "applied".into();
                            decision.reason = "causal_targets_reserved_in_existing_ledger".into();
                            for order in orders {
                                decision.order_ids.push(order.id.clone());
                                report.orders.insert(order.id.clone(), order);
                            }
                        }
                        Err(reason) => {
                            decision.status = "rejected".into();
                            decision.reason = reason;
                        }
                    }
                }
            }
            report.decisions.push(decision);
        }
        next_decision += due;
        report.ticks.push(TickReceipt {
            ordinal,
            tick: tick.clone(),
            observation_prefix_id: prefix_id(&minutes[..admitted])?,
            portfolio_snapshot_hash: identity("internal-paper-portfolio-snapshot/1", &portfolio)?,
            journal_events: portfolio.journals.len(),
            decisions_processed: report.decisions.len(),
            fills: report.modeled_fills.len(),
            reserved_cash_micros: portfolio.reserved_cash()?.to_string(),
        });
    }
    portfolio.validate()?;
    report.portfolio = portfolio;
    report.pending_decisions = plan.decisions[next_decision..].to_vec();
    report.expired = ticks.last().is_some_and(|t| t.at >= plan.expires_at);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        calendar::Session,
        data::LicenseDeclaration,
        identity::canonical,
        strategy::{Condition, Expr, Unit},
    };
    fn fixture() -> (InternalPaperPlan, Strategy, Calendar) {
        let calendar = Calendar {
            schema: "session-calendar/1".into(),
            name: "synthetic paper only".into(),
            timezone_reference: "UTC fixture".into(),
            source_reference: "owned fixture".into(),
            license: LicenseDeclaration {
                source: "synthetic".into(),
                reference: "owned".into(),
                permitted_use: "software testing".into(),
                storage_permitted: true,
                research_permitted: true,
                ai_use_permitted: false,
                redistribution_permitted: false,
                expires_at: None,
            },
            sessions: vec![Session {
                date: "1970-01-01".into(),
                open: 120,
                close: 3720,
            }],
        };
        let strategy = Strategy {
            schema: "strategy/1".into(),
            name: "common close predicate".into(),
            frequency: Frequency::FiveMinute,
            universe: vec!["AAA".into()],
            signal: Condition::Gt {
                left: Expr::Close {
                    symbol: "AAA".into(),
                    lag: 0,
                },
                right: Expr::Constant {
                    value: "1".into(),
                    unit: Unit::Price,
                },
            },
            on_true_bps: 5000,
            on_false_bps: 0,
            max_holding_bars: None,
        };
        let plan = InternalPaperPlan {
            schema: "internal-paper-plan/1".into(),
            strategy_id: identity("strategy/1", &strategy).unwrap(),
            calendar_id: identity("session-calendar/1", &calendar).unwrap(),
            registered_at: 100,
            decisions: vec![421],
            expires_at: 2000,
            maximum_look_delay_seconds: 0,
            maximum_bar_age_seconds: 300,
            initial_cash_micros: 1_000_000_000,
            sleeve_capital_micros: 1_000_000_000,
            portfolio_policy: PortfolioPolicy {
                max_mark_age_seconds: 300,
                ..PortfolioPolicy::default()
            },
            model: PaperFillModel {
                latency_seconds: 0,
                order_lifetime_seconds: 1500,
                spread_bps: 0,
                slippage_bps: 0,
                price_bound_bps: 1000,
                fee_micros: 10000,
                max_participation_bps: 10000,
            },
        };
        (plan, strategy, calendar)
    }
    fn minute(start: i64, price: i128, volume: u64) -> MinuteObservation {
        MinuteObservation {
            schema: "minute-observation/1".into(),
            symbol: "AAA".into(),
            event_at_ns: start * NS,
            captured_at_ns: (start + 60) * NS + NS / 2,
            open_micros: price,
            high_micros: price,
            low_micros: price,
            close_micros: price,
            volume,
            kind: MinuteKind::Original,
            raw_hash: format!("{start:064x}"),
        }
    }
    fn warmup() -> Vec<MinuteObservation> {
        (0..5)
            .map(|i| minute(120 + i * 60, 10_000_000, 100))
            .collect()
    }
    fn tick(at: i64, len: usize) -> PaperTick {
        PaperTick {
            at,
            observation_prefix_len: len,
        }
    }
    fn quantity(p: &Portfolio) -> u64 {
        p.sleeves[STRATEGY_SLEEVE]
            .quantities
            .get("AAA")
            .copied()
            .unwrap_or(0)
    }
    #[test]
    fn strict_later_original_minute_fills_the_existing_ledger_and_replay_is_identical() {
        let (p, s, c) = fixture();
        let mut input = warmup();
        input.push(minute(420, 10_000_000, 100));
        input.push(minute(480, 10_000_000, 100));
        let ticks = vec![tick(421, 5), tick(481, 6), tick(541, 7)];
        let report = run(&p, &s, &c, &input, &ticks).unwrap();
        assert_eq!(report.decisions[0].status, "applied");
        assert_eq!(report.modeled_fills.len(), 1);
        let fill = &report.modeled_fills[0];
        assert_eq!(
            (fill.quantity, fill.price_micros, fill.fee_micros),
            (50, 10_000_000, 10000)
        );
        assert_eq!(
            (
                fill.order_created_at,
                fill.inferred_interval_start,
                fill.booked_at
            ),
            (421, 480, 541)
        );
        assert_eq!(report.portfolio.aggregate.cash, 499_990_000);
        assert_eq!(quantity(&report.portfolio), 50);
        assert_eq!(report.portfolio.reserved_cash().unwrap(), 0);
        assert_eq!(report.ticks[0].reserved_cash_micros, "550500000");
        assert_eq!(report.ticks[1].fills, 0);
        assert!(
            !report.broker_authority
                && !report.qualified
                && !report.live_eligible
                && !report.native_fill_parity_established
        );
        report.portfolio.validate().unwrap();
        let replay = run(&p, &s, &c, &input, &ticks).unwrap();
        assert_eq!(report.id().unwrap(), replay.id().unwrap());
        // All financial changes can be replayed through the unchanged ledger.
        let mut ledger = Portfolio::new(p.initial_cash_micros, p.portfolio_policy.clone()).unwrap();
        for j in &report.portfolio.journals {
            ledger.apply(&j.event_id, j.event.clone()).unwrap();
        }
        assert_eq!(ledger, report.portfolio);
        let wire = serde_json::to_value(&p).unwrap();
        assert_eq!(wire["initial_cash_micros"], "1000000000");
        assert_eq!(
            serde_json::to_value(fill).unwrap()["price_micros"],
            "10000000"
        );
    }
    #[test]
    fn partial_fills_missing_decision_and_expiry_conserve_cash_and_reservations() {
        let (mut p, s, c) = fixture();
        p.decisions.push(721);
        let mut input = warmup();
        input.push(minute(480, 10_000_000, 2));
        input.push(minute(540, 10_000_000, 3));
        let live = run(
            &p,
            &s,
            &c,
            &input,
            &[tick(421, 5), tick(541, 6), tick(601, 7), tick(721, 7)],
        )
        .unwrap();
        assert_eq!(
            live.modeled_fills
                .iter()
                .map(|f| f.quantity)
                .collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert_eq!(quantity(&live.portfolio), 5);
        assert_eq!(live.portfolio.aggregate.cash, 949_980_000);
        assert_eq!(live.decisions[1].status, "blocked");
        assert!(live.decisions[1].order_ids.is_empty());
        assert_eq!(live.portfolio.orders.len(), 1);
        assert_eq!(live.portfolio.reserved_cash().unwrap(), 495_450_000);
        let expired = run(
            &p,
            &s,
            &c,
            &input,
            &[
                tick(421, 5),
                tick(541, 6),
                tick(601, 7),
                tick(721, 7),
                tick(2000, 7),
            ],
        )
        .unwrap();
        assert!(expired.expired);
        assert_eq!(expired.portfolio.reserved_cash().unwrap(), 0);
        assert_eq!(
            expired.portfolio.aggregate.cash,
            live.portfolio.aggregate.cash
        );
        assert_eq!(quantity(&expired.portfolio), 5);
        assert!(expired
            .portfolio
            .orders
            .values()
            .all(|o| o.state == OrderState::Canceled));
        assert_eq!(
            canonical(&&expired.ticks[..4]).unwrap(),
            canonical(&live.ticks).unwrap()
        );
    }
    #[test]
    fn late_looks_and_late_ingest_never_backfill_decisions_or_book_before_actual_ticks() {
        let (p, s, c) = fixture();
        let input = warmup();
        let late = run(&p, &s, &c, &input, &[tick(500, 5)]).unwrap();
        assert_eq!(late.decisions[0].status, "missed");
        assert!(late.portfolio.orders.is_empty());
        let first = run(&p, &s, &c, &input, &[tick(421, 4)]).unwrap();
        let later = run(&p, &s, &c, &input, &[tick(421, 4), tick(500, 5)]).unwrap();
        assert_eq!(first.decisions[0].status, "blocked");
        assert_eq!(
            canonical(&first.decisions).unwrap(),
            canonical(&later.decisions).unwrap()
        );
        assert!(later.portfolio.orders.is_empty());
        let mut input = warmup();
        input.push(minute(480, 10_000_000, 100));
        let delayed = run(&p, &s, &c, &input, &[tick(421, 5), tick(900, 6)]).unwrap();
        assert_eq!(delayed.modeled_fills[0].booked_at, 900);
        assert_eq!(delayed.modeled_fills[0].inferred_interval_start, 480);
        assert!(delayed.modeled_fills[0].booked_at > input[5].captured_at_ns / NS + 1);
        // Admission of several old captures in one tick must retain their
        // exact receipt ordering instead of letting vector order choose price.
        input.push(minute(540, 11_000_000, 100));
        let ordered = run(&p, &s, &c, &input, &[tick(421, 5), tick(900, 7)]).unwrap();
        input.swap(5, 6);
        let permuted = run(&p, &s, &c, &input, &[tick(421, 5), tick(900, 7)]).unwrap();
        assert_eq!(
            ordered.portfolio.aggregate.cash,
            permuted.portfolio.aggregate.cash
        );
        assert_eq!(ordered.modeled_fills[0].price_micros, 10_000_000);
        assert_eq!(permuted.modeled_fills[0].price_micros, 10_000_000);
    }
    #[test]
    fn duplicate_originals_revisions_and_future_poison_do_not_reprice_prior_fills() {
        let (p, s, c) = fixture();
        let mut input = warmup();
        input.push(minute(480, 10_000_000, 100));
        let ticks = vec![tick(421, 5), tick(541, 6)];
        let before = run(&p, &s, &c, &input, &ticks).unwrap();
        let mut revision = input[5].clone();
        revision.kind = MinuteKind::Revision;
        revision.open_micros = 20_000_000;
        revision.high_micros = 20_000_000;
        revision.low_micros = 20_000_000;
        revision.close_micros = 20_000_000;
        revision.captured_at_ns = 600 * NS;
        revision.raw_hash = "e".repeat(64);
        input.push(revision);
        input.push(input[5].clone());
        input.push(minute(660, 1_000_000_000_000_000, 100));
        let after = run(
            &p,
            &s,
            &c,
            &input,
            &[tick(421, 5), tick(541, 6), tick(721, 9)],
        )
        .unwrap();
        assert_eq!(
            canonical(&before.modeled_fills).unwrap(),
            canonical(&after.modeled_fills).unwrap()
        );
        assert_eq!(
            canonical(&before.ticks).unwrap(),
            canonical(&&after.ticks[..2]).unwrap()
        );
        assert_eq!(
            before.portfolio.aggregate.cash,
            after.portfolio.aggregate.cash
        );
        assert_eq!(quantity(&after.portfolio), 50);
        let mut only_revision = warmup();
        let mut future = minute(480, 10_000_000, 100);
        future.kind = MinuteKind::Revision;
        only_revision.push(future);
        let no_fill = run(&p, &s, &c, &only_revision, &ticks).unwrap();
        assert!(no_fill.modeled_fills.is_empty());
    }
    #[test]
    fn fees_and_price_bounds_are_reserved_before_any_fill_and_partial_partition_is_funded() {
        let (mut p, mut s, c) = fixture();
        s.on_true_bps = 10000;
        p.strategy_id = identity("strategy/1", &s).unwrap();
        p.model.fee_micros = 1_000_000;
        let mut input = warmup();
        for start in [480, 540, 600] {
            input.push(minute(start, 10_000_000, 1));
        }
        let report = run(
            &p,
            &s,
            &c,
            &input,
            &[tick(421, 5), tick(541, 6), tick(601, 7), tick(661, 8)],
        )
        .unwrap();
        assert_eq!(quantity(&report.portfolio), 3);
        assert_eq!(report.portfolio.aggregate.cash, 967_000_000);
        assert_eq!(report.portfolio.reserved_cash().unwrap(), 960_000_000);
        assert!(report.portfolio.aggregate.cash >= report.portfolio.reserved_cash().unwrap());
        let mut high = warmup();
        high.push(minute(480, 20_000_000, 100));
        let bounded = run(&p, &s, &c, &high, &[tick(421, 5), tick(541, 6)]).unwrap();
        assert!(bounded.modeled_fills.is_empty());
        assert!(bounded.portfolio.reserved_cash().unwrap() > 0);
    }
    #[test]
    fn an_explicit_ready_zero_target_can_exit_while_a_missing_decision_cannot() {
        let (mut p, s, c) = fixture();
        p.decisions.push(721);
        let mut input = warmup();
        for start in [420, 480, 540, 600, 660] {
            let mut observation = minute(start, 500_000, 100);
            if start == 480 {
                // The modeled opening buy precedes this adverse closing mark.
                observation.open_micros = 10_000_000;
                observation.high_micros = 10_000_000;
            }
            input.push(observation);
        }
        input.push(minute(780, 500_000, 100));
        let report = run(
            &p,
            &s,
            &c,
            &input,
            &[tick(421, 5), tick(541, 7), tick(721, 10), tick(841, 11)],
        )
        .unwrap();
        assert_eq!(report.decisions[1].status, "applied");
        assert_eq!(
            report.decisions[1].signal.as_ref().unwrap().target_bps,
            Some(0)
        );
        assert_eq!(report.modeled_fills.len(), 2);
        assert!(report.modeled_fills[0].buy && !report.modeled_fills[1].buy);
        assert_eq!(report.modeled_fills[1].quantity, 50);
        assert_eq!(quantity(&report.portfolio), 0);
        assert_eq!(report.portfolio.aggregate.cash, 524_980_000);
        assert_eq!(report.portfolio.reserved_cash().unwrap(), 0);
    }
    #[test]
    fn risk_rejection_is_atomic_and_unsupported_holding_exit_or_bad_clocks_are_denied() {
        let (mut p, s, c) = fixture();
        p.portfolio_policy.max_symbol_bps = 1000;
        p.portfolio_policy.max_gross_bps = 1000;
        let input = warmup();
        let report = run(&p, &s, &c, &input, &[tick(421, 5)]).unwrap();
        assert_eq!(report.decisions[0].status, "rejected");
        assert_eq!(report.portfolio.journals.len(), 2);
        assert!(report.portfolio.targets.is_empty() && report.portfolio.orders.is_empty());
        let mut holding = s.clone();
        holding.max_holding_bars = Some(2);
        p.strategy_id = identity("strategy/1", &holding).unwrap();
        assert!(run(&p, &holding, &c, &input, &[tick(421, 5)]).is_err());
        let (p, s, c) = fixture();
        assert!(run(&p, &s, &c, &input, &[tick(421, 5), tick(421, 5)]).is_err());
        assert!(run(&p, &s, &c, &input, &[tick(421, 5), tick(500, 4)]).is_err());
        assert!(run(&p, &s, &c, &input, &[tick(400, 5)]).is_err());
        let mut conflict = input.clone();
        let mut changed = input[0].clone();
        changed.volume += 1;
        conflict.push(changed);
        assert!(run(&p, &s, &c, &conflict, &[tick(421, 6)]).is_err());
    }
}
