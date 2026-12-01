//! Event-sourced shared-account paper portfolios. Exact money is integer micro-units.
//! This module does not confer validation, capital approval, or broker authority.
use crate::identity::valid_symbol;
use crate::ledger::Ledger;
use crate::risk::OrderState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const HOUSE: &str = "house";
const MAX_EVENTS: usize = 20_000;
fn add(a: i128, b: i128) -> Result<i128, String> {
    a.checked_add(b).ok_or("portfolio amount overflow".into())
}
fn notional(p: i128, q: u64) -> Result<i128, String> {
    p.checked_mul(q as i128)
        .ok_or("portfolio notional overflow".into())
}
fn ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.:".contains(&c))
}
fn zero_micros(value: &i128) -> bool {
    *value == 0
}
fn live(s: &OrderState) -> bool {
    !matches!(
        s,
        OrderState::Filled | OrderState::Canceled | OrderState::Rejected
    )
}
fn quantity(m: &BTreeMap<String, u64>, symbol: &str) -> u64 {
    *m.get(symbol).unwrap_or(&0)
}
fn adjust(m: &mut BTreeMap<String, u64>, symbol: &str, q: u64, buy: bool) -> Result<(), String> {
    let old = quantity(m, symbol);
    let next = if buy {
        old.checked_add(q)
    } else {
        old.checked_sub(q)
    }
    .ok_or("portfolio quantity overflow/oversell")?;
    if next == 0 {
        m.remove(symbol);
    } else {
        m.insert(symbol.into(), next);
    }
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortfolioPolicy {
    pub max_sleeves: usize,
    pub max_open_orders: usize,
    pub max_mark_age_seconds: i64,
    pub max_gross_bps: u32,
    pub max_symbol_bps: u32,
    #[serde(with = "crate::ledger::wire")]
    pub max_order_micros: i128,
}
impl Default for PortfolioPolicy {
    fn default() -> Self {
        Self {
            max_sleeves: 64,
            max_open_orders: 256,
            max_mark_age_seconds: 86_400,
            max_gross_bps: 10_000,
            max_symbol_bps: 10_000,
            max_order_micros: 1_000_000_000_000,
        }
    }
}
impl PortfolioPolicy {
    fn validate(&self) -> Result<(), String> {
        if self.max_sleeves == 0
            || self.max_sleeves > 1024
            || self.max_open_orders == 0
            || self.max_open_orders > 10_000
            || self.max_mark_age_seconds < 0
            || self.max_gross_bps > 10_000
            || self.max_symbol_bps > self.max_gross_bps
            || self.max_order_micros <= 0
        {
            return Err("invalid long-only cash portfolio policy".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Sleeve {
    pub suspended: bool,
    #[serde(with = "crate::ledger::wire")]
    pub cash: i128,
    #[serde(with = "crate::ledger::wire")]
    pub net_capital: i128,
    #[serde(with = "crate::ledger::wire")]
    pub capital_ceiling: i128,
    #[serde(with = "crate::ledger::wire")]
    pub fees: i128,
    #[serde(with = "crate::ledger::wire")]
    pub dividend_income: i128,
    pub quantities: BTreeMap<String, u64>,
    pub claims: BTreeMap<String, Claim>,
}
impl Sleeve {
    fn new(capital: i128, ceiling: i128) -> Self {
        Self {
            suspended: false,
            cash: capital,
            net_capital: capital,
            capital_ceiling: ceiling,
            fees: 0,
            dividend_income: 0,
            quantities: BTreeMap::new(),
            claims: BTreeMap::new(),
        }
    }
    fn receivables(&self) -> Result<i128, String> {
        self.claims
            .values()
            .filter(|c| !c.paid)
            .try_fold(0, |a, c| add(a, c.amount))
    }
    pub fn nav(
        &self,
        marks: &BTreeMap<String, ObservedMark>,
        at: i64,
        max_age: i64,
    ) -> Result<i128, String> {
        let mut nav = add(self.cash, self.receivables()?)?;
        for (s, q) in &self.quantities {
            nav = add(nav, notional(mark(marks, s, at, max_age)?, *q)?)?;
        }
        Ok(nav)
    }
    /// Mark-to-market P&L includes all cash flows, fees and earned dividend claims.
    /// Aggregate FIFO tax lots remain in `Portfolio::aggregate`; this is not a sleeve tax ledger.
    pub fn pnl(
        &self,
        marks: &BTreeMap<String, ObservedMark>,
        at: i64,
        max_age: i64,
    ) -> Result<i128, String> {
        self.nav(marks, at, max_age)?
            .checked_sub(self.net_capital)
            .ok_or("P&L overflow".into())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    #[serde(with = "crate::ledger::wire")]
    pub amount: i128,
    pub paid: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ObservedMark {
    #[serde(with = "crate::ledger::wire")]
    pub price: i128,
    pub observed_at: i64,
}
fn mark(
    marks: &BTreeMap<String, ObservedMark>,
    s: &str,
    at: i64,
    age: i64,
) -> Result<i128, String> {
    let m = marks.get(s).ok_or("missing portfolio mark")?;
    if m.price <= 0
        || at < 0
        || m.observed_at < 0
        || m.observed_at > at
        || at.checked_sub(m.observed_at).ok_or("mark time overflow")? > age
    {
        return Err("invalid, future or stale portfolio mark".into());
    }
    Ok(m.price)
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub sleeve: String,
    pub symbol: String,
    pub quantity: u64,
    pub intent_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OrderAllocation {
    pub sleeve: String,
    pub intent_id: String,
    pub quantity: u64,
    pub filled: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SharedOrder {
    pub id: String,
    pub symbol: String,
    pub buy: bool,
    #[serde(with = "crate::ledger::wire")]
    pub bound_micros: i128,
    /// Sells reserve this additional cash per remaining share for fees. Buy
    /// bounds already include fees, so their separate fee bound must be zero.
    #[serde(
        default,
        skip_serializing_if = "zero_micros",
        with = "crate::ledger::wire"
    )]
    pub fee_bound_micros: i128,
    pub allocations: Vec<OrderAllocation>,
    pub state: OrderState,
}
impl SharedOrder {
    fn remaining(&self) -> Result<u64, String> {
        self.allocations.iter().try_fold(0u64, |a, x| {
            a.checked_add(x.quantity.checked_sub(x.filled).ok_or("order overfill")?)
                .ok_or("order quantity overflow".into())
        })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FillAttribution {
    pub sleeve: String,
    pub quantity: u64,
    #[serde(with = "crate::ledger::wire")]
    pub fee: i128,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AttributedFill {
    pub event_id: String,
    pub order_id: Option<String>,
    pub symbol: String,
    pub buy: bool,
    pub quantity: u64,
    #[serde(with = "crate::ledger::wire")]
    pub price: i128,
    #[serde(with = "crate::ledger::wire")]
    pub fee: i128,
    pub allocations: Vec<FillAttribution>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Demand {
    pub sleeve: String,
    pub symbol: String,
    pub buy: bool,
    pub quantity: u64,
    pub intent_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PortfolioEvent {
    CreateSleeve {
        sleeve: String,
        #[serde(with = "crate::ledger::wire")]
        capital_ceiling: i128,
    },
    /// Positive transfers house cash to the sleeve; negative returns cash to house.
    AllocateCapital {
        sleeve: String,
        #[serde(with = "crate::ledger::wire")]
        amount: i128,
    },
    Suspend {
        sleeve: String,
        suspended: bool,
        reason: String,
    },
    SetTargets {
        sleeve: String,
        targets: Vec<Target>,
    },
    /// Match only residual, unsubmitted targets at an explicitly observed price.
    NetTargets {
        symbol: String,
        mark: ObservedMark,
        at: i64,
    },
    Reserve {
        order: SharedOrder,
        marks: BTreeMap<String, ObservedMark>,
        at: i64,
    },
    Dispatch {
        order_id: String,
    },
    Ambiguous {
        order_id: String,
    },
    Acknowledge {
        order_id: String,
    },
    RequestCancel {
        order_id: String,
    },
    ConfirmCancel {
        order_id: String,
    },
    Reject {
        order_id: String,
    },
    ResolveHalt {
        reason: String,
        marks: BTreeMap<String, ObservedMark>,
        at: i64,
    },
    Fill {
        order_id: String,
        quantity: u64,
        #[serde(with = "crate::ledger::wire")]
        price: i128,
        #[serde(with = "crate::ledger::wire")]
        fee: i128,
        marks: BTreeMap<String, ObservedMark>,
        at: i64,
    },
    /// Explicit house attribution for an observed manual/external trade, never a strategy allocation.
    HouseFill {
        symbol: String,
        buy: bool,
        quantity: u64,
        #[serde(with = "crate::ledger::wire")]
        price: i128,
        #[serde(with = "crate::ledger::wire")]
        fee: i128,
        marks: BTreeMap<String, ObservedMark>,
        at: i64,
    },
    Split {
        symbol: String,
        numerator: u64,
        denominator: u64,
    },
    AccrueDividend {
        action_id: String,
        symbol: String,
        #[serde(with = "crate::ledger::wire")]
        amount_per_share: i128,
        entitled_at: i64,
        payable_at: i64,
    },
    PayDividend {
        action_id: String,
        at: i64,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortfolioJournal {
    pub event_id: String,
    pub event: PortfolioEvent,
}
fn event_time(event: &PortfolioEvent) -> Option<i64> {
    match event {
        PortfolioEvent::NetTargets { at, .. }
        | PortfolioEvent::Reserve { at, .. }
        | PortfolioEvent::Fill { at, .. }
        | PortfolioEvent::HouseFill { at, .. }
        | PortfolioEvent::ResolveHalt { at, .. }
        | PortfolioEvent::PayDividend { at, .. } => Some(*at),
        PortfolioEvent::AccrueDividend { entitled_at, .. } => Some(*entitled_at),
        _ => None,
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PortfolioEnvironment {
    InternalPaper,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Portfolio {
    pub environment: PortfolioEnvironment,
    pub qualified: bool,
    pub live_eligible: bool,
    #[serde(with = "crate::ledger::wire")]
    pub initial_cash: i128,
    pub policy: PortfolioPolicy,
    pub aggregate: Ledger,
    pub sleeves: BTreeMap<String, Sleeve>,
    pub targets: BTreeMap<String, Vec<Target>>,
    pub orders: BTreeMap<String, SharedOrder>,
    pub fills: Vec<AttributedFill>,
    pub halted: bool,
    pub journals: Vec<PortfolioJournal>,
}
impl Portfolio {
    pub fn new(initial_cash: i128, policy: PortfolioPolicy) -> Result<Self, String> {
        policy.validate()?;
        let aggregate = Ledger::new(initial_cash)?;
        Ok(Self {
            environment: PortfolioEnvironment::InternalPaper,
            qualified: false,
            live_eligible: false,
            initial_cash,
            policy,
            aggregate,
            sleeves: BTreeMap::from([(HOUSE.into(), Sleeve::new(initial_cash, initial_cash))]),
            targets: BTreeMap::new(),
            orders: BTreeMap::new(),
            fills: vec![],
            halted: false,
            journals: vec![],
        })
    }
    pub fn apply(&mut self, event_id: &str, event: PortfolioEvent) -> Result<(), String> {
        self.validate()?;
        if !ident(event_id) {
            return Err("invalid portfolio event identity".into());
        }
        if let Some(old) = self.journals.iter().find(|j| j.event_id == event_id) {
            return if old.event == event {
                Ok(())
            } else {
                Err("conflicting portfolio event identity".into())
            };
        }
        if self.journals.len() >= MAX_EVENTS {
            return Err("portfolio event resource limit".into());
        }
        let mut next = self.clone();
        next.apply_raw(event_id, &event)?;
        next.journals.push(PortfolioJournal {
            event_id: event_id.into(),
            event,
        });
        next.check_invariants()?;
        *self = next;
        Ok(())
    }
    /// Rebuild all projections; rejects balanced tampering as well as arithmetic inconsistency.
    pub fn validate(&self) -> Result<(), String> {
        if self.journals.len() > MAX_EVENTS {
            return Err("portfolio event resource limit".into());
        }
        self.check_invariants()?;
        let mut replay = Self::new(self.initial_cash, self.policy.clone())?;
        let mut seen = BTreeSet::new();
        for j in &self.journals {
            if !ident(&j.event_id) || !seen.insert(&j.event_id) {
                return Err("duplicate/invalid portfolio journal identity".into());
            }
            replay.apply_raw(&j.event_id, &j.event)?;
            replay.journals.push(j.clone());
        }
        if &replay != self {
            return Err("portfolio journal/projection mismatch".into());
        }
        Ok(())
    }
    fn reservations(&self, sleeve: &str) -> Result<(i128, BTreeMap<String, u64>), String> {
        let mut cash = 0;
        let mut sells = BTreeMap::new();
        for o in self.orders.values().filter(|o| live(&o.state)) {
            for a in o.allocations.iter().filter(|a| a.sleeve == sleeve) {
                let q = a.quantity.checked_sub(a.filled).ok_or("overfill")?;
                if o.buy {
                    cash = add(cash, notional(o.bound_micros, q)?)?;
                } else {
                    cash = add(cash, notional(o.fee_bound_micros, q)?)?;
                    let n = quantity(&sells, &o.symbol)
                        .checked_add(q)
                        .ok_or("sell reservation overflow")?;
                    if n > 0 {
                        sells.insert(o.symbol.clone(), n);
                    }
                }
            }
        }
        Ok((cash, sells))
    }
    pub fn reserved_cash(&self) -> Result<i128, String> {
        self.sleeves
            .keys()
            .try_fold(0, |sum, s| add(sum, self.reservations(s)?.0))
    }
    pub fn last_observed_at(&self) -> Option<i64> {
        self.journals
            .iter()
            .filter_map(|j| event_time(&j.event))
            .max()
    }
    fn check_invariants(&self) -> Result<(), String> {
        self.policy.validate()?;
        self.aggregate.validate()?;
        if self.qualified || self.live_eligible {
            return Err("paper portfolio cannot acquire validation or live authority".into());
        }
        if self.sleeves.len() > self.policy.max_sleeves + 1
            || !self.sleeves.contains_key(HOUSE)
            || self.fills.len() > MAX_EVENTS
        {
            return Err("portfolio sleeve/fill resource bound".into());
        }
        let (mut cash, mut capital, mut fees, mut income, mut receivables) = (0, 0, 0, 0, 0);
        let mut holdings = BTreeMap::new();
        for (id, a) in &self.sleeves {
            if !ident(id)
                || a.cash < 0
                || a.net_capital < 0
                || a.net_capital > a.capital_ceiling
                || a.fees < 0
                || a.dividend_income < 0
            {
                return Err("invalid sleeve accounting/capital ceiling".into());
            }
            cash = add(cash, a.cash)?;
            capital = add(capital, a.net_capital)?;
            fees = add(fees, a.fees)?;
            income = add(income, a.dividend_income)?;
            receivables = add(receivables, a.receivables()?)?;
            let (reserved, sells) = self.reservations(id)?;
            if reserved > a.cash || sells.iter().any(|(s, q)| *q > quantity(&a.quantities, s)) {
                return Err("sleeve reservation exceeds cash/holdings".into());
            }
            for (s, q) in &a.quantities {
                if !valid_symbol(s) || *q == 0 {
                    return Err("invalid sleeve holding".into());
                }
                let n = quantity(&holdings, s)
                    .checked_add(*q)
                    .ok_or("aggregate quantity overflow")?;
                holdings.insert(s.clone(), n);
            }
        }
        let aggregate_holdings: BTreeMap<String, u64> = self
            .aggregate
            .positions
            .iter()
            .map(|(s, p)| (s.clone(), p.quantity))
            .collect();
        if cash != self.aggregate.cash
            || capital != self.aggregate.contributed
            || fees != self.aggregate.fees
            || income != self.aggregate.dividend_income
            || receivables != self.aggregate.receivables()?
            || holdings != aggregate_holdings
        {
            return Err("aggregate/sleeve/house conservation failure".into());
        }
        for (id, o) in &self.orders {
            if id != &o.id
                || !ident(id)
                || !valid_symbol(&o.symbol)
                || o.bound_micros <= 0
                || o.fee_bound_micros < 0
                || (o.buy && o.fee_bound_micros != 0)
                || o.allocations.is_empty()
                || o.allocations.len() > self.policy.max_sleeves + 1
            {
                return Err("invalid order projection".into());
            }
            let mut seen = BTreeSet::new();
            for a in &o.allocations {
                if !self.sleeves.contains_key(&a.sleeve)
                    || !seen.insert(&a.sleeve)
                    || !ident(&a.intent_id)
                    || a.quantity == 0
                    || a.filled > a.quantity
                {
                    return Err("invalid order allocation projection".into());
                }
            }
            if matches!(o.state, OrderState::Filled) != (o.remaining()? == 0) {
                return Err("order terminal quantity mismatch".into());
            }
        }
        for f in &self.fills {
            let q = f.allocations.iter().try_fold(0u64, |q, a| {
                q.checked_add(a.quantity).ok_or("fill quantity overflow")
            })?;
            let fee = f.allocations.iter().try_fold(0, |fee, a| add(fee, a.fee))?;
            if q != f.quantity || fee != f.fee {
                return Err("fill attribution conservation failure".into());
            }
        }
        Ok(())
    }
    pub fn unsubmitted_demands(&self) -> Result<Vec<Demand>, String> {
        let mut result = vec![];
        for (id, targets) in &self.targets {
            let a = self.sleeves.get(id).ok_or("target sleeve missing")?;
            if a.suspended {
                continue;
            }
            for t in targets {
                let mut expected = i128::from(quantity(&a.quantities, &t.symbol));
                for o in self
                    .orders
                    .values()
                    .filter(|o| live(&o.state) && o.symbol == t.symbol)
                {
                    for allocation in o.allocations.iter().filter(|a| a.sleeve == *id) {
                        let q = i128::from(
                            allocation
                                .quantity
                                .checked_sub(allocation.filled)
                                .ok_or("order overfill")?,
                        );
                        expected = add(expected, if o.buy { q } else { -q })?;
                    }
                }
                let delta = i128::from(t.quantity)
                    .checked_sub(expected)
                    .ok_or("target delta overflow")?;
                if delta != 0 {
                    result.push(Demand {
                        sleeve: id.clone(),
                        symbol: t.symbol.clone(),
                        buy: delta > 0,
                        quantity: u64::try_from(delta.unsigned_abs())
                            .map_err(|_| "demand quantity overflow")?,
                        intent_id: t.intent_id.clone(),
                    });
                }
            }
        }
        Ok(result)
    }
    fn apply_raw(&mut self, event_id: &str, event: &PortfolioEvent) -> Result<(), String> {
        if event_time(event).is_some_and(|at| {
            at < 0
                || self
                    .last_observed_at()
                    .is_some_and(|previous| at < previous)
        }) {
            return Err("portfolio observed event time cannot move backward".into());
        }
        match event {
            PortfolioEvent::CreateSleeve {
                sleeve,
                capital_ceiling,
            } => {
                if !ident(sleeve)
                    || sleeve == HOUSE
                    || self.sleeves.contains_key(sleeve)
                    || *capital_ceiling < 0
                    || self.sleeves.len() > self.policy.max_sleeves
                {
                    return Err("invalid/existing sleeve or capacity".into());
                }
                self.sleeves
                    .insert(sleeve.clone(), Sleeve::new(0, *capital_ceiling));
            }
            PortfolioEvent::AllocateCapital { sleeve, amount } => {
                if sleeve == HOUSE || *amount == 0 {
                    return Err("invalid capital allocation".into());
                }
                let a = self.sleeves.get(sleeve).ok_or("unknown sleeve")?;
                if *amount > 0 && a.suspended {
                    return Err("suspended sleeve cannot acquire capital".into());
                }
                let capital = add(a.net_capital, *amount)?;
                if capital < 0 || capital > a.capital_ceiling {
                    return Err("capital ceiling/withdrawal exceeded".into());
                }
                let house = self.sleeves.get(HOUSE).ok_or("missing house")?;
                let sleeve_cash = add(a.cash, *amount)?;
                let house_cash = house.cash.checked_sub(*amount).ok_or("capital overflow")?;
                if sleeve_cash < self.reservations(sleeve)?.0
                    || house_cash < self.reservations(HOUSE)?.0
                {
                    return Err("capital cash is reserved/unavailable".into());
                }
                let house_capital = house
                    .net_capital
                    .checked_sub(*amount)
                    .ok_or("capital overflow")?;
                if house_capital < 0 {
                    return Err("house capital unavailable".into());
                }
                let a = self.sleeves.get_mut(sleeve).ok_or("unknown sleeve")?;
                a.cash = sleeve_cash;
                a.net_capital = capital;
                let h = self.sleeves.get_mut(HOUSE).ok_or("missing house")?;
                h.cash = house_cash;
                h.net_capital = house_capital;
            }
            PortfolioEvent::Suspend {
                sleeve,
                suspended,
                reason,
            } => {
                if sleeve == HOUSE || reason.trim().is_empty() || reason.len() > 1024 {
                    return Err("invalid suspension record".into());
                }
                self.sleeves
                    .get_mut(sleeve)
                    .ok_or("unknown sleeve")?
                    .suspended = *suspended;
            }
            PortfolioEvent::SetTargets { sleeve, targets } => {
                let a = self.sleeves.get(sleeve).ok_or("unknown sleeve")?;
                if sleeve == HOUSE || a.suspended || self.halted || targets.len() > 256 {
                    return Err("new intents suspended or excessive".into());
                }
                let mut seen = BTreeSet::new();
                for t in targets {
                    if &t.sleeve != sleeve
                        || !valid_symbol(&t.symbol)
                        || !ident(&t.intent_id)
                        || !seen.insert(&t.symbol)
                    {
                        return Err("invalid/duplicate target".into());
                    }
                }
                let mut sorted = targets.clone();
                sorted.sort_by(|a, b| a.symbol.cmp(&b.symbol));
                self.targets.insert(sleeve.clone(), sorted);
            }
            PortfolioEvent::NetTargets {
                symbol,
                mark: price,
                at,
            } => self.net_targets(symbol, price, *at)?,
            PortfolioEvent::Reserve { order, marks, at } => {
                if self.halted
                    || self.orders.contains_key(&order.id)
                    || self.orders.values().filter(|o| live(&o.state)).count()
                        >= self.policy.max_open_orders
                    || order.state != OrderState::Reserved
                    || !ident(&order.id)
                    || !valid_symbol(&order.symbol)
                    || order.bound_micros <= 0
                    || order.fee_bound_micros < 0
                    || (order.buy && order.fee_bound_micros != 0)
                    || order.allocations.is_empty()
                {
                    return Err("invalid/duplicate reservation or halted portfolio".into());
                }
                let mut order = order.clone();
                order.allocations.sort_by(|a, b| a.sleeve.cmp(&b.sleeve));
                let mut seen = BTreeSet::new();
                let mut qty = 0u64;
                let demands = self.unsubmitted_demands()?;
                for a in &order.allocations {
                    let sleeve = self
                        .sleeves
                        .get(&a.sleeve)
                        .ok_or("unknown allocation sleeve")?;
                    if sleeve.suspended
                        || a.filled != 0
                        || a.quantity == 0
                        || !ident(&a.intent_id)
                        || !seen.insert(&a.sleeve)
                    {
                        return Err("invalid/suspended order allocation".into());
                    }
                    if a.sleeve != HOUSE
                        && !demands.iter().any(|d| {
                            d.sleeve == a.sleeve
                                && d.symbol == order.symbol
                                && d.buy == order.buy
                                && d.intent_id == a.intent_id
                                && d.quantity >= a.quantity
                        })
                    {
                        return Err("order allocation exceeds matching unsubmitted intent".into());
                    }
                    qty = qty
                        .checked_add(a.quantity)
                        .ok_or("order quantity overflow")?;
                }
                if notional(order.bound_micros, qty)? > self.policy.max_order_micros {
                    return Err("portfolio order ceiling".into());
                }
                self.orders.insert(order.id.clone(), order);
                self.check_invariants()?;
                self.check_risk(marks, *at)?;
            }
            PortfolioEvent::Dispatch { order_id } => {
                if self.halted {
                    return Err("dispatch halted".into());
                }
                if self
                    .orders
                    .get(order_id)
                    .ok_or("unknown order")?
                    .allocations
                    .iter()
                    .any(|a| self.sleeves[&a.sleeve].suspended)
                {
                    return Err("suspended sleeve cannot dispatch a new order".into());
                }
                let o = self.orders.get_mut(order_id).ok_or("unknown order")?;
                if o.state != OrderState::Reserved {
                    return Err("order not reserved".into());
                }
                o.state = OrderState::PotentiallySent;
            }
            PortfolioEvent::Ambiguous { order_id } => {
                let o = self.orders.get_mut(order_id).ok_or("unknown order")?;
                if o.state != OrderState::PotentiallySent {
                    return Err("order was not potentially sent".into());
                }
                o.state = OrderState::Unknown;
                self.halted = true;
            }
            PortfolioEvent::Acknowledge { order_id } => {
                let o = self.orders.get_mut(order_id).ok_or("unknown order")?;
                if !matches!(o.state, OrderState::PotentiallySent | OrderState::Unknown) {
                    return Err("invalid acknowledgment".into());
                }
                o.state = OrderState::Acknowledged;
            }
            PortfolioEvent::RequestCancel { order_id } => {
                let o = self.orders.get_mut(order_id).ok_or("unknown order")?;
                if !matches!(o.state, OrderState::Acknowledged | OrderState::PartFilled) {
                    return Err("unresolved/unsent/terminal order cannot cancel".into());
                }
                o.state = OrderState::CancelPending;
            }
            PortfolioEvent::ConfirmCancel { order_id } => {
                let o = self.orders.get_mut(order_id).ok_or("unknown order")?;
                if o.state != OrderState::CancelPending {
                    return Err("cancellation not pending".into());
                }
                o.state = OrderState::Canceled;
            }
            PortfolioEvent::Reject { order_id } => {
                let o = self.orders.get_mut(order_id).ok_or("unknown order")?;
                if !matches!(
                    o.state,
                    OrderState::Reserved
                        | OrderState::PotentiallySent
                        | OrderState::Unknown
                        | OrderState::Acknowledged
                ) {
                    return Err("invalid rejection".into());
                }
                o.state = OrderState::Rejected;
            }
            PortfolioEvent::ResolveHalt { reason, marks, at } => {
                if reason.trim().is_empty()
                    || reason.len() > 1024
                    || self.orders.values().any(|o| {
                        matches!(o.state, OrderState::Unknown | OrderState::PotentiallySent)
                    })
                {
                    return Err("unresolved order ambiguity or missing resolution".into());
                }
                self.check_risk(marks, *at)?;
                self.halted = false;
            }
            PortfolioEvent::Fill {
                order_id,
                quantity,
                price,
                fee,
                marks,
                at,
            } => {
                self.apply_fill(event_id, Some(order_id), "", false, *quantity, *price, *fee)?;
                self.halt_if_exposure_breached(marks, *at);
            }
            PortfolioEvent::HouseFill {
                symbol,
                buy,
                quantity,
                price,
                fee,
                marks,
                at,
            } => {
                self.apply_fill(event_id, None, symbol, *buy, *quantity, *price, *fee)?;
                self.halt_if_exposure_breached(marks, *at);
            }
            PortfolioEvent::Split {
                symbol,
                numerator,
                denominator,
            } => {
                if *numerator == 0
                    || *denominator == 0
                    || self
                        .orders
                        .values()
                        .any(|o| o.symbol == *symbol && live(&o.state))
                {
                    return Err("split requires reconciled orders and positive ratio".into());
                }
                self.aggregate
                    .split(event_id, symbol, *numerator, *denominator)?;
                let scale = |q: u64| -> Result<u64, String> {
                    let n = (q as u128)
                        .checked_mul(*numerator as u128)
                        .ok_or("split overflow")?;
                    if n % (*denominator as u128) != 0 {
                        return Err(
                            "fractional sleeve/target split requires explicit cash-in-lieu policy"
                                .into(),
                        );
                    }
                    u64::try_from(n / (*denominator as u128))
                        .map_err(|_| "split quantity overflow".into())
                };
                for a in self.sleeves.values_mut() {
                    if let Some(q) = a.quantities.get_mut(symbol) {
                        *q = scale(*q)?;
                    }
                }
                for t in self
                    .targets
                    .values_mut()
                    .flatten()
                    .filter(|t| t.symbol == *symbol)
                {
                    t.quantity = scale(t.quantity)?;
                }
            }
            PortfolioEvent::AccrueDividend {
                action_id,
                symbol,
                amount_per_share,
                entitled_at,
                payable_at,
            } => {
                self.aggregate.accrue_dividend(
                    event_id,
                    action_id,
                    symbol,
                    *amount_per_share,
                    *entitled_at,
                    *payable_at,
                )?;
                for a in self.sleeves.values_mut() {
                    let amount = notional(*amount_per_share, quantity(&a.quantities, symbol))?;
                    a.claims.insert(
                        action_id.clone(),
                        Claim {
                            amount,
                            paid: false,
                        },
                    );
                    a.dividend_income = add(a.dividend_income, amount)?;
                }
            }
            PortfolioEvent::PayDividend { action_id, at } => {
                self.aggregate.pay_dividend(event_id, action_id, *at)?;
                for a in self.sleeves.values_mut() {
                    if let Some(claim) = a.claims.get_mut(action_id) {
                        if claim.paid {
                            return Err("dividend already paid".into());
                        }
                        a.cash = add(a.cash, claim.amount)?;
                        claim.paid = true;
                    }
                }
            }
        }
        Ok(())
    }
    fn halt_if_exposure_breached(&mut self, marks: &BTreeMap<String, ObservedMark>, at: i64) {
        if self.check_risk(marks, at).is_err() {
            self.halted = true;
        }
    }
    fn check_risk(&self, marks: &BTreeMap<String, ObservedMark>, at: i64) -> Result<(), String> {
        let mut exposure = BTreeMap::new();
        let mut equity = add(self.aggregate.cash, self.aggregate.receivables()?)?;
        for (s, p) in &self.aggregate.positions {
            let v = notional(
                mark(marks, s, at, self.policy.max_mark_age_seconds)?,
                p.quantity,
            )?;
            exposure.insert(s.clone(), v);
            equity = add(equity, v)?;
        }
        // Outstanding sells are never credited against a buy commitment: either can fill first.
        for o in self.orders.values().filter(|o| o.buy && live(&o.state)) {
            let current = mark(marks, &o.symbol, at, self.policy.max_mark_age_seconds)?;
            let v = notional(current.max(o.bound_micros), o.remaining()?)?;
            exposure.insert(
                o.symbol.clone(),
                add(*exposure.get(&o.symbol).unwrap_or(&0), v)?,
            );
        }
        if equity <= 0 {
            return Err("nonpositive portfolio equity".into());
        }
        let max_symbol = equity
            .checked_mul(self.policy.max_symbol_bps as i128)
            .ok_or("risk overflow")?
            / 10_000;
        let max_gross = equity
            .checked_mul(self.policy.max_gross_bps as i128)
            .ok_or("risk overflow")?
            / 10_000;
        let mut gross = 0;
        for v in exposure.values() {
            if *v > max_symbol {
                return Err("aggregate symbol exposure ceiling".into());
            }
            gross = add(gross, *v)?;
        }
        if gross > max_gross {
            return Err("aggregate gross exposure ceiling".into());
        }
        Ok(())
    }
    fn net_targets(
        &mut self,
        symbol: &str,
        observed: &ObservedMark,
        at: i64,
    ) -> Result<(), String> {
        if self.halted || !valid_symbol(symbol) {
            return Err("netting halted or invalid symbol".into());
        }
        let price = mark(
            &BTreeMap::from([(symbol.into(), observed.clone())]),
            symbol,
            at,
            self.policy.max_mark_age_seconds,
        )?;
        let demands = self.unsubmitted_demands()?;
        let mut buys: Vec<Demand> = demands
            .iter()
            .filter(|d| d.symbol == symbol && d.buy)
            .cloned()
            .collect();
        let mut sells: Vec<Demand> = demands
            .iter()
            .filter(|d| d.symbol == symbol && !d.buy)
            .cloned()
            .collect();
        buys.sort_by(|a, b| a.sleeve.cmp(&b.sleeve));
        sells.sort_by(|a, b| a.sleeve.cmp(&b.sleeve));
        for b in &mut buys {
            for s in &mut sells {
                if b.quantity == 0 || s.quantity == 0 || b.sleeve == s.sleeve {
                    continue;
                }
                let buyer = self.sleeves.get(&b.sleeve).ok_or("buyer missing")?;
                let seller = self.sleeves.get(&s.sleeve).ok_or("seller missing")?;
                let available_cash = buyer
                    .cash
                    .checked_sub(self.reservations(&b.sleeve)?.0)
                    .ok_or("cash reservation mismatch")?;
                let available_quantity = quantity(&seller.quantities, symbol)
                    .checked_sub(quantity(&self.reservations(&s.sleeve)?.1, symbol))
                    .ok_or("sell reservation mismatch")?;
                let affordable = u64::try_from((available_cash / price).min(u64::MAX as i128))
                    .map_err(|_| "cash unavailable")?;
                let q = b
                    .quantity
                    .min(s.quantity)
                    .min(available_quantity)
                    .min(affordable);
                if q == 0 {
                    continue;
                }
                let value = notional(price, q)?;
                let buyer = self.sleeves.get_mut(&b.sleeve).ok_or("buyer missing")?;
                buyer.cash = buyer.cash.checked_sub(value).ok_or("cash overflow")?;
                adjust(&mut buyer.quantities, symbol, q, true)?;
                let seller = self.sleeves.get_mut(&s.sleeve).ok_or("seller missing")?;
                seller.cash = add(seller.cash, value)?;
                adjust(&mut seller.quantities, symbol, q, false)?;
                b.quantity -= q;
                s.quantity -= q;
            }
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn apply_fill(
        &mut self,
        event_id: &str,
        order_id: Option<&String>,
        symbol: &str,
        buy: bool,
        q: u64,
        price: i128,
        fee: i128,
    ) -> Result<(), String> {
        if q == 0 || price <= 0 || fee < 0 {
            return Err("invalid observed fill".into());
        }
        let (symbol, buy, mut allocations) = if let Some(id) = order_id {
            let o = self.orders.get(id).ok_or("unknown fill order")?;
            if !matches!(
                o.state,
                OrderState::PotentiallySent
                    | OrderState::Unknown
                    | OrderState::Acknowledged
                    | OrderState::PartFilled
                    | OrderState::CancelPending
            ) || q > o.remaining()?
            {
                return Err("unsent/terminal order or overfill".into());
            }
            if o.buy && add(notional(price, q)?, fee)? > notional(o.bound_micros, q)? {
                return Err("fill exceeds reserved all-in bound".into());
            }
            if !o.buy && fee > notional(o.fee_bound_micros, q)? {
                return Err("sell fill exceeds reserved fee bound".into());
            }
            let mut remaining = q;
            let mut result = vec![];
            // Frozen lexical priority is stable across any partial-fill partition.
            for a in &o.allocations {
                let n = remaining.min(a.quantity - a.filled);
                if n > 0 {
                    result.push(FillAttribution {
                        sleeve: a.sleeve.clone(),
                        quantity: n,
                        fee: 0,
                    });
                    remaining -= n;
                }
            }
            (o.symbol.clone(), o.buy, result)
        } else {
            if !valid_symbol(symbol) {
                return Err("invalid external/manual symbol".into());
            }
            (
                symbol.into(),
                buy,
                vec![FillAttribution {
                    sleeve: HOUSE.into(),
                    quantity: q,
                    fee: 0,
                }],
            )
        };
        // Largest remainder allocates every fee micro-unit; lexical order breaks ties.
        let mut assigned = 0;
        let mut fractions = vec![];
        for (i, a) in allocations.iter_mut().enumerate() {
            let f = fee
                .checked_mul(a.quantity as i128)
                .ok_or("fee attribution overflow")?;
            a.fee = f / q as i128;
            assigned = add(assigned, a.fee)?;
            fractions.push((f % q as i128, i));
        }
        fractions.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let remainder = usize::try_from(fee.checked_sub(assigned).ok_or("fee remainder overflow")?)
            .map_err(|_| "fee remainder overflow")?;
        if remainder > allocations.len() {
            return Err("fee allocation arithmetic failure".into());
        }
        for (_, i) in fractions.into_iter().take(remainder) {
            allocations[i].fee = add(allocations[i].fee, 1)?;
        }
        for allocation in &allocations {
            let a = self
                .sleeves
                .get(&allocation.sleeve)
                .ok_or("allocation sleeve missing")?;
            let gross = notional(price, allocation.quantity)?;
            let after = if buy {
                a.cash
                    .checked_sub(add(gross, allocation.fee)?)
                    .ok_or("fill cash overflow")?
            } else {
                add(a.cash, gross)?
                    .checked_sub(allocation.fee)
                    .ok_or("fill fee overflow")?
            };
            if after < 0 {
                return Err("fill exceeds sleeve cash".into());
            }
            let a = self
                .sleeves
                .get_mut(&allocation.sleeve)
                .ok_or("allocation sleeve missing")?;
            a.cash = after;
            a.fees = add(a.fees, allocation.fee)?;
            adjust(&mut a.quantities, &symbol, allocation.quantity, buy)?;
        }
        if let Some(id) = order_id {
            let o = self.orders.get_mut(id).ok_or("fill order missing")?;
            for attribution in &allocations {
                let a = o
                    .allocations
                    .iter_mut()
                    .find(|a| a.sleeve == attribution.sleeve)
                    .ok_or("allocation missing")?;
                a.filled = a
                    .filled
                    .checked_add(attribution.quantity)
                    .ok_or("overfill")?;
            }
            o.state = if o.remaining()? == 0 {
                OrderState::Filled
            } else if o.state == OrderState::CancelPending {
                OrderState::CancelPending
            } else {
                OrderState::PartFilled
            };
        }
        if buy {
            self.aggregate.buy(event_id, &symbol, q, price, fee)?;
        } else {
            self.aggregate.sell(event_id, &symbol, q, price, fee)?;
        }
        self.fills.push(AttributedFill {
            event_id: event_id.into(),
            order_id: order_id.cloned(),
            symbol,
            buy,
            quantity: q,
            price,
            fee,
            allocations,
        });
        Ok(())
    }
}

/// Every row is a synchronous vector of simple returns. `available_at` must be
/// strictly before the allocation decision; future rows never enter estimation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ReturnObservation {
    pub period_end: i64,
    pub available_at: i64,
    pub returns: BTreeMap<String, f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AllocationMethod {
    EqualWeight,
    InverseVolatility,
    /// Diagonal-target shrinkage: (1-lambda)*sample + lambda*diag(sample).
    MinimumVariance {
        shrinkage: f64,
    },
    EqualRiskContribution {
        shrinkage: f64,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AllocationRequest {
    pub schema: String,
    pub universe: Vec<String>,
    pub method: AllocationMethod,
    pub observations: Vec<ReturnObservation>,
    pub at: i64,
    pub window: usize,
    pub min_observations: usize,
    pub max_observation_age_seconds: i64,
    pub gross_bps: u32,
    pub lower_bps: u32,
    pub upper_bps: u32,
    /// Per-observation volatility, not an annualized value or performance promise.
    pub target_volatility: Option<f64>,
    pub volatility_floor: f64,
    pub max_turnover_bps: u32,
    pub previous_weights_bps: BTreeMap<String, u32>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AllocationProposal {
    pub schema: String,
    pub input_identity: String,
    pub weights_bps: BTreeMap<String, u32>,
    pub cash_bps: u32,
    pub observations_used: usize,
    pub last_period_end: Option<i64>,
    pub last_available_at: Option<i64>,
    pub estimated_volatility_per_observation: Option<f64>,
    pub risk_contribution_fractions: Option<BTreeMap<String, f64>>,
    pub turnover_bps: u32,
    pub iterations: usize,
    pub qualified: bool,
    pub live_eligible: bool,
    pub limitations: Vec<String>,
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn matvec(a: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    a.iter().map(|r| dot(r, x)).collect()
}
fn variance(c: &[Vec<f64>], w: &[f64]) -> Result<f64, String> {
    let v = dot(w, &matvec(c, w));
    if !v.is_finite() || v <= 0.0 {
        Err("nonpositive/undefined estimated portfolio variance".into())
    } else {
        Ok(v)
    }
}
fn positive_definite(a: &[Vec<f64>]) -> Result<(), String> {
    let n = a.len();
    let scale = (0..n).map(|i| a[i][i]).fold(0.0_f64, f64::max);
    if !scale.is_finite() || scale <= 0.0 {
        return Err("nonpositive covariance scale".into());
    }
    let mut l = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let mut v = a[i][j] / scale;
            for k in 0..j {
                v -= l[i][k] * l[j][k];
            }
            if i == j {
                if !v.is_finite() || v <= 1e-14 {
                    return Err(
                        "singular/indefinite or numerically ill-conditioned covariance".into(),
                    );
                }
                l[i][j] = v.sqrt();
            } else {
                l[i][j] = v / l[j][j];
            }
        }
    }
    Ok(())
}
fn project_simplex(v: &[f64], gross: f64, lower: f64, upper: f64) -> Result<Vec<f64>, String> {
    if gross < (v.len() as f64) * lower - 1e-12 || gross > (v.len() as f64) * upper + 1e-12 {
        return Err("infeasible bounded simplex".into());
    }
    let mut lo = v.iter().map(|x| x - upper).fold(f64::INFINITY, f64::min) - 1.0;
    let mut hi = v
        .iter()
        .map(|x| x - lower)
        .fold(f64::NEG_INFINITY, f64::max)
        + 1.0;
    for _ in 0..120 {
        let mid = (lo + hi) / 2.0;
        let sum: f64 = v.iter().map(|x| (x - mid).clamp(lower, upper)).sum();
        if sum > gross {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let theta = (lo + hi) / 2.0;
    let w: Vec<f64> = v.iter().map(|x| (x - theta).clamp(lower, upper)).collect();
    if (w.iter().sum::<f64>() - gross).abs() > 1e-10 {
        return Err("bounded simplex numerical failure".into());
    }
    Ok(w)
}
fn sample_covariance(
    rows: &[&ReturnObservation],
    universe: &[String],
) -> Result<Vec<Vec<f64>>, String> {
    let n = universe.len();
    let t = rows.len();
    if t < 2 {
        return Err("covariance requires at least two synchronous observations".into());
    }
    let mut means = vec![0.0; n];
    for row in rows {
        if row.returns.len() != n {
            return Err("risk estimation requires complete synchronous universe".into());
        }
        for (i, s) in universe.iter().enumerate() {
            let r = *row.returns.get(s).ok_or("missing synchronous return")?;
            if !r.is_finite() || r < -1.0 || r.abs() > 1e6 {
                return Err("invalid simple return in covariance estimate".into());
            }
            means[i] += r / (t as f64);
        }
    }
    let mut c = vec![vec![0.0; n]; n];
    for row in rows {
        for i in 0..n {
            let a = row.returns[&universe[i]] - means[i];
            for j in 0..=i {
                c[i][j] += a * (row.returns[&universe[j]] - means[j]) / (t - 1) as f64;
            }
        }
    }
    for i in 0..n {
        for j in 0..i {
            c[j][i] = c[i][j];
        }
    }
    if c.iter().flatten().any(|x| !x.is_finite()) {
        return Err("covariance arithmetic overflow".into());
    }
    Ok(c)
}
fn rounded_weights(
    weights: &[f64],
    universe: &[String],
    lower: u32,
    upper: u32,
    gross: u32,
) -> Result<BTreeMap<String, u32>, String> {
    let mut integers = vec![];
    let mut fractions = vec![];
    for (i, w) in weights.iter().enumerate() {
        let scaled = w * 10_000.0;
        if !scaled.is_finite() || scaled < lower as f64 - 1e-7 || scaled > upper as f64 + 1e-7 {
            return Err("allocation violates integer weight constraints".into());
        }
        let floor = scaled.floor().max(lower as f64).min(upper as f64) as u32;
        integers.push(floor);
        fractions.push((scaled - floor as f64, i));
    }
    let sum: u32 = integers.iter().sum();
    if sum > gross {
        return Err("integer allocation floor exceeds gross constraint".into());
    }
    let remainder = gross - sum;
    fractions.sort_by(|a, b| b.0.total_cmp(&a.0).then(universe[a.1].cmp(&universe[b.1])));
    let mut assigned = 0;
    for (_, i) in fractions {
        if assigned == remainder {
            break;
        }
        if integers[i] < upper {
            integers[i] += 1;
            assigned += 1;
        }
    }
    if assigned != remainder {
        return Err("integer allocation constraints cannot be satisfied".into());
    }
    Ok(universe.iter().cloned().zip(integers).collect())
}
/// Pure, deterministic research/paper allocation. Numerical estimates are
/// diagnostics; integer basis-point proposals carry no validation/live authority.
pub fn allocate(request: &AllocationRequest) -> Result<AllocationProposal, String> {
    let n = request.universe.len();
    if request.schema != "portfolio-allocation/1"
        || n == 0
        || n > 64
        || request.at < 0
        || request.window < 2
        || request.window > 10_000
        || request.min_observations < 2
        || request.min_observations > request.window
        || request.max_observation_age_seconds < 0
        || request.observations.len() > 100_000
        || request.observations.len().saturating_mul(n) > 2_000_000
        || request.gross_bps > 10_000
        || request.lower_bps > request.upper_bps
        || request.upper_bps > 10_000
        || request.max_turnover_bps > 20_000
        || !request.volatility_floor.is_finite()
        || request.volatility_floor <= 0.0
    {
        return Err("invalid/resource-excessive allocation request".into());
    }
    let mut universe = request.universe.clone();
    universe.sort();
    universe.dedup();
    if universe.len() != n || universe.iter().any(|s| !valid_symbol(s)) {
        return Err("invalid/duplicate allocation universe".into());
    }
    if (n as u64) * (request.lower_bps as u64) > request.gross_bps as u64
        || (n as u64) * (request.upper_bps as u64) < request.gross_bps as u64
    {
        return Err("infeasible allocation bounds".into());
    }
    let mut rows = vec![];
    let mut last = None;
    for row in &request.observations {
        if row.period_end < 0
            || row.available_at < row.period_end
            || last.is_some_and(|v| row.period_end <= v)
        {
            return Err("unordered/duplicate or impossible return availability".into());
        }
        last = Some(row.period_end);
        if row.period_end < request.at && row.available_at < request.at {
            rows.push(row);
        }
    }
    if rows.len() > request.window {
        rows.drain(..rows.len() - request.window);
    }
    let needs_cov = !matches!(request.method, AllocationMethod::EqualWeight)
        || request.target_volatility.is_some();
    if needs_cov && rows.len() < request.min_observations {
        return Err("insufficient lagged synchronous observations".into());
    }
    if needs_cov
        && rows.last().is_none_or(|row| {
            request.at - row.period_end > request.max_observation_age_seconds
                || request.at - row.available_at > request.max_observation_age_seconds
        })
    {
        return Err("stale lagged covariance observations".into());
    }
    let covariance = if needs_cov {
        Some(sample_covariance(&rows, &universe)?)
    } else {
        None
    };
    if matches!(
        request.method,
        AllocationMethod::EqualWeight | AllocationMethod::InverseVolatility
    ) {
        if let Some(c) = &covariance {
            positive_definite(c)?;
        }
    }
    let gross = request.gross_bps as f64 / 10_000.0;
    let lower = request.lower_bps as f64 / 10_000.0;
    let upper = request.upper_bps as f64 / 10_000.0;
    let mut iterations = 0;
    let mut weights = vec![gross / n as f64; n];
    let mut risk_cov = covariance.clone();
    match request.method {
        AllocationMethod::EqualWeight => {}
        AllocationMethod::InverseVolatility => {
            let c = covariance.as_ref().ok_or("missing covariance")?;
            let mut raw = vec![];
            for (i, row) in c.iter().enumerate() {
                if row[i] <= 0.0 {
                    return Err("zero/negative instrument variance".into());
                }
                raw.push(1.0 / row[i].sqrt().max(request.volatility_floor));
            }
            let sum: f64 = raw.iter().sum();
            weights = raw.iter().map(|x| x / sum * gross).collect();
            // Projection is an explicit constrained inverse-vol rule, not silent bound relaxation.
            weights = project_simplex(&weights, gross, lower, upper)?;
        }
        AllocationMethod::MinimumVariance { shrinkage }
        | AllocationMethod::EqualRiskContribution { shrinkage } => {
            if !shrinkage.is_finite() || !(0.0..=1.0).contains(&shrinkage) {
                return Err("shrinkage must be in [0,1]".into());
            }
            let mut c = covariance.clone().ok_or("missing covariance")?;
            for (i, row) in c.iter_mut().enumerate() {
                for (j, value) in row.iter_mut().enumerate() {
                    if i != j {
                        *value *= 1.0 - shrinkage;
                    }
                }
            }
            positive_definite(&c)?;
            risk_cov = Some(c.clone());
            let scale = (0..n).map(|i| c[i][i]).fold(0.0_f64, f64::max);
            for row in &mut c {
                for value in row {
                    *value /= scale;
                }
            }
            if matches!(request.method, AllocationMethod::MinimumVariance { .. }) {
                let lipschitz = c
                    .iter()
                    .map(|r| r.iter().map(|x| x.abs()).sum::<f64>())
                    .fold(0.0_f64, f64::max);
                let mut converged = false;
                for k in 0..20_000 {
                    let gradient = matvec(&c, &weights);
                    let v: Vec<f64> = weights
                        .iter()
                        .zip(gradient)
                        .map(|(w, g)| w - g / lipschitz)
                        .collect();
                    let next = project_simplex(&v, gross, lower, upper)?;
                    let delta = next
                        .iter()
                        .zip(&weights)
                        .map(|(a, b)| (a - b).abs())
                        .fold(0.0_f64, f64::max);
                    weights = next;
                    iterations = k + 1;
                    if delta < 1e-12 {
                        converged = true;
                        break;
                    }
                }
                if !converged {
                    return Err("constrained minimum variance optimizer did not converge".into());
                }
            } else {
                let mut x = vec![1.0; n];
                let mut converged = false;
                for k in 0..20_000 {
                    let mut delta = 0.0_f64;
                    for i in 0..n {
                        let off: f64 = (0..n).filter(|j| *j != i).map(|j| c[i][j] * x[j]).sum();
                        let discriminant = off * off + 4.0 * c[i][i];
                        let next = if off >= 0.0 {
                            2.0 / (off + discriminant.sqrt())
                        } else {
                            (-off + discriminant.sqrt()) / (2.0 * c[i][i])
                        };
                        if !next.is_finite() || next <= 0.0 {
                            return Err("ERC numerical failure".into());
                        }
                        delta = delta.max((next - x[i]).abs());
                        x[i] = next;
                    }
                    iterations = k + 1;
                    if delta < 1e-12 {
                        converged = true;
                        break;
                    }
                }
                if !converged {
                    return Err("equal risk contribution optimizer did not converge".into());
                }
                let sum: f64 = x.iter().sum();
                weights = x.iter().map(|v| v / sum * gross).collect();
                // Capping an ERC solution would cease to be ERC: reject infeasible requests.
                if weights
                    .iter()
                    .any(|w| *w < lower - 1e-10 || *w > upper + 1e-10)
                {
                    return Err(
                        "equal risk contribution solution infeasible under weight bounds".into(),
                    );
                }
                let product = matvec(&c, &weights);
                let v = variance(&c, &weights)?;
                if weights
                    .iter()
                    .zip(product)
                    .any(|(w, m)| (w * m / v - 1.0 / n as f64).abs() > 1e-8)
                {
                    return Err("ERC first-order risk contribution check failed".into());
                }
            }
        }
    }
    let mut effective_gross = request.gross_bps;
    if let Some(target) = request.target_volatility {
        if !target.is_finite() || target <= 0.0 {
            return Err("invalid target volatility".into());
        }
        let v = variance(covariance.as_ref().ok_or("missing covariance")?, &weights)?.sqrt();
        let factor = (target / v.max(request.volatility_floor)).min(1.0);
        for w in &mut weights {
            *w *= factor;
        }
        effective_gross = (weights.iter().sum::<f64>() * 10_000.0).floor() as u32;
        // Residual risk-target rounding goes to cash. Lower bounds remain hard.
        let total: f64 = weights.iter().sum();
        if total > 0.0 {
            for w in &mut weights {
                *w *= effective_gross as f64 / 10_000.0 / total;
            }
        }
    }
    let mut weights_bps = rounded_weights(
        &weights,
        &universe,
        request.lower_bps,
        request.upper_bps,
        effective_gross,
    )?;
    // Basis-point remainder allocation can raise variance very slightly. Move
    // one gross basis point at a time to cash until the rounded proposal also
    // respects the requested model-volatility bound; never relax lower bounds.
    if let Some(target) = request.target_volatility {
        while effective_gross > 0 {
            let rounded: Vec<f64> = universe
                .iter()
                .map(|s| weights_bps[s] as f64 / 10_000.0)
                .collect();
            if variance(covariance.as_ref().ok_or("missing covariance")?, &rounded)?.sqrt()
                <= target * (1.0 + 1e-12)
            {
                break;
            }
            let previous_gross = effective_gross;
            effective_gross -= 1;
            if (n as u64) * request.lower_bps as u64 > effective_gross as u64 {
                return Err("volatility target infeasible under minimum allocations".into());
            }
            for weight in &mut weights {
                *weight *= effective_gross as f64 / previous_gross as f64;
            }
            weights_bps = rounded_weights(
                &weights,
                &universe,
                request.lower_bps,
                request.upper_bps,
                effective_gross,
            )?;
        }
    }
    if request
        .previous_weights_bps
        .keys()
        .any(|s| !universe.contains(s))
        || request.previous_weights_bps.values().any(|v| *v > 10_000)
        || request
            .previous_weights_bps
            .values()
            .map(|v| *v as u64)
            .sum::<u64>()
            > 10_000
    {
        return Err("invalid previous weights".into());
    }
    let mut turnover = 0u32;
    for (s, w) in &weights_bps {
        turnover = turnover
            .checked_add(w.abs_diff(*request.previous_weights_bps.get(s).unwrap_or(&0)))
            .ok_or("turnover overflow")?;
    }
    if turnover > request.max_turnover_bps {
        return Err("allocation exceeds frozen turnover bound".into());
    }
    let rounded: Vec<f64> = universe
        .iter()
        .map(|s| weights_bps[s] as f64 / 10_000.0)
        .collect();
    let estimated_volatility_per_observation = if effective_gross == 0 {
        Some(0.0)
    } else if let Some(c) = &covariance {
        Some(variance(c, &rounded)?.sqrt())
    } else {
        None
    };
    let risk_contribution_fractions = if effective_gross == 0 {
        None
    } else if let Some(c) = &risk_cov {
        let v = variance(c, &rounded)?;
        let m = matvec(c, &rounded);
        Some(
            universe
                .iter()
                .enumerate()
                .map(|(i, s)| (s.clone(), rounded[i] * m[i] / v))
                .collect(),
        )
    } else {
        None
    };
    Ok(AllocationProposal {schema:"portfolio-allocation-proposal/1".into(),input_identity:crate::identity::identity("portfolio-allocation-request/1",request)?,weights_bps,cash_bps:10_000-effective_gross,observations_used:rows.len(),last_period_end:rows.last().map(|r|r.period_end),last_available_at:rows.iter().map(|r|r.available_at).max(),estimated_volatility_per_observation,risk_contribution_fractions,turnover_bps:turnover,iterations,qualified:false,live_eligible:false,limitations:vec!["Allocation rule is a research variant; this proposal conveys no scientific qualification or live capital authority.".into(),"Covariance and volatility are lagged sample estimates per observation; economic overlap and regime stress need separately dated exposure data.".into(),"Integer basis-point rounding leaves residual cash and slightly changes continuous risk contributions.".into()]})
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ExposureMap {
    pub symbol: String,
    pub observed_at: i64,
    pub effective_at: i64,
    /// Signed factor loadings in basis points. Unknown mappings are rejected.
    pub factors_bps: BTreeMap<String, i32>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FactorExposure {
    pub factor: String,
    #[serde(with = "crate::ledger::wire")]
    pub micros: i128,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RiskSnapshot {
    #[serde(with = "crate::ledger::wire")]
    pub nav: i128,
    #[serde(with = "crate::ledger::wire")]
    pub cash: i128,
    #[serde(with = "crate::ledger::wire")]
    pub reserved_cash: i128,
    #[serde(with = "crate::ledger::wire")]
    pub gross_micros: i128,
    pub factor_exposures: Vec<FactorExposure>,
    /// Signed mark-to-market change at the declared instrument shock; pending
    /// buys are included at their bound and pending sells never reduce loss.
    #[serde(with = "crate::ledger::wire")]
    pub stressed_change_micros: i128,
}
impl Portfolio {
    pub fn risk_snapshot(
        &self,
        marks: &BTreeMap<String, ObservedMark>,
        at: i64,
        mappings: &[ExposureMap],
        mapping_max_age: i64,
        shocks_bps: &BTreeMap<String, i32>,
    ) -> Result<RiskSnapshot, String> {
        self.validate()?;
        if mapping_max_age < 0 || mappings.len() > 1024 {
            return Err("invalid exposure mapping bound".into());
        }
        let mut mapping = BTreeMap::new();
        for m in mappings {
            if !valid_symbol(&m.symbol)
                || m.observed_at < 0
                || m.effective_at < 0
                || m.observed_at > at
                || m.effective_at > at
                || at
                    .checked_sub(m.observed_at)
                    .ok_or("mapping time overflow")?
                    > mapping_max_age
                || m.factors_bps.len() > 256
                || m.factors_bps.is_empty()
                || m.factors_bps
                    .iter()
                    .any(|(f, b)| !ident(f) || b.unsigned_abs() > 1_000_000)
                || mapping.insert(m.symbol.clone(), m).is_some()
            {
                return Err("missing, duplicate, stale/future or invalid factor mapping".into());
            }
        }
        let mut values = BTreeMap::new();
        let mut pending_values = BTreeMap::new();
        let mut nav = add(self.aggregate.cash, self.aggregate.receivables()?)?;
        for (s, p) in &self.aggregate.positions {
            let v = notional(
                mark(marks, s, at, self.policy.max_mark_age_seconds)?,
                p.quantity,
            )?;
            nav = add(nav, v)?;
            values.insert(s.clone(), v);
        }
        for o in self.orders.values().filter(|o| o.buy && live(&o.state)) {
            let v = notional(
                o.bound_micros.max(mark(
                    marks,
                    &o.symbol,
                    at,
                    self.policy.max_mark_age_seconds,
                )?),
                o.remaining()?,
            )?;
            pending_values.insert(
                o.symbol.clone(),
                add(*pending_values.get(&o.symbol).unwrap_or(&0), v)?,
            );
            values.insert(
                o.symbol.clone(),
                add(*values.get(&o.symbol).unwrap_or(&0), v)?,
            );
        }
        let mut factors = BTreeMap::new();
        let mut gross = 0;
        let mut stress = 0;
        for (s, v) in values {
            gross = add(gross, v)?;
            let m = mapping
                .get(&s)
                .ok_or("unknown economic exposure: no factor map")?;
            let shock = *shocks_bps
                .get(&s)
                .ok_or("stress scenario missing exposed symbol")?;
            if !(-10_000..=100_000).contains(&shock) {
                return Err("invalid long-only instrument stress shock".into());
            }
            // Positive scenario returns on unfilled orders are not booked as hypothetical gains.
            let stressed_value = if shock > 0 {
                v.checked_sub(*pending_values.get(&s).unwrap_or(&0))
                    .ok_or("pending exposure mismatch")?
            } else {
                v
            };
            let contribution = stressed_value
                .checked_mul(i128::from(shock))
                .ok_or("stress overflow")?
                / 10_000;
            stress = add(stress, contribution)?;
            for (f, b) in &m.factors_bps {
                let value = v
                    .checked_mul(i128::from(*b))
                    .ok_or("factor exposure overflow")?
                    / 10_000;
                factors.insert(f.clone(), add(*factors.get(f).unwrap_or(&0), value)?);
            }
        }
        Ok(RiskSnapshot {
            nav,
            cash: self.aggregate.cash,
            reserved_cash: self.reserved_cash()?,
            gross_micros: gross,
            factor_exposures: factors
                .into_iter()
                .map(|(factor, micros)| FactorExposure { factor, micros })
                .collect(),
            stressed_change_micros: stress,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn marks(price: i128) -> BTreeMap<String, ObservedMark> {
        BTreeMap::from([(
            "SPY".into(),
            ObservedMark {
                price,
                observed_at: 10,
            },
        )])
    }
    fn apply(p: &mut Portfolio, id: &str, event: PortfolioEvent) {
        p.apply(id, event).unwrap();
        p.validate().unwrap();
    }
    fn setup() -> Portfolio {
        let mut p = Portfolio::new(100_000_000, PortfolioPolicy::default()).unwrap();
        for (s, capital) in [("a", 40_000_000), ("b", 40_000_000)] {
            apply(
                &mut p,
                &format!("create-{s}"),
                PortfolioEvent::CreateSleeve {
                    sleeve: s.into(),
                    capital_ceiling: capital,
                },
            );
            apply(
                &mut p,
                &format!("capital-{s}"),
                PortfolioEvent::AllocateCapital {
                    sleeve: s.into(),
                    amount: capital,
                },
            );
        }
        p
    }
    fn target(p: &mut Portfolio, id: &str, s: &str, q: u64) {
        apply(
            p,
            id,
            PortfolioEvent::SetTargets {
                sleeve: s.into(),
                targets: vec![Target {
                    sleeve: s.into(),
                    symbol: "SPY".into(),
                    quantity: q,
                    intent_id: id.into(),
                }],
            },
        );
    }
    fn order(id: &str, buy: bool, allocations: &[(&str, &str, u64)]) -> SharedOrder {
        SharedOrder {
            id: id.into(),
            symbol: "SPY".into(),
            buy,
            bound_micros: 10_100_000,
            fee_bound_micros: 0,
            allocations: allocations
                .iter()
                .map(|(s, i, q)| OrderAllocation {
                    sleeve: (*s).into(),
                    intent_id: (*i).into(),
                    quantity: *q,
                    filled: 0,
                })
                .collect(),
            state: OrderState::Reserved,
        }
    }
    fn reserve_dispatch(p: &mut Portfolio, o: SharedOrder) {
        let id = o.id.clone();
        let at = p.last_observed_at().unwrap_or(10).max(10);
        apply(
            p,
            &format!("reserve-{id}"),
            PortfolioEvent::Reserve {
                order: o,
                marks: marks(10_000_000),
                at,
            },
        );
        apply(
            p,
            &format!("dispatch-{id}"),
            PortfolioEvent::Dispatch { order_id: id },
        );
    }
    #[test]
    fn exact_partial_fill_fee_capital_and_house_reference() {
        // Independent hand calculation: 100 initial; 40 each sleeve, 20 house.
        // Shared five-share buy at 10 plus 0.000007 fee: a receives first three
        // shares and 0.000004 fee; b receives two shares and 0.000003 fee.
        let mut p = setup();
        target(&mut p, "intent-a", "a", 3);
        target(&mut p, "intent-b", "b", 2);
        reserve_dispatch(
            &mut p,
            order(
                "shared",
                true,
                &[("b", "intent-b", 2), ("a", "intent-a", 3)],
            ),
        );
        apply(
            &mut p,
            "fill-one",
            PortfolioEvent::Fill {
                order_id: "shared".into(),
                quantity: 2,
                price: 10_000_000,
                fee: 3,
                marks: marks(10_000_000),
                at: 10,
            },
        );
        assert_eq!(p.sleeves["a"].cash, 19_999_997);
        assert_eq!(p.sleeves["b"].cash, 40_000_000);
        apply(
            &mut p,
            "fill-two",
            PortfolioEvent::Fill {
                order_id: "shared".into(),
                quantity: 3,
                price: 10_000_000,
                fee: 4,
                marks: marks(10_000_000),
                at: 10,
            },
        );
        assert_eq!(p.sleeves["a"].cash, 9_999_996);
        assert_eq!(p.sleeves["b"].cash, 19_999_997);
        assert_eq!(p.aggregate.cash, 49_999_993);
        assert_eq!(p.aggregate.fees, 7);
        assert_eq!(p.sleeves["a"].fees, 4);
        assert_eq!(p.sleeves["b"].fees, 3);
        assert_eq!(
            p.sleeves["a"].pnl(&marks(11_000_000), 10, 0).unwrap(),
            2_999_996
        );
        assert_eq!(
            p.sleeves["b"].pnl(&marks(11_000_000), 10, 0).unwrap(),
            1_999_997
        );
        assert_eq!(p.reserved_cash().unwrap(), 0);
        // Explicit external/manual trade belongs to house and is never donated to a strategy.
        apply(
            &mut p,
            "manual",
            PortfolioEvent::HouseFill {
                symbol: "SPY".into(),
                buy: true,
                quantity: 1,
                price: 10_000_000,
                fee: 1,
                marks: marks(10_000_000),
                at: 10,
            },
        );
        assert_eq!(p.sleeves[HOUSE].quantities["SPY"], 1);
        assert_eq!(p.sleeves["a"].quantities["SPY"], 3);
        let encoded = serde_json::to_value(&p).unwrap();
        assert_eq!(encoded["aggregate"]["cash"], "39999992");
        assert!(!p.live_eligible);
        assert!(!p.qualified);
    }
    #[test]
    fn unsubmitted_only_internal_netting_at_one_observable_price() {
        let mut p = setup();
        target(&mut p, "a-first", "a", 3);
        reserve_dispatch(&mut p, order("buy-a", true, &[("a", "a-first", 3)]));
        apply(
            &mut p,
            "a-fill",
            PortfolioEvent::Fill {
                order_id: "buy-a".into(),
                quantity: 3,
                price: 10_000_000,
                fee: 0,
                marks: marks(10_000_000),
                at: 10,
            },
        );
        target(&mut p, "a-exit", "a", 1);
        target(&mut p, "b-enter", "b", 2);
        let aggregate = p.aggregate.clone();
        let fills = p.fills.len();
        apply(
            &mut p,
            "net",
            PortfolioEvent::NetTargets {
                symbol: "SPY".into(),
                mark: ObservedMark {
                    price: 12_000_000,
                    observed_at: 20,
                },
                at: 20,
            },
        );
        assert_eq!(p.aggregate, aggregate);
        assert_eq!(p.fills.len(), fills);
        assert_eq!(p.sleeves["a"].quantities["SPY"], 1);
        assert_eq!(p.sleeves["b"].quantities["SPY"], 2);
        assert_eq!(p.sleeves["a"].cash, 34_000_000);
        assert_eq!(p.sleeves["b"].cash, 16_000_000);
        assert!(p.unsubmitted_demands().unwrap().is_empty());
        // An already submitted sell remains a sell commitment when targets change.
        target(&mut p, "a-sell", "a", 0);
        reserve_dispatch(&mut p, order("sell-a", false, &[("a", "a-sell", 1)]));
        target(&mut p, "b-more", "b", 3);
        apply(
            &mut p,
            "net-reserved",
            PortfolioEvent::NetTargets {
                symbol: "SPY".into(),
                mark: ObservedMark {
                    price: 12_000_000,
                    observed_at: 21,
                },
                at: 21,
            },
        );
        assert_eq!(p.sleeves["a"].quantities["SPY"], 1);
        assert_eq!(p.sleeves["b"].quantities["SPY"], 2);
        assert_eq!(p.orders["sell-a"].state, OrderState::PotentiallySent);
    }
    #[test]
    fn idempotent_atomic_and_balanced_tampering_rejected() {
        let mut p = setup();
        let e = PortfolioEvent::AllocateCapital {
            sleeve: "a".into(),
            amount: 1,
        };
        let old = p.clone();
        assert!(p.apply("too-much", e).is_err());
        assert_eq!(p, old);
        let e = PortfolioEvent::Suspend {
            sleeve: "a".into(),
            suspended: true,
            reason: "operator paper pause".into(),
        };
        apply(&mut p, "pause", e.clone());
        p.apply("pause", e).unwrap();
        assert!(p
            .apply(
                "pause",
                PortfolioEvent::Suspend {
                    sleeve: "a".into(),
                    suspended: false,
                    reason: "different".into()
                }
            )
            .is_err());
        let mut bad = p.clone();
        bad.sleeves.get_mut("a").unwrap().cash -= 1;
        bad.sleeves.get_mut("b").unwrap().cash += 1;
        assert!(bad.check_invariants().is_ok());
        assert!(bad.validate().is_err());
        let mut bad = p;
        bad.live_eligible = true;
        assert!(bad.validate().is_err());
    }
    #[test]
    fn reservations_cannot_double_spend_or_borrow_sleeve_capital() {
        let mut p = setup();
        target(&mut p, "a-want", "a", 4);
        let old = p.clone();
        let o = order("too-much", true, &[("a", "a-want", 4)]);
        assert!(p
            .apply(
                "overspend",
                PortfolioEvent::Reserve {
                    order: o,
                    marks: marks(10_000_000),
                    at: 10
                }
            )
            .is_err());
        assert_eq!(p, old);
        reserve_dispatch(&mut p, order("first", true, &[("a", "a-want", 3)]));
        let old = p.clone();
        assert!(p
            .apply(
                "steal-reserve",
                PortfolioEvent::AllocateCapital {
                    sleeve: "a".into(),
                    amount: -10_000_000
                }
            )
            .is_err());
        assert_eq!(p, old);
        assert!(p
            .apply(
                "duplicate-demand",
                PortfolioEvent::Reserve {
                    order: order("second", true, &[("a", "a-want", 2)]),
                    marks: marks(10_000_000),
                    at: 10
                }
            )
            .is_err());
        assert!(p
            .apply(
                "house-steal",
                PortfolioEvent::HouseFill {
                    symbol: "SPY".into(),
                    buy: true,
                    quantity: 3,
                    price: 10_000_000,
                    fee: 0,
                    marks: marks(10_000_000),
                    at: 10
                }
            )
            .is_err());
    }
    #[test]
    fn suspended_ownership_ambiguous_order_and_cancel_race() {
        let mut p = setup();
        target(&mut p, "wanted", "a", 3);
        reserve_dispatch(&mut p, order("o", true, &[("a", "wanted", 3)]));
        apply(
            &mut p,
            "unknown",
            PortfolioEvent::Ambiguous {
                order_id: "o".into(),
            },
        );
        assert!(p.halted);
        let reserved = p.reserved_cash().unwrap();
        assert!(p
            .apply(
                "premature-resume",
                PortfolioEvent::ResolveHalt {
                    reason: "unresolved".into(),
                    marks: marks(10_000_000),
                    at: 10
                }
            )
            .is_err());
        apply(
            &mut p,
            "pause-a",
            PortfolioEvent::Suspend {
                sleeve: "a".into(),
                suspended: true,
                reason: "degradation".into(),
            },
        );
        apply(
            &mut p,
            "ack",
            PortfolioEvent::Acknowledge {
                order_id: "o".into(),
            },
        );
        apply(
            &mut p,
            "cancel",
            PortfolioEvent::RequestCancel {
                order_id: "o".into(),
            },
        );
        apply(
            &mut p,
            "racing-fill",
            PortfolioEvent::Fill {
                order_id: "o".into(),
                quantity: 1,
                price: 10_000_000,
                fee: 1,
                marks: marks(10_000_000),
                at: 10,
            },
        );
        assert_eq!(p.orders["o"].state, OrderState::CancelPending);
        assert_eq!(p.sleeves["a"].quantities["SPY"], 1);
        assert!(p.sleeves["a"].suspended);
        assert!(p.reserved_cash().unwrap() < reserved);
        apply(
            &mut p,
            "canceled",
            PortfolioEvent::ConfirmCancel {
                order_id: "o".into(),
            },
        );
        assert_eq!(p.reserved_cash().unwrap(), 0);
        apply(
            &mut p,
            "resolved",
            PortfolioEvent::ResolveHalt {
                reason: "paper order cancellation confirmed".into(),
                marks: marks(10_000_000),
                at: 10,
            },
        );
        assert!(!p.halted);
        assert!(p
            .apply(
                "paused-intent",
                PortfolioEvent::SetTargets {
                    sleeve: "a".into(),
                    targets: vec![]
                }
            )
            .is_err());
    }
    #[test]
    fn sell_fees_are_reserved_and_observed_exposure_breach_halts() {
        // A market mark rising far beyond the execution price can breach the
        // aggregate concentration ceiling. The known fill stays recorded.
        let policy = PortfolioPolicy {
            max_symbol_bps: 6000,
            ..PortfolioPolicy::default()
        };
        let mut p = Portfolio::new(100_000_000, policy).unwrap();
        apply(
            &mut p,
            "create",
            PortfolioEvent::CreateSleeve {
                sleeve: "a".into(),
                capital_ceiling: 40_000_000,
            },
        );
        apply(
            &mut p,
            "fund",
            PortfolioEvent::AllocateCapital {
                sleeve: "a".into(),
                amount: 40_000_000,
            },
        );
        target(&mut p, "buy", "a", 2);
        reserve_dispatch(&mut p, order("entry", true, &[("a", "buy", 2)]));
        apply(
            &mut p,
            "entry-fill",
            PortfolioEvent::Fill {
                order_id: "entry".into(),
                quantity: 2,
                price: 10_000_000,
                fee: 0,
                marks: marks(100_000_000),
                at: 10,
            },
        );
        assert!(p.halted);
        assert_eq!(p.sleeves["a"].quantities["SPY"], 2);
        assert!(p
            .apply(
                "resume-still-excess",
                PortfolioEvent::ResolveHalt {
                    reason: "still excessive".into(),
                    marks: marks(100_000_000),
                    at: 10
                }
            )
            .is_err());
        apply(
            &mut p,
            "resume",
            PortfolioEvent::ResolveHalt {
                reason: "paper marks corrected by source".into(),
                marks: marks(10_000_000),
                at: 10,
            },
        );
        target(&mut p, "sell", "a", 0);
        let mut sell = order("exit", false, &[("a", "sell", 2)]);
        sell.fee_bound_micros = 100_000;
        reserve_dispatch(&mut p, sell);
        assert_eq!(p.reserved_cash().unwrap(), 200_000);
        let before = p.clone();
        assert!(p
            .apply(
                "fee-overrun",
                PortfolioEvent::Fill {
                    order_id: "exit".into(),
                    quantity: 1,
                    price: 10_000_000,
                    fee: 100_001,
                    marks: marks(10_000_000),
                    at: 10
                }
            )
            .is_err());
        assert_eq!(p, before);
        apply(
            &mut p,
            "exit-fill",
            PortfolioEvent::Fill {
                order_id: "exit".into(),
                quantity: 1,
                price: 10_000_000,
                fee: 100_000,
                marks: marks(10_000_000),
                at: 10,
            },
        );
        assert_eq!(p.reserved_cash().unwrap(), 100_000);
    }
    #[test]
    fn claims_stay_with_ex_date_owner_and_splits_conserve_aggregate() {
        let mut p = setup();
        target(&mut p, "a-buy", "a", 2);
        reserve_dispatch(&mut p, order("o", true, &[("a", "a-buy", 2)]));
        apply(
            &mut p,
            "buy",
            PortfolioEvent::Fill {
                order_id: "o".into(),
                quantity: 2,
                price: 10_000_000,
                fee: 0,
                marks: marks(10_000_000),
                at: 10,
            },
        );
        apply(
            &mut p,
            "ex",
            PortfolioEvent::AccrueDividend {
                action_id: "distribution".into(),
                symbol: "SPY".into(),
                amount_per_share: 500_000,
                entitled_at: 20,
                payable_at: 30,
            },
        );
        target(&mut p, "a-flat", "a", 0);
        target(&mut p, "b-buy", "b", 2);
        apply(
            &mut p,
            "transfer",
            PortfolioEvent::NetTargets {
                symbol: "SPY".into(),
                mark: ObservedMark {
                    price: 10_000_000,
                    observed_at: 21,
                },
                at: 21,
            },
        );
        assert_eq!(p.sleeves["a"].claims["distribution"].amount, 1_000_000);
        assert_eq!(p.sleeves["b"].claims["distribution"].amount, 0);
        assert!(p
            .apply(
                "early",
                PortfolioEvent::PayDividend {
                    action_id: "distribution".into(),
                    at: 29
                }
            )
            .is_err());
        apply(
            &mut p,
            "pay",
            PortfolioEvent::PayDividend {
                action_id: "distribution".into(),
                at: 30,
            },
        );
        assert_eq!(p.sleeves["a"].cash, 41_000_000);
        assert_eq!(p.aggregate.receivables().unwrap(), 0);
        apply(
            &mut p,
            "split",
            PortfolioEvent::Split {
                symbol: "SPY".into(),
                numerator: 2,
                denominator: 1,
            },
        );
        assert_eq!(p.sleeves["b"].quantities["SPY"], 4);
        assert_eq!(p.aggregate.positions["SPY"].quantity, 4);
        let old = p.clone();
        assert!(p
            .apply(
                "fractional",
                PortfolioEvent::Split {
                    symbol: "SPY".into(),
                    numerator: 1,
                    denominator: 3
                }
            )
            .is_err());
        assert_eq!(p, old);
    }
    fn request(method: AllocationMethod) -> AllocationRequest {
        // Sample covariance is diag(0.0001333333,0.0005333333), zero off diagonal.
        let observations = [[-0.01, -0.02], [-0.01, 0.02], [0.01, -0.02], [0.01, 0.02]];
        AllocationRequest {
            schema: "portfolio-allocation/1".into(),
            universe: vec!["BBB".into(), "AAA".into()],
            method,
            observations: observations
                .into_iter()
                .enumerate()
                .map(|(i, r)| ReturnObservation {
                    period_end: (i + 1) as i64,
                    available_at: (i + 1) as i64,
                    returns: BTreeMap::from([("AAA".into(), r[0]), ("BBB".into(), r[1])]),
                })
                .collect(),
            at: 10,
            window: 4,
            min_observations: 4,
            max_observation_age_seconds: 100,
            gross_bps: 10_000,
            lower_bps: 0,
            upper_bps: 10_000,
            target_volatility: None,
            volatility_floor: 0.00001,
            max_turnover_bps: 10_000,
            previous_weights_bps: BTreeMap::new(),
        }
    }
    #[test]
    fn independent_closed_form_allocator_references() {
        let equal = allocate(&request(AllocationMethod::EqualWeight)).unwrap();
        assert_eq!(
            equal.weights_bps,
            BTreeMap::from([("AAA".into(), 5000), ("BBB".into(), 5000)])
        );
        let inv = allocate(&request(AllocationMethod::InverseVolatility)).unwrap();
        assert_eq!(inv.weights_bps["AAA"], 6667);
        assert_eq!(inv.weights_bps["BBB"], 3333);
        // Diagonal two-asset min-var has w1 = variance2/(variance1+variance2)=4/5.
        let mv = allocate(&request(AllocationMethod::MinimumVariance {
            shrinkage: 0.0,
        }))
        .unwrap();
        assert_eq!(mv.weights_bps["AAA"], 8000);
        assert_eq!(mv.weights_bps["BBB"], 2000);
        let erc = allocate(&request(AllocationMethod::EqualRiskContribution {
            shrinkage: 0.25,
        }))
        .unwrap();
        assert_eq!(erc.weights_bps["AAA"], 6667);
        assert_eq!(erc.weights_bps["BBB"], 3333);
        let c = erc.risk_contribution_fractions.unwrap();
        assert!((c["AAA"] - 0.5).abs() < 0.0001);
        assert!(!erc.qualified && !erc.live_eligible);
        // Actual sample variances: 0.0001333333 and 0.0005333333 (n-1 denominator).
        assert!(
            (mv.estimated_volatility_per_observation.unwrap()
                - (0.00010666666666666667_f64).sqrt())
            .abs()
                < 1e-12
        );
    }
    #[test]
    fn constrained_min_var_and_vol_target_reference() {
        let mut r = request(AllocationMethod::MinimumVariance { shrinkage: 0.5 });
        r.upper_bps = 6000;
        let result = allocate(&r).unwrap();
        assert_eq!(result.weights_bps["AAA"], 6000);
        assert_eq!(result.weights_bps["BBB"], 4000);
        r.method = AllocationMethod::EqualRiskContribution { shrinkage: 1.0 };
        assert!(allocate(&r).unwrap_err().contains("infeasible"));
        let mut r = request(AllocationMethod::EqualWeight);
        let base = allocate(&{
            let mut x = r.clone();
            x.target_volatility = Some(1.0);
            x
        })
        .unwrap()
        .estimated_volatility_per_observation
        .unwrap();
        r.target_volatility = Some(base / 2.0);
        let result = allocate(&r).unwrap();
        assert!((result.cash_bps as i64 - 5000).abs() <= 1);
        assert!(result.estimated_volatility_per_observation.unwrap() <= base / 2.0 + 1e-12);
    }
    #[test]
    fn future_covariance_missing_singular_and_frozen_turnover_fail_closed() {
        let r = request(AllocationMethod::MinimumVariance { shrinkage: 0.0 });
        let original = allocate(&r).unwrap();
        let mut future = r.clone();
        future.observations.push(ReturnObservation {
            period_end: 10,
            available_at: 11,
            returns: BTreeMap::from([("AAA".into(), 1000.0), ("BBB".into(), -0.99)]),
        });
        assert_eq!(allocate(&future).unwrap().weights_bps, original.weights_bps);
        let mut missing = r.clone();
        missing.observations[1].returns.remove("BBB");
        assert!(allocate(&missing).is_err());
        let mut singular = r.clone();
        for row in &mut singular.observations {
            let x = row.returns["AAA"];
            row.returns.insert("BBB".into(), x);
        }
        assert!(allocate(&singular).unwrap_err().contains("singular"));
        singular.method = AllocationMethod::MinimumVariance { shrinkage: 0.5 };
        assert!(allocate(&singular).is_ok());
        let mut stale = r.clone();
        stale.at = 4;
        assert!(allocate(&stale).is_err());
        let mut turnover = r.clone();
        turnover.max_turnover_bps = 9999;
        assert!(allocate(&turnover).unwrap_err().contains("turnover"));
        let mut infeasible = r;
        infeasible.upper_bps = 4999;
        assert!(allocate(&infeasible).is_err());
    }
    #[test]
    fn stale_marks_exposure_overlap_and_pending_buys_stress() {
        let mut p = setup();
        target(&mut p, "buy-a", "a", 2);
        reserve_dispatch(&mut p, order("o", true, &[("a", "buy-a", 2)]));
        let mappings = vec![ExposureMap {
            symbol: "SPY".into(),
            observed_at: 10,
            effective_at: 10,
            factors_bps: BTreeMap::from([("equity".into(), 10_000), ("technology".into(), 3000)]),
        }];
        let snapshot = p
            .risk_snapshot(
                &marks(10_000_000),
                10,
                &mappings,
                0,
                &BTreeMap::from([("SPY".into(), -2000)]),
            )
            .unwrap();
        assert_eq!(snapshot.nav, 100_000_000);
        assert_eq!(snapshot.reserved_cash, 20_200_000);
        assert_eq!(snapshot.gross_micros, 20_200_000);
        assert_eq!(snapshot.stressed_change_micros, -4_040_000);
        assert_eq!(snapshot.factor_exposures[0].micros, 20_200_000);
        assert!(p
            .risk_snapshot(
                &marks(10_000_000),
                11,
                &mappings,
                0,
                &BTreeMap::from([("SPY".into(), -2000)])
            )
            .is_err());
        assert!(p
            .risk_snapshot(
                &marks(10_000_000),
                10,
                &[],
                0,
                &BTreeMap::from([("SPY".into(), -2000)])
            )
            .is_err());
        let old = p.clone();
        assert!(p
            .apply(
                "future-net",
                PortfolioEvent::NetTargets {
                    symbol: "SPY".into(),
                    mark: ObservedMark {
                        price: 1,
                        observed_at: 20
                    },
                    at: 19
                }
            )
            .is_err());
        assert_eq!(p, old);
    }
}
