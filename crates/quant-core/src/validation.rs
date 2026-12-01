//! Frozen chronological diagnostics. No scientific promotion policy is implemented.
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalkForwardSchedule {
    pub initial_train_sessions: usize,
    pub test_sessions: usize,
    pub step_sessions: usize,
    pub gap_sessions: usize,
    pub rolling: bool,
    pub max_folds: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fold {
    pub train_start: usize,
    pub train_end: usize,
    pub test_start: usize,
    pub test_end: usize,
}
impl WalkForwardSchedule {
    pub fn folds(&self, sessions: &[String]) -> Result<Vec<Fold>, String> {
        if self.initial_train_sessions < 2
            || self.test_sessions < 2
            || self.step_sessions < self.test_sessions
            || self.max_folds == 0
            || self.max_folds > 32
            || sessions.len() > 100_000
            || sessions.windows(2).any(|w| w[0] >= w[1])
        {
            return Err("invalid/nonchronological/overlapping walk-forward schedule".into());
        }
        let mut folds = vec![];
        let mut end = self.initial_train_sessions;
        loop {
            let start = end
                .checked_add(self.gap_sessions)
                .ok_or("schedule overflow")?;
            let test_end = start
                .checked_add(self.test_sessions)
                .ok_or("schedule overflow")?;
            if test_end > sessions.len() || folds.len() == self.max_folds {
                break;
            }
            folds.push(Fold {
                train_start: if self.rolling {
                    end - self.initial_train_sessions
                } else {
                    0
                },
                train_end: end,
                test_start: start,
                test_end,
            });
            end = end
                .checked_add(self.step_sessions)
                .ok_or("schedule overflow")?;
        }
        if folds.is_empty() {
            return Err("no complete walk-forward folds".into());
        }
        Ok(folds)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedMaximumReference {
    pub value: f64,
    pub units: String,
    pub construction: String,
    pub provenance: String,
    pub trial_universe_hash: String,
}
pub fn deflated_sharpe_diagnostic(
    returns: &[f64],
    reference: &ExpectedMaximumReference,
) -> Result<f64, String> {
    if !reference.value.is_finite()
        || reference.units != "per_period_sharpe"
        || reference.construction.is_empty()
        || reference.construction.len() > 2048
        || reference.provenance.is_empty()
        || reference.provenance.len() > 4096
        || !crate::identity::valid_digest(&reference.trial_universe_hash)
    {
        return Err(
            "incomplete expected-maximum reference; no effective trial count is inferred".into(),
        );
    }
    crate::statistics::probabilistic_sharpe(returns, reference.value)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anchored_rolling_gaps_and_partial_folds() {
        let sessions: Vec<_> = (0..15).map(|i| format!("s{i:02}")).collect();
        let mut schedule = WalkForwardSchedule {
            initial_train_sessions: 5,
            test_sessions: 3,
            step_sessions: 3,
            gap_sessions: 1,
            rolling: false,
            max_folds: 32,
        };
        let a = schedule.folds(&sessions).unwrap();
        assert_eq!(a.len(), 3);
        assert_eq!(
            a[1],
            Fold {
                train_start: 0,
                train_end: 8,
                test_start: 9,
                test_end: 12
            }
        );
        schedule.rolling = true;
        assert_eq!(schedule.folds(&sessions).unwrap()[1].train_start, 3);
        schedule.step_sessions = 2;
        assert!(schedule.folds(&sessions).is_err());
    }
}
