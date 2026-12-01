//! Descriptive/model-dependent diagnostics only. Never an approval to trade.
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub observations: usize,
    pub mean: f64,
    pub volatility: f64,
    pub sharpe_per_period: Option<f64>,
    pub skewness: Option<f64>,
    pub kurtosis: Option<f64>,
    pub max_drawdown: Option<f64>,
}
fn finite(v: &[f64]) -> Result<(), String> {
    if v.is_empty() || v.len() > 2_000_000 || v.iter().any(|x| !x.is_finite()) {
        return Err("requires bounded nonempty finite observations".into());
    }
    Ok(())
}
pub fn summarize(r: &[f64]) -> Result<Summary, String> {
    finite(r)?;
    let n = r.len() as f64;
    let scale = r.iter().fold(0f64, |a, b| a.max(b.abs()));
    let mean = if scale == 0.0 {
        0.0
    } else {
        r.iter().map(|x| x / scale).sum::<f64>() / n * scale
    };
    let mut m2 = 0.;
    let mut m3 = 0.;
    let mut m4 = 0.;
    if scale > 0. {
        for x in r {
            let d = x / scale - mean / scale;
            m2 += d * d;
            m3 += d * d * d;
            m4 += d * d * d * d;
        }
    }
    let vol = if n > 1.0 {
        (m2 / (n - 1.)).sqrt() * scale
    } else {
        0.
    };
    if !mean.is_finite() || !vol.is_finite() {
        return Err("numeric range exceeded".into());
    }
    let mut wealth_log = 0.;
    let mut peak = 0f64;
    let mut dd = 0f64;
    let mut drawdown = Some(0.);
    for x in r {
        if *x < -1. {
            drawdown = None;
            break;
        }
        if *x == -1. {
            dd = 1.;
            break;
        }
        wealth_log += x.ln_1p();
        peak = peak.max(wealth_log);
        dd = dd.max(-(wealth_log - peak).exp_m1());
    }
    if drawdown.is_some() {
        drawdown = Some(dd)
    }
    let shape = if m2 > 0. {
        Some((m3 / n / (m2 / n).powf(1.5), m4 / n / (m2 / n).powi(2)))
    } else {
        None
    };
    Ok(Summary {
        observations: r.len(),
        mean,
        volatility: vol,
        sharpe_per_period: if vol > 0. { Some(mean / vol) } else { None },
        skewness: shape.map(|x| x.0),
        kurtosis: shape.map(|x| x.1),
        max_drawdown: drawdown,
    })
}
fn cdf(z: f64) -> f64 {
    if z == 0. {
        return 0.5;
    }
    let t = 1. / (1. + 0.2316419 * z.abs());
    let p = t
        * (0.319381530
            + t * (-0.356563782 + t * (1.781477937 + t * (-1.821255978 + t * 1.330274429))));
    let tail = (-0.5 * z * z).exp() / (2. * std::f64::consts::PI).sqrt() * p;
    if z < 0. {
        tail
    } else {
        1. - tail
    }
}
pub fn probabilistic_sharpe(r: &[f64], reference: f64) -> Result<f64, String> {
    if r.len() < 4 || !reference.is_finite() {
        return Err("PSR requires >=4 observations and finite reference".into());
    }
    let s = summarize(r)?;
    let sr = s.sharpe_per_period.ok_or("zero dispersion")?;
    let v = 1. - s.skewness.ok_or("missing skew")? * sr
        + (s.kurtosis.ok_or("missing kurtosis")? - 1.) * sr * sr / 4.;
    if v <= 0. || !v.is_finite() {
        return Err("invalid diagnostic variance".into());
    }
    Ok(cdf(
        (sr - reference) * (r.len() as f64 - 1.).sqrt() / v.sqrt()
    ))
}
fn order(p: &[f64], alpha: f64) -> Result<Vec<usize>, String> {
    if !alpha.is_finite()
        || !(0.0..=1.0).contains(&alpha)
        || p.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
    {
        return Err("invalid probability".into());
    }
    let mut o: Vec<_> = (0..p.len()).collect();
    o.sort_by(|a, b| p[*a].total_cmp(&p[*b]).then(a.cmp(b)));
    Ok(o)
}
pub fn holm(p: &[f64], alpha: f64) -> Result<Vec<bool>, String> {
    let o = order(p, alpha)?;
    let mut out = vec![false; p.len()];
    for (i, j) in o.into_iter().enumerate() {
        if p[j] > alpha / (p.len() - i) as f64 {
            break;
        }
        out[j] = true
    }
    Ok(out)
}
fn step_up(p: &[f64], alpha: f64, by: bool) -> Result<Vec<bool>, String> {
    let o = order(p, alpha)?;
    let h = if by {
        (1..=p.len()).map(|i| 1. / i as f64).sum()
    } else {
        1.
    };
    let mut count = 0;
    for (i, j) in o.iter().enumerate() {
        if p[*j] <= alpha / h * (i + 1) as f64 / p.len() as f64 {
            count = i + 1
        }
    }
    let mut out = vec![false; p.len()];
    for j in o.into_iter().take(count) {
        out[j] = true
    }
    Ok(out)
}
pub fn benjamini_hochberg(p: &[f64], a: f64) -> Result<Vec<bool>, String> {
    step_up(p, a, false)
}
pub fn benjamini_yekutieli(p: &[f64], a: f64) -> Result<Vec<bool>, String> {
    step_up(p, a, true)
}
pub fn zero_event_upper_bound(runs: usize, delta: f64) -> Result<f64, String> {
    if runs == 0 || !delta.is_finite() || delta <= 0. || delta >= 1. {
        return Err("invalid calibration count/confidence".into());
    }
    Ok(-(delta.ln() / runs as f64).exp_m1())
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct LabelInterval {
    pub start: i64,
    pub end: i64,
}
pub fn purged_training_indices(
    labels: &[LabelInterval],
    start: i64,
    end: i64,
    embargo: i64,
) -> Result<Vec<usize>, String> {
    if start >= end || embargo < 0 || labels.iter().any(|l| l.start >= l.end) {
        return Err("invalid interval".into());
    }
    let end = end.checked_add(embargo).ok_or("embargo overflow")?;
    Ok(labels
        .iter()
        .enumerate()
        .filter_map(|(i, l)| (!(l.start < end && l.end > start)).then_some(i))
        .collect())
}
pub struct SplitMix64(pub u64);
impl SplitMix64 {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / 9007199254740992.
    }
    fn index(&mut self, n: usize) -> usize {
        let bound = n as u64;
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let v = self.next_u64();
            if v >= threshold {
                return (v % bound) as usize;
            }
        }
    }
}
pub fn stationary_bootstrap_means(
    r: &[f64],
    replicates: usize,
    block: f64,
    seed: u64,
) -> Result<Vec<f64>, String> {
    finite(r)?;
    if replicates == 0
        || replicates > 100000
        || !block.is_finite()
        || block < 1.0
        || r.len()
            .checked_mul(replicates)
            .is_none_or(|n| n > 10_000_000)
    {
        return Err("bootstrap resource bound".into());
    }
    let mut rng = SplitMix64(seed);
    let mut out = Vec::with_capacity(replicates);
    for _ in 0..replicates {
        let mut i = rng.index(r.len());
        let mut mean = 0.;
        for j in 0..r.len() {
            mean += r[i] / r.len() as f64;
            if j + 1 < r.len() {
                i = if rng.unit() < 1. / block {
                    rng.index(r.len())
                } else {
                    (i + 1) % r.len()
                }
            }
        }
        if !mean.is_finite() {
            return Err("bootstrap overflow".into());
        }
        out.push(mean)
    }
    Ok(out)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PboReport {
    pub candidates: usize,
    pub blocks: usize,
    pub valid_splits: usize,
    pub overfit_splits: usize,
    pub pbo: f64,
}
pub fn probability_of_backtest_overfitting(
    matrix: &[Vec<f64>],
    blocks: usize,
) -> Result<PboReport, String> {
    if !(4..=12).contains(&blocks) || blocks % 2 != 0 || matrix.len() < 2 || matrix.len() > 1024 {
        return Err("PBO bounds require 2..1024 candidates and even 4..12 blocks".into());
    }
    let n = matrix[0].len();
    if n < blocks || matrix.len().checked_mul(n).is_none_or(|n| n > 2_000_000) {
        return Err("PBO observation bound".into());
    }
    for r in matrix {
        finite(r)?;
        if r.len() != n {
            return Err("unaligned PBO series".into());
        }
    }
    let scale = matrix.iter().flatten().fold(1f64, |a, x| a.max(x.abs()));
    let sums: Vec<Vec<f64>> = matrix
        .iter()
        .map(|r| {
            (0..blocks)
                .map(|b| {
                    r[n * b / blocks..n * (b + 1) / blocks]
                        .iter()
                        .map(|x| x / scale)
                        .sum()
                })
                .collect()
        })
        .collect();
    let mut splits = 0;
    let mut overfit = 0;
    for mask in 0u32..(1 << blocks) {
        if mask.count_ones() as usize != blocks / 2 {
            continue;
        }
        let mut train = vec![0.; matrix.len()];
        let mut test = vec![0.; matrix.len()];
        for i in 0..matrix.len() {
            for b in 0..blocks {
                if mask & (1 << b) != 0 {
                    train[i] += sums[i][b]
                } else {
                    test[i] += sums[i][b]
                }
            }
        }
        let mut selected = 0;
        for i in 1..matrix.len() {
            if train[i] > train[selected] {
                selected = i
            }
        }
        let low = test.iter().filter(|x| **x < test[selected]).count();
        let ties = test.iter().filter(|x| **x == test[selected]).count();
        if 2 * low + ties <= matrix.len() {
            overfit += 1
        }
        splits += 1;
    }
    Ok(PboReport {
        candidates: matrix.len(),
        blocks,
        valid_splits: splits,
        overfit_splits: overfit,
        pbo: overfit as f64 / splits as f64,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shape_reference() {
        let s = summarize(&[0.1, -0.1, 0.2, -0.2]).unwrap();
        assert!(s.mean.abs() < 1e-15);
        assert!((s.volatility - (0.1f64 / 3.).sqrt()).abs() < 1e-12);
        assert!((s.kurtosis.unwrap() - 1.36).abs() < 1e-12);
        assert!(
            (probabilistic_sharpe(&[-0.01, 0.01, -0.01, 0.01], 0.).unwrap() - 0.5).abs() < 1e-12
        );
        assert!(probabilistic_sharpe(&[0.; 4], 0.).is_err());
    }
    #[test]
    fn multiplicity() {
        let p = [0.001, 0.01, 0.04, 0.04];
        assert_eq!(holm(&p, 0.05).unwrap(), [true, true, false, false]);
        assert_eq!(benjamini_hochberg(&p, 0.05).unwrap(), [true; 4]);
        assert_eq!(
            benjamini_yekutieli(&p, 0.05).unwrap(),
            [true, true, false, false]
        );
        assert!(holm(&[f64::NAN], 0.05).is_err());
    }
    #[test]
    fn bootstrap_and_bound() {
        let r = [-0.1, 0.2, 0.3, -0.2];
        assert_eq!(
            stationary_bootstrap_means(&r, 20, 2.0, 7).unwrap(),
            stationary_bootstrap_means(&r, 20, 2.0, 7).unwrap()
        );
        assert!((zero_event_upper_bound(1, 0.05).unwrap() - 0.95).abs() < 1e-15);
        assert!(zero_event_upper_bound(0, 0.05).is_err());
    }
    #[test]
    fn purge_boundaries() {
        let l = [
            LabelInterval { start: 0, end: 10 },
            LabelInterval { start: 9, end: 11 },
            LabelInterval { start: 20, end: 22 },
            LabelInterval { start: 25, end: 30 },
        ];
        assert_eq!(purged_training_indices(&l, 10, 20, 5).unwrap(), vec![0, 3]);
    }
    #[test]
    fn pbo_enumeration() {
        let r = probability_of_backtest_overfitting(&[vec![0.02; 8], vec![0.01; 8]], 4).unwrap();
        assert_eq!(r.valid_splits, 6);
        assert_eq!(r.pbo, 0.);
        assert_eq!(
            probability_of_backtest_overfitting(&[vec![0.01; 8], vec![0.01; 8]], 4)
                .unwrap()
                .pbo,
            1.
        );
    }
}
