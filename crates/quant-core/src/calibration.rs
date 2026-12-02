//! Finite, deterministic calibration of a complete declared return-world research
//! program. These worlds test software/conditional inference, not market validity.
use crate::{
    confirmation::{self, AlignedReturns, ConfirmationPolicy, FrozenCandidate, FrozenConfirmation},
    identity::identity,
    statistics::SplitMix64,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateRule {
    pub name: String,
    pub lookback: usize,
    pub direction: i32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResearchProgram {
    pub schema: String,
    pub candidates: Vec<CandidateRule>,
    pub select_top: usize,
    pub discovery_observations: usize,
    pub confirmation_observations: usize,
    pub cost_bps_per_unit_turnover: f64,
    pub policy: ConfirmationPolicy,
    pub selection: String,
}
impl ResearchProgram {
    pub fn validate(&self) -> Result<(), String> {
        self.policy.validate()?;
        if self.schema != "return-world-research-program/1"
            || self.selection != "discovery_mean_net_descending_then_candidate_id/1"
            || self.candidates.is_empty()
            || self.candidates.len() > 32
            || self.select_top == 0
            || self.select_top > self.candidates.len()
            || self.select_top > self.policy.maximum_candidates
            || !(20..=2048).contains(&self.discovery_observations)
            || !(20..=2048).contains(&self.confirmation_observations)
            || self.confirmation_observations < self.policy.minimum_observations
            || !self.cost_bps_per_unit_turnover.is_finite()
            || (self.cost_bps_per_unit_turnover == 0.
                && self.cost_bps_per_unit_turnover.is_sign_negative())
            || (self.policy.minimum_effect == 0. && self.policy.minimum_effect.is_sign_negative())
            || !(0.0..=1000.0).contains(&self.cost_bps_per_unit_turnover)
            || self.policy.calibration_evidence_id.is_some()
            || self.candidates.iter().any(|c| {
                c.name.trim().is_empty()
                    || c.name.len() > 128
                    || c.lookback > self.discovery_observations
                    || ![-1, 1].contains(&c.direction)
            })
        {
            return Err(
                "invalid finite research program, costs, selection, or observations".into(),
            );
        }
        let ids = self
            .candidates
            .iter()
            .map(|c| identity("calibration-candidate/1", c))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if ids.len() != self.candidates.len() {
            return Err("duplicate candidate rule".into());
        }
        let semantic_rules = self
            .candidates
            .iter()
            .map(|c| (c.lookback, c.direction))
            .collect::<BTreeSet<_>>();
        if semantic_rules.len() != self.candidates.len() {
            return Err("renaming an identical candidate does not create a new trial".into());
        }
        Ok(())
    }
    pub fn id(&self) -> Result<String, String> {
        self.validate()?;
        identity("return-world-research-program/1", self)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldModel {
    pub schema: String,
    pub ar1: f64,
    pub innovation_scale: f64,
    pub positive_control_drift: f64,
    pub assumptions: String,
}
impl WorldModel {
    fn validate(&self) -> Result<(), String> {
        if self.schema != "bounded-ar1-volatility-return-world/1"
            || !self.ar1.is_finite()
            || (self.ar1 == 0. && self.ar1.is_sign_negative())
            || self.ar1.abs() >= 0.99
            || !self.innovation_scale.is_finite()
            || !(0.000001..=0.05).contains(&self.innovation_scale)
            || !self.positive_control_drift.is_finite()
            || !(0.000001..=0.05).contains(&self.positive_control_drift)
            || self.innovation_scale * 1.5 + self.positive_control_drift > 0.5
            || self.assumptions.trim().is_empty()
            || self.assumptions.len() > 8192
        {
            return Err("invalid bounded scenario assumptions".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrationPlan {
    pub schema: String,
    pub program: ResearchProgram,
    pub model: WorldModel,
    pub calibration_seeds: Vec<u64>,
    pub final_seeds: Vec<u64>,
    pub confidence_error: f64,
    pub maximum_false_promotion_rate: f64,
    pub minimum_power: f64,
    pub maximum_bootstrap_cells: u64,
}
impl CalibrationPlan {
    pub fn validate(&self) -> Result<(), String> {
        self.program.validate()?;
        self.model.validate()?;
        let valid_seeds =
            |s: &[u64]| !s.is_empty() && s.len() <= 1000 && !s.windows(2).any(|w| w[0] >= w[1]);
        if self.schema != "complete-program-calibration-plan/1"
            || !valid_seeds(&self.calibration_seeds)
            || !valid_seeds(&self.final_seeds)
            || self
                .calibration_seeds
                .iter()
                .any(|s| self.final_seeds.binary_search(s).is_ok())
            || !self.confidence_error.is_finite()
            || !(0.000001..=0.2).contains(&self.confidence_error)
            || !self.maximum_false_promotion_rate.is_finite()
            || !(0.000001..=0.5).contains(&self.maximum_false_promotion_rate)
            || !self.minimum_power.is_finite()
            || !(0.01..=1.0).contains(&self.minimum_power)
            || self.maximum_bootstrap_cells == 0
            || self.maximum_bootstrap_cells > 100_000_000
        {
            return Err("invalid confidence allocation, disjoint seed sets, or budget".into());
        }
        let cells = (self.calibration_seeds.len() + self.final_seeds.len()) as u64
            * 2
            * self.program.confirmation_observations as u64
            * self.program.select_top as u64
            * self.program.policy.bootstrap_replicates as u64;
        if cells > self.maximum_bootstrap_cells
            || (self.calibration_seeds.len() + self.final_seeds.len())
                * 2
                * (self.program.discovery_observations + self.program.confirmation_observations)
                * self.program.candidates.len()
                > 20_000_000
            || self.program.confirmation_observations
                * self.program.select_top
                * self.program.policy.bootstrap_replicates
                > 10_000_000
        {
            return Err(
                "declared complete-program bootstrap budget exceeded before execution".into(),
            );
        }
        Ok(())
    }
    pub fn id(&self) -> Result<String, String> {
        self.validate()?;
        identity("complete-program-calibration-plan/1", self)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinomialBounds {
    pub successes: usize,
    pub trials: usize,
    pub one_sided_error: f64,
    pub lower: f64,
    pub upper: f64,
}
fn binomial_cdf(k: usize, n: usize, p: f64) -> f64 {
    if k >= n {
        return 1.;
    }
    if p <= 0. {
        return 1.;
    }
    if p >= 1. {
        return 0.;
    }
    let mut log_term = n as f64 * (-p).ln_1p();
    let mut log_sum = log_term;
    for j in 1..=k {
        log_term += ((n - j + 1) as f64).ln() - (j as f64).ln() + p.ln() - (-p).ln_1p();
        let m = log_sum.max(log_term);
        log_sum = m + ((log_sum - m).exp() + (log_term - m).exp()).ln();
    }
    log_sum.exp().clamp(0., 1.)
}
/// One-sided Clopper-Pearson bounds, obtained by inversion of binomial tails.
pub fn binomial_bounds(k: usize, n: usize, error: f64) -> Result<BinomialBounds, String> {
    if n == 0 || n > 10_000 || k > n || !error.is_finite() || error <= 0. || error >= 0.5 {
        return Err("invalid binomial sample or confidence".into());
    }
    let lower = if k == 0 {
        0.
    } else {
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..80 {
            let mid = (lo + hi) / 2.;
            if binomial_cdf(k - 1, n, mid) > 1. - error {
                lo = mid
            } else {
                hi = mid
            }
        }
        (lo + hi) / 2.
    };
    let upper = if k == n {
        1.
    } else {
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..80 {
            let mid = (lo + hi) / 2.;
            if binomial_cdf(k, n, mid) > error {
                lo = mid
            } else {
                hi = mid
            }
        }
        (lo + hi) / 2.
    };
    Ok(BinomialBounds {
        successes: k,
        trials: n,
        one_sided_error: error,
        lower,
        upper,
    })
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationSetReport {
    pub seeds_digest: String,
    pub null_false_promotions: BinomialBounds,
    pub positive_control_promotions: BinomialBounds,
    pub meets_declared_rates: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationReport {
    pub schema: String,
    pub plan_id: String,
    pub complete_program_identity: String,
    pub runner_id: String,
    pub calibration: CalibrationSetReport,
    pub final_fresh_seed_test: CalibrationSetReport,
    pub confidence_allocation: String,
    pub outcome: String,
    pub independently_reviewed: bool,
    pub qualified_for_bounded_research_claim: bool,
    pub live_eligible: bool,
    pub limitation: String,
}
impl CalibrationReport {
    pub fn validate_for(&self, plan: &CalibrationPlan) -> Result<(), String> {
        plan.validate()?;
        if self.schema!="complete-program-calibration-report/1" || self.plan_id!=plan.id()?
            || self.complete_program_identity!=plan.program.id()? || self.runner_id!=runner_id()?
            || self.independently_reviewed || self.qualified_for_bounded_research_claim || self.live_eligible
            || self.confidence_allocation!="Bonferroni confidence_error/4 for null upper and power lower in calibration and final sets; no tuning after either set"
            || self.limitation.trim().is_empty()
        { return Err("calibration report identity/authority/allocation differs from frozen program".into()); }
        for (set, seeds) in [
            (&self.calibration, &plan.calibration_seeds),
            (&self.final_fresh_seed_test, &plan.final_seeds),
        ] {
            if set.seeds_digest != identity("calibration-seed-set/1", &seeds)? {
                return Err("calibration report seed set differs".into());
            }
            for bounds in [&set.null_false_promotions, &set.positive_control_promotions] {
                let expected =
                    binomial_bounds(bounds.successes, seeds.len(), plan.confidence_error / 4.)?;
                if bounds.trials != expected.trials
                    || bounds.one_sided_error != expected.one_sided_error
                    || !bounds.lower.is_finite()
                    || !bounds.upper.is_finite()
                    || (bounds.lower - expected.lower).abs() > 1e-12
                    || (bounds.upper - expected.upper).abs() > 1e-12
                {
                    return Err(
                        "calibration report sample counts or binomial bounds are inconsistent"
                            .into(),
                    );
                }
            }
            let meets = set.null_false_promotions.upper <= plan.maximum_false_promotion_rate
                && set.positive_control_promotions.lower >= plan.minimum_power;
            if set.meets_declared_rates != meets {
                return Err("calibration report rate disposition is inconsistent".into());
            }
        }
        let outcome = if self.calibration.meets_declared_rates
            && self.final_fresh_seed_test.meets_declared_rates
        {
            "CONDITIONAL_SIMULATION_RATES_MET_PENDING_INDEPENDENT_REVIEW"
        } else {
            "INCONCLUSIVE_DECLARED_RATES_NOT_ESTABLISHED"
        };
        if self.outcome != outcome {
            return Err("calibration outcome differs from frozen rate criteria".into());
        }
        Ok(())
    }
}
fn returns(program: &ResearchProgram, model: &WorldModel, seed: u64, positive: bool) -> Vec<f64> {
    let mut rng = SplitMix64(seed);
    let mut volatility_state = 0.;
    (0..program.discovery_observations + program.confirmation_observations)
        .map(|_| {
            // Dependence changes volatility, never the conditional mean. An AR
            // process in returns would give momentum a predictable edge and
            // would therefore be an invalid global-null control.
            volatility_state = model.ar1 * volatility_state + (rng.unit() * 2. - 1.);
            let scale =
                model.innovation_scale * (1. + 0.5 * volatility_state * (1. - model.ar1.abs()));
            (rng.unit() * 2. - 1.) * scale
                + if positive {
                    model.positive_control_drift
                } else {
                    0.
                }
        })
        .collect()
}
fn run_world(plan: &CalibrationPlan, seed: u64, positive: bool) -> Result<bool, String> {
    let p = &plan.program;
    let market = returns(p, &plan.model, seed, positive);
    let mut prefix = Vec::with_capacity(market.len() + 1);
    prefix.push(0.);
    for value in &market {
        prefix.push(prefix.last().copied().unwrap() + value);
    }
    let cut = p.discovery_observations;
    let mut trials = vec![];
    for candidate in &p.candidates {
        let id = identity("calibration-candidate/1", candidate)?;
        let mut previous_position = 0.;
        let mut net = vec![];
        for (i, r) in market.iter().enumerate() {
            let position = if candidate.lookback == 0 {
                candidate.direction as f64
            } else if i < candidate.lookback {
                0.
            } else {
                let signal = prefix[i] - prefix[i - candidate.lookback];
                if signal > 0. {
                    candidate.direction as f64
                } else if signal < 0. {
                    -candidate.direction as f64
                } else {
                    0.
                }
            };
            net.push(
                position * r
                    - (position - previous_position).abs() * p.cost_bps_per_unit_turnover / 10_000.,
            );
            previous_position = position;
        }
        let score = net[..cut].iter().sum::<f64>() / cut as f64;
        trials.push((id, score, net[cut..].to_vec()));
    }
    trials.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    trials.truncate(p.select_top);
    trials.sort_by(|a, b| a.0.cmp(&b.0));
    let mut policy = p.policy.clone();
    policy.seed = seed ^ 0xd6e8feb86659fd93;
    let program_id = p.id()?;
    let request = FrozenConfirmation {
        schema: "frozen-confirmation/1".into(),
        family_id: program_id.clone(),
        partition_id: identity("world-partition/1", &(seed, positive))?,
        policy_id: policy.id()?,
        runner_id: runner_id()?,
        complete_program_identity: Some(program_id.clone()),
        search_manifest_id: program_id.clone(),
        declared_external_history_id: identity("synthetic-no-external-history/1", &program_id)?,
        candidates: trials
            .iter()
            .map(|(id, _, _)| FrozenCandidate {
                candidate_id: id.clone(),
                strategy_id: id.clone(),
                execution_id: program_id.clone(),
            })
            .collect(),
    };
    let data = AlignedReturns {
        timestamps: (0..p.confirmation_observations as i64).collect(),
        benchmark: vec![0.; p.confirmation_observations],
        candidates: trials
            .into_iter()
            .map(|(id, _, net)| (id, net))
            .collect::<BTreeMap<_, _>>(),
    };
    let report = confirmation::confirm(&policy, &request, &data, None)?;
    Ok(report.diagnostics.len() == p.select_top
        && report.diagnostics.iter().any(|d| d.minimum_effect_exceeded))
}
pub fn runner_id() -> Result<String, String> {
    identity(
        "complete-program-calibration-runner/1",
        &(
            "lagged-position-turnover-discovery-bootstrap/1",
            include_str!("calibration.rs"),
            include_str!("confirmation.rs"),
            include_str!("statistics.rs"),
            include_str!("identity.rs"),
            include_str!("../../../Cargo.lock"),
        ),
    )
}
fn run_set(plan: &CalibrationPlan, seeds: &[u64]) -> Result<CalibrationSetReport, String> {
    let mut null = 0;
    let mut power = 0;
    for seed in seeds {
        null += usize::from(run_world(plan, *seed, false)?);
        power += usize::from(run_world(plan, *seed, true)?);
    }
    // Four rate statements across the two nonadaptive sets receive equal error.
    let error = plan.confidence_error / 4.;
    let null = binomial_bounds(null, seeds.len(), error)?;
    let power = binomial_bounds(power, seeds.len(), error)?;
    Ok(CalibrationSetReport {
        seeds_digest: identity("calibration-seed-set/1", &seeds)?,
        meets_declared_rates: null.upper <= plan.maximum_false_promotion_rate
            && power.lower >= plan.minimum_power,
        null_false_promotions: null,
        positive_control_promotions: power,
    })
}
pub fn run(plan: &CalibrationPlan) -> Result<CalibrationReport, String> {
    plan.validate()?;
    let calibration = run_set(plan, &plan.calibration_seeds)?;
    let final_test = run_set(plan, &plan.final_seeds)?;
    let meets = calibration.meets_declared_rates && final_test.meets_declared_rates;
    Ok(CalibrationReport{schema:"complete-program-calibration-report/1".into(),plan_id:plan.id()?,complete_program_identity:plan.program.id()?,runner_id:runner_id()?,calibration,final_fresh_seed_test:final_test,confidence_allocation:"Bonferroni confidence_error/4 for null upper and power lower in calibration and final sets; no tuning after either set".into(),outcome:if meets{"CONDITIONAL_SIMULATION_RATES_MET_PENDING_INDEPENDENT_REVIEW"}else{"INCONCLUSIVE_DECLARED_RATES_NOT_ESTABLISHED"}.into(),independently_reviewed:false,qualified_for_bounded_research_claim:false,live_eligible:false,limitation:"Bounded martingale-difference null returns with AR(1) latent volatility, constant linear turnover costs, no exchange fill/capacity model. Binomial intervals assume independent identically distributed worlds; deterministic seed enumeration does not prove this assumption. Fresh means disjoint declared/registry-reserved seed identities, not a proof of researcher ignorance. Human review and market assumptions remain unmeasured.".into()})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_binomial_reference() {
        let b = binomial_bounds(0, 100, 0.05).unwrap();
        assert!((b.upper - (1. - 0.05f64.powf(0.01))).abs() < 1e-12);
        assert_eq!(b.lower, 0.);
        let b = binomial_bounds(5, 10, 0.025).unwrap();
        assert!((b.lower - 0.18708602844739852).abs() < 1e-12);
        assert!((b.upper - 0.8129139715526015).abs() < 1e-12);
        assert!(binomial_bounds(11, 10, 0.05).is_err());
    }
    fn plan() -> CalibrationPlan {
        CalibrationPlan {
            schema: "complete-program-calibration-plan/1".into(),
            program: ResearchProgram {
                schema: "return-world-research-program/1".into(),
                candidates: vec![
                    CandidateRule {
                        name: "long".into(),
                        lookback: 0,
                        direction: 1,
                    },
                    CandidateRule {
                        name: "trend".into(),
                        lookback: 3,
                        direction: 1,
                    },
                ],
                select_top: 1,
                discovery_observations: 32,
                confirmation_observations: 32,
                cost_bps_per_unit_turnover: 1.,
                selection: "discovery_mean_net_descending_then_candidate_id/1".into(),
                policy: ConfirmationPolicy {
                    schema: "finite-family-confirmation/1".into(),
                    estimand: "mean net paired simple return".into(),
                    sampling_interval: "synthetic step".into(),
                    benchmark_id: "a".repeat(64),
                    minimum_effect: 0.00001,
                    family_wise_error: 0.05,
                    confidence: 0.95,
                    minimum_observations: 20,
                    maximum_candidates: 2,
                    bootstrap_replicates: 99,
                    expected_block_length: 2.,
                    seed: 8,
                    assumptions: "bounded stationary world conditional only".into(),
                    block_length_justification: "declared AR dependence".into(),
                    calibration_evidence_id: None,
                    disclosure_schema: "coarse-confirmation/1".into(),
                },
            },
            model: WorldModel {
                schema: "bounded-ar1-volatility-return-world/1".into(),
                ar1: 0.2,
                innovation_scale: 0.01,
                positive_control_drift: 0.01,
                assumptions: "synthetic controls".into(),
            },
            calibration_seeds: vec![1, 2, 3],
            final_seeds: vec![10, 11, 12],
            confidence_error: 0.05,
            maximum_false_promotion_rate: 0.1,
            minimum_power: 0.8,
            maximum_bootstrap_cells: 1000000,
        }
    }
    #[test]
    fn whole_program_deterministic_and_honest() {
        let p = plan();
        let a = run(&p).unwrap();
        let b = run(&p).unwrap();
        assert_eq!(
            serde_json::to_value(&a).unwrap(),
            serde_json::to_value(&b).unwrap()
        );
        assert!(
            !a.live_eligible
                && !a.independently_reviewed
                && !a.qualified_for_bounded_research_claim
        );
        assert_eq!(a.calibration.null_false_promotions.trials, 3);
        assert!(a.calibration.null_false_promotions.upper > 0.1);
        assert!(a.outcome.starts_with("INCONCLUSIVE"));
        a.validate_for(&p).unwrap();
        let mut forged = a.clone();
        forged.calibration.null_false_promotions.upper = 0.;
        assert!(forged.validate_for(&p).is_err());
        let mut forged = a.clone();
        forged
            .final_fresh_seed_test
            .positive_control_promotions
            .trials += 1;
        assert!(forged.validate_for(&p).is_err());
        let mut forged = a;
        forged.outcome = "CONDITIONAL_SIMULATION_RATES_MET_PENDING_INDEPENDENT_REVIEW".into();
        assert!(forged.validate_for(&p).is_err());
    }
    #[test]
    fn overlap_and_budget_fail_before_execution() {
        let mut p = plan();
        p.final_seeds = vec![3, 4];
        assert!(run(&p).is_err());
        let mut p = plan();
        p.maximum_bootstrap_cells = 100;
        assert!(run(&p).is_err());
        let mut p = plan();
        p.program.candidates.push(p.program.candidates[0].clone());
        assert!(p.id().is_err());
    }
}
