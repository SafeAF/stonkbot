use crate::{
    data::{Bar, Frequency},
    identity::valid_symbol,
    ledger::{parse_micros, SCALE},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Price,
    Ratio,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Expr {
    Close { symbol: String, lag: usize },
    Sma { symbol: String, window: usize },
    Return { symbol: String, window: usize },
    Volatility { symbol: String, window: usize },
    Constant { value: String, unit: Unit },
    Add { left: Box<Expr>, right: Box<Expr> },
    Subtract { left: Box<Expr>, right: Box<Expr> },
    Multiply { left: Box<Expr>, right: Box<Expr> },
    Divide { left: Box<Expr>, right: Box<Expr> },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    Gt {
        left: Expr,
        right: Expr,
    },
    Lt {
        left: Expr,
        right: Expr,
    },
    And {
        left: Box<Condition>,
        right: Box<Condition>,
    },
    Or {
        left: Box<Condition>,
        right: Box<Condition>,
    },
    Not {
        value: Box<Condition>,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strategy {
    pub schema: String,
    pub name: String,
    pub frequency: Frequency,
    pub universe: Vec<String>,
    pub signal: Condition,
    pub on_true_bps: u32,
    pub on_false_bps: u32,
    pub max_holding_bars: Option<usize>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Truth {
    True,
    False,
    Missing,
}
pub struct AsOf<'a> {
    pub cutoff: i64,
    pub history: &'a BTreeMap<String, Vec<Bar>>,
}
impl Expr {
    fn check(
        &self,
        allowed: &BTreeSet<&str>,
        nodes: &mut usize,
        depth: usize,
    ) -> Result<Unit, String> {
        *nodes += 1;
        if *nodes > 256 || depth > 16 {
            return Err("AST resource bound exceeded".into());
        }
        let instrument = |s: &str| {
            if allowed.contains(s) {
                Ok(())
            } else {
                Err("expression uses ungranted instrument".to_string())
            }
        };
        match self {
            Self::Close { symbol, lag } => {
                instrument(symbol)?;
                if *lag > 10000 {
                    return Err("lag exceeds limit".into());
                }
                Ok(Unit::Price)
            }
            Self::Sma { symbol, window }
            | Self::Return { symbol, window }
            | Self::Volatility { symbol, window } => {
                instrument(symbol)?;
                if *window == 0 || *window > 10000 {
                    return Err("window outside 1..10000".into());
                }
                Ok(if matches!(self, Self::Sma { .. }) {
                    Unit::Price
                } else {
                    Unit::Ratio
                })
            }
            Self::Constant { value, unit } => {
                parse_micros(value)?;
                Ok(*unit)
            }
            Self::Add { left, right } | Self::Subtract { left, right } => {
                let a = left.check(allowed, nodes, depth + 1)?;
                let b = right.check(allowed, nodes, depth + 1)?;
                if a != b {
                    return Err("cannot add/subtract unlike units".into());
                }
                Ok(a)
            }
            Self::Multiply { left, right } => {
                let a = left.check(allowed, nodes, depth + 1)?;
                let b = right.check(allowed, nodes, depth + 1)?;
                if a == Unit::Price && b == Unit::Price {
                    return Err("price squared unsupported".into());
                }
                Ok(if a == Unit::Price || b == Unit::Price {
                    Unit::Price
                } else {
                    Unit::Ratio
                })
            }
            Self::Divide { left, right } => {
                let a = left.check(allowed, nodes, depth + 1)?;
                let b = right.check(allowed, nodes, depth + 1)?;
                if a == Unit::Ratio && b == Unit::Price {
                    return Err("inverse price unsupported".into());
                }
                Ok(if a == b { Unit::Ratio } else { Unit::Price })
            }
        }
    }
    fn evaluation_cost(&self) -> usize {
        match self {
            Self::Close { lag, .. } => 2 * (lag + 1),
            Self::Sma { window, .. } | Self::Return { window, .. } => 3 * (window + 1),
            Self::Volatility { window, .. } => 5 * (window + 1),
            Self::Constant { .. } => 1,
            Self::Add { left, right }
            | Self::Subtract { left, right }
            | Self::Multiply { left, right }
            | Self::Divide { left, right } => 1 + left.evaluation_cost() + right.evaluation_cost(),
        }
    }
    pub fn eval(&self, ctx: &AsOf<'_>) -> Result<Option<f64>, String> {
        let values = |symbol: &str, needed: usize| -> Result<Vec<f64>, String> {
            // AsOf history must be chronological; refuse ambiguous caller state rather than
            // accidentally interpreting arrival order as market-time order.
            let Some(v) = ctx.history.get(symbol) else {
                return Ok(Vec::new());
            };
            let mut tail: Vec<_> = v
                .iter()
                .rev()
                .filter(|b| b.end <= ctx.cutoff && b.available_at <= ctx.cutoff)
                .take(needed)
                .collect();
            tail.reverse();
            if tail.windows(2).any(|w| w[0].end >= w[1].end) {
                return Err("as-of history tail is not chronological".into());
            }
            tail.into_iter()
                .map(|b| parse_micros(&b.close).map(|x| x as f64 / SCALE as f64))
                .collect()
        };
        let out = match self {
            Self::Close { symbol, lag } => {
                let v = values(symbol, lag + 1)?;
                v.len().checked_sub(lag + 1).map(|i| v[i])
            }
            Self::Sma { symbol, window } => {
                let v = values(symbol, *window)?;
                if v.len() < *window {
                    None
                } else {
                    Some(v[v.len() - window..].iter().sum::<f64>() / *window as f64)
                }
            }
            Self::Return { symbol, window } => {
                let v = values(symbol, window + 1)?;
                if v.len() <= *window {
                    None
                } else {
                    Some(v[v.len() - 1] / v[v.len() - 1 - window] - 1.0)
                }
            }
            Self::Volatility { symbol, window } => {
                let v = values(symbol, window + 1)?;
                if v.len() <= *window || *window < 2 {
                    None
                } else {
                    let r: Vec<_> = v[v.len() - window - 1..]
                        .windows(2)
                        .map(|w| w[1] / w[0] - 1.0)
                        .collect();
                    let mean = r.iter().sum::<f64>() / r.len() as f64;
                    Some(
                        (r.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (r.len() - 1) as f64)
                            .sqrt(),
                    )
                }
            }
            Self::Constant { value, .. } => Some(parse_micros(value)? as f64 / SCALE as f64),
            Self::Add { left, right }
            | Self::Subtract { left, right }
            | Self::Multiply { left, right }
            | Self::Divide { left, right } => match (left.eval(ctx)?, right.eval(ctx)?) {
                (Some(a), Some(b)) => Some(match self {
                    Self::Add { .. } => a + b,
                    Self::Subtract { .. } => a - b,
                    Self::Multiply { .. } => a * b,
                    _ => {
                        if b == 0.0 {
                            return Err("division by zero".into());
                        }
                        a / b
                    }
                }),
                _ => None,
            },
        };
        if out.is_some_and(|x| !x.is_finite()) {
            return Err("nonfinite expression".into());
        }
        Ok(out)
    }
}
impl Condition {
    fn check(
        &self,
        allowed: &BTreeSet<&str>,
        nodes: &mut usize,
        depth: usize,
    ) -> Result<(), String> {
        *nodes += 1;
        if *nodes > 256 || depth > 16 {
            return Err("condition resource bound exceeded".into());
        }
        match self {
            Self::Gt { left, right } | Self::Lt { left, right } => {
                if left.check(allowed, nodes, depth + 1)?
                    != right.check(allowed, nodes, depth + 1)?
                {
                    return Err("comparison has unlike units".into());
                }
            }
            Self::And { left, right } | Self::Or { left, right } => {
                left.check(allowed, nodes, depth + 1)?;
                right.check(allowed, nodes, depth + 1)?
            }
            Self::Not { value } => value.check(allowed, nodes, depth + 1)?,
        }
        Ok(())
    }
    fn evaluation_cost(&self) -> usize {
        match self {
            Self::Gt { left, right } | Self::Lt { left, right } => {
                1 + left.evaluation_cost() + right.evaluation_cost()
            }
            Self::And { left, right } | Self::Or { left, right } => {
                1 + left.evaluation_cost() + right.evaluation_cost()
            }
            Self::Not { value } => 1 + value.evaluation_cost(),
        }
    }
    pub fn eval(&self, ctx: &AsOf<'_>) -> Result<Truth, String> {
        use Truth::*;
        Ok(match self {
            Self::Gt { left, right } | Self::Lt { left, right } => {
                match (left.eval(ctx)?, right.eval(ctx)?) {
                    (Some(a), Some(b)) => {
                        if if matches!(self, Self::Gt { .. }) {
                            a > b
                        } else {
                            a < b
                        } {
                            True
                        } else {
                            False
                        }
                    }
                    _ => Missing,
                }
            }
            Self::And { left, right } => match (left.eval(ctx)?, right.eval(ctx)?) {
                (False, _) | (_, False) => False,
                (True, True) => True,
                _ => Missing,
            },
            Self::Or { left, right } => match (left.eval(ctx)?, right.eval(ctx)?) {
                (True, _) | (_, True) => True,
                (False, False) => False,
                _ => Missing,
            },
            Self::Not { value } => match value.eval(ctx)? {
                True => False,
                False => True,
                Missing => Missing,
            },
        })
    }
}
impl Strategy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "strategy/1"
            || self.name.is_empty()
            || self.name.len() > 128
            || self.universe.is_empty()
            || self.universe.len() > 16
            || self.universe.iter().any(|s| !valid_symbol(s))
            || self.on_true_bps > 10000
            || self.on_false_bps > 10000
            || self
                .max_holding_bars
                .is_some_and(|n| n == 0 || n > 1_000_000)
        {
            return Err("invalid strategy schema, instrument or allocation bound".into());
        }
        let allowed: BTreeSet<_> = self.universe.iter().map(String::as_str).collect();
        if allowed.len() != self.universe.len() {
            return Err("duplicate instrument".into());
        }
        self.signal.check(&allowed, &mut 0, 0)
    }
    pub fn check_evaluation_budget(&self, decisions: usize) -> Result<(), String> {
        self.validate()?;
        if self
            .signal
            .evaluation_cost()
            .checked_mul(decisions)
            .is_none_or(|cost| cost > 100_000_000)
        {
            return Err(
                "strategy/dataset exceeds 100 million estimated indicator operations".into(),
            );
        }
        Ok(())
    }
    pub fn target(&self, ctx: &AsOf<'_>) -> Result<Option<u32>, String> {
        self.validate()?;
        Ok(match self.signal.eval(ctx)? {
            Truth::True => Some(self.on_true_bps),
            Truth::False => Some(self.on_false_bps),
            Truth::Missing => None,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn constant(v: &str, u: Unit) -> Expr {
        Expr::Constant {
            value: v.into(),
            unit: u,
        }
    }
    #[test]
    fn units_fail_closed() {
        let s = Strategy {
            schema: "strategy/1".into(),
            name: "a".into(),
            frequency: Frequency::Daily,
            universe: vec!["SPY".into()],
            signal: Condition::Gt {
                left: constant("1", Unit::Price),
                right: constant("1", Unit::Ratio),
            },
            on_true_bps: 10000,
            on_false_bps: 0,
            max_holding_bars: None,
        };
        assert!(s.validate().is_err());
    }
    #[test]
    fn future_is_not_observable() {
        let mut h = BTreeMap::new();
        h.insert(
            "SPY".into(),
            vec![Bar {
                symbol: "SPY".into(),
                session: "2024-01-02".into(),
                start: 1,
                end: 2,
                available_at: 3,
                open: "10".into(),
                high: "10".into(),
                low: "10".into(),
                close: "10".into(),
                volume: 1,
            }],
        );
        assert_eq!(
            Expr::Close {
                symbol: "SPY".into(),
                lag: 0
            }
            .eval(&AsOf {
                cutoff: 2,
                history: &h
            })
            .unwrap(),
            None
        );
        assert_eq!(
            Expr::Close {
                symbol: "SPY".into(),
                lag: 0
            }
            .eval(&AsOf {
                cutoff: 3,
                history: &h
            })
            .unwrap(),
            Some(10.0)
        );
    }
}
