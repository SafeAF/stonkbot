use crate::{
    actions::{ActionKind, CorporateAction, CorporateActionStream},
    data::Bar,
    identity::identity,
    ledger::{parse_micros, Ledger},
    risk::PaperRiskPolicy,
    strategy::{AsOf, Strategy},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionConfig {
    pub initial_cash: String,
    pub spread_bps: u32,
    pub slippage_bps: u32,
    pub fee: String,
    pub max_participation_bps: u32,
    pub risk: PaperRiskPolicy,
}
impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            initial_cash: "10000".into(),
            spread_bps: 2,
            slippage_bps: 5,
            fee: "0.01".into(),
            max_participation_bps: 100,
            risk: PaperRiskPolicy::default(),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub at: i64,
    pub target_bps: Option<u32>,
    pub available_bars: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimFill {
    pub id: String,
    pub symbol: String,
    pub side: String,
    pub quantity: u64,
    #[serde(with = "crate::ledger::wire")]
    pub price_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub fee_micros: i128,
    pub decision_at: i64,
    pub interval_start: i64,
    pub interval_end: i64,
    pub inferred: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquityPoint {
    pub at: i64,
    #[serde(with = "crate::ledger::wire")]
    pub equity_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub cash_micros: i128,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rejection {
    pub at: i64,
    pub symbol: String,
    pub reason: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BacktestResult {
    pub schema: String,
    pub environment: String,
    pub strategy_digest: String,
    pub execution_digest: String,
    pub ledger: Ledger,
    pub decisions: Vec<Decision>,
    pub fills: Vec<SimFill>,
    pub equity: Vec<EquityPoint>,
    pub rejections: Vec<Rejection>,
    pub returns: Vec<f64>,
    pub warnings: Vec<String>,
    pub live_eligible: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionReceipt {
    pub action_id: String,
    pub source_id: String,
    pub symbol: String,
    pub phase: String,
    pub at: i64,
    pub quantity_before: u64,
    pub quantity_after: u64,
    #[serde(with = "crate::ledger::wire")]
    pub cash_delta_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub receivable_delta_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub basis_before_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub basis_after_micros: i128,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionBacktestResult {
    pub schema: String,
    pub actions_digest: String,
    pub dataset_id: String,
    pub availability_scope: String,
    pub coverage_basis: String,
    pub backtest: BacktestResult,
    pub actions: Vec<ActionReceipt>,
    pub qualified: bool,
    pub live_eligible: bool,
}
#[derive(Clone)]
struct Pending {
    at: i64,
    weight: u32,
}

pub fn run(
    strategy: &Strategy,
    bars: &[Bar],
    config: &ExecutionConfig,
) -> Result<BacktestResult, String> {
    run_internal(strategy, bars, config, None).map(|(result, _)| result)
}

/// Corporate actions are applied to raw prices before the symbol's opening
/// orders. Entitlements are frozen on ex-date; cash arrives only on pay-date.
/// This mode is exploratory corrected history, never original-vintage proof.
pub fn run_with_actions(
    strategy: &Strategy,
    bars: &[Bar],
    config: &ExecutionConfig,
    actions: &CorporateActionStream,
) -> Result<ActionBacktestResult, String> {
    actions.validate_for(bars, &strategy.universe)?;
    let (backtest, receipts) = run_internal(strategy, bars, config, Some(actions))?;
    Ok(ActionBacktestResult {
        schema: "action-backtest-result/1".into(),
        actions_digest: actions.id()?,
        dataset_id: actions.dataset_id.clone(),
        availability_scope: actions.availability_basis.clone(),
        coverage_basis: actions.review.coverage_basis.clone(),
        backtest,
        actions: receipts,
        qualified: false,
        live_eligible: false,
    })
}

fn run_internal(
    strategy: &Strategy,
    bars: &[Bar],
    config: &ExecutionConfig,
    actions: Option<&CorporateActionStream>,
) -> Result<(BacktestResult, Vec<ActionReceipt>), String> {
    strategy.validate()?;
    config.risk.validate()?;
    if bars.is_empty()
        || bars.len() > 2_000_000
        || config.spread_bps > 1000
        || config.slippage_bps > 1000
        || config.max_participation_bps == 0
        || config.max_participation_bps > 10000
    {
        return Err("invalid simulation input/model bounds".into());
    }
    let initial = parse_micros(&config.initial_cash)?;
    let fee = parse_micros(&config.fee)?;
    if initial <= 0 || fee < 0 {
        return Err("invalid starting cash/fee".into());
    }
    let granted: BTreeSet<_> = strategy.universe.iter().map(String::as_str).collect();
    let selected: Vec<&Bar> = bars
        .iter()
        .filter(|b| granted.contains(b.symbol.as_str()))
        .collect();
    strategy.check_evaluation_budget(selected.len())?;
    if selected.is_empty() {
        return Err("strategy has no data".into());
    }
    let observed_horizon = selected.iter().map(|bar| bar.end).max().unwrap_or(0);
    let mut keys = BTreeSet::new();
    let mut intervals: BTreeMap<&str, Vec<(i64, i64)>> = BTreeMap::new();
    for b in &selected {
        b.validate(strategy.frequency)?;
        intervals
            .entry(&b.symbol)
            .or_default()
            .push((b.start, b.end));
        if !keys.insert((b.symbol.clone(), b.start)) {
            return Err("duplicate simulation bar".into());
        }
    }
    for spans in intervals.values_mut() {
        spans.sort_unstable();
        if spans.windows(2).any(|w| w[0].1 > w[1].0) {
            return Err("overlapping simulation bars".into());
        }
    }
    let mut events: BTreeMap<i64, (Vec<&Bar>, Vec<&Bar>)> = BTreeMap::new();
    for b in selected {
        events.entry(b.start).or_default().0.push(b);
        events.entry(b.available_at).or_default().1.push(b);
    }
    let mut scheduled: BTreeMap<i64, Vec<(&CorporateAction, bool)>> = BTreeMap::new();
    if let Some(stream) = actions {
        for a in &stream.events {
            if !granted.contains(a.symbol.as_str()) {
                continue;
            }
            scheduled
                .entry(a.effective_at)
                .or_default()
                .push((a, false));
            events.entry(a.effective_at).or_default();
            if let ActionKind::CashDividend { payable_at, .. } = a.event {
                // Payments after the observed experiment horizon remain exact
                // receivables. Do not manufacture post-horizon cash or returns.
                if payable_at <= observed_horizon {
                    scheduled.entry(payable_at).or_default().push((a, true));
                    events.entry(payable_at).or_default();
                }
            }
        }
    }
    let mut ledger = Ledger::new(initial)?;
    let mut history: BTreeMap<String, Vec<Bar>> = BTreeMap::new();
    let mut marks: BTreeMap<String, i128> = BTreeMap::new();
    let mut mark_times: BTreeMap<String, i64> = BTreeMap::new();
    let mut capacity_used: BTreeMap<String, (i64, u64)> = BTreeMap::new();
    let mut pending: BTreeMap<String, Pending> = BTreeMap::new();
    let mut holding_age: BTreeMap<String, usize> = BTreeMap::new();
    let mut entry_start: BTreeMap<String, i64> = BTreeMap::new();
    let mut out=BacktestResult{schema:"backtest-result/2".into(),environment:"historical_hypothetical".into(),strategy_digest:identity("strategy/1",strategy)?,execution_digest:identity("execution/1",config)?,ledger:ledger.clone(),decisions:vec![],fills:vec![],equity:vec![],rejections:vec![],returns:vec![],warnings:vec!["Simulated fills use next eligible opening price plus adverse costs; no observed liquidity, queue or market-impact proof.".into(),"Immediate cash settlement is an internal simulation capability, not qualified cash-account brokerage settlement.".into(),"Corporate-action-dependent histories must not be used until an explicit action stream is supported.".into(),"Leverage/shorting/stop/limit orders and live execution are unavailable in this initial kernel.".into(),"Capacity uses each completed volume observation once; observations older than two nominal intervals prevent fills, including exits. This proxy is not observed market liquidity.".into()],live_eligible:false};
    let mut action_receipts = Vec::new();
    let actions_digest = actions.map(CorporateActionStream::id).transpose()?;
    if actions.is_some() {
        out.schema = "backtest-result/3".into();
        out.warnings[2] = "Explicit reviewed splits and ordinary cash dividends are applied to unadjusted prices. Provider-corrected snapshots and operator attestations do not establish complete corporate actions, original publication times, tax character, or identity continuity.".into();
        out.warnings.push("Splits clear the affected symbol's indicator history, pending targets, and observed-volume allowance; indicators require fresh post-split warmup. No adjusted history is invented. Cash-in-lieu, special due-bill dividends, withholding, mergers, spin-offs, symbol changes and delistings are unsupported.".into());
        if actions.is_some_and(|a| a.review.coverage_basis == "captured_provider_records_only") {
            out.warnings.push("CAPTURED RECORDS ONLY: action coverage and identity continuity remain unknown. Only captured supported events are applied; empty pages do not establish action-free history. Missing or delayed actions can materially invalidate P&L and indicators. This exploratory corrected-history result is unqualified and cannot be used as protected validation evidence.".into());
        }
    }
    for (at, (mut opens, mut closes)) in events {
        if let Some(mut action_events) = scheduled.remove(&at) {
            // Accrual precedes payment if both share a boundary. Stream
            // validation rejects ambiguous split/ex ordering for one symbol.
            action_events.sort_by(|a, b| {
                (a.1, &a.0.symbol, &a.0.source_id).cmp(&(b.1, &b.0.symbol, &b.0.source_id))
            });
            for (action, pay) in action_events {
                let quantity_before = ledger
                    .positions
                    .get(&action.symbol)
                    .map_or(0, |p| p.quantity);
                let basis_before = position_basis(&ledger, &action.symbol)?;
                let cash_before = ledger.cash;
                let receivables_before = ledger.receivables()?;
                let action_id = action.id()?;
                let phase = if pay {
                    ledger.pay_dividend(&format!("{action_id}/pay"), &action_id, at)?;
                    "pay_cash"
                } else {
                    match &action.event {
                        ActionKind::Split {
                            numerator,
                            denominator,
                        } => {
                            if quantity_before != 0 {
                                ledger.split(
                                    &format!("{action_id}/split"),
                                    &action.symbol,
                                    *numerator,
                                    *denominator,
                                )?;
                            }
                            history.remove(&action.symbol);
                            pending.remove(&action.symbol);
                            capacity_used.remove(&action.symbol);
                            // A same-boundary observed opening replaces this
                            // mark before any NAV/sizing calculation.
                            marks.remove(&action.symbol);
                            mark_times.remove(&action.symbol);
                            "split"
                        }
                        ActionKind::CashDividend {
                            amount_per_share,
                            payable_at,
                        } => {
                            ledger.accrue_dividend(
                                &format!("{action_id}/ex"),
                                &action_id,
                                &action.symbol,
                                parse_micros(amount_per_share)?,
                                at,
                                *payable_at,
                            )?;
                            "ex_entitlement"
                        }
                    }
                };
                action_receipts.push(ActionReceipt {
                    action_id,
                    source_id: action.source_id.clone(),
                    symbol: action.symbol.clone(),
                    phase: phase.into(),
                    at,
                    quantity_before,
                    quantity_after: ledger
                        .positions
                        .get(&action.symbol)
                        .map_or(0, |p| p.quantity),
                    cash_delta_micros: ledger
                        .cash
                        .checked_sub(cash_before)
                        .ok_or("action cash overflow")?,
                    receivable_delta_micros: ledger
                        .receivables()?
                        .checked_sub(receivables_before)
                        .ok_or("action receivable overflow")?,
                    basis_before_micros: basis_before,
                    basis_after_micros: position_basis(&ledger, &action.symbol)?,
                });
            }
        }
        opens.sort_by_key(|b| b.symbol.as_str());
        closes.sort_by_key(|b| b.symbol.as_str());
        // Mark every simultaneous open before sizing. Sells first release actual simulated cash.
        for b in &opens {
            marks.insert(b.symbol.clone(), b.prices()?[0]);
            mark_times.insert(b.symbol.clone(), b.start);
            if entry_start.get(&b.symbol).is_some_and(|t| b.start > *t) {
                *holding_age.entry(b.symbol.clone()).or_default() += 1;
            }
        }
        let opening_equity = ledger.nav(&marks)?;
        let mut orders = Vec::new();
        for b in opens {
            let Some(p) = pending.get(&b.symbol).cloned() else {
                continue;
            };
            if p.at > at {
                continue;
            }
            let raw = b.prices()?[0];
            let held = ledger.positions.get(&b.symbol).map_or(0, |x| x.quantity);
            let target_value = opening_equity
                .checked_mul(p.weight as i128)
                .ok_or("size overflow")?
                / 10000;
            let mut desired = u64::try_from(target_value / raw).map_err(|_| "quantity overflow")?;
            if strategy
                .max_holding_bars
                .is_some_and(|n| holding_age.get(&b.symbol).copied().unwrap_or(0) >= n)
            {
                desired = 0;
            }
            let buy = desired > held;
            let delta = desired.abs_diff(held);
            let observation = history.get(&b.symbol).and_then(|h| h.last());
            let Some(observation) = observation else {
                continue;
            };
            // Capacity is a conservative proxy from one completed observation, consumed once.
            // Old data cannot repeatedly fund capacity across unobserved intervals.
            if at.saturating_sub(observation.end) > strategy.frequency.seconds() * 2 {
                out.rejections.push(Rejection {
                    at,
                    symbol: b.symbol.clone(),
                    reason: "latest completed observation is stale (over two nominal intervals)"
                        .into(),
                });
                continue;
            }
            let consumed = capacity_used
                .get(&b.symbol)
                .filter(|(end, _)| *end == observation.end)
                .map_or(0, |(_, used)| *used);
            let cap = (observation.volume as u128 * config.max_participation_bps as u128 / 10000)
                .min(u64::MAX as u128) as u64;
            let cap = cap.saturating_sub(consumed);
            let quantity = delta.min(cap);
            if delta == 0 {
                pending.remove(&b.symbol);
                continue;
            }
            if quantity == 0 {
                out.rejections.push(Rejection {
                    at,
                    symbol: b.symbol.clone(),
                    reason: "prior-observed-volume participation cap is zero".into(),
                });
                continue;
            }
            orders.push((buy, b, p, quantity, observation.end));
        }
        orders.sort_by(|a, b| (a.0, a.1.symbol.as_str()).cmp(&(b.0, b.1.symbol.as_str())));
        for (buy, b, p, mut quantity, volume_end) in orders {
            let raw = b.prices()?[0];
            let adverse = config.slippage_bps + config.spread_bps.div_ceil(2);
            let price = if buy {
                raw.checked_mul((10000 + adverse) as i128)
                    .and_then(|v| v.checked_add(9999))
                    .ok_or("price overflow")?
                    / 10000
            } else {
                raw.checked_mul((10000 - adverse) as i128)
                    .ok_or("price overflow")?
                    / 10000
            };
            if buy {
                let affordable = ledger.cash.checked_sub(fee).unwrap_or(0).max(0) / price;
                quantity = quantity.min(u64::try_from(affordable).unwrap_or(u64::MAX));
            }
            if quantity == 0 {
                out.rejections.push(Rejection {
                    at,
                    symbol: b.symbol.clone(),
                    reason: "insufficient cash including costs".into(),
                });
                continue;
            }
            let notional = price
                .checked_mul(quantity as i128)
                .ok_or("order overflow")?;
            let held = ledger.positions.get(&b.symbol).map_or(0, |x| x.quantity);
            let post_qty = if buy {
                held.checked_add(quantity).ok_or("quantity overflow")?
            } else {
                held.checked_sub(quantity).ok_or("oversell")?
            };
            let gross = ledger.positions.iter().try_fold(0i128, |sum, (s, pos)| {
                sum.checked_add(
                    marks
                        .get(s)
                        .ok_or("missing mark")?
                        .checked_mul(pos.quantity as i128)
                        .ok_or("gross overflow")?,
                )
                .ok_or("gross overflow")
            })?;
            let prev = raw.checked_mul(held as i128).ok_or("position overflow")?;
            let post = raw
                .checked_mul(post_qty as i128)
                .ok_or("position overflow")?;
            let post_gross = gross
                .checked_sub(prev)
                .and_then(|x| x.checked_add(post))
                .ok_or("gross overflow")?;
            if buy {
                if let Err(reason) = config.risk.check(
                    &b.symbol,
                    notional,
                    post,
                    post_gross,
                    ledger.nav(&marks)?,
                    out.fills.len(),
                ) {
                    out.rejections.push(Rejection {
                        at,
                        symbol: b.symbol.clone(),
                        reason,
                    });
                    pending.remove(&b.symbol);
                    continue;
                }
            }
            let old_id = identity(
                "sim-fill/1",
                &(
                    &out.strategy_digest,
                    &out.execution_digest,
                    &b.symbol,
                    p.at,
                    at,
                    out.fills.len(),
                    buy,
                    quantity,
                    price,
                ),
            )?;
            let id = if let Some(actions_id) = &actions_digest {
                identity("action-sim-fill/1", &(actions_id, old_id))?
            } else {
                old_id
            };
            if buy {
                ledger.buy(&id, &b.symbol, quantity, price, fee)?;
            } else {
                ledger.sell(&id, &b.symbol, quantity, price, fee)?;
            }
            if held == 0 && buy {
                holding_age.insert(b.symbol.clone(), 0);
                entry_start.insert(b.symbol.clone(), b.start);
            }
            if post_qty == 0 {
                holding_age.remove(&b.symbol);
                entry_start.remove(&b.symbol);
            }
            let consumed = capacity_used
                .entry(b.symbol.clone())
                .or_insert((volume_end, 0));
            if consumed.0 != volume_end {
                *consumed = (volume_end, 0);
            }
            consumed.1 = consumed
                .1
                .checked_add(quantity)
                .ok_or("capacity overflow")?;
            out.fills.push(SimFill {
                id,
                symbol: b.symbol.clone(),
                side: if buy { "buy" } else { "sell" }.into(),
                quantity,
                price_micros: price,
                fee_micros: fee,
                decision_at: p.at,
                interval_start: b.start,
                interval_end: b.end,
                inferred: true,
            });
        }
        if !closes.is_empty() {
            for b in closes {
                if mark_times.get(&b.symbol).is_none_or(|t| b.end >= *t) {
                    marks.insert(b.symbol.clone(), b.prices()?[3]);
                    mark_times.insert(b.symbol.clone(), b.end);
                }
                let h = history.entry(b.symbol.clone()).or_default();
                let position = h.partition_point(|old| old.end < b.end);
                h.insert(position, b.clone());
            }
            let target = strategy.target(&AsOf {
                cutoff: at,
                history: &history,
            })?;
            out.decisions.push(Decision {
                at,
                target_bps: target,
                available_bars: history.values().map(Vec::len).sum(),
            });
            if let Some(total) = target {
                for s in &strategy.universe {
                    pending.insert(
                        s.clone(),
                        Pending {
                            at,
                            weight: total / strategy.universe.len() as u32,
                        },
                    );
                }
            }
            let nav = ledger.nav(&marks)?;
            let previous = out.equity.last().map_or(initial, |x| x.equity_micros);
            if previous <= 0 {
                return Err("nonpositive equity return denominator".into());
            }
            out.returns.push(nav as f64 / previous as f64 - 1.0);
            out.equity.push(EquityPoint {
                at,
                equity_micros: nav,
                cash_micros: ledger.cash,
            });
        }
    }
    ledger.validate()?;
    out.ledger = ledger;
    Ok((out, action_receipts))
}

fn position_basis(ledger: &Ledger, symbol: &str) -> Result<i128, String> {
    ledger.positions.get(symbol).map_or(Ok(0), |position| {
        position.lots.iter().try_fold(0i128, |total, lot| {
            total
                .checked_add(lot.basis)
                .ok_or_else(|| "position basis overflow".into())
        })
    })
}

#[cfg(test)]
mod action_tests {
    use super::*;
    use crate::{
        actions::{ActionKind, ActionReview},
        data::Frequency,
        strategy::{Condition, Expr, Unit},
    };

    fn fixture(prices: &[&str]) -> (Strategy, Vec<Bar>, ExecutionConfig, CorporateActionStream) {
        let strategy = Strategy {
            schema: "strategy/1".into(),
            name: "corporate action temporal fixture".into(),
            frequency: Frequency::Daily,
            universe: vec!["SPY".into()],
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
            on_true_bps: 10000,
            on_false_bps: 0,
            max_holding_bars: None,
        };
        let bars = prices
            .iter()
            .enumerate()
            .map(|(i, p)| Bar {
                symbol: "SPY".into(),
                session: format!("2024-01-{:02}", i + 2),
                start: 10 + i as i64 * 20,
                end: 20 + i as i64 * 20,
                available_at: 20 + i as i64 * 20,
                open: (*p).into(),
                high: (*p).into(),
                low: (*p).into(),
                close: (*p).into(),
                volume: 10000,
            })
            .collect();
        let config = ExecutionConfig {
            initial_cash: "1000".into(),
            spread_bps: 0,
            slippage_bps: 0,
            fee: "0".into(),
            max_participation_bps: 10000,
            risk: PaperRiskPolicy::default(),
        };
        let stream = CorporateActionStream {
            schema: "corporate-action-stream/1".into(),
            dataset_id: "1".repeat(64),
            price_adjustment: "unadjusted".into(),
            availability_basis: "synthetic_fixture".into(),
            coverage_start: 10,
            coverage_end: prices.len() as i64 * 20,
            symbols: vec!["SPY".into()],
            source_hashes: vec!["2".repeat(64)],
            review: ActionReview {
                reviewed_at: 1000,
                review_reference: "synthetic temporal test only".into(),
                identity_continuity_reference: "synthetic stable instrument".into(),
                coverage_basis: "operator_attested_complete".into(),
                knowledge_limitations_accepted: false,
                supported_action_coverage_attested: true,
                unsupported_actions_absent_attested: true,
            },
            events: vec![],
        };
        (strategy, bars, config, stream)
    }

    fn action(source_id: &str, effective_at: i64, event: ActionKind) -> CorporateAction {
        CorporateAction {
            source_id: source_id.into(),
            source_hash: "2".repeat(64),
            symbol: "SPY".into(),
            effective_at,
            event,
        }
    }

    #[test]
    fn split_preserves_exact_basis_and_nav_then_requires_fresh_observations() {
        let (s, b, c, mut a) = fixture(&["10", "10", "5", "5", "5"]);
        a.events.push(action(
            "split",
            50,
            ActionKind::Split {
                numerator: 2,
                denominator: 1,
            },
        ));
        let r = run_with_actions(&s, &b, &c, &a).unwrap();
        assert_eq!(r.backtest.schema, "backtest-result/3");
        assert_eq!(r.backtest.ledger.positions["SPY"].quantity, 200);
        assert_eq!(
            r.backtest.equity.last().unwrap().equity_micros,
            parse_micros("1000").unwrap()
        );
        assert_eq!(r.actions[0].quantity_before, 100);
        assert_eq!(r.actions[0].quantity_after, 200);
        assert_eq!(
            r.actions[0].basis_before_micros,
            r.actions[0].basis_after_micros
        );
        assert_eq!(r.backtest.decisions[2].available_bars, 1);
        assert!(!r.backtest.fills.iter().any(|f| f.interval_start == 50));
        r.backtest.ledger.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&r).unwrap(),
            serde_json::to_value(run_with_actions(&s, &b, &c, &a).unwrap()).unwrap()
        );
    }

    #[test]
    fn ex_entitlement_survives_sale_and_payment_is_not_early() {
        let (mut s, b, c, mut a) = fixture(&["10", "10", "9", "9", "9"]);
        s.signal = Condition::Gt {
            left: Expr::Close {
                symbol: "SPY".into(),
                lag: 0,
            },
            right: Expr::Constant {
                value: "9".into(),
                unit: Unit::Price,
            },
        };
        a.events.push(action(
            "cash",
            50,
            ActionKind::CashDividend {
                amount_per_share: "1".into(),
                payable_at: 85,
            },
        ));
        let r = run_with_actions(&s, &b, &c, &a).unwrap();
        let id = a.events[0].id().unwrap();
        let claim = &r.backtest.ledger.dividend_claims[&id];
        assert_eq!(claim.entitled_quantity, 100);
        assert!(claim.paid);
        assert!(r
            .backtest
            .fills
            .iter()
            .any(|f| f.side == "sell" && f.interval_start == 70));
        assert_eq!(r.actions[0].phase, "ex_entitlement");
        assert_eq!(r.actions[0].cash_delta_micros, 0);
        assert_eq!(
            r.actions[0].receivable_delta_micros,
            parse_micros("100").unwrap()
        );
        assert_eq!(r.actions[1].at, 85);
        assert_eq!(r.actions[1].quantity_before, 0);
        assert_eq!(r.actions[1].cash_delta_micros, parse_micros("100").unwrap());
        assert_eq!(r.backtest.ledger.cash, parse_micros("1000").unwrap());
    }

    #[test]
    fn ex_date_buyer_has_no_claim_and_post_horizon_payment_stays_receivable() {
        let (s, b, c, mut a) = fixture(&["10", "10", "9", "9"]);
        // The first buy is at 30, after the ex-date boundary at that same open.
        a.events.push(action(
            "no-entitlement",
            30,
            ActionKind::CashDividend {
                amount_per_share: "1".into(),
                payable_at: 65,
            },
        ));
        let r = run_with_actions(&s, &b, &c, &a).unwrap();
        assert_eq!(
            r.backtest.ledger.dividend_claims[&a.events[0].id().unwrap()].entitled_quantity,
            0
        );
        assert_eq!(r.backtest.ledger.dividend_income, 0);
        a.events[0] = action(
            "unpaid",
            50,
            ActionKind::CashDividend {
                amount_per_share: "1".into(),
                payable_at: 1000,
            },
        );
        let unpaid = run_with_actions(&s, &b, &c, &a).unwrap();
        assert_eq!(unpaid.actions.len(), 1);
        assert!(!unpaid.backtest.ledger.dividend_claims[&a.events[0].id().unwrap()].paid);
        assert_eq!(
            unpaid.backtest.ledger.receivables().unwrap(),
            parse_micros("100").unwrap()
        );
        assert_eq!(unpaid.backtest.ledger.cash, 0);
        assert_eq!(
            unpaid.backtest.equity.last().unwrap().equity_micros,
            parse_micros("1000").unwrap()
        );
    }

    #[test]
    fn unsupported_fractional_unarchived_adjusted_ambiguous_and_late_actions_fail() {
        let (s, mut b, c, mut a) = fixture(&["10", "10", "30", "30"]);
        a.events.push(action(
            "fraction",
            50,
            ActionKind::Split {
                numerator: 1,
                denominator: 3,
            },
        ));
        assert!(run_with_actions(&s, &b, &c, &a)
            .unwrap_err()
            .contains("fractional"));
        a.events[0].event = ActionKind::Split {
            numerator: 2,
            denominator: 1,
        };
        a.price_adjustment = "split_adjusted".into();
        assert!(run_with_actions(&s, &b, &c, &a).is_err());
        a.price_adjustment = "unadjusted".into();
        a.events[0].source_hash = "3".repeat(64);
        assert!(a.validate().is_err());
        a.events[0].source_hash = "2".repeat(64);
        a.events.push(a.events[0].clone());
        assert!(a.validate().is_err());
        a.events.pop();
        a.events.push(action(
            "simultaneous",
            50,
            ActionKind::CashDividend {
                amount_per_share: "1".into(),
                payable_at: 65,
            },
        ));
        a.events
            .sort_by_key(|e| (e.effective_at, e.symbol.clone(), e.source_id.clone()));
        assert!(a.validate().unwrap_err().contains("ambiguous"));
        a.events.retain(|e| e.source_id == "fraction");
        b[1].available_at = 50;
        assert!(run_with_actions(&s, &b, &c, &a)
            .unwrap_err()
            .contains("delayed pre-action"));
        b[1].available_at = 40;
        a.events[0].effective_at = 51;
        assert!(run_with_actions(&s, &b, &c, &a)
            .unwrap_err()
            .contains("opening boundary"));
        a.events[0].effective_at = 50;
        a.review.unsupported_actions_absent_attested = false;
        assert!(a.validate().is_err());
        assert!(serde_json::from_value::<ActionKind>(
            serde_json::json!({"kind":"merger","ratio":"1"})
        )
        .is_err());
    }

    #[test]
    fn ordinary_run_keeps_version_two_and_action_digest_separates_fill_identity() {
        let (s, b, c, a) = fixture(&["10", "10", "10"]);
        let ordinary = run(&s, &b, &c).unwrap();
        assert_eq!(ordinary.schema, "backtest-result/2");
        assert!(ordinary
            .warnings
            .iter()
            .any(|w| w.contains("until an explicit action stream")));
        let explicit = run_with_actions(&s, &b, &c, &a).unwrap();
        assert_eq!(ordinary.fills.len(), explicit.backtest.fills.len());
        assert_ne!(ordinary.fills[0].id, explicit.backtest.fills[0].id);
        assert_eq!(ordinary.ledger.cash, explicit.backtest.ledger.cash);
        assert_eq!(
            ordinary.equity[1].equity_micros,
            explicit.backtest.equity[1].equity_micros
        );
    }

    #[test]
    fn captured_records_acknowledge_unknown_coverage_and_horizon_payment_is_included() {
        let (s, b, c, mut a) = fixture(&["10", "10", "9", "9"]);
        a.review.coverage_basis = "captured_provider_records_only".into();
        a.review.supported_action_coverage_attested = false;
        a.review.unsupported_actions_absent_attested = false;
        a.review.knowledge_limitations_accepted = true;
        a.events.push(action(
            "cash",
            50,
            ActionKind::CashDividend {
                amount_per_share: "1".into(),
                payable_at: a.coverage_end,
            },
        ));
        let r = run_with_actions(&s, &b, &c, &a).unwrap();
        assert!(!r.qualified);
        assert_eq!(r.coverage_basis, "captured_provider_records_only");
        assert!(r
            .backtest
            .warnings
            .iter()
            .any(|w| w.contains("CAPTURED RECORDS ONLY")));
        assert!(r.backtest.ledger.dividend_claims[&a.events[0].id().unwrap()].paid);
        assert_eq!(r.backtest.ledger.cash, parse_micros("100").unwrap());
        // A broader review interval cannot manufacture cash beyond the last
        // observed selected bar.
        a.coverage_end += 100;
        a.events[0].event = ActionKind::CashDividend {
            amount_per_share: "1".into(),
            payable_at: 100,
        };
        let later = run_with_actions(&s, &b, &c, &a).unwrap();
        assert!(!later.backtest.ledger.dividend_claims[&a.events[0].id().unwrap()].paid);
        a.events.clear();
        let empty = run_with_actions(&s, &b, &c, &a).unwrap();
        assert!(!empty.qualified);
        assert_eq!(empty.coverage_basis, "captured_provider_records_only");
        assert!(empty
            .backtest
            .warnings
            .iter()
            .any(|w| w.contains("empty pages do not establish action-free")));
        a.review.knowledge_limitations_accepted = false;
        assert!(a.validate().is_err());
        a.review.knowledge_limitations_accepted = true;
        a.review.supported_action_coverage_attested = true;
        assert!(a.validate().is_err());
    }

    #[test]
    fn dividend_cannot_relabel_a_simultaneous_pre_ex_close_as_post_ex_nav() {
        let (s, mut b, c, mut a) = fixture(&["10", "10", "9", "9"]);
        a.events.push(action(
            "cash",
            50,
            ActionKind::CashDividend {
                amount_per_share: "1".into(),
                payable_at: 65,
            },
        ));
        // A continuous prior interval closing exactly at the action boundary
        // has no supported pre/post action ordering in this session kernel.
        b[1].end = 50;
        b[1].available_at = 50;
        assert!(run_with_actions(&s, &b, &c, &a)
            .unwrap_err()
            .contains("delayed pre-action"));
        // The same refusal covers a genuinely delayed prior-session bar.
        b[1].end = 40;
        assert!(run_with_actions(&s, &b, &c, &a)
            .unwrap_err()
            .contains("delayed pre-action"));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::Frequency,
        strategy::{Condition, Expr, Unit},
    };
    fn fixture() -> (Strategy, Vec<Bar>, ExecutionConfig) {
        let s = Strategy {
            schema: "strategy/1".into(),
            name: "buy hold".into(),
            frequency: Frequency::Daily,
            universe: vec!["SPY".into()],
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
            on_true_bps: 5000,
            on_false_bps: 0,
            max_holding_bars: None,
        };
        let bars = (0..3)
            .map(|i| Bar {
                symbol: "SPY".into(),
                session: format!("2024-01-0{}", i + 2),
                start: 10 + i * 20,
                end: 20 + i * 20,
                available_at: 20 + i * 20,
                open: "10".into(),
                high: "10".into(),
                low: "10".into(),
                close: "10".into(),
                volume: 100000,
            })
            .collect();
        let c = ExecutionConfig {
            initial_cash: "1000".into(),
            spread_bps: 0,
            slippage_bps: 0,
            fee: "0".into(),
            max_participation_bps: 10000,
            risk: PaperRiskPolicy::default(),
        };
        (s, bars, c)
    }
    #[test]
    fn no_same_close_and_replay() {
        let (s, b, c) = fixture();
        let a = run(&s, &b, &c).unwrap();
        assert!(!a.live_eligible);
        assert_eq!(a.fills[0].interval_start, 30);
        assert!(a.fills[0].decision_at < a.fills[0].interval_start);
        assert_eq!(a.ledger.positions["SPY"].quantity, 50);
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&run(&s, &b, &c).unwrap()).unwrap()
        );
    }
    #[test]
    fn future_price_cannot_change_earlier_decision() {
        let (s, mut b, c) = fixture();
        let a = run(&s, &b, &c).unwrap();
        b[2].close = "100".into();
        b[2].high = "100".into();
        let r = run(&s, &b, &c).unwrap();
        assert_eq!(a.decisions[0].target_bps, r.decisions[0].target_bps);
        assert_eq!(a.fills[0].price_micros, r.fills[0].price_micros);
    }
    fn custom_bars(rows: &[(i64, i64, i64, &str, &str, u64)]) -> Vec<Bar> {
        rows.iter()
            .map(|&(start, end, available_at, open, close, volume)| Bar {
                symbol: "SPY".into(),
                session: "2024-01-02".into(),
                start,
                end,
                available_at,
                open: open.into(),
                high: if parse_micros(open).unwrap() > parse_micros(close).unwrap() {
                    open
                } else {
                    close
                }
                .into(),
                low: if parse_micros(open).unwrap() < parse_micros(close).unwrap() {
                    open
                } else {
                    close
                }
                .into(),
                close: close.into(),
                volume,
            })
            .collect()
    }
    #[test]
    fn delayed_observation_is_sorted_without_retrograde_mark() {
        let (mut s, _, mut c) = fixture();
        c.initial_cash = "100".into();
        s.on_true_bps = 10000;
        s.signal = Condition::Gt {
            left: Expr::Close {
                symbol: "SPY".into(),
                lag: 0,
            },
            right: Expr::Sma {
                symbol: "SPY".into(),
                window: 2,
            },
        };
        let b = custom_bars(&[
            (0, 1, 10, "10", "10", 1000),
            (2, 3, 4, "20", "20", 1000),
            (5, 6, 7, "30", "30", 1000),
            (11, 12, 13, "30", "30", 1000),
        ]);
        let r = run(&s, &b, &c).unwrap();
        assert_eq!(r.fills[0].interval_start, 11);
        assert_eq!(r.fills[0].quantity, 3);
        assert_eq!(
            r.decisions.iter().find(|p| p.at == 10).unwrap().target_bps,
            Some(10000)
        );
    }
    #[test]
    fn capacity_is_not_reused_until_new_observation() {
        let (mut s, _, mut c) = fixture();
        s.on_true_bps = 10000;
        c.max_participation_bps = 2000;
        let b = custom_bars(&[
            (0, 1, 2, "1", "1", 10),
            (3, 4, 100, "1", "1", 10),
            (5, 6, 101, "1", "1", 10),
            (7, 8, 102, "1", "1", 10),
            (9, 10, 103, "1", "1", 10),
            (104, 105, 106, "1", "1", 10),
        ]);
        let r = run(&s, &b, &c).unwrap();
        assert_eq!(
            r.fills
                .iter()
                .map(|f| (f.interval_start, f.quantity))
                .collect::<Vec<_>>(),
            [(3, 2), (104, 2)]
        );
    }
    #[test]
    fn simultaneous_close_cannot_create_or_cancel_current_open_order() {
        let (mut s, _, mut c) = fixture();
        s.on_true_bps = 10000;
        c.initial_cash = "100".into();
        s.signal = Condition::Gt {
            left: Expr::Close {
                symbol: "SPY".into(),
                lag: 0,
            },
            right: Expr::Constant {
                value: "10".into(),
                unit: Unit::Price,
            },
        };
        let b = custom_bars(&[
            (0, 10, 10, "50", "20", 100),
            (10, 20, 20, "50", "5", 100),
            (20, 30, 30, "50", "5", 100),
            (30, 40, 40, "50", "5", 100),
        ]);
        let r = run(&s, &b, &c).unwrap();
        assert_eq!(
            r.fills
                .iter()
                .map(|f| (f.interval_start, f.side.as_str(), f.quantity))
                .collect::<Vec<_>>(),
            [(20, "buy", 2), (30, "sell", 2)]
        );
    }
    #[test]
    fn forced_partial_exit_survives_bullish_decisions() {
        let (mut s, _, mut c) = fixture();
        s.on_true_bps = 10000;
        s.max_holding_bars = Some(2);
        c.initial_cash = "10".into();
        let b = custom_bars(&[
            (0, 1, 1, "1", "1", 10),
            (2, 3, 3, "1", "1", 1),
            (4, 5, 5, "1", "1", 1),
            (6, 7, 7, "1", "1", 1),
            (8, 9, 9, "1", "1", 1),
            (10, 11, 11, "1", "1", 1),
        ]);
        let r = run(&s, &b, &c).unwrap();
        assert_eq!(
            r.fills
                .iter()
                .map(|f| (f.interval_start, f.side.as_str(), f.quantity))
                .collect::<Vec<_>>(),
            [
                (2, "buy", 10),
                (6, "sell", 1),
                (8, "sell", 1),
                (10, "sell", 1)
            ]
        );
        assert_eq!(r.ledger.positions["SPY"].quantity, 7);
        assert_eq!(r.ledger.cash, 3_000_000);
    }
    #[test]
    fn overlap_rejected_at_kernel_boundary() {
        let (s, _, c) = fixture();
        let b = custom_bars(&[(0, 10, 10, "1", "1", 10), (9, 20, 20, "1", "1", 10)]);
        assert!(run(&s, &b, &c).is_err());
    }
}
