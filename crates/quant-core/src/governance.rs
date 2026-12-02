//! Readiness and acceptance are different claims with different authorities.
use crate::identity::{identity, valid_digest};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AcceptanceScope {
    Software,
    Scientific,
    Capital,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GateProposal {
    pub schema: String,
    pub phase: u8,
    pub component: String,
    pub scope: AcceptanceScope,
    pub build_digest: String,
    pub evidence: Vec<String>,
    pub dependencies: Vec<String>,
    pub limitations: Vec<String>,
}
impl GateProposal {
    pub fn id(&self) -> Result<String, String> {
        identity("phase-gate-proposal/1", self)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "phase-gate-proposal/1"
            || self.phase > 8
            || self.component.trim().is_empty()
            || self.component.len() > 256
            || !valid_digest(&self.build_digest)
            || self.evidence.is_empty()
            || self.evidence.len() > 128
            || self.dependencies.len() > 128
            || self
                .evidence
                .iter()
                .chain(&self.dependencies)
                .any(|v| !valid_digest(v))
            || self.evidence.iter().collect::<BTreeSet<_>>().len() != self.evidence.len()
            || self.dependencies.iter().collect::<BTreeSet<_>>().len() != self.dependencies.len()
            || self.limitations.len() > 64
            || self
                .limitations
                .iter()
                .any(|s| s.trim().is_empty() || s.len() > 2048)
        {
            return Err("invalid bounded phase gate proposal".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReviewOutcome {
    Approved,
    Rejected,
    Inconclusive,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GateReview {
    pub schema: String,
    pub proposal_id: String,
    pub outcome: ReviewOutcome,
    pub evidence_hash: String,
    pub review_reference: String,
    pub rationale: String,
}
impl GateReview {
    pub fn id(&self) -> Result<String, String> {
        identity("phase-gate-review/1", self)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "phase-gate-review/1"
            || !valid_digest(&self.proposal_id)
            || !valid_digest(&self.evidence_hash)
            || self.review_reference.trim().is_empty()
            || self.review_reference.len() > 2048
            || self.rationale.trim().is_empty()
            || self.rationale.len() > 8192
        {
            return Err("invalid phase review evidence".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataRestriction {
    pub schema: String,
    pub subject_id: String,
    pub kind: String,
    pub reason: String,
    pub blocking: bool,
    pub evidence_hash: String,
}
impl DataRestriction {
    pub fn id(&self) -> Result<String, String> {
        identity("data-restriction/1", self)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "data-restriction/1"
            || !valid_digest(&self.subject_id)
            || !valid_digest(&self.evidence_hash)
            || ![
                "identity",
                "rights",
                "availability",
                "corporate_actions",
                "quality",
                "correction",
                "operational",
            ]
            .contains(&self.kind.as_str())
            || self.reason.trim().is_empty()
            || self.reason.len() > 8192
        {
            return Err("invalid data restriction".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestrictionResolution {
    pub schema: String,
    pub restriction_id: String,
    pub evidence_hash: String,
    pub reason: String,
}
impl RestrictionResolution {
    pub fn id(&self) -> Result<String, String> {
        identity("restriction-resolution/1", self)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "restriction-resolution/1"
            || !valid_digest(&self.restriction_id)
            || !valid_digest(&self.evidence_hash)
            || self.reason.trim().is_empty()
            || self.reason.len() > 8192
        {
            return Err("invalid resolution evidence".into());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evidence_scope_and_dependency_change_proposal_identity() {
        let p = GateProposal {
            schema: "phase-gate-proposal/1".into(),
            phase: 3,
            component: "private replay software".into(),
            scope: AcceptanceScope::Software,
            build_digest: "a".repeat(64),
            evidence: vec!["b".repeat(64)],
            dependencies: vec![],
            limitations: vec!["No scientific approval".into()],
        };
        p.validate().unwrap();
        let mut q = p.clone();
        q.scope = AcceptanceScope::Scientific;
        assert_ne!(p.id().unwrap(), q.id().unwrap());
        q.evidence.clear();
        assert!(q.validate().is_err());
    }
}
