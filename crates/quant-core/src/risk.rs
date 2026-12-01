//! Deterministic internal-paper controls. No live broker or capital-authorizing path.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaperRiskPolicy {
    pub max_gross_bps: u32,
    pub max_position_bps: u32,
    #[serde(with = "crate::ledger::wire")]
    pub max_order_micros: i128,
    pub max_orders: usize,
    pub allow_leveraged: bool,
}
impl Default for PaperRiskPolicy {
    fn default() -> Self {
        Self {
            max_gross_bps: 10000,
            max_position_bps: 10000,
            max_order_micros: 1_000_000_000_000,
            max_orders: 10000,
            allow_leveraged: false,
        }
    }
}
impl PaperRiskPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.max_gross_bps > 10000
            || self.max_position_bps > self.max_gross_bps
            || self.max_order_micros <= 0
            || self.max_orders == 0
            || self.max_orders > 1_000_000
        {
            return Err("unsupported paper risk bounds".into());
        }
        Ok(())
    }
    pub fn check(
        &self,
        symbol: &str,
        order: i128,
        post_position: i128,
        post_gross: i128,
        equity: i128,
        orders: usize,
    ) -> Result<(), String> {
        self.validate()?;
        if !self.allow_leveraged && ["SOXL", "SOXS", "SPXL", "SPXS"].contains(&symbol) {
            return Err("leveraged/inverse instrument denied by policy".into());
        }
        if equity <= 0
            || order < 0
            || post_position < 0
            || post_gross < 0
            || order > self.max_order_micros
            || orders >= self.max_orders
        {
            return Err("paper risk size/frequency/equity limit".into());
        }
        let limit = |bps: u32| {
            equity
                .checked_mul(bps as i128)
                .map(|v| v / 10000)
                .ok_or("risk overflow")
        };
        if post_position > limit(self.max_position_bps)? || post_gross > limit(self.max_gross_bps)?
        {
            return Err("paper position/gross exposure limit".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OrderState {
    Reserved,
    PotentiallySent,
    Unknown,
    Acknowledged,
    PartFilled,
    CancelPending,
    Filled,
    Canceled,
    Rejected,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commitment {
    pub id: String,
    pub symbol: String,
    pub quantity: u64,
    pub buy: bool,
    #[serde(with = "crate::ledger::wire")]
    pub bound_micros: i128,
    pub filled: u64,
    pub state: OrderState,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PaperFill {
    pub id: String,
    pub commitment: String,
    pub quantity: u64,
    #[serde(with = "crate::ledger::wire")]
    pub price_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub fee_micros: i128,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ReservationBook {
    pub commitments: BTreeMap<String, Commitment>,
    pub applied_fills: BTreeMap<String, PaperFill>,
    pub halted: bool,
}
impl ReservationBook {
    pub fn reserve(
        &mut self,
        item: Commitment,
        cash: i128,
        holdings: &BTreeMap<String, u64>,
    ) -> Result<(), String> {
        if self.halted
            || cash < 0
            || item.id.is_empty()
            || item.id.len() > 256
            || !crate::identity::valid_symbol(&item.symbol)
            || item.quantity == 0
            || item.bound_micros <= 0
            || item.filled != 0
            || item.state != OrderState::Reserved
            || self.commitments.contains_key(&item.id)
        {
            return Err("invalid reservation".into());
        }
        let mut buy_total = 0i128;
        let mut sells: BTreeMap<String, u64> = BTreeMap::new();
        for c in self.commitments.values().chain(std::iter::once(&item)) {
            if matches!(
                c.state,
                OrderState::Filled | OrderState::Canceled | OrderState::Rejected
            ) {
                continue;
            }
            let q = c.quantity.checked_sub(c.filled).ok_or("overfill")?;
            if c.buy {
                buy_total = buy_total
                    .checked_add(
                        c.bound_micros
                            .checked_mul(q as i128)
                            .ok_or("reserve overflow")?,
                    )
                    .ok_or("reserve overflow")?;
            } else {
                let entry = sells.entry(c.symbol.clone()).or_default();
                *entry = entry.checked_add(q).ok_or("quantity overflow")?;
            }
        }
        if buy_total > cash
            || sells
                .iter()
                .any(|(s, q)| *q > *holdings.get(s).unwrap_or(&0))
        {
            return Err("insufficient unreserved cash/quantity".into());
        }
        self.commitments.insert(item.id.clone(), item);
        Ok(())
    }
    pub fn mark_potentially_sent(&mut self, id: &str) -> Result<(), String> {
        let c = self.commitments.get_mut(id).ok_or("unknown commitment")?;
        if self.halted || c.state != OrderState::Reserved {
            return Err("dispatch denied".into());
        }
        c.state = OrderState::PotentiallySent;
        Ok(())
    }
    pub fn ambiguous(&mut self, id: &str) -> Result<(), String> {
        let c = self.commitments.get_mut(id).ok_or("unknown commitment")?;
        if c.state != OrderState::PotentiallySent {
            return Err("not potentially sent".into());
        }
        c.state = OrderState::Unknown;
        self.halted = true;
        Ok(())
    }
    pub fn acknowledge(&mut self, id: &str) -> Result<(), String> {
        let c = self.commitments.get_mut(id).ok_or("unknown commitment")?;
        if !matches!(c.state, OrderState::PotentiallySent | OrderState::Unknown) {
            return Err("invalid acknowledgment transition".into());
        }
        c.state = OrderState::Acknowledged;
        Ok(())
    }
    pub fn request_cancel(&mut self, id: &str) -> Result<(), String> {
        let c = self.commitments.get_mut(id).ok_or("unknown commitment")?;
        if !matches!(c.state, OrderState::Acknowledged | OrderState::PartFilled) {
            return Err("cannot cancel unresolved/terminal commitment".into());
        }
        c.state = OrderState::CancelPending;
        Ok(())
    }
    pub fn confirm_cancel(&mut self, id: &str) -> Result<(), String> {
        let c = self.commitments.get_mut(id).ok_or("unknown commitment")?;
        if c.state == OrderState::Canceled {
            return Ok(());
        }
        if c.state != OrderState::CancelPending {
            return Err("cancellation not pending".into());
        }
        c.state = OrderState::Canceled;
        Ok(())
    }
    pub fn apply_paper_fill(
        &mut self,
        fill: PaperFill,
        ledger: &mut crate::ledger::Ledger,
    ) -> Result<(), String> {
        if let Some(previous) = self.applied_fills.get(&fill.id) {
            return if previous == &fill {
                Ok(())
            } else {
                Err("conflicting fill identity".into())
            };
        }
        if fill.id.is_empty()
            || fill.id.len() > 256
            || fill.quantity == 0
            || fill.price_micros <= 0
            || fill.fee_micros < 0
        {
            return Err("invalid fill".into());
        }
        let c = self
            .commitments
            .get(&fill.commitment)
            .ok_or("unknown commitment")?;
        if !matches!(
            c.state,
            OrderState::PotentiallySent
                | OrderState::Unknown
                | OrderState::Acknowledged
                | OrderState::PartFilled
                | OrderState::CancelPending
        ) {
            return Err("fill cannot change terminal or unsent commitment".into());
        }
        let filled = c
            .filled
            .checked_add(fill.quantity)
            .ok_or("fill quantity overflow")?;
        if filled > c.quantity {
            return Err("overfill".into());
        }
        let gross = fill
            .price_micros
            .checked_mul(fill.quantity as i128)
            .ok_or("fill overflow")?;
        let bound = c
            .bound_micros
            .checked_mul(fill.quantity as i128)
            .ok_or("bound overflow")?;
        if c.buy && gross.checked_add(fill.fee_micros).ok_or("fill overflow")? > bound {
            return Err("fill exceeds reserved all-in price bound".into());
        }
        let mut staged = ledger.clone();
        if c.buy {
            staged.buy(
                &fill.id,
                &c.symbol,
                fill.quantity,
                fill.price_micros,
                fill.fee_micros,
            )?;
        } else {
            staged.sell(
                &fill.id,
                &c.symbol,
                fill.quantity,
                fill.price_micros,
                fill.fee_micros,
            )?;
        }
        staged.validate()?;
        let cancel_pending = c.state == OrderState::CancelPending;
        let c = self
            .commitments
            .get_mut(&fill.commitment)
            .ok_or("unknown commitment")?;
        c.filled = filled;
        c.state = if filled == c.quantity {
            OrderState::Filled
        } else if cancel_pending {
            OrderState::CancelPending
        } else {
            OrderState::PartFilled
        };
        self.applied_fills.insert(fill.id.clone(), fill);
        *ledger = staged;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_buys_cannot_reserve_same_cash() {
        let mut b = ReservationBook::default();
        let c = |id: &str| Commitment {
            id: id.into(),
            symbol: "SPY".into(),
            quantity: 1,
            buy: true,
            bound_micros: 80,
            filled: 0,
            state: OrderState::Reserved,
        };
        b.reserve(c("one"), 100, &BTreeMap::new()).unwrap();
        assert!(b.reserve(c("two"), 100, &BTreeMap::new()).is_err());
        b.mark_potentially_sent("one").unwrap();
        b.ambiguous("one").unwrap();
        assert!(b.halted);
        assert_eq!(b.commitments.len(), 1);
    }
    #[test]
    fn partial_fill_cancel_race_and_duplicate_conservation() {
        let mut b = ReservationBook::default();
        let mut l = crate::ledger::Ledger::new(1000).unwrap();
        b.reserve(
            Commitment {
                id: "one".into(),
                symbol: "SPY".into(),
                quantity: 10,
                buy: true,
                bound_micros: 80,
                filled: 0,
                state: OrderState::Reserved,
            },
            l.cash,
            &BTreeMap::new(),
        )
        .unwrap();
        b.mark_potentially_sent("one").unwrap();
        b.acknowledge("one").unwrap();
        b.request_cancel("one").unwrap();
        let f = PaperFill {
            id: "f1".into(),
            commitment: "one".into(),
            quantity: 4,
            price_micros: 79,
            fee_micros: 4,
        };
        b.apply_paper_fill(f.clone(), &mut l).unwrap();
        b.apply_paper_fill(f.clone(), &mut l).unwrap();
        assert_eq!(l.cash, 680);
        assert_eq!(b.commitments["one"].state, OrderState::CancelPending);
        let mut conflict = f;
        conflict.quantity = 1;
        assert!(b.apply_paper_fill(conflict, &mut l).is_err());
        b.confirm_cancel("one").unwrap();
        let old = l.clone();
        assert!(b
            .apply_paper_fill(
                PaperFill {
                    id: "late".into(),
                    commitment: "one".into(),
                    quantity: 1,
                    price_micros: 79,
                    fee_micros: 0
                },
                &mut l
            )
            .is_err());
        assert_eq!(old, l);
        l.validate().unwrap();
    }
}
