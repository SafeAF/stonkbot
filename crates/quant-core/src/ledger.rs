//! Exact immediate-settlement simulation ledger; no live brokerage capability.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
/// Exact integer micro-units are strings on the wire, preserving i128 values
/// through JSON parsers and Serde's internally tagged event representation.
pub mod wire {
    use serde::{
        de::{Error, Visitor},
        Deserializer, Serializer,
    };
    pub fn serialize<S: Serializer>(v: &i128, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<i128, D::Error> {
        struct Integer;
        impl Visitor<'_> for Integer {
            type Value = i128;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an exact integer micro-unit string")
            }
            fn visit_str<E: Error>(self, v: &str) -> Result<i128, E> {
                if v.len() > 40 || v.trim() != v {
                    return Err(E::custom("invalid integer units"));
                }
                v.parse().map_err(E::custom)
            }
            fn visit_i64<E: Error>(self, v: i64) -> Result<i128, E> {
                Ok(v as i128)
            }
            fn visit_u64<E: Error>(self, v: u64) -> Result<i128, E> {
                Ok(v as i128)
            }
            fn visit_i128<E: Error>(self, v: i128) -> Result<i128, E> {
                Ok(v)
            }
        }
        d.deserialize_any(Integer)
    }
}
pub const SCALE: i128 = 1_000_000;
pub fn parse_micros(s: &str) -> Result<i128, String> {
    if s.is_empty() || s.trim() != s || s.len() > 48 {
        return Err("invalid decimal amount".into());
    }
    let (negative, s) = if let Some(v) = s.strip_prefix('-') {
        (true, v)
    } else {
        (false, s.strip_prefix('+').unwrap_or(s))
    };
    let (w, f) = s.split_once('.').unwrap_or((s, ""));
    if w.is_empty() && f.is_empty()
        || f.len() > 6
        || !w.bytes().chain(f.bytes()).all(|c| c.is_ascii_digit())
    {
        return Err("amount requires decimal digits and at most six decimal places".into());
    }
    let mut v = 0u128;
    for d in w.bytes() {
        v = v
            .checked_mul(10)
            .and_then(|x| x.checked_add((d - b'0') as u128))
            .ok_or("decimal overflow")?
    }
    v = v.checked_mul(SCALE as u128).ok_or("decimal overflow")?;
    let mut fraction = 0u128;
    for d in f.bytes() {
        fraction = fraction * 10 + (d - b'0') as u128
    }
    fraction *= 10u128.pow(6 - f.len() as u32);
    v = v.checked_add(fraction).ok_or("decimal overflow")?;
    if negative && v == (i128::MAX as u128) + 1 {
        Ok(i128::MIN)
    } else {
        let v = i128::try_from(v).map_err(|_| "decimal overflow")?;
        Ok(if negative { -v } else { v })
    }
}
pub fn format_micros(v: i128) -> String {
    let a = v.unsigned_abs();
    format!(
        "{}{}.{:06}",
        if v < 0 { "-" } else { "" },
        a / SCALE as u128,
        a % SCALE as u128
    )
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Lot {
    pub quantity: u64,
    #[serde(with = "crate::ledger::wire")]
    pub basis: i128,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub quantity: u64,
    pub lots: Vec<Lot>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Posting {
    pub account: String,
    #[serde(with = "crate::ledger::wire")]
    pub amount: i128,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LedgerEvent {
    Contribution {
        #[serde(with = "crate::ledger::wire")]
        amount: i128,
    },
    Buy {
        symbol: String,
        quantity: u64,
        #[serde(with = "crate::ledger::wire")]
        price: i128,
        #[serde(with = "crate::ledger::wire")]
        fee: i128,
    },
    Sell {
        symbol: String,
        quantity: u64,
        #[serde(with = "crate::ledger::wire")]
        price: i128,
        #[serde(with = "crate::ledger::wire")]
        fee: i128,
    },
    Dividend {
        symbol: String,
        #[serde(with = "crate::ledger::wire")]
        amount_per_share: i128,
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
    Split {
        symbol: String,
        numerator: u64,
        denominator: u64,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub event_id: String,
    pub event: LedgerEvent,
    pub postings: Vec<Posting>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DividendClaim {
    pub symbol: String,
    pub entitled_quantity: u64,
    #[serde(with = "crate::ledger::wire")]
    pub amount_per_share: i128,
    #[serde(with = "crate::ledger::wire")]
    pub amount: i128,
    pub entitled_at: i64,
    pub payable_at: i64,
    pub paid: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    #[serde(with = "crate::ledger::wire")]
    pub cash: i128,
    #[serde(with = "crate::ledger::wire")]
    pub contributed: i128,
    #[serde(with = "crate::ledger::wire")]
    pub realized: i128,
    #[serde(with = "crate::ledger::wire")]
    pub fees: i128,
    #[serde(with = "crate::ledger::wire")]
    pub dividend_income: i128,
    pub positions: BTreeMap<String, Position>,
    #[serde(default)]
    pub dividend_claims: BTreeMap<String, DividendClaim>,
    pub journals: Vec<Journal>,
}
fn add(a: i128, b: i128) -> Result<i128, String> {
    a.checked_add(b).ok_or("accounting overflow".into())
}
fn mul(a: i128, b: u64) -> Result<i128, String> {
    a.checked_mul(b as i128).ok_or("notional overflow".into())
}
fn signed_sum(values: impl IntoIterator<Item = i128>) -> Result<i128, String> {
    let mut p = Vec::new();
    let mut n = Vec::new();
    for v in values {
        if v > 0 {
            p.push(v as u128)
        } else if v < 0 {
            n.push(v.unsigned_abs())
        }
    }
    for a in &mut p {
        for b in &mut n {
            let c = (*a).min(*b);
            *a -= c;
            *b -= c;
            if *a == 0 {
                break;
            }
        }
    }
    let p = p
        .into_iter()
        .try_fold(0u128, |a, b| a.checked_add(b).ok_or("sum overflow"))?;
    let n = n
        .into_iter()
        .try_fold(0u128, |a, b| a.checked_add(b).ok_or("sum overflow"))?;
    if n == 0 {
        i128::try_from(p).map_err(|_| "sum overflow".into())
    } else if n == (i128::MAX as u128) + 1 {
        Ok(i128::MIN)
    } else {
        Ok(-i128::try_from(n).map_err(|_| "sum overflow")?)
    }
}
impl Ledger {
    fn empty() -> Self {
        Self {
            cash: 0,
            contributed: 0,
            realized: 0,
            fees: 0,
            dividend_income: 0,
            positions: BTreeMap::new(),
            dividend_claims: BTreeMap::new(),
            journals: vec![],
        }
    }
    pub fn new(initial: i128) -> Result<Self, String> {
        if initial < 0 {
            return Err("negative starting capital".into());
        }
        let mut l = Self::empty();
        l.apply(
            "initial-contribution",
            LedgerEvent::Contribution { amount: initial },
        )?;
        Ok(l)
    }
    pub fn buy(&mut self, id: &str, s: &str, q: u64, p: i128, f: i128) -> Result<(), String> {
        self.transact(
            id,
            LedgerEvent::Buy {
                symbol: s.into(),
                quantity: q,
                price: p,
                fee: f,
            },
        )
    }
    pub fn sell(&mut self, id: &str, s: &str, q: u64, p: i128, f: i128) -> Result<(), String> {
        self.transact(
            id,
            LedgerEvent::Sell {
                symbol: s.into(),
                quantity: q,
                price: p,
                fee: f,
            },
        )
    }
    pub fn dividend(&mut self, id: &str, s: &str, amount: i128) -> Result<(), String> {
        self.transact(
            id,
            LedgerEvent::Dividend {
                symbol: s.into(),
                amount_per_share: amount,
            },
        )
    }
    pub fn accrue_dividend(
        &mut self,
        event_id: &str,
        action_id: &str,
        symbol: &str,
        amount_per_share: i128,
        entitled_at: i64,
        payable_at: i64,
    ) -> Result<(), String> {
        self.transact(
            event_id,
            LedgerEvent::AccrueDividend {
                action_id: action_id.into(),
                symbol: symbol.into(),
                amount_per_share,
                entitled_at,
                payable_at,
            },
        )
    }
    pub fn pay_dividend(&mut self, event_id: &str, action_id: &str, at: i64) -> Result<(), String> {
        self.transact(
            event_id,
            LedgerEvent::PayDividend {
                action_id: action_id.into(),
                at,
            },
        )
    }
    pub fn receivables(&self) -> Result<i128, String> {
        self.dividend_claims
            .values()
            .filter(|c| !c.paid)
            .try_fold(0i128, |sum, c| add(sum, c.amount))
    }
    pub fn split(&mut self, id: &str, s: &str, n: u64, d: u64) -> Result<(), String> {
        self.transact(
            id,
            LedgerEvent::Split {
                symbol: s.into(),
                numerator: n,
                denominator: d,
            },
        )
    }
    fn transact(&mut self, id: &str, event: LedgerEvent) -> Result<(), String> {
        self.check_projection()?;
        if let Some(j) = self.journals.iter().find(|j| j.event_id == id) {
            return if j.event == event {
                Ok(())
            } else {
                Err("conflicting event identity".into())
            };
        }
        let mut next = self.clone();
        next.apply(id, event)?;
        *self = next;
        Ok(())
    }
    fn apply(&mut self, id: &str, event: LedgerEvent) -> Result<(), String> {
        if id.is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
            return Err("invalid event identity".into());
        }
        let mut postings = Vec::new();
        let mut post = |account: &str, amount: i128| {
            if amount != 0 {
                postings.push(Posting {
                    account: account.into(),
                    amount,
                })
            }
        };
        match &event {
            LedgerEvent::Contribution { amount } => {
                if id != "initial-contribution" || !self.journals.is_empty() || *amount < 0 {
                    return Err("invalid contribution".into());
                }
                self.cash = *amount;
                self.contributed = *amount;
                post("Assets:Cash", *amount);
                post("Equity:Contributed", -*amount);
            }
            LedgerEvent::Buy {
                symbol,
                quantity,
                price,
                fee,
            } => {
                validate_trade(symbol, *quantity, *price, *fee)?;
                let gross = mul(*price, *quantity)?;
                let total = add(gross, *fee)?;
                if total > self.cash {
                    return Err("insufficient cash".into());
                }
                self.cash -= total;
                self.fees = add(self.fees, *fee)?;
                let p = self.positions.entry(symbol.clone()).or_insert(Position {
                    quantity: 0,
                    lots: vec![],
                });
                p.quantity = p
                    .quantity
                    .checked_add(*quantity)
                    .ok_or("quantity overflow")?;
                p.lots.push(Lot {
                    quantity: *quantity,
                    basis: gross,
                });
                post("Assets:Cash", -total);
                post(&format!("Assets:Position:{symbol}"), gross);
                post("Expenses:Fees", *fee);
            }
            LedgerEvent::Sell {
                symbol,
                quantity,
                price,
                fee,
            } => {
                validate_trade(symbol, *quantity, *price, *fee)?;
                let gross = mul(*price, *quantity)?;
                let p = self.positions.get_mut(symbol).ok_or("unknown position")?;
                if *quantity > p.quantity {
                    return Err("oversell".into());
                }
                let mut remaining = *quantity;
                let mut basis = 0;
                let mut lots = Vec::new();
                for lot in &p.lots {
                    let used = remaining.min(lot.quantity);
                    let allocated = if used == lot.quantity {
                        lot.basis
                    } else {
                        let divisor = lot.quantity as i128;
                        let base = mul(lot.basis / divisor, used)?;
                        let residual = ((lot.basis % divisor) as u128 * used as u128
                            / lot.quantity as u128) as i128;
                        add(base, residual)?
                    };
                    basis = add(basis, allocated)?;
                    remaining -= used;
                    if used < lot.quantity {
                        lots.push(Lot {
                            quantity: lot.quantity - used,
                            basis: lot.basis - allocated,
                        })
                    }
                }
                if remaining != 0 {
                    return Err("inconsistent FIFO lots".into());
                }
                p.quantity -= quantity;
                p.lots = lots;
                if p.quantity == 0 {
                    self.positions.remove(symbol);
                }
                let proceeds = gross.checked_sub(*fee).ok_or("net proceeds overflow")?;
                self.cash = add(self.cash, proceeds)?;
                if self.cash < 0 {
                    return Err("sale fee exceeds available funds".into());
                }
                let gain = gross.checked_sub(basis).ok_or("gain overflow")?;
                self.realized = add(self.realized, gain)?;
                self.fees = add(self.fees, *fee)?;
                post("Assets:Cash", proceeds);
                post(&format!("Assets:Position:{symbol}"), -basis);
                post("Expenses:Fees", *fee);
                post(
                    "Income:Realized",
                    gain.checked_neg().ok_or("gain posting overflow")?,
                );
            }
            LedgerEvent::Dividend {
                symbol,
                amount_per_share,
            } => {
                if *amount_per_share <= 0 {
                    return Err("invalid distribution".into());
                }
                let p = self
                    .positions
                    .get(symbol)
                    .ok_or("unknown distribution position")?;
                let amount = mul(*amount_per_share, p.quantity)?;
                self.cash = add(self.cash, amount)?;
                self.dividend_income = add(self.dividend_income, amount)?;
                post("Assets:Cash", amount);
                post("Income:Dividends", -amount);
            }
            LedgerEvent::AccrueDividend {
                action_id,
                symbol,
                amount_per_share,
                entitled_at,
                payable_at,
            } => {
                if action_id.is_empty()
                    || action_id.len() > 256
                    || self.dividend_claims.contains_key(action_id)
                    || !crate::identity::valid_symbol(symbol)
                    || *amount_per_share <= 0
                    || *entitled_at < 0
                    || *payable_at < *entitled_at
                {
                    return Err("invalid/duplicate dividend entitlement".into());
                }
                let quantity = self.positions.get(symbol).map_or(0, |p| p.quantity);
                let amount = mul(*amount_per_share, quantity)?;
                self.dividend_claims.insert(
                    action_id.clone(),
                    DividendClaim {
                        symbol: symbol.clone(),
                        entitled_quantity: quantity,
                        amount_per_share: *amount_per_share,
                        amount,
                        entitled_at: *entitled_at,
                        payable_at: *payable_at,
                        paid: false,
                    },
                );
                self.dividend_income = add(self.dividend_income, amount)?;
                post("Assets:DividendReceivable", amount);
                post("Income:Dividends", -amount);
            }
            LedgerEvent::PayDividend { action_id, at } => {
                let claim = self
                    .dividend_claims
                    .get_mut(action_id)
                    .ok_or("unknown dividend entitlement")?;
                if claim.paid || *at < claim.payable_at {
                    return Err("dividend already paid or payment too early".into());
                }
                let amount = claim.amount;
                claim.paid = true;
                self.cash = add(self.cash, amount)?;
                post("Assets:Cash", amount);
                post("Assets:DividendReceivable", -amount);
            }
            LedgerEvent::Split {
                symbol,
                numerator,
                denominator,
            } => {
                if *numerator == 0 || *denominator == 0 {
                    return Err("invalid split ratio".into());
                }
                let p = self
                    .positions
                    .get_mut(symbol)
                    .ok_or("unknown split position")?;
                let convert = |q: u64| -> Result<u64, String> {
                    let total = q as u128 * *numerator as u128;
                    if total % *denominator as u128 != 0 {
                        return Err("unsupported fractional split claim".into());
                    }
                    u64::try_from(total / *denominator as u128)
                        .map_err(|_| "split quantity overflow".into())
                };
                p.quantity = convert(p.quantity)?;
                for lot in &mut p.lots {
                    lot.quantity = convert(lot.quantity)?;
                }
            }
        }
        if signed_sum(postings.iter().map(|p| p.amount))? != 0 {
            return Err("unbalanced journal".into());
        }
        self.check_projection()?;
        self.journals.push(Journal {
            event_id: id.into(),
            event,
            postings,
        });
        Ok(())
    }
    fn check_projection(&self) -> Result<(), String> {
        if self.cash < 0 || self.contributed < 0 || self.fees < 0 || self.dividend_income < 0 {
            return Err("negative restricted account".into());
        }
        let mut basis = 0;
        for (s, p) in &self.positions {
            if !crate::identity::valid_symbol(s) || p.quantity == 0 || p.lots.is_empty() {
                return Err("invalid position".into());
            }
            let mut q = 0u64;
            for l in &p.lots {
                if l.quantity == 0 || l.basis <= 0 {
                    return Err("invalid lot".into());
                }
                q = q.checked_add(l.quantity).ok_or("lot quantity overflow")?;
                basis = add(basis, l.basis)?;
            }
            if q != p.quantity {
                return Err("lot/position mismatch".into());
            }
        }
        for (action, claim) in &self.dividend_claims {
            if action.is_empty()
                || action.len() > 256
                || !crate::identity::valid_symbol(&claim.symbol)
                || claim.amount_per_share <= 0
                || claim.amount != mul(claim.amount_per_share, claim.entitled_quantity)?
                || claim.entitled_at < 0
                || claim.payable_at < claim.entitled_at
            {
                return Err("invalid dividend claim".into());
            }
        }
        if add(add(self.cash, basis)?, self.receivables()?)?
            != signed_sum([
                self.contributed,
                self.realized,
                self.dividend_income,
                -self.fees,
            ])?
        {
            return Err("accounting conservation failure".into());
        }
        Ok(())
    }
    pub fn validate(&self) -> Result<(), String> {
        self.check_projection()?;
        if self.journals.is_empty() {
            return Err("missing journal".into());
        }
        let mut replay = Self::empty();
        let mut seen = BTreeSet::new();
        for j in &self.journals {
            if !seen.insert(&j.event_id) {
                return Err("duplicate journal identity".into());
            }
            replay.apply(&j.event_id, j.event.clone())?;
            if replay.journals.last() != Some(j) {
                return Err("journal posting tampering".into());
            }
        }
        if replay != *self {
            return Err("projection disagrees with replay".into());
        }
        Ok(())
    }
    pub fn nav(&self, marks: &BTreeMap<String, i128>) -> Result<i128, String> {
        self.check_projection()?;
        let mut total = add(self.cash, self.receivables()?)?;
        for (s, p) in &self.positions {
            let m = *marks.get(s).ok_or("missing valuation mark")?;
            if m < 0 {
                return Err("negative mark".into());
            }
            total = add(total, mul(m, p.quantity)?)?;
        }
        Ok(total)
    }
}
fn validate_trade(s: &str, q: u64, p: i128, f: i128) -> Result<(), String> {
    if !crate::identity::valid_symbol(s) || q == 0 || p <= 0 || f < 0 {
        return Err("invalid trade units/quantity/price/fee".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn m(s: &str) -> i128 {
        parse_micros(s).unwrap()
    }
    #[test]
    fn golden() {
        let mut l = Ledger::new(m("1000")).unwrap();
        l.buy("buy", "SPY", 10, m("10"), m("1")).unwrap();
        l.dividend("div", "SPY", m("0.5")).unwrap();
        l.sell("sell", "SPY", 10, m("12"), m("1")).unwrap();
        assert_eq!(l.cash, m("1023"));
        assert_eq!(l.realized, m("20"));
        assert_eq!(l.fees, m("2"));
        l.validate().unwrap();
    }
    #[test]
    fn fifo_and_atomic_errors() {
        let mut l = Ledger::new(m("1000")).unwrap();
        l.buy("a", "SPY", 2, m("10"), 0).unwrap();
        l.buy("b", "SPY", 3, m("20"), 0).unwrap();
        l.sell("c", "SPY", 3, m("30"), 0).unwrap();
        assert_eq!(l.realized, m("50"));
        let prev = l.clone();
        assert!(l.sell("oversell", "SPY", 3, m("30"), 0).is_err());
        assert_eq!(prev, l);
        assert!(l.split("fractional", "SPY", 1, 3).is_err());
        assert_eq!(prev, l);
        l.validate().unwrap();
    }
    #[test]
    fn split_basis_idempotency_tamper() {
        let mut l = Ledger::new(100).unwrap();
        l.buy("a", "SPY", 1, 1, 0).unwrap();
        l.split("s", "SPY", 3, 1).unwrap();
        assert_eq!(l.positions["SPY"].lots[0].basis, 1);
        l.sell("x", "SPY", 1, 1, 0).unwrap();
        l.sell("y", "SPY", 1, 1, 0).unwrap();
        l.sell("z", "SPY", 1, 1, 0).unwrap();
        assert_eq!(l.cash, 102);
        let prev = l.clone();
        l.sell("z", "SPY", 1, 1, 0).unwrap();
        assert_eq!(prev, l);
        assert!(l.sell("z", "SPY", 2, 1, 0).is_err());
        l.journals[1].postings[0].account = "fake".into();
        assert!(l.validate().is_err());
    }
    #[test]
    fn exact_decimal_bounds() {
        for v in [i128::MIN, -1, 0, 1, i128::MAX] {
            assert_eq!(parse_micros(&format_micros(v)).unwrap(), v)
        }
        for s in ["1e3", "NaN", "1.0000001", " 1", "1.2.3"] {
            assert!(parse_micros(s).is_err())
        }
        let mut l = Ledger::new(i128::MAX).unwrap();
        let old = l.clone();
        assert!(l.buy("o", "SPY", 2, i128::MAX, 0).is_err());
        assert_eq!(old, l);
    }
    #[test]
    fn generated_conservation() {
        for seed in 0..20 {
            let mut l = Ledger::new(m("10000")).unwrap();
            for i in 0..20 {
                let p = (seed + i + 1) as i128 * SCALE;
                let q = (i % 5 + 1) as u64;
                l.buy(&format!("b{i}"), "SPY", q, p, 1).unwrap();
                l.dividend(&format!("d{i}"), "SPY", 1).unwrap();
                l.sell(&format!("s{i}"), "SPY", q, p + SCALE, 1).unwrap();
                l.validate().unwrap();
            }
        }
    }
    #[test]
    fn journal_json_roundtrip_preserves_exact_large_amounts() {
        let mut l = Ledger::new(i128::MAX).unwrap();
        l.buy("large", "SPY", 1, 1, 0).unwrap();
        let json = serde_json::to_vec(&l).unwrap();
        let replay: Ledger = serde_json::from_slice(&json).unwrap();
        assert_eq!(l, replay);
        replay.validate().unwrap();
    }
    #[test]
    fn ex_date_receivable_survives_sale_without_funding_purchases() {
        let mut l = Ledger::new(m("1000")).unwrap();
        l.buy("b", "SPY", 10, m("10"), m("1")).unwrap();
        l.accrue_dividend("ex", "action-1", "SPY", m("0.5"), 10, 20)
            .unwrap();
        assert_eq!(l.cash, m("899"));
        assert_eq!(l.receivables().unwrap(), m("5"));
        l.sell("s", "SPY", 10, m("12"), m("1")).unwrap();
        assert_eq!(l.cash, m("1018"));
        assert_eq!(l.nav(&BTreeMap::new()).unwrap(), m("1023"));
        let old = l.clone();
        assert!(l.pay_dividend("early", "action-1", 19).is_err());
        assert_eq!(l, old);
        assert!(l
            .accrue_dividend("duplicate-action", "action-1", "SPY", m("0.5"), 10, 20)
            .is_err());
        assert_eq!(l, old);
        l.pay_dividend("pay", "action-1", 20).unwrap();
        l.pay_dividend("pay", "action-1", 20).unwrap();
        assert_eq!(l.cash, m("1023"));
        assert_eq!(l.dividend_income, m("5"));
        assert_eq!(l.receivables().unwrap(), 0);
        l.validate().unwrap();
        let encoded = serde_json::to_vec(&l).unwrap();
        let mut decoded: Ledger = serde_json::from_slice(&encoded).unwrap();
        decoded.dividend_claims.get_mut("action-1").unwrap().paid = false;
        assert!(decoded.validate().is_err());
    }
    #[test]
    fn zero_entitlement_is_durable_and_split_preserves_monetary_claim() {
        let mut l = Ledger::new(m("100")).unwrap();
        l.accrue_dividend("zero", "action-zero", "SPY", m("1"), 0, 20)
            .unwrap();
        l.buy("b", "SPY", 2, m("10"), 0).unwrap();
        l.accrue_dividend("ex", "action-held", "SPY", m("1"), 10, 20)
            .unwrap();
        l.split("split", "SPY", 2, 1).unwrap();
        assert_eq!(l.receivables().unwrap(), m("2"));
        l.pay_dividend("p0", "action-zero", 20).unwrap();
        l.pay_dividend("p1", "action-held", 20).unwrap();
        assert_eq!(l.cash, m("82"));
        l.validate().unwrap();
    }
}
