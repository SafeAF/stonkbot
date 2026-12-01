//! Frozen finite-family confirmation. Bootstrap conclusions are conditional on
//! reviewed assumptions and program-level calibration; nothing authorizes capital.
use crate::identity::{identity, valid_digest};
use crate::statistics::stationary_bootstrap_means;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmationPolicy {
    pub schema: String,
    pub estimand: String,
    pub sampling_interval: String,
    pub benchmark_id: String,
    pub minimum_effect: f64,
    pub family_wise_error: f64,
    pub confidence: f64,
    pub minimum_observations: usize,
    pub maximum_candidates: usize,
    pub bootstrap_replicates: usize,
    pub expected_block_length: f64,
    pub seed: u64,
    pub assumptions: String,
    pub block_length_justification: String,
    pub calibration_evidence_id: Option<String>,
    pub disclosure_schema: String,
}
impl ConfirmationPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "finite-family-confirmation/1"
            || self.disclosure_schema != "coarse-confirmation/1"
            || !valid_digest(&self.benchmark_id)
            || !self.minimum_effect.is_finite()
            || self.minimum_effect < 0.
            || !self.family_wise_error.is_finite()
            || self.family_wise_error <= 0.
            || self.family_wise_error >= 1.
            || !self.confidence.is_finite()
            || (self.confidence - (1. - self.family_wise_error)).abs() > 1e-12
            || !(4..=100_000).contains(&self.minimum_observations)
            || !(1..=64).contains(&self.maximum_candidates)
            || !(99..=100_000).contains(&self.bootstrap_replicates)
            || !self.expected_block_length.is_finite()
            || self.expected_block_length < 1.
            || self
                .calibration_evidence_id
                .as_ref()
                .is_some_and(|x| !valid_digest(x))
            || [
                &self.estimand,
                &self.sampling_interval,
                &self.assumptions,
                &self.block_length_justification,
            ]
            .iter()
            .any(|s| s.trim().is_empty() || s.len() > 16_384)
        {
            return Err("incomplete or invalid frozen confirmation policy".into());
        }
        // The empirical quantile must have enough resolution for the entire
        // declared family. This is a resolution check, not validity proof.
        if self.family_wise_error / (self.maximum_candidates as f64)
            < 1. / (self.bootstrap_replicates + 1) as f64
        {
            return Err("bootstrap resolution is insufficient for declared family/error".into());
        }
        Ok(())
    }
    pub fn id(&self) -> Result<String, String> {
        self.validate()?;
        identity("confirmation-policy/1", self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrozenCandidate {
    pub candidate_id: String,
    pub strategy_id: String,
    pub execution_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrozenConfirmation {
    pub schema: String,
    pub family_id: String,
    pub partition_id: String,
    pub policy_id: String,
    pub runner_id: String,
    /// Missing legacy requests retain their original identity, but cannot be
    /// qualified against a calibration for an unidentified discovery program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complete_program_identity: Option<String>,
    pub search_manifest_id: String,
    pub declared_external_history_id: String,
    pub candidates: Vec<FrozenCandidate>,
}
impl FrozenConfirmation {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "frozen-confirmation/1"
            || ![
                &self.family_id,
                &self.partition_id,
                &self.policy_id,
                &self.runner_id,
                &self.search_manifest_id,
                &self.declared_external_history_id,
            ]
            .iter()
            .all(|s| valid_digest(s))
            || self
                .complete_program_identity
                .as_ref()
                .is_some_and(|s| !valid_digest(s))
            || self.candidates.is_empty()
            || self.candidates.len() > 64
            || self.candidates.iter().any(|x| {
                ![&x.candidate_id, &x.strategy_id, &x.execution_id]
                    .iter()
                    .all(|s| valid_digest(s))
            })
            || self
                .candidates
                .windows(2)
                .any(|w| w[0].candidate_id >= w[1].candidate_id)
        {
            return Err("invalid or unsorted frozen confirmation bundle".into());
        }
        Ok(())
    }
    pub fn id(&self) -> Result<String, String> {
        self.validate()?;
        identity("frozen-confirmation/1", self)
    }
}

/// Approved through an independent operator connection, never taken from a
/// research request. These references attest review; they do not manufacture
/// null worlds or establish assumptions from a JSON assertion.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedCalibration {
    pub schema: String,
    pub policy_id: String,
    pub runner_id: String,
    pub evidence_manifest_id: String,
    pub complete_program_identity: String,
    pub null_scenario_manifest_id: String,
    pub positive_control_manifest_id: String,
    pub confidence_allocation_manifest_id: String,
    pub independently_reviewed_scope: String,
}
impl ReviewedCalibration {
    pub fn id(&self) -> Result<String, String> {
        if self.schema != "reviewed-calibration/1"
            || ![
                &self.policy_id,
                &self.runner_id,
                &self.evidence_manifest_id,
                &self.complete_program_identity,
                &self.null_scenario_manifest_id,
                &self.positive_control_manifest_id,
                &self.confidence_allocation_manifest_id,
            ]
            .iter()
            .all(|x| valid_digest(x))
            || self.independently_reviewed_scope.trim().is_empty()
            || self.independently_reviewed_scope.len() > 16_384
        {
            return Err("incomplete reviewed calibration provenance".into());
        }
        identity("reviewed-calibration/1", self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlignedReturns {
    pub timestamps: Vec<i64>,
    pub benchmark: Vec<f64>,
    pub candidates: BTreeMap<String, Vec<f64>>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConfirmationOutcome {
    Inconclusive,
    Fail,
    QualifiedForBoundedResearchClaim,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateDiagnostic {
    pub candidate_id: String,
    pub observations: usize,
    pub mean_net_excess_return: f64,
    pub simultaneous_lower_bound: f64,
    pub minimum_effect_exceeded: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmationReport {
    pub schema: String,
    pub request_id: String,
    pub policy_id: String,
    pub runner_id: String,
    pub outcome: ConfirmationOutcome,
    pub calibration_qualified: bool,
    pub qualified_for_bounded_research_claim: bool,
    pub live_eligible: bool,
    pub reason: String,
    pub diagnostics: Vec<CandidateDiagnostic>,
    pub assumptions: String,
}
impl ConfirmationReport {
    pub fn coarse(&self) -> serde_json::Value {
        serde_json::json!({"schema":"coarse-confirmation/1","request_id":self.request_id,
            "policy_id":self.policy_id,"runner_id":self.runner_id,"outcome":self.outcome,
            "qualified_for_bounded_research_claim":self.qualified_for_bounded_research_claim,
            "calibration_qualified":self.calibration_qualified,"live_eligible":false,
            "reason":self.reason})
    }
}

/// One fixed, fully enumerated family. Reuses a joint stationary-bootstrap index
/// sequence across candidates (same length and seed), preserving synchronous
/// dependence. Basic one-sided intervals use Bonferroni alpha/m. Coverage is an
/// approximation conditional on stationary/dependence/moment assumptions.
pub fn confirm(
    policy: &ConfirmationPolicy,
    request: &FrozenConfirmation,
    data: &AlignedReturns,
    calibration: Option<&ReviewedCalibration>,
) -> Result<ConfirmationReport, String> {
    policy.validate()?;
    request.validate()?;
    if request.policy_id != policy.id()? || request.candidates.len() > policy.maximum_candidates {
        return Err("request differs from reviewed policy/family".into());
    }
    let n = data.timestamps.len();
    if n == 0
        || n > 100_000
        || data.timestamps.windows(2).any(|w| w[0] >= w[1])
        || data.benchmark.len() != n
        || data.candidates.len() != request.candidates.len()
        || request
            .candidates
            .iter()
            .any(|c| !data.candidates.contains_key(&c.candidate_id))
        || data.candidates.values().any(|r| r.len() != n)
        || data
            .benchmark
            .iter()
            .chain(data.candidates.values().flatten())
            .any(|r| !r.is_finite() || *r < -1.)
        || n.checked_mul(policy.bootstrap_replicates)
            .and_then(|x| x.checked_mul(data.candidates.len()))
            .is_none_or(|x| x > 10_000_000)
    {
        return Err("unaligned, nonfinite, invalid, or excessive confirmation observations".into());
    }
    let calibrated = match calibration {
        Some(c) => {
            c.id()?;
            c.policy_id == request.policy_id
                && c.runner_id == request.runner_id
                && request.complete_program_identity.as_ref() == Some(&c.complete_program_identity)
                && policy.calibration_evidence_id.as_ref() == Some(&c.evidence_manifest_id)
        }
        None => false,
    };
    let mut report = ConfirmationReport {
        schema: "confirmation-report/1".into(),
        request_id: request.id()?,
        policy_id: request.policy_id.clone(),
        runner_id: request.runner_id.clone(),
        outcome: ConfirmationOutcome::Inconclusive,
        calibration_qualified: calibrated,
        qualified_for_bounded_research_claim: false,
        live_eligible: false,
        reason: "insufficient reviewed/calibrated evidence".into(),
        diagnostics: vec![],
        assumptions: policy.assumptions.clone(),
    };
    if n < policy.minimum_observations || policy.expected_block_length > n as f64 {
        report.reason =
            "insufficient observations for the frozen evidence/block requirement".into();
        return Ok(report);
    }
    let tail = policy.family_wise_error / request.candidates.len() as f64;
    for c in &request.candidates {
        let excess: Vec<_> = data.candidates[&c.candidate_id]
            .iter()
            .zip(&data.benchmark)
            .map(|(a, b)| a - b)
            .collect();
        let mean = excess.iter().map(|x| x / n as f64).sum::<f64>();
        if !mean.is_finite() || excess.iter().all(|x| *x == excess[0]) {
            report.reason = "degenerate or unsupported paired excess-return distribution".into();
            return Ok(report);
        }
        let mut means = stationary_bootstrap_means(
            &excess,
            policy.bootstrap_replicates,
            policy.expected_block_length,
            policy.seed,
        )?;
        means.sort_by(f64::total_cmp);
        // Conservative upper order statistic of centered bootstrap errors. No
        // interpolation or post-result block/seed selection is performed.
        let rank = (((1. - tail) * (means.len() + 1) as f64).ceil() as usize)
            .saturating_sub(1)
            .min(means.len() - 1);
        let lower = mean - (means[rank] - mean);
        if !lower.is_finite() {
            return Err("confirmation numeric overflow".into());
        }
        report.diagnostics.push(CandidateDiagnostic {
            candidate_id: c.candidate_id.clone(),
            observations: n,
            mean_net_excess_return: mean,
            simultaneous_lower_bound: lower,
            minimum_effect_exceeded: lower > policy.minimum_effect,
        });
    }
    if !calibrated {
        report.reason = "bootstrap diagnostic only: complete-program calibration has no matching independent approval".into();
    } else if report.diagnostics.iter().any(|d| d.minimum_effect_exceeded) {
        report.outcome = ConfirmationOutcome::QualifiedForBoundedResearchClaim;
        report.qualified_for_bounded_research_claim = true;
        report.reason = "reviewed finite-family conditional lower bound exceeds the frozen minimum effect; no capital authority".into();
    } else {
        report.outcome = ConfirmationOutcome::Fail;
        report.reason =
            "no candidate exceeded the reviewed simultaneous minimum-effect bound".into();
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn inputs() -> (ConfirmationPolicy, FrozenConfirmation, AlignedReturns) {
        let h = |c: char| c.to_string().repeat(64);
        let p = ConfirmationPolicy {
            schema: "finite-family-confirmation/1".into(),
            estimand: "mean paired net simple return".into(),
            sampling_interval: "daily".into(),
            benchmark_id: h('a'),
            minimum_effect: 0.0001,
            family_wise_error: 0.05,
            confidence: 0.95,
            minimum_observations: 20,
            maximum_candidates: 1,
            bootstrap_replicates: 499,
            expected_block_length: 3.,
            seed: 7,
            assumptions: "stationary weak dependence and finite moments; conditional inference"
                .into(),
            block_length_justification: "predeclared diagnostic fixture".into(),
            calibration_evidence_id: None,
            disclosure_schema: "coarse-confirmation/1".into(),
        };
        let r = FrozenConfirmation {
            schema: "frozen-confirmation/1".into(),
            family_id: h('b'),
            partition_id: h('c'),
            policy_id: p.id().unwrap(),
            runner_id: h('d'),
            complete_program_identity: None,
            search_manifest_id: h('e'),
            declared_external_history_id: h('f'),
            candidates: vec![FrozenCandidate {
                candidate_id: h('a'),
                strategy_id: h('b'),
                execution_id: h('c'),
            }],
        };
        let d = AlignedReturns {
            timestamps: (0..40).collect(),
            benchmark: vec![0.; 40],
            candidates: BTreeMap::from([(
                h('a'),
                (0..40)
                    .map(|i| if i % 2 == 0 { 0.01 } else { 0.02 })
                    .collect(),
            )]),
        };
        (p, r, d)
    }
    #[test]
    fn strong_signal_without_reviewed_calibration_stays_inconclusive() {
        let (p, r, d) = inputs();
        let a = confirm(&p, &r, &d, None).unwrap();
        let b = confirm(&p, &r, &d, None).unwrap();
        assert_eq!(
            serde_json::to_vec(&a).unwrap(),
            serde_json::to_vec(&b).unwrap()
        );
        assert_eq!(a.outcome, ConfirmationOutcome::Inconclusive);
        assert!(!a.live_eligible && !a.qualified_for_bounded_research_claim);
        assert!(a.diagnostics[0].minimum_effect_exceeded);
        assert!(a.coarse().get("diagnostics").is_none());
    }
    #[test]
    fn invalid_alignment_and_degenerate_samples_cannot_qualify() {
        let (p, r, mut d) = inputs();
        d.timestamps[1] = 0;
        assert!(confirm(&p, &r, &d, None).is_err());
        d.timestamps[1] = 1;
        d.candidates.values_mut().next().unwrap().fill(0.01);
        assert_eq!(
            confirm(&p, &r, &d, None).unwrap().outcome,
            ConfirmationOutcome::Inconclusive
        );
        d.benchmark.pop();
        assert!(confirm(&p, &r, &d, None).is_err());
    }
    #[test]
    fn calibration_for_another_or_unidentified_program_cannot_qualify() {
        let (mut p, mut r, d) = inputs();
        let h = |c: char| c.to_string().repeat(64);
        p.calibration_evidence_id = Some(h('a'));
        r.policy_id = p.id().unwrap();
        r.complete_program_identity = Some(h('b'));
        let calibration = ReviewedCalibration {
            schema: "reviewed-calibration/1".into(),
            policy_id: r.policy_id.clone(),
            runner_id: r.runner_id.clone(),
            evidence_manifest_id: h('a'),
            complete_program_identity: h('c'),
            null_scenario_manifest_id: h('d'),
            positive_control_manifest_id: h('e'),
            confidence_allocation_manifest_id: h('f'),
            independently_reviewed_scope: "unit fixture references only; no real evidence asserted"
                .into(),
        };
        assert!(
            !confirm(&p, &r, &d, Some(&calibration))
                .unwrap()
                .calibration_qualified
        );
        r.complete_program_identity = None;
        assert!(serde_json::to_value(&r)
            .unwrap()
            .get("complete_program_identity")
            .is_none());
        assert!(
            !confirm(&p, &r, &d, Some(&calibration))
                .unwrap()
                .calibration_qualified
        );
    }
}
