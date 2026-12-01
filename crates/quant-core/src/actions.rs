//! Explicit, reviewed corporate actions for unadjusted historical research.
//!
//! A provider snapshot is not a completeness proof. The review is an operator
//! attestation, and corrected-history replay never establishes historical
//! publication or live execution authority.
use crate::{
    data::Bar,
    identity::{identity, valid_digest, valid_symbol},
    ledger::parse_micros,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActionReview {
    pub reviewed_at: i64,
    pub review_reference: String,
    pub identity_continuity_reference: String,
    pub coverage_basis: String,
    pub knowledge_limitations_accepted: bool,
    pub supported_action_coverage_attested: bool,
    pub unsupported_actions_absent_attested: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActionKind {
    Split {
        numerator: u64,
        denominator: u64,
    },
    CashDividend {
        amount_per_share: String,
        payable_at: i64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CorporateAction {
    pub source_id: String,
    pub source_hash: String,
    pub symbol: String,
    /// Split effective boundary or cash dividend ex-entitlement boundary.
    /// Both precede any simulated orders at this symbol's session opening.
    pub effective_at: i64,
    pub event: ActionKind,
}
impl CorporateAction {
    pub fn id(&self) -> Result<String, String> {
        identity("corporate-action/1", self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CorporateActionStream {
    pub schema: String,
    /// Immutable imported dataset identity, checked by the application.
    pub dataset_id: String,
    pub price_adjustment: String,
    pub availability_basis: String,
    pub coverage_start: i64,
    pub coverage_end: i64,
    pub symbols: Vec<String>,
    pub source_hashes: Vec<String>,
    pub review: ActionReview,
    pub events: Vec<CorporateAction>,
}
impl CorporateActionStream {
    pub fn id(&self) -> Result<String, String> {
        identity("corporate-action-stream/1", self)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "corporate-action-stream/1"
            || !valid_digest(&self.dataset_id)
            || self.price_adjustment != "unadjusted"
            || !["provider_corrected_history", "synthetic_fixture"]
                .contains(&self.availability_basis.as_str())
            || self.coverage_start < 0
            || self.coverage_end <= self.coverage_start
            || self.coverage_end - self.coverage_start > 10 * 366 * 86400
            || self.symbols.is_empty()
            || self.symbols.len() > 64
            || self.symbols.iter().any(|s| !valid_symbol(s))
            || self.symbols.windows(2).any(|s| s[0] >= s[1])
            || self.source_hashes.is_empty()
            || self.source_hashes.len() > 10_000
            || self.source_hashes.iter().any(|h| !valid_digest(h))
            || self.source_hashes.windows(2).any(|h| h[0] >= h[1])
            || self.events.len() > 20_000
            || self.review.reviewed_at < 0
            || self.review.review_reference.trim().is_empty()
            || self.review.review_reference.len() > 2048
            || self.review.identity_continuity_reference.trim().is_empty()
            || self.review.identity_continuity_reference.len() > 2048
        {
            return Err("invalid or unattested corporate-action stream contract".into());
        }
        match self.review.coverage_basis.as_str() {
            "operator_attested_complete"
                if self.review.supported_action_coverage_attested
                    && self.review.unsupported_actions_absent_attested => {}
            "captured_provider_records_only"
                if !self.review.supported_action_coverage_attested
                    && !self.review.unsupported_actions_absent_attested
                    && self.review.knowledge_limitations_accepted => {}
            _ => return Err("action coverage basis/attestations are inconsistent".into()),
        }
        let sources: BTreeSet<_> = self.source_hashes.iter().collect();
        let symbols: BTreeSet<_> = self.symbols.iter().collect();
        let mut ids = BTreeSet::new();
        let mut boundaries: BTreeMap<(&str, i64), (usize, usize)> = BTreeMap::new();
        for a in &self.events {
            if a.source_id.trim().is_empty()
                || a.source_id.len() > 256
                || !ids.insert(&a.source_id)
                || !sources.contains(&a.source_hash)
                || !symbols.contains(&a.symbol)
                || a.effective_at < self.coverage_start
                || a.effective_at >= self.coverage_end
            {
                return Err(
                    "invalid, duplicate, unarchived or out-of-coverage corporate action".into(),
                );
            }
            let counts = boundaries.entry((&a.symbol, a.effective_at)).or_default();
            match &a.event {
                ActionKind::Split {
                    numerator,
                    denominator,
                } => {
                    if *numerator == 0 || *denominator == 0 || numerator == denominator {
                        return Err("invalid or redundant split ratio".into());
                    }
                    counts.0 += 1;
                }
                ActionKind::CashDividend {
                    amount_per_share,
                    payable_at,
                } => {
                    if parse_micros(amount_per_share)? <= 0
                        || *payable_at < a.effective_at
                        || payable_at.saturating_sub(self.coverage_end) > 366 * 86400
                    {
                        return Err("invalid exact cash dividend or payment chronology".into());
                    }
                    counts.1 += 1;
                }
            }
        }
        if self.events.windows(2).any(|w| {
            (w[0].effective_at, &w[0].symbol, &w[0].source_id)
                >= (w[1].effective_at, &w[1].symbol, &w[1].source_id)
        }) {
            return Err("corporate-action events must have a strict canonical order".into());
        }
        if boundaries
            .values()
            .any(|(splits, dividends)| *splits > 1 || (*splits > 0 && *dividends > 0))
        {
            return Err("ambiguous simultaneous split/dividend ordering is unsupported".into());
        }
        Ok(())
    }

    pub fn validate_for(&self, bars: &[Bar], universe: &[String]) -> Result<(), String> {
        self.validate()?;
        if bars.is_empty() || bars.len() > 2_000_000 {
            return Err("corporate-action replay requires bounded bars".into());
        }
        let symbols: BTreeSet<_> = self.symbols.iter().map(String::as_str).collect();
        if universe.iter().any(|s| !symbols.contains(s.as_str())) {
            return Err("strategy instrument lacks reviewed action/identity coverage".into());
        }
        let mut actual = BTreeSet::new();
        let mut opens = BTreeSet::new();
        let mut arrivals: BTreeMap<&str, Vec<(i64, i64)>> = BTreeMap::new();
        for b in bars {
            if !symbols.contains(b.symbol.as_str())
                || b.start < self.coverage_start
                || b.end > self.coverage_end
            {
                return Err("bar lies outside reviewed action/identity coverage".into());
            }
            actual.insert(b.symbol.as_str());
            opens.insert((b.symbol.as_str(), b.start));
            arrivals
                .entry(&b.symbol)
                .or_default()
                .push((b.end, b.available_at));
        }
        if actual != symbols {
            return Err("reviewed action instruments differ from dataset instruments".into());
        }
        for spans in arrivals.values_mut() {
            spans.sort_unstable();
            let mut maximum_available = 0;
            for (_, available) in spans {
                maximum_available = maximum_available.max(*available);
                *available = maximum_available;
            }
        }
        for a in &self.events {
            if !opens.contains(&(a.symbol.as_str(), a.effective_at)) {
                return Err("corporate action requires an observed symbol opening boundary".into());
            }
            if arrivals.get(a.symbol.as_str()).is_some_and(|v| {
                let before = v.partition_point(|(end, _)| *end <= a.effective_at);
                before != 0 && v[before - 1].1 >= a.effective_at
            }) {
                return Err("delayed pre-action bar crosses the corporate-action boundary".into());
            }
        }
        Ok(())
    }
}
