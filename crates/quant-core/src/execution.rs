//! Broker execution protocol. Portfolio remains the single financial ledger.
//! A send intent is persisted before transport; ambiguous sends are never retried.
use crate::{
    identity::{identity, valid_digest, valid_symbol},
    portfolio::{ObservedMark, Portfolio, PortfolioEvent, SharedOrder},
    risk::OrderState,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
}
fn err<T>(s: &str) -> Result<T, String> {
    Err(s.into())
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Environment {
    Offline,
    AlpacaPaper,
    Live,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LoadedBundle {
    pub schema: String,
    pub root_digest: String,
    pub artifacts: BTreeMap<String, String>,
}
impl LoadedBundle {
    pub fn id(&self) -> Result<String, String> {
        if self.schema != "loaded-execution-bundle/1"
            || !valid_digest(&self.root_digest)
            || self.artifacts.is_empty()
            || self.artifacts.len() > 256
            || self
                .artifacts
                .iter()
                .any(|(p, h)| !ident(p) || !valid_digest(h))
        {
            return err("invalid loaded bundle closure");
        }
        identity("loaded-execution-bundle/1", self)
    }
}
/// Broker cash admission uses explicit dated economic exposure, never ticker heuristics.
pub fn validate_cash_instrument(
    instrument: &crate::catalog::Instrument,
    at: i64,
    bundle: &LoadedBundle,
) -> Result<(), String> {
    use crate::catalog::InstrumentKind;
    if !matches!(
        instrument.kind,
        InstrumentKind::Equity | InstrumentKind::Etf
    ) || instrument.currency != "USD"
        || instrument.lot_size != 1
        || crate::ledger::parse_micros(&instrument.multiplier)? != 1_000_000
        || crate::ledger::parse_micros(&instrument.tick_size)? != 10000
    {
        return err("execution supports USD whole-share cent-tick cash equities/ETFs only");
    }
    let exposure = instrument
        .exposure
        .as_ref()
        .ok_or("unknown economic exposure blocks broker execution")?;
    if exposure.classification != "unlevered"
        || exposure.daily_leverage_bps != 10000
        || exposure.reset_frequency != "none"
        || exposure.known_at > at
        || exposure.valid_from > at
        || exposure.valid_until.is_some_and(|end| at >= end)
        || !bundle
            .artifacts
            .values()
            .any(|h| h == &exposure.evidence_hash)
    {
        return err("broker execution requires dated evidenced unlevered one-times exposure with no daily reset");
    }
    if instrument
        .evidence_hashes
        .iter()
        .any(|h| !bundle.artifacts.values().any(|included| included == h))
    {
        return err("instrument evidence absent from exact transitive execution bundle");
    }
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LaneDefinition {
    pub schema: String,
    pub account_id: String,
    pub environment: Environment,
    pub portfolio_id: String,
    pub bundle: LoadedBundle,
    #[serde(with = "crate::ledger::wire")]
    pub capital_ceiling: i128,
    pub symbols: Vec<String>,
    pub max_account_age_seconds: i64,
    pub max_feed_age_seconds: i64,
    pub max_orders: usize,
    pub session: PaperSession,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PaperSession {
    pub starts_at: i64,
    pub expires_at: i64,
    pub look_schedule: Vec<i64>,
    pub minimum_fills: u64,
    pub max_slippage_bps: i64,
    pub max_cost_bps: i64,
}
impl LaneDefinition {
    pub fn id(&self) -> Result<String, String> {
        self.bundle.id()?;
        let symbols: BTreeSet<_> = self.symbols.iter().collect();
        if self.schema != "broker-execution-lane/1"
            || !ident(&self.account_id)
            || !valid_digest(&self.portfolio_id)
            || self.capital_ceiling <= 0
            || self.symbols.is_empty()
            || self.symbols.len() > 128
            || symbols.len() != self.symbols.len()
            || self.symbols.iter().any(|s| !valid_symbol(s))
            || !(1..=300).contains(&self.max_account_age_seconds)
            || !(1..=300).contains(&self.max_feed_age_seconds)
            || !(1..=10000).contains(&self.max_orders)
            || self.session.starts_at < 0
            || self.session.expires_at <= self.session.starts_at
            || self.session.expires_at - self.session.starts_at > 366 * 86400
            || self.session.look_schedule.is_empty()
            || self.session.look_schedule.len() > 100
            || self.session.look_schedule.windows(2).any(|w| w[0] >= w[1])
            || self
                .session
                .look_schedule
                .iter()
                .any(|t| *t < self.session.starts_at || *t > self.session.expires_at)
            || self.session.max_slippage_bps < 0
            || self.session.max_cost_bps < 0
        {
            return err("invalid frozen execution lane bounds");
        }
        identity("broker-execution-lane/1", self)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CapitalGrant {
    pub schema: String,
    pub signer_key_id: String,
    pub bundle_id: String,
    pub account_id: String,
    pub environment: Environment,
    #[serde(with = "crate::ledger::wire")]
    pub capital_ceiling: i128,
    pub symbols: Vec<String>,
    pub issued_at: i64,
    pub expires_at: i64,
    pub revocation_epoch: u64,
    pub scientific_receipt: String,
    pub operating_receipt: String,
    pub scope: String,
}
impl CapitalGrant {
    pub fn validate(&self, d: &LaneDefinition, at: i64, epoch: u64) -> Result<(), String> {
        if self.schema != "human-capital-grant/1"
            || !ident(&self.signer_key_id)
            || self.bundle_id != d.bundle.id()?
            || self.account_id != d.account_id
            || self.environment != d.environment
            || self.capital_ceiling < d.capital_ceiling
            || self.capital_ceiling <= 0
            || self.symbols != d.symbols
            || self.issued_at < 0
            || self.issued_at > at
            || self.expires_at <= at
            || self.expires_at < d.session.expires_at
            || self.revocation_epoch != epoch
            || !valid_digest(&self.scientific_receipt)
            || !valid_digest(&self.operating_receipt)
            || self.scope != "long_cash_limit_day"
        {
            return err("grant does not authorize the exact loaded lane");
        }
        Ok(())
    }
    pub fn id(&self) -> Result<String, String> {
        identity("human-capital-grant/1", self)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Health {
    pub account_id: String,
    pub observed_at: i64,
    pub feed_observed_at: i64,
    pub authenticated: bool,
    pub active: bool,
    pub trading_blocked: bool,
    pub market_open: bool,
    #[serde(with = "crate::ledger::wire")]
    pub cash: i128,
    pub holdings: BTreeMap<String, u64>,
    pub open_client_ids: BTreeSet<String>,
    pub full_snapshot: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BrokerOrder {
    pub client_order_id: String,
    pub portfolio_order_id: String,
    pub broker_order_id: Option<String>,
    pub symbol: String,
    pub buy: bool,
    pub quantity: u64,
    #[serde(with = "crate::ledger::wire")]
    pub limit_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub decision_micros: i128,
    pub send_attempts: u32,
    pub cancel_attempts: u32,
    pub state: OrderState,
    pub filled: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ExecutionFill {
    pub execution_id: String,
    pub client_order_id: String,
    pub quantity: u64,
    #[serde(default)]
    pub cumulative_quantity: Option<u64>,
    #[serde(default)]
    pub source_capture: Option<String>,
    #[serde(with = "crate::ledger::wire")]
    pub price: i128,
    #[serde(with = "crate::ledger::wire")]
    pub fee: i128,
    pub at: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    pub at: i64,
    pub reason: String,
    pub epoch: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    pub definition: LaneDefinition,
    pub activated: bool,
    pub killed: bool,
    pub revocation_epoch: u64,
    pub verified_grant: Option<CapitalGrant>,
    pub health: Option<Health>,
    pub orders: BTreeMap<String, BrokerOrder>,
    pub fills: BTreeMap<String, ExecutionFill>,
    pub incidents: Vec<Incident>,
    pub looks: BTreeSet<i64>,
    pub captured_evidence: BTreeMap<String, String>,
    pub native_paper_responses: BTreeSet<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    PortfolioControl {
        control: Box<PortfolioEvent>,
        at: i64,
    },
    Capture {
        capture_id: String,
        digest: String,
        evidence_kind: String,
        at: i64,
    },
    Observe {
        health: Health,
        at: i64,
    },
    /// Adapter supplies only grants whose detached signature and authority receipts have passed.
    Activate {
        grant: Option<CapitalGrant>,
        at: i64,
    },
    Reserve {
        order: SharedOrder,
        #[serde(with = "crate::ledger::wire")]
        limit_micros: i128,
        #[serde(with = "crate::ledger::wire")]
        decision_micros: i128,
        marks: BTreeMap<String, ObservedMark>,
        at: i64,
    },
    BeginSend {
        client_order_id: String,
        at: i64,
    },
    Acknowledge {
        client_order_id: String,
        broker_order_id: String,
        at: i64,
    },
    Unknown {
        client_order_id: String,
        reason: String,
        at: i64,
    },
    RequestCancel {
        client_order_id: String,
        at: i64,
    },
    CancelConfirmed {
        client_order_id: String,
        at: i64,
    },
    Rejected {
        client_order_id: String,
        at: i64,
    },
    Fill {
        fill: ExecutionFill,
        marks: BTreeMap<String, ObservedMark>,
    },
    Kill {
        reason: String,
        at: i64,
    },
    Revoke {
        reason: String,
        at: i64,
    },
    Rearm {
        reason: String,
        at: i64,
    },
    Look {
        scheduled_at: i64,
        at: i64,
    },
}
impl Event {
    pub fn risk_admission_at(&self) -> Option<i64> {
        match self {
            Self::Activate { at, .. }
            | Self::Reserve { at, .. }
            | Self::BeginSend { at, .. }
            | Self::Rearm { at, .. } => Some(*at),
            Self::PortfolioControl { control, at }
                if !matches!(
                    control.as_ref(),
                    PortfolioEvent::Suspend { .. } | PortfolioEvent::ResolveHalt { .. }
                ) =>
            {
                Some(*at)
            }
            _ => None,
        }
    }
}
impl Lane {
    pub fn new(definition: LaneDefinition) -> Result<Self, String> {
        definition.id()?;
        Ok(Self {
            definition,
            activated: false,
            killed: true,
            revocation_epoch: 0,
            verified_grant: None,
            health: None,
            orders: BTreeMap::new(),
            fills: BTreeMap::new(),
            incidents: vec![],
            looks: BTreeSet::new(),
            captured_evidence: BTreeMap::new(),
            native_paper_responses: BTreeSet::new(),
        })
    }
    fn halt(&mut self, at: i64, reason: &str) -> Result<(), String> {
        if at < 0
            || reason.trim().is_empty()
            || reason.len() > 1024
            || self.incidents.len() >= 10000
        {
            return err("invalid incident");
        }
        self.killed = true;
        self.incidents.push(Incident {
            at,
            reason: reason.into(),
            epoch: self.revocation_epoch,
        });
        Ok(())
    }
    pub fn transport_fresh_at(&self, at: i64) -> Result<(), String> {
        if !self.activated
            || self.killed
            || at < self.definition.session.starts_at
            || at >= self.definition.session.expires_at
        {
            return err("transport inactive, killed or outside frozen session");
        }
        let h = self
            .health
            .as_ref()
            .ok_or("transport account observation absent")?;
        if !h.authenticated
            || !h.active
            || h.trading_blocked
            || !h.market_open
            || !h.full_snapshot
            || h.account_id != self.definition.account_id
            || h.observed_at > at
            || h.feed_observed_at > at
            || at - h.observed_at > self.definition.max_account_age_seconds
            || at - h.feed_observed_at > self.definition.max_feed_age_seconds
        {
            return err("transport account/feed freshness expired");
        }
        if self.definition.environment == Environment::Live {
            self.verified_grant
                .as_ref()
                .ok_or("live grant absent")?
                .validate(&self.definition, at, self.revocation_epoch)?;
        }
        Ok(())
    }
    /// Exclusive authorization expiry, checked again after durable request
    /// capture immediately before handing a POST to the HTTP client.
    pub fn transport_deadline(&self, at: i64) -> Result<i64, String> {
        self.transport_fresh_at(at)?;
        let h = self.health.as_ref().ok_or("account snapshot missing")?;
        let mut deadline = self.definition.session.expires_at;
        deadline = deadline.min(
            h.observed_at
                .checked_add(self.definition.max_account_age_seconds)
                .and_then(|t| t.checked_add(1))
                .ok_or("health deadline overflow")?,
        );
        deadline = deadline.min(
            h.feed_observed_at
                .checked_add(self.definition.max_feed_age_seconds)
                .and_then(|t| t.checked_add(1))
                .ok_or("feed deadline overflow")?,
        );
        if self.definition.environment == Environment::Live {
            deadline = deadline.min(
                self.verified_grant
                    .as_ref()
                    .ok_or("live grant missing")?
                    .expires_at,
            );
        }
        Ok(deadline)
    }
    fn ready(&self, p: &Portfolio, at: i64) -> Result<(), String> {
        if !self.activated
            || self.killed
            || p.halted
            || at < self.definition.session.starts_at
            || at >= self.definition.session.expires_at
        {
            return err("execution inactive, killed, halted or outside frozen session");
        }
        if self
            .orders
            .values()
            .any(|o| matches!(o.state, OrderState::PotentiallySent | OrderState::Unknown))
        {
            return err("unresolved send outcome blocks all new execution risk");
        }
        self.fresh(p, at)?;
        if self.definition.environment == Environment::Live {
            self.verified_grant
                .as_ref()
                .ok_or("live human grant missing")?
                .validate(&self.definition, at, self.revocation_epoch)?;
        }
        Ok(())
    }
    fn fresh(&self, p: &Portfolio, at: i64) -> Result<(), String> {
        let h = self.health.as_ref().ok_or("account snapshot missing")?;
        if !h.authenticated
            || !h.active
            || h.trading_blocked
            || !h.market_open
            || !h.full_snapshot
            || h.account_id != self.definition.account_id
            || h.observed_at > at
            || h.feed_observed_at > at
            || at - h.observed_at > self.definition.max_account_age_seconds
            || at - h.feed_observed_at > self.definition.max_feed_age_seconds
            || h.cash != p.aggregate.cash
            || h.holdings
                != p.aggregate
                    .positions
                    .iter()
                    .map(|(s, p)| (s.clone(), p.quantity))
                    .collect::<BTreeMap<_, _>>()
        {
            return err("stale, blocked, mismatched or incomplete broker/feed snapshot");
        }
        let known: BTreeSet<String> = self
            .orders
            .values()
            .filter(|o| {
                matches!(
                    o.state,
                    OrderState::Acknowledged | OrderState::PartFilled | OrderState::CancelPending
                )
            })
            .map(|o| o.client_order_id.clone())
            .collect();
        if known != h.open_client_ids {
            return err("open broker orders do not reconcile");
        }
        Ok(())
    }
    /// Stages the state and all financial events; caller persists both atomically.
    pub fn apply(
        &mut self,
        p: &mut Portfolio,
        event: &Event,
        event_id: &str,
    ) -> Result<Vec<PortfolioEvent>, String> {
        if !ident(event_id) {
            return err("invalid execution event identity");
        }
        self.definition.id()?;
        p.validate()?;
        let mut next = self.clone();
        let mut ledger = p.clone();
        let mut events = vec![];
        next.apply_raw(&ledger, event, &mut events)?;
        for (i, e) in events.iter().enumerate() {
            ledger.apply(&format!("x-{event_id}-{i}"), e.clone())?;
        }
        if ledger.halted && !p.halted {
            let at = match event {
                Event::Fill { fill, .. } => fill.at,
                Event::PortfolioControl { at, .. } => *at,
                _ => 0,
            };
            next.halt(
                at,
                "shared portfolio risk halt; independent incident review required",
            )?;
        }
        ledger.validate()?;
        *self = next;
        *p = ledger;
        Ok(events)
    }
    fn apply_raw(
        &mut self,
        p: &Portfolio,
        event: &Event,
        out: &mut Vec<PortfolioEvent>,
    ) -> Result<(), String> {
        match event {
            Event::PortfolioControl { control, at } => {
                if *at < 0 {
                    return err("invalid portfolio control time");
                }
                if matches!(control.as_ref(),PortfolioEvent::NetTargets{at:inner,..}|PortfolioEvent::ResolveHalt{at:inner,..} if inner!=at)
                {
                    return err("portfolio control time must match the lane event");
                }
                match control.as_ref() {
                    PortfolioEvent::CreateSleeve { .. }
                    | PortfolioEvent::AllocateCapital { .. }
                    | PortfolioEvent::SetTargets { .. }
                    | PortfolioEvent::NetTargets { .. } => self.ready(p, *at)?,
                    PortfolioEvent::Suspend { .. } | PortfolioEvent::ResolveHalt { .. } => {}
                    _ => {
                        return err(
                            "financial broker events cannot be injected through portfolio controls",
                        )
                    }
                }
                out.push(control.as_ref().clone());
            }

            Event::Capture {
                capture_id,
                digest,
                evidence_kind,
                at,
            } => {
                if !ident(capture_id)
                    || !valid_digest(digest)
                    || !ident(evidence_kind)
                    || *at < 0
                    || self.captured_evidence.len() >= 20000
                {
                    return err("invalid captured execution evidence");
                }
                if let Some(old) = self.captured_evidence.get(capture_id) {
                    if old != digest {
                        return err("captured evidence identity conflict");
                    }
                }
                self.captured_evidence
                    .insert(capture_id.clone(), digest.clone());
                if evidence_kind == "native_paper_response" {
                    self.native_paper_responses.insert(digest.clone());
                }
            }

            Event::Observe { health, at } => {
                if *at < 0
                    || health.observed_at < 0
                    || health.feed_observed_at < 0
                    || health.observed_at > *at
                    || health.feed_observed_at > *at
                    || health.cash < 0
                    || health
                        .holdings
                        .iter()
                        .any(|(s, q)| !valid_symbol(s) || *q == 0)
                {
                    return err("invalid account observation");
                }
                if let Some(old) = &self.health {
                    if health.observed_at < old.observed_at {
                        return err("out-of-order account observation");
                    }
                }
                self.health = Some(health.clone());
                if let Err(reason) = self.fresh(p, *at) {
                    self.halt(*at, &reason)?;
                }
            }
            Event::Activate { grant, at } => {
                if self.activated {
                    return err("already active lane requires explicit rearm after a stop");
                }
                self.fresh(p, *at)?;
                if *at < self.definition.session.starts_at
                    || *at >= self.definition.session.expires_at
                {
                    return err("activation outside prospective session");
                }
                if self.definition.environment == Environment::Live {
                    grant.as_ref().ok_or("human grant missing")?.validate(
                        &self.definition,
                        *at,
                        self.revocation_epoch,
                    )?;
                } else if grant.is_some() {
                    return err("paper/offline activation cannot import a live grant");
                }
                self.verified_grant = grant.clone();
                self.activated = true;
                self.killed = false;
            }
            Event::Reserve {
                order,
                limit_micros,
                decision_micros,
                marks,
                at,
            } => {
                self.ready(p, *at)?;
                if self.orders.len() >= self.definition.max_orders
                    || !self.definition.symbols.contains(&order.symbol)
                    || *limit_micros <= 0
                    || *decision_micros <= 0
                    || order.state != OrderState::Reserved
                    || self
                        .orders
                        .values()
                        .any(|o| o.portfolio_order_id == order.id)
                {
                    return err("unsupported or duplicate broker order");
                }
                let decision_mark = marks
                    .get(&order.symbol)
                    .ok_or("missing frozen decision mark")?;
                if decision_mark.price != *decision_micros
                    || decision_mark.observed_at > *at
                    || decision_mark.observed_at < 0
                    || at - decision_mark.observed_at > self.definition.max_feed_age_seconds
                {
                    return err("decision price differs from the fresh observed mark");
                }
                let adverse = if order.buy {
                    limit_micros.checked_sub(*decision_micros)
                } else {
                    decision_micros.checked_sub(*limit_micros)
                }
                .ok_or("limit slippage overflow")?;
                if adverse > 0
                    && adverse
                        .checked_mul(10000)
                        .ok_or("limit slippage overflow")?
                        > decision_micros
                            .checked_mul(self.definition.session.max_slippage_bps as i128)
                            .ok_or("limit slippage overflow")?
                {
                    return err("limit exceeds frozen slippage budget");
                }
                // Exact cent ticks for US equity bounds; no market, fractional, leverage or extended-hours route.
                if limit_micros % 10000 != 0
                    || (order.buy && *limit_micros > order.bound_micros)
                    || (!order.buy && *limit_micros < order.bound_micros)
                {
                    return err("limit violates exact tick or portfolio bound");
                }
                let quantity = order.allocations.iter().try_fold(0u64, |a, x| {
                    a.checked_add(x.quantity).ok_or("quantity overflow")
                })?;
                if limit_micros
                    .checked_mul(quantity as i128)
                    .ok_or("notional overflow")?
                    > self.definition.capital_ceiling
                {
                    return err("lane capital ceiling exceeded");
                }
                let id = identity("broker-client-order/1", &(self.definition.id()?, &order.id))?;
                let client = format!("kq-{}", &id[..45]);
                self.orders.insert(
                    client.clone(),
                    BrokerOrder {
                        client_order_id: client,
                        portfolio_order_id: order.id.clone(),
                        broker_order_id: None,
                        symbol: order.symbol.clone(),
                        buy: order.buy,
                        quantity,
                        limit_micros: *limit_micros,
                        decision_micros: *decision_micros,
                        send_attempts: 0,
                        cancel_attempts: 0,
                        state: OrderState::Reserved,
                        filled: 0,
                    },
                );
                out.push(PortfolioEvent::Reserve {
                    order: order.clone(),
                    marks: marks.clone(),
                    at: *at,
                });
            }
            Event::BeginSend {
                client_order_id,
                at,
            } => {
                self.ready(p, *at)?;
                let o = self
                    .orders
                    .get_mut(client_order_id)
                    .ok_or("unknown client order")?;
                if o.state != OrderState::Reserved || o.send_attempts != 0 {
                    return err("send already attempted; reconcile by client ID");
                }
                o.state = OrderState::PotentiallySent;
                o.send_attempts = 1;
                out.push(PortfolioEvent::Dispatch {
                    order_id: o.portfolio_order_id.clone(),
                });
            }
            Event::Acknowledge {
                client_order_id,
                broker_order_id,
                at,
            } => {
                if *at < 0 || !ident(broker_order_id) {
                    return err("invalid broker acknowledgment");
                }
                if self.orders.values().any(|o| {
                    o.client_order_id != *client_order_id
                        && o.broker_order_id.as_ref() == Some(broker_order_id)
                }) {
                    return err("broker ID already bound");
                }
                let o = self
                    .orders
                    .get_mut(client_order_id)
                    .ok_or("unknown client order")?;
                if o.broker_order_id
                    .as_ref()
                    .is_some_and(|id| id != broker_order_id)
                {
                    return err("broker ID conflict");
                }
                if o.broker_order_id.is_none()
                    && o.send_attempts == 1
                    && matches!(
                        o.state,
                        OrderState::PartFilled
                            | OrderState::CancelPending
                            | OrderState::Filled
                            | OrderState::Canceled
                            | OrderState::Rejected
                    )
                {
                    // A verified history/stream match may bind a previously unknown
                    // broker ID after an exact fill; terminal money state is unchanged.
                    o.broker_order_id = Some(broker_order_id.clone());
                    return Ok(());
                }
                if matches!(
                    o.state,
                    OrderState::Acknowledged
                        | OrderState::PartFilled
                        | OrderState::CancelPending
                        | OrderState::Filled
                        | OrderState::Canceled
                ) && o.broker_order_id.as_ref() == Some(broker_order_id)
                {
                    return Ok(());
                }
                if !matches!(o.state, OrderState::PotentiallySent | OrderState::Unknown) {
                    return err("acknowledgment transition denied");
                }
                o.broker_order_id = Some(broker_order_id.clone());
                o.state = OrderState::Acknowledged;
                out.push(PortfolioEvent::Acknowledge {
                    order_id: o.portfolio_order_id.clone(),
                });
            }
            Event::Unknown {
                client_order_id,
                reason,
                at,
            } => {
                let o = self
                    .orders
                    .get_mut(client_order_id)
                    .ok_or("unknown client order")?;
                if o.state != OrderState::PotentiallySent {
                    return err("only a potentially sent order can become unknown");
                }
                o.state = OrderState::Unknown;
                out.push(PortfolioEvent::Ambiguous {
                    order_id: o.portfolio_order_id.clone(),
                });
                self.halt(*at, reason)?;
            }
            Event::RequestCancel {
                client_order_id,
                at,
            } => {
                if *at < 0 {
                    return err("invalid cancel time");
                }
                let o = self
                    .orders
                    .get_mut(client_order_id)
                    .ok_or("unknown client order")?;
                if !matches!(o.state, OrderState::Acknowledged | OrderState::PartFilled) {
                    return err("cancellation requires resolved open order");
                }
                o.state = OrderState::CancelPending;
                o.cancel_attempts = o
                    .cancel_attempts
                    .checked_add(1)
                    .ok_or("cancel attempts overflow")?;
                out.push(PortfolioEvent::RequestCancel {
                    order_id: o.portfolio_order_id.clone(),
                });
            }
            Event::CancelConfirmed {
                client_order_id,
                at,
            } => {
                if *at < 0 {
                    return err("invalid cancel time");
                }
                let o = self
                    .orders
                    .get_mut(client_order_id)
                    .ok_or("unknown client order")?;
                if o.state == OrderState::Canceled {
                    return Ok(());
                }
                if o.state != OrderState::CancelPending {
                    return err("cancel confirmation requires pending cancel");
                }
                o.state = OrderState::Canceled;
                out.push(PortfolioEvent::ConfirmCancel {
                    order_id: o.portfolio_order_id.clone(),
                });
            }
            Event::Rejected {
                client_order_id,
                at,
            } => {
                if *at < 0 {
                    return err("invalid rejection time");
                }
                let o = self
                    .orders
                    .get_mut(client_order_id)
                    .ok_or("unknown client order")?;
                if o.state == OrderState::Rejected {
                    return Ok(());
                }
                if !matches!(
                    o.state,
                    OrderState::Reserved
                        | OrderState::PotentiallySent
                        | OrderState::Unknown
                        | OrderState::Acknowledged
                ) {
                    return err("rejection transition denied");
                }
                o.state = OrderState::Rejected;
                out.push(PortfolioEvent::Reject {
                    order_id: o.portfolio_order_id.clone(),
                });
            }
            Event::Fill { fill, marks } => {
                if fill
                    .source_capture
                    .as_ref()
                    .is_some_and(|h| !self.native_paper_responses.contains(h))
                {
                    return err(
                        "native execution source capture absent from immutable transport evidence",
                    );
                }
                // A native history response may corroborate an already applied
                // stream/manual record. Bind that provenance without another
                // financial event, and never erase an existing native source.
                let prior_id = if self.fills.contains_key(&fill.execution_id) {
                    Some(fill.execution_id.clone())
                } else {
                    fill.cumulative_quantity.and_then(|cumulative| {
                        self.fills
                            .iter()
                            .find(|(_, f)| {
                                f.client_order_id == fill.client_order_id
                                    && f.cumulative_quantity == Some(cumulative)
                            })
                            .map(|(id, _)| id.clone())
                    })
                };
                if let Some(prior_id) = prior_id {
                    let old = self
                        .fills
                        .get_mut(&prior_id)
                        .ok_or("prior execution absent")?;
                    if old.client_order_id != fill.client_order_id
                        || old.cumulative_quantity != fill.cumulative_quantity
                        || old.quantity != fill.quantity
                        || old.price != fill.price
                        || old.fee != fill.fee
                        || old.at != fill.at
                    {
                        return err("conflicting broker execution identity or cumulative history");
                    }
                    if old.source_capture.is_none() {
                        old.source_capture = fill.source_capture.clone();
                    }
                    return Ok(());
                }
                if !ident(&fill.execution_id)
                    || fill.quantity == 0
                    || fill.price <= 0
                    || fill.fee < 0
                    || fill.at < 0
                    || self.fills.len() >= 20000
                {
                    return err("invalid broker execution");
                }
                let o = self
                    .orders
                    .get_mut(&fill.client_order_id)
                    .ok_or("unknown fill client ID")?;
                if !matches!(
                    o.state,
                    OrderState::PotentiallySent
                        | OrderState::Unknown
                        | OrderState::Acknowledged
                        | OrderState::PartFilled
                        | OrderState::CancelPending
                ) {
                    return err("terminal or unsent fill denied");
                }
                let filled = o
                    .filled
                    .checked_add(fill.quantity)
                    .ok_or("fill quantity overflow")?;
                if fill.cumulative_quantity.is_some_and(|c| c != filled) {
                    return err("execution history gap or out-of-order cumulative fill");
                }
                if filled > o.quantity
                    || (o.buy && fill.price > o.limit_micros)
                    || (!o.buy && fill.price < o.limit_micros)
                {
                    return err("overfill or violated broker limit");
                }
                o.filled = filled;
                o.state = if filled == o.quantity {
                    OrderState::Filled
                } else if o.state == OrderState::CancelPending {
                    OrderState::CancelPending
                } else {
                    OrderState::PartFilled
                };
                out.push(PortfolioEvent::Fill {
                    order_id: o.portfolio_order_id.clone(),
                    quantity: fill.quantity,
                    price: fill.price,
                    fee: fill.fee,
                    marks: marks.clone(),
                    at: fill.at,
                });
                self.fills.insert(fill.execution_id.clone(), fill.clone());
            }
            Event::Kill { reason, at } => self.halt(*at, reason)?,
            Event::Revoke { reason, at } => {
                self.revocation_epoch = self
                    .revocation_epoch
                    .checked_add(1)
                    .ok_or("revocation epoch overflow")?;
                self.verified_grant = None;
                self.activated = false;
                self.halt(*at, reason)?;
            }
            Event::Rearm { reason, at } => {
                if reason.trim().is_empty()
                    || reason.len() > 1024
                    || !self.activated
                    || self.orders.values().any(|o| {
                        matches!(o.state, OrderState::PotentiallySent | OrderState::Unknown)
                    })
                {
                    return err("rearm requires active reconciled lane and incident resolution");
                }
                self.fresh(p, *at)?;
                if self.definition.environment == Environment::Live {
                    self.verified_grant
                        .as_ref()
                        .ok_or("grant missing")?
                        .validate(&self.definition, *at, self.revocation_epoch)?;
                }
                if p.halted {
                    return err("portfolio risk halt requires explicit portfolio-control resolution with fresh marks");
                }
                self.killed = false;
            }
            Event::Look { scheduled_at, at } => {
                if *at < *scheduled_at
                    || *at - *scheduled_at > self.definition.max_feed_age_seconds
                    || *at > self.definition.session.expires_at
                    || !self.definition.session.look_schedule.contains(scheduled_at)
                    || self.looks.contains(scheduled_at)
                {
                    return err("look must match one unused frozen schedule point");
                }
                self.looks.insert(*scheduled_at);
            }
        }
        Ok(())
    }
    pub fn report(&self, at: i64) -> Result<QualificationReport, String> {
        let mut gross = 0i128;
        let mut adverse = 0i128;
        let mut fees = 0i128;
        let mut qty = 0u64;
        for f in self.fills.values() {
            let o = &self.orders[&f.client_order_id];
            gross = gross
                .checked_add(
                    o.decision_micros
                        .checked_mul(f.quantity as i128)
                        .ok_or("report overflow")?,
                )
                .ok_or("report overflow")?;
            let difference = if o.buy {
                f.price - o.decision_micros
            } else {
                o.decision_micros - f.price
            };
            adverse = adverse
                .checked_add(
                    difference
                        .checked_mul(f.quantity as i128)
                        .ok_or("report overflow")?,
                )
                .ok_or("report overflow")?;
            fees = fees.checked_add(f.fee).ok_or("report overflow")?;
            qty = qty.checked_add(f.quantity).ok_or("report overflow")?;
        }
        let bps = |n: i128| -> Result<i128, String> {
            if gross == 0 {
                Ok(0)
            } else {
                Ok(n.checked_mul(10000).ok_or("report overflow")? / gross)
            }
        };
        let slippage = bps(adverse)?;
        let cost = bps(adverse.checked_add(fees).ok_or("report overflow")?)?;
        let unresolved = self
            .orders
            .values()
            .filter(|o| {
                !matches!(
                    o.state,
                    OrderState::Filled | OrderState::Canceled | OrderState::Rejected
                )
            })
            .count();
        let due = self
            .definition
            .session
            .look_schedule
            .iter()
            .filter(|t| **t <= at)
            .count();
        let mut blockers = vec![];
        if at < self.definition.session.expires_at {
            blockers.push("prospective session incomplete".into());
        }
        if self.definition.environment != Environment::AlpacaPaper {
            blockers.push("not a prospective broker paper session".into());
        }
        if (self.fills.len() as u64) < self.definition.session.minimum_fills {
            blockers.push("insufficient captured broker executions".into());
        }
        if slippage > self.definition.session.max_slippage_bps as i128
            || cost > self.definition.session.max_cost_bps as i128
        {
            blockers.push("frozen cost/slippage budget exceeded".into());
        }
        if self.looks.len() != due {
            blockers.push("scheduled looks missing".into());
        }
        if unresolved > 0 {
            blockers.push("unresolved orders".into());
        }
        if self.killed || !self.incidents.is_empty() {
            blockers.push("incident review required".into());
        }
        let native_complete = !self.fills.is_empty()
            && self.fills.values().all(|f| {
                f.source_capture
                    .as_ref()
                    .is_some_and(|h| self.native_paper_responses.contains(h))
            });
        if !native_complete {
            blockers.push("native broker execution provenance incomplete".into());
        }
        let eligible =
            self.definition.environment == Environment::AlpacaPaper && blockers.is_empty();
        Ok(QualificationReport {
            schema: "prospective-paper-report/1".into(),
            lane_id: self.definition.id()?,
            at,
            eligible_for_human_operating_review: eligible,
            native_execution_provenance_complete: native_complete,
            executions: self.fills.len(),
            filled_quantity: qty,
            decision_notional: gross,
            adverse_slippage: adverse,
            fees,
            slippage_bps: slippage,
            cost_bps: cost,
            unresolved_orders: unresolved,
            blockers,
            qualified: false,
            live_eligible: false,
        })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct QualificationReport {
    pub schema: String,
    pub lane_id: String,
    pub at: i64,
    pub eligible_for_human_operating_review: bool,
    pub native_execution_provenance_complete: bool,
    pub executions: usize,
    pub filled_quantity: u64,
    #[serde(with = "crate::ledger::wire")]
    pub decision_notional: i128,
    #[serde(with = "crate::ledger::wire")]
    pub adverse_slippage: i128,
    #[serde(with = "crate::ledger::wire")]
    pub fees: i128,
    #[serde(with = "crate::ledger::wire")]
    pub slippage_bps: i128,
    #[serde(with = "crate::ledger::wire")]
    pub cost_bps: i128,
    pub unresolved_orders: usize,
    pub blockers: Vec<String>,
    pub qualified: bool,
    pub live_eligible: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portfolio::{OrderAllocation, PortfolioPolicy, HOUSE};
    fn fixture() -> (Lane, Portfolio) {
        let d = LaneDefinition {
            schema: "broker-execution-lane/1".into(),
            account_id: "fixture-account".into(),
            environment: Environment::Offline,
            portfolio_id: "1".repeat(64),
            bundle: LoadedBundle {
                schema: "loaded-execution-bundle/1".into(),
                root_digest: "2".repeat(64),
                artifacts: BTreeMap::from([("execution_binary".into(), "3".repeat(64))]),
            },
            capital_ceiling: 100_000_000,
            symbols: vec!["SPY".into()],
            max_account_age_seconds: 30,
            max_feed_age_seconds: 30,
            max_orders: 10,
            session: PaperSession {
                starts_at: 100,
                expires_at: 1000,
                look_schedule: vec![200, 1000],
                minimum_fills: 1,
                max_slippage_bps: 50,
                max_cost_bps: 60,
            },
        };
        let mut l = Lane::new(d).unwrap();
        let mut p = Portfolio::new(100_000_000, PortfolioPolicy::default()).unwrap();
        let h = Health {
            account_id: "fixture-account".into(),
            observed_at: 100,
            feed_observed_at: 100,
            authenticated: true,
            active: true,
            trading_blocked: false,
            market_open: true,
            cash: 100_000_000,
            holdings: BTreeMap::new(),
            open_client_ids: BTreeSet::new(),
            full_snapshot: true,
        };
        l.apply(&mut p, &Event::Observe { health: h, at: 100 }, "observe")
            .unwrap();
        l.apply(
            &mut p,
            &Event::Activate {
                grant: None,
                at: 100,
            },
            "activate",
        )
        .unwrap();
        (l, p)
    }
    fn reserve(l: &mut Lane, p: &mut Portfolio) -> String {
        let order = SharedOrder {
            id: "order-a".into(),
            symbol: "SPY".into(),
            buy: true,
            bound_micros: 10_010_000,
            fee_bound_micros: 0,
            allocations: vec![OrderAllocation {
                sleeve: HOUSE.into(),
                intent_id: "intent-a".into(),
                quantity: 5,
                filled: 0,
            }],
            state: OrderState::Reserved,
        };
        l.apply(
            p,
            &Event::Reserve {
                order,
                limit_micros: 10_000_000,
                decision_micros: 10_000_000,
                marks: BTreeMap::from([(
                    "SPY".into(),
                    ObservedMark {
                        price: 10_000_000,
                        observed_at: 100,
                    },
                )]),
                at: 100,
            },
            "reserve",
        )
        .unwrap();
        l.orders.keys().next().unwrap().clone()
    }
    #[test]
    fn unknown_send_reservation_survives_restart_and_no_resend() {
        let (mut l, mut p) = fixture();
        let c = reserve(&mut l, &mut p);
        l.apply(
            &mut p,
            &Event::BeginSend {
                client_order_id: c.clone(),
                at: 101,
            },
            "send",
        )
        .unwrap();
        l.apply(
            &mut p,
            &Event::Unknown {
                client_order_id: c.clone(),
                reason: "timeout".into(),
                at: 102,
            },
            "unknown",
        )
        .unwrap();
        let bytes = serde_json::to_vec(&l).unwrap();
        let mut restarted: Lane = serde_json::from_slice(&bytes).unwrap();
        assert!(restarted
            .apply(
                &mut p,
                &Event::BeginSend {
                    client_order_id: c.clone(),
                    at: 103
                },
                "resend"
            )
            .is_err());
        assert!(restarted.killed);
        assert_eq!(p.reserved_cash().unwrap(), 50_050_000);
        assert_eq!(restarted.orders[&c].send_attempts, 1);
    }
    #[test]
    fn cancel_partial_race_and_fill_dedup_conserve_cash() {
        let (mut l, mut p) = fixture();
        let c = reserve(&mut l, &mut p);
        l.apply(
            &mut p,
            &Event::BeginSend {
                client_order_id: c.clone(),
                at: 101,
            },
            "send",
        )
        .unwrap();
        l.apply(
            &mut p,
            &Event::Acknowledge {
                client_order_id: c.clone(),
                broker_order_id: "broker-a".into(),
                at: 101,
            },
            "ack",
        )
        .unwrap();
        l.apply(
            &mut p,
            &Event::RequestCancel {
                client_order_id: c.clone(),
                at: 102,
            },
            "cancel",
        )
        .unwrap();
        let fill = ExecutionFill {
            execution_id: "execution-a".into(),
            client_order_id: c.clone(),
            quantity: 2,
            cumulative_quantity: None,
            source_capture: None,
            price: 9_990_000,
            fee: 1000,
            at: 102,
        };
        let e = Event::Fill {
            fill: fill.clone(),
            marks: BTreeMap::from([(
                "SPY".into(),
                ObservedMark {
                    price: 10_000_000,
                    observed_at: 102,
                },
            )]),
        };
        l.apply(&mut p, &e, "fill").unwrap();
        l.apply(&mut p, &e, "fill-repeat").unwrap();
        assert_eq!(l.fills.len(), 1);
        assert_eq!(p.aggregate.cash, 80_019_000);
        assert_eq!(l.orders[&c].state, OrderState::CancelPending);
        l.apply(
            &mut p,
            &Event::CancelConfirmed {
                client_order_id: c.clone(),
                at: 103,
            },
            "canceled",
        )
        .unwrap();
        assert_eq!(p.reserved_cash().unwrap(), 0);
        let before = (l.clone(), p.clone());
        let mut bad = fill;
        bad.quantity = 1;
        assert!(l
            .apply(
                &mut p,
                &Event::Fill {
                    fill: bad,
                    marks: BTreeMap::new()
                },
                "conflict"
            )
            .is_err());
        assert_eq!(before, (l, p));
    }
    #[test]
    fn full_fill_before_ack_can_bind_verified_broker_id_without_financial_mutation() {
        let (mut lane, mut portfolio) = fixture();
        let client = reserve(&mut lane, &mut portfolio);
        lane.apply(
            &mut portfolio,
            &Event::BeginSend {
                client_order_id: client.clone(),
                at: 101,
            },
            "send",
        )
        .unwrap();
        lane.apply(
            &mut portfolio,
            &Event::Unknown {
                client_order_id: client.clone(),
                reason: "timeout".into(),
                at: 102,
            },
            "unknown",
        )
        .unwrap();
        let fill = ExecutionFill {
            execution_id: "exact-stream-execution".into(),
            client_order_id: client.clone(),
            quantity: 5,
            cumulative_quantity: Some(5),
            source_capture: None,
            price: 10_000_000,
            fee: 0,
            at: 103,
        };
        lane.apply(
            &mut portfolio,
            &Event::Fill {
                fill,
                marks: BTreeMap::from([(
                    "SPY".into(),
                    ObservedMark {
                        price: 10_000_000,
                        observed_at: 103,
                    },
                )]),
            },
            "fill",
        )
        .unwrap();
        assert_eq!(lane.orders[&client].state, OrderState::Filled);
        let before = portfolio.clone();
        let effects = lane
            .apply(
                &mut portfolio,
                &Event::Acknowledge {
                    client_order_id: client.clone(),
                    broker_order_id: "verified-broker-id".into(),
                    at: 104,
                },
                "late-ack",
            )
            .unwrap();
        assert!(effects.is_empty());
        assert_eq!(portfolio, before);
        assert_eq!(lane.orders[&client].state, OrderState::Filled);
        assert_eq!(
            lane.orders[&client].broker_order_id.as_deref(),
            Some("verified-broker-id")
        );
    }
    #[test]
    fn history_and_stream_cumulative_execution_identity_cannot_double_apply() {
        let (mut lane, mut portfolio) = fixture();
        let client = reserve(&mut lane, &mut portfolio);
        lane.apply(
            &mut portfolio,
            &Event::BeginSend {
                client_order_id: client.clone(),
                at: 101,
            },
            "send",
        )
        .unwrap();
        lane.apply(
            &mut portfolio,
            &Event::Acknowledge {
                client_order_id: client.clone(),
                broker_order_id: "broker-a".into(),
                at: 101,
            },
            "ack",
        )
        .unwrap();
        let fill = ExecutionFill {
            execution_id: "stream-execution".into(),
            client_order_id: client.clone(),
            quantity: 2,
            cumulative_quantity: Some(2),
            source_capture: None,
            price: 9_990_000,
            fee: 0,
            at: 102,
        };
        let marks = BTreeMap::from([(
            "SPY".into(),
            ObservedMark {
                price: 10_000_000,
                observed_at: 102,
            },
        )]);
        lane.apply(
            &mut portfolio,
            &Event::Fill {
                fill: fill.clone(),
                marks: marks.clone(),
            },
            "stream",
        )
        .unwrap();
        let before = portfolio.clone();
        let mut history = fill.clone();
        history.execution_id = "20260101000000000::history-id".into();
        let capture = "7".repeat(64);
        lane.apply(
            &mut portfolio,
            &Event::Capture {
                capture_id: "native-fill-page".into(),
                digest: capture.clone(),
                evidence_kind: "native_paper_response".into(),
                at: 103,
            },
            "capture",
        )
        .unwrap();
        history.source_capture = Some(capture.clone());
        lane.apply(
            &mut portfolio,
            &Event::Fill {
                fill: history.clone(),
                marks: marks.clone(),
            },
            "history",
        )
        .unwrap();
        assert_eq!(portfolio, before);
        assert_eq!(lane.fills.len(), 1);
        assert_eq!(lane.fills["stream-execution"].source_capture, Some(capture));
        let mut uncaptured = history.clone();
        uncaptured.source_capture = Some("8".repeat(64));
        assert!(lane
            .apply(
                &mut portfolio,
                &Event::Fill {
                    fill: uncaptured,
                    marks: marks.clone()
                },
                "uncaptured"
            )
            .is_err());
        assert!(
            !lane
                .report(1000)
                .unwrap()
                .eligible_for_human_operating_review
        );
        history.price += 1;
        assert!(lane
            .apply(
                &mut portfolio,
                &Event::Fill {
                    fill: history,
                    marks: marks.clone()
                },
                "conflict"
            )
            .is_err());
        let missing = ExecutionFill {
            execution_id: "gap".into(),
            client_order_id: client,
            quantity: 1,
            cumulative_quantity: Some(4),
            source_capture: None,
            price: 9_990_000,
            fee: 0,
            at: 103,
        };
        assert!(lane
            .apply(
                &mut portfolio,
                &Event::Fill {
                    fill: missing,
                    marks
                },
                "gap"
            )
            .is_err());
        assert_eq!(portfolio, before);
    }
    #[test]
    fn stale_auth_and_foreign_account_latch_kill() {
        for field in 0..3 {
            let (mut l, mut p) = fixture();
            let mut h = l.health.clone().unwrap();
            match field {
                0 => h.authenticated = false,
                1 => h.account_id = "foreign".into(),
                _ => h.feed_observed_at = 1,
            };
            l.apply(
                &mut p,
                &Event::Observe { health: h, at: 101 },
                "bad-observation",
            )
            .unwrap();
            assert!(l.killed);
            assert!(l
                .apply(
                    &mut p,
                    &Event::Rearm {
                        reason: "review".into(),
                        at: 101
                    },
                    "rearm"
                )
                .is_err());
        }
    }
    #[test]
    fn limits_capital_and_symbols_fail_atomically() {
        let (mut l, mut p) = fixture();
        let before = (l.clone(), p.clone());
        let o = SharedOrder {
            id: "bad".into(),
            symbol: "FUTURE".into(),
            buy: true,
            bound_micros: 10_000_000,
            fee_bound_micros: 0,
            allocations: vec![OrderAllocation {
                sleeve: HOUSE.into(),
                intent_id: "i".into(),
                quantity: 1,
                filled: 0,
            }],
            state: OrderState::Reserved,
        };
        assert!(l
            .apply(
                &mut p,
                &Event::Reserve {
                    order: o,
                    limit_micros: 10_000_001,
                    decision_micros: 10_000_000,
                    marks: BTreeMap::new(),
                    at: 100
                },
                "bad"
            )
            .is_err());
        assert_eq!(before, (l, p));
    }
    #[test]
    fn detached_grant_binding_revocation_and_expiry() {
        let (mut l, mut p) = fixture();
        l.definition.environment = Environment::Live;
        let mut g = CapitalGrant {
            schema: "human-capital-grant/1".into(),
            signer_key_id: "human-a".into(),
            bundle_id: l.definition.bundle.id().unwrap(),
            account_id: l.definition.account_id.clone(),
            environment: Environment::Live,
            capital_ceiling: 100_000_000,
            symbols: l.definition.symbols.clone(),
            issued_at: 90,
            expires_at: 1001,
            revocation_epoch: 0,
            scientific_receipt: "4".repeat(64),
            operating_receipt: "5".repeat(64),
            scope: "long_cash_limit_day".into(),
        };
        g.validate(&l.definition, 100, 0).unwrap();
        g.account_id = "other".into();
        assert!(g.validate(&l.definition, 100, 0).is_err());
        g.account_id = l.definition.account_id.clone();
        assert!(g.validate(&l.definition, 1001, 0).is_err());
        assert!(g.validate(&l.definition, 100, 1).is_err());
        l.apply(
            &mut p,
            &Event::Revoke {
                reason: "operator incident".into(),
                at: 101,
            },
            "revoke",
        )
        .unwrap();
        assert_eq!(l.revocation_epoch, 1);
        assert!(!l.activated);
        assert!(l.killed);
    }
    #[test]
    fn unknown_leveraged_inverse_future_or_stale_metadata_cannot_enter_cash_lane() {
        use crate::catalog::{DatedExposure, Instrument, InstrumentKind};
        let (lane, _) = fixture();
        let mut bundle = lane.definition.bundle;
        bundle
            .artifacts
            .insert("exposure_evidence".into(), "a".repeat(64));
        let mut instrument = Instrument {
            permanent_id: "permanent-a".into(),
            kind: InstrumentKind::Etf,
            currency: "USD".into(),
            venue: "XNYS".into(),
            listing_start: 1,
            listing_end: None,
            symbols: vec![],
            lot_size: 1,
            tick_size: "0.01".into(),
            multiplier: "1".into(),
            expiry: None,
            exposure: Some(DatedExposure {
                classification: "unlevered".into(),
                daily_leverage_bps: 10000,
                underlier: None,
                reset_frequency: "none".into(),
                valid_from: 1,
                valid_until: None,
                known_at: 99,
                evidence_hash: "a".repeat(64),
            }),
            factors: vec![],
            evidence_hashes: vec!["a".repeat(64)],
        };
        validate_cash_instrument(&instrument, 100, &bundle).unwrap();
        let exposure = instrument.exposure.take().unwrap();
        assert!(validate_cash_instrument(&instrument, 100, &bundle).is_err());
        instrument.exposure = Some(exposure.clone());
        instrument.exposure.as_mut().unwrap().classification = "inverse".into();
        instrument.exposure.as_mut().unwrap().daily_leverage_bps = -10000;
        assert!(validate_cash_instrument(&instrument, 100, &bundle).is_err());
        instrument.exposure = Some(exposure.clone());
        instrument.exposure.as_mut().unwrap().classification = "leveraged".into();
        instrument.exposure.as_mut().unwrap().daily_leverage_bps = 30000;
        assert!(validate_cash_instrument(&instrument, 100, &bundle).is_err());
        instrument.exposure = Some(exposure.clone());
        instrument.kind = InstrumentKind::Future;
        assert!(validate_cash_instrument(&instrument, 100, &bundle).is_err());
        instrument.kind = InstrumentKind::Etf;
        instrument.exposure.as_mut().unwrap().known_at = 101;
        assert!(validate_cash_instrument(&instrument, 100, &bundle).is_err());
        instrument.exposure = Some(exposure);
        instrument.exposure.as_mut().unwrap().valid_until = Some(100);
        assert!(validate_cash_instrument(&instrument, 100, &bundle).is_err());
    }
    #[test]
    fn frozen_looks_never_confer_qualification() {
        let (mut l, mut p) = fixture();
        assert!(l
            .apply(
                &mut p,
                &Event::Look {
                    scheduled_at: 200,
                    at: 199
                },
                "early"
            )
            .is_err());
        l.apply(
            &mut p,
            &Event::Look {
                scheduled_at: 200,
                at: 200,
            },
            "look",
        )
        .unwrap();
        assert!(l
            .apply(
                &mut p,
                &Event::Look {
                    scheduled_at: 200,
                    at: 201
                },
                "peek"
            )
            .is_err());
        let report = l.report(1000).unwrap();
        assert!(!report.qualified && !report.live_eligible);
        assert!(!report.blockers.is_empty());
        assert!(serde_json::to_value(report).unwrap()["fees"].is_string());
    }
}
