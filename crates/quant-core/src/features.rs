//! Explicitly versioned descriptive OHLCV features. Existing strategy identities
//! and execution semantics are unchanged; no feature is a trading qualification.
use crate::{
    data::{Bar, Frequency},
    identity::{identity, valid_digest, valid_symbol},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureRequest {
    pub schema: String,
    pub dataset_id: String,
    pub symbol: String,
    pub decision_at: i64,
    pub maximum_age: i64,
    pub window: usize,
    pub frequency: Frequency,
    pub maximum_gap_seconds: i64,
    pub volatility_regime_threshold: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureSnapshot {
    pub schema: String,
    pub request_id: String,
    pub dataset_id: String,
    pub symbol: String,
    pub decision_at: i64,
    pub observations: usize,
    pub latest_available_at: i64,
    pub trailing_return: f64,
    pub realized_volatility: f64,
    pub mean_high_low_fraction: f64,
    pub current_volume_to_prior_mean: Option<f64>,
    pub volume_weighted_typical_price: String,
    pub regime: String,
    pub qualified: bool,
    pub live_eligible: bool,
}
pub fn compute(request: &FeatureRequest, bars: &[Bar]) -> Result<FeatureSnapshot, String> {
    if request.schema != "ohlcv-feature-request/1"
        || !valid_digest(&request.dataset_id)
        || !valid_symbol(&request.symbol)
        || request.decision_at < 0
        || request.maximum_age <= 0
        || !(3..=10000).contains(&request.window)
        || request.maximum_gap_seconds <= 0
        || !request.volatility_regime_threshold.is_finite()
        || request.volatility_regime_threshold <= 0.
        || bars.len() > 2_000_000
    {
        return Err("invalid bounded OHLCV feature request".into());
    }
    let mut selected = vec![];
    for bar in bars.iter().filter(|b| b.symbol == request.symbol) {
        bar.validate(request.frequency)?;
        if bar.available_at < request.decision_at {
            selected.push(bar);
        }
    }
    selected.sort_by_key(|b| b.start);
    if selected.windows(2).any(|w| w[0].end > w[1].start) {
        return Err("duplicate or overlapping feature bars".into());
    }
    if selected.len() < request.window {
        return Err("insufficient strictly prior feature observations".into());
    }
    let selected = &selected[selected.len() - request.window..];
    if request.decision_at - selected.last().unwrap().available_at > request.maximum_age
        || request.decision_at - selected.last().unwrap().end > request.maximum_age
        || selected
            .windows(2)
            .any(|w| w[1].start - w[0].end > request.maximum_gap_seconds)
    {
        return Err("stale or discontinuous feature window".into());
    }
    let prices = selected
        .iter()
        .map(|b| b.prices())
        .collect::<Result<Vec<_>, _>>()?;
    let closes = prices.iter().map(|p| p[3] as f64).collect::<Vec<_>>();
    let r = closes
        .windows(2)
        .map(|w| w[1] / w[0] - 1.)
        .collect::<Vec<_>>();
    let mean = r.iter().sum::<f64>() / r.len() as f64;
    let vol = (r.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (r.len() - 1) as f64).sqrt();
    let range = prices
        .iter()
        .map(|p| (p[1] - p[2]) as f64 / p[3] as f64)
        .sum::<f64>()
        / prices.len() as f64;
    // Exact integer arithmetic for the volume-weighted price (rounded down at one
    // micro-unit); floating analytical values never enter ledger amounts.
    let mut weighted = 0i128;
    let mut volume = 0i128;
    for (b, p) in selected.iter().zip(&prices) {
        let typical_numerator = p[1]
            .checked_add(p[2])
            .and_then(|v| v.checked_add(p[3]))
            .ok_or("price overflow")?;
        weighted = weighted
            .checked_add(
                typical_numerator
                    .checked_mul(b.volume as i128)
                    .ok_or("weighted price overflow")?,
            )
            .ok_or("weighted sum overflow")?;
        volume = volume
            .checked_add(b.volume as i128)
            .ok_or("volume overflow")?;
    }
    if volume == 0 {
        return Err("zero-volume feature window".into());
    }
    let prior = selected[..selected.len() - 1]
        .iter()
        .map(|b| b.volume as f64)
        .sum::<f64>()
        / (selected.len() - 1) as f64;
    let ratio = if prior > 0. {
        Some(selected.last().unwrap().volume as f64 / prior)
    } else {
        None
    };
    let trailing = closes.last().unwrap() / closes[0] - 1.;
    if [vol, range, trailing].iter().any(|v| !v.is_finite())
        || ratio.is_some_and(|v| !v.is_finite())
    {
        return Err("nonfinite feature calculation".into());
    }
    Ok(FeatureSnapshot {
        schema: "ohlcv-feature-snapshot/1".into(),
        request_id: identity("ohlcv-feature-request/1", request)?,
        dataset_id: request.dataset_id.clone(),
        symbol: request.symbol.clone(),
        decision_at: request.decision_at,
        observations: selected.len(),
        latest_available_at: selected.iter().map(|b| b.available_at).max().unwrap(),
        trailing_return: trailing,
        realized_volatility: vol,
        mean_high_low_fraction: range,
        current_volume_to_prior_mean: ratio,
        volume_weighted_typical_price: crate::ledger::format_micros(
            weighted
                / volume
                    .checked_mul(3)
                    .ok_or("weighted denominator overflow")?,
        ),
        regime: if vol > request.volatility_regime_threshold {
            "high_realized_volatility"
        } else {
            "low_realized_volatility"
        }
        .into(),
        qualified: false,
        live_eligible: false,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weighted_typical_price_rounds_once_at_the_final_micro_unit() {
        let mut bars = vec![];
        for i in 0..3 {
            let (low, high, close) = if i == 0 {
                ("100", "100.000001", "100")
            } else {
                ("100.000001", "100.000002", "100.000002")
            };
            bars.push(Bar {
                symbol: "SPY".into(),
                session: "2026-01-02".into(),
                start: i * 300,
                end: (i + 1) * 300,
                available_at: (i + 1) * 300,
                open: low.into(),
                high: high.into(),
                low: low.into(),
                close: close.into(),
                volume: 1,
            });
        }
        let req = FeatureRequest {
            schema: "ohlcv-feature-request/1".into(),
            dataset_id: "a".repeat(64),
            symbol: "SPY".into(),
            decision_at: 901,
            maximum_age: 500,
            window: 3,
            frequency: Frequency::FiveMinute,
            maximum_gap_seconds: 1,
            volatility_regime_threshold: 0.1,
        };
        // (300000001+300000005+300000005)/(3*3) = 100000001 micros.
        assert_eq!(
            compute(&req, &bars).unwrap().volume_weighted_typical_price,
            "100.000001"
        );
    }
    #[test]
    fn excludes_equal_availability_and_checks_gaps() {
        let mut bars = vec![];
        for i in 0..4 {
            bars.push(Bar {
                symbol: "SPY".into(),
                session: "2026-01-02".into(),
                start: i * 300,
                end: (i + 1) * 300,
                available_at: (i + 1) * 300,
                open: (100 + i).to_string(),
                high: (102 + i).to_string(),
                low: (99 + i).to_string(),
                close: (101 + i).to_string(),
                volume: 100,
            });
        }
        let mut req = FeatureRequest {
            schema: "ohlcv-feature-request/1".into(),
            dataset_id: "a".repeat(64),
            symbol: "SPY".into(),
            decision_at: 1200,
            maximum_age: 500,
            window: 3,
            frequency: Frequency::FiveMinute,
            maximum_gap_seconds: 1,
            volatility_regime_threshold: 0.1,
        };
        let result = compute(&req, &bars).unwrap();
        assert_eq!(result.latest_available_at, 900);
        assert_eq!(result.observations, 3);
        assert!((result.trailing_return - 103. / 101. + 1.).abs() < 1e-10);
        assert!(!result.live_eligible);
        req.decision_at = 900;
        assert!(compute(&req, &bars).is_err());
        req.decision_at = 10000;
        for bar in &mut bars {
            bar.available_at = 9999;
        }
        // A fresh backfill receipt cannot make an old market event fresh.
        assert!(compute(&req, &bars).is_err());
    }
}
