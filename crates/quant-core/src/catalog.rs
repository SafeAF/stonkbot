//! Permanent identities and dated metadata. A symbol is never an identity.
use crate::{
    data::LicenseDeclaration,
    identity::{identity, valid_digest},
    ledger::parse_micros,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn bounded(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.len() <= n && !s.chars().any(char::is_control)
}
fn symbol(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentKind {
    Equity,
    Etf,
    Future,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SymbolAssignment {
    pub symbol: String,
    pub valid_from: i64,
    pub valid_until: Option<i64>,
    pub known_at: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FactorMapping {
    pub factor: String,
    pub loading_bps: i32,
    pub valid_from: i64,
    pub valid_until: i64,
    pub known_at: i64,
    pub evidence_hash: String,
}
/// Explicit dated economic exposure; absent metadata is unknown, never 1x.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DatedExposure {
    pub classification: String,
    pub daily_leverage_bps: i32,
    pub underlier: Option<String>,
    pub reset_frequency: String,
    pub valid_from: i64,
    pub valid_until: Option<i64>,
    pub known_at: i64,
    pub evidence_hash: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Instrument {
    pub permanent_id: String,
    pub kind: InstrumentKind,
    pub currency: String,
    pub venue: String,
    pub listing_start: i64,
    pub listing_end: Option<i64>,
    pub symbols: Vec<SymbolAssignment>,
    pub lot_size: u64,
    pub tick_size: String,
    pub multiplier: String,
    pub expiry: Option<i64>,
    #[serde(default)]
    pub exposure: Option<DatedExposure>,
    pub factors: Vec<FactorMapping>,
    pub evidence_hashes: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogSnapshot {
    pub schema: String,
    pub observed_at: i64,
    pub known_at: i64,
    pub availability_basis: String,
    pub source_reference: String,
    pub license: LicenseDeclaration,
    pub instruments: Vec<Instrument>,
}
impl CatalogSnapshot {
    pub fn id(&self) -> Result<String, String> {
        identity("instrument-catalog/1", self)
    }
    pub fn validate(&self, now: i64) -> Result<(), String> {
        self.license.validate(now)?;
        if self.schema != "instrument-catalog/1"
            || self.observed_at < 0
            || self.observed_at > self.known_at
            || self.known_at > now
            || ![
                "observed_snapshot",
                "original_publication",
                "synthetic_fixture",
            ]
            .contains(&self.availability_basis.as_str())
            || !bounded(&self.source_reference, 2048)
            || self.instruments.is_empty()
            || self.instruments.len() > 10000
        {
            return Err("invalid bounded instrument catalog or knowledge timestamps".into());
        }
        let mut identities = BTreeSet::new();
        let mut assignments: BTreeMap<&str, Vec<(i64, i64)>> = BTreeMap::new();
        for i in &self.instruments {
            if !bounded(&i.permanent_id, 128)
                || !identities.insert(&i.permanent_id)
                || i.currency != "USD"
                || !bounded(&i.venue, 64)
                || i.listing_start < 0
                || i.listing_end.is_some_and(|v| v <= i.listing_start)
                || i.lot_size == 0
                || i.lot_size > 1_000_000
                || i.symbols.is_empty()
                || i.symbols.len() > 128
                || i.factors.len() > 256
                || i.evidence_hashes.is_empty()
                || i.evidence_hashes.len() > 128
                || i.evidence_hashes.iter().any(|h| !valid_digest(h))
                || i.evidence_hashes.iter().collect::<BTreeSet<_>>().len()
                    != i.evidence_hashes.len()
            {
                return Err("invalid permanent instrument, listing, units or evidence".into());
            }
            if let Some(e) = &i.exposure {
                let consistent = match e.classification.as_str() {
                    "unlevered" => e.daily_leverage_bps == 10000 && e.reset_frequency == "none",
                    "leveraged" => e.daily_leverage_bps > 10000 && e.reset_frequency == "daily",
                    "inverse" => e.daily_leverage_bps < 0 && e.reset_frequency == "daily",
                    _ => false,
                };
                if !consistent
                    || e.daily_leverage_bps.unsigned_abs() > 100000
                    || e.known_at < 0
                    || e.known_at > self.known_at
                    || e.valid_from < i.listing_start
                    || e.valid_until.is_some_and(|v| v <= e.valid_from)
                    || !valid_digest(&e.evidence_hash)
                    || !i.evidence_hashes.contains(&e.evidence_hash)
                    || e.underlier.as_ref().is_some_and(|v| !bounded(v, 128))
                    || (e.classification != "unlevered" && e.underlier.is_none())
                {
                    return Err("invalid or unevidenced dated economic exposure".into());
                }
            }
            let tick = parse_micros(&i.tick_size)?;
            let multiplier = parse_micros(&i.multiplier)?;
            if tick <= 0 || multiplier <= 0 {
                return Err("instrument tick and multiplier must be positive exact amounts".into());
            }
            match i.kind {
                InstrumentKind::Future if i.expiry.is_none_or(|e| e <= i.listing_start) => {
                    return Err("futures research metadata requires an explicit expiry".into())
                }
                InstrumentKind::Equity | InstrumentKind::Etf
                    if i.expiry.is_some() || multiplier != 1_000_000 =>
                {
                    return Err(
                        "cash equity metadata cannot imply derivative multiplier or expiry".into(),
                    )
                }
                _ => {}
            }
            let mut own = vec![];
            for a in &i.symbols {
                let end = a.valid_until.unwrap_or(i64::MAX);
                if !symbol(&a.symbol)
                    || a.valid_from < i.listing_start
                    || end <= a.valid_from
                    || a.known_at < 0
                    || a.known_at > self.known_at
                    || i.listing_end.is_some_and(|v| end > v)
                    || i.expiry.is_some_and(|v| end > v)
                {
                    return Err("invalid dated symbol assignment".into());
                }
                own.push((a.valid_from, end));
                assignments
                    .entry(&a.symbol)
                    .or_default()
                    .push((a.valid_from, end));
            }
            own.sort_unstable();
            if own.windows(2).any(|v| v[1].0 < v[0].1) {
                return Err("one permanent instrument has overlapping symbol assignments".into());
            }
            let mut factors: BTreeMap<&str, Vec<(i64, i64)>> = BTreeMap::new();
            for f in &i.factors {
                if !bounded(&f.factor, 128)
                    || f.loading_bps.unsigned_abs() > 1_000_000
                    || f.valid_from < 0
                    || f.valid_until <= f.valid_from
                    || f.known_at < 0
                    || f.known_at > self.known_at
                    || !valid_digest(&f.evidence_hash)
                {
                    return Err("invalid dated factor evidence".into());
                }
                factors
                    .entry(&f.factor)
                    .or_default()
                    .push((f.valid_from, f.valid_until));
            }
            for rows in factors.values_mut() {
                rows.sort_unstable();
                if rows.windows(2).any(|v| v[1].0 < v[0].1) {
                    return Err("ambiguous overlapping factor mapping".into());
                }
            }
        }
        for rows in assignments.values_mut() {
            rows.sort_unstable();
            if rows.windows(2).any(|v| v[1].0 < v[0].1) {
                return Err("ticker reuse overlaps distinct instrument identities".into());
            }
        }
        Ok(())
    }
    pub fn resolve(
        &self,
        name: &str,
        event_at: i64,
        knowledge_at: i64,
        now: i64,
    ) -> Result<&Instrument, String> {
        self.validate(now)?;
        if event_at < 0 || knowledge_at < self.known_at || knowledge_at > now {
            return Err("catalog was not available at the requested decision".into());
        }
        self.instruments
            .iter()
            .find(|i| {
                i.symbols.iter().any(|a| {
                    a.symbol == name
                        && a.known_at <= knowledge_at
                        && a.valid_from <= event_at
                        && event_at < a.valid_until.unwrap_or(i64::MAX)
                })
            })
            .ok_or_else(|| {
                "no unambiguous instrument assignment at the requested event/knowledge times".into()
            })
    }
    pub fn factors_at(
        &self,
        id: &str,
        event_at: i64,
        knowledge_at: i64,
        now: i64,
    ) -> Result<Vec<&FactorMapping>, String> {
        self.validate(now)?;
        if knowledge_at < self.known_at || knowledge_at > now {
            return Err("factor catalog unavailable at decision".into());
        }
        let instrument = self
            .instruments
            .iter()
            .find(|i| i.permanent_id == id)
            .ok_or("unknown permanent instrument")?;
        let rows: Vec<_> = instrument
            .factors
            .iter()
            .filter(|f| {
                f.valid_from <= event_at && event_at < f.valid_until && f.known_at <= knowledge_at
            })
            .collect();
        if rows.is_empty() {
            return Err("dated factor map missing; diversification cannot be assumed".into());
        }
        Ok(rows)
    }
    pub fn compatible_identity(&self, earlier: &Self) -> Result<(), String> {
        for i in &self.instruments {
            if let Some(old) = earlier
                .instruments
                .iter()
                .find(|o| o.permanent_id == i.permanent_id)
            {
                if i.kind != old.kind
                    || i.currency != old.currency
                    || i.listing_start != old.listing_start
                    || i.multiplier != old.multiplier
                    || i.expiry != old.expiry
                {
                    return Err(
                        "permanent identity economic meaning changed; create a different identity"
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot() -> CatalogSnapshot {
        CatalogSnapshot {
            schema: "instrument-catalog/1".into(),
            observed_at: 100,
            known_at: 100,
            availability_basis: "synthetic_fixture".into(),
            source_reference: "synthetic identity fixture".into(),
            license: LicenseDeclaration {
                source: "synthetic".into(),
                reference: "owned fixture".into(),
                permitted_use: "tests".into(),
                storage_permitted: true,
                research_permitted: true,
                ai_use_permitted: true,
                redistribution_permitted: true,
                expires_at: None,
            },
            instruments: vec![Instrument {
                permanent_id: "issuer:one".into(),
                kind: InstrumentKind::Equity,
                currency: "USD".into(),
                venue: "TEST".into(),
                listing_start: 1,
                listing_end: None,
                symbols: vec![
                    SymbolAssignment {
                        symbol: "AAA".into(),
                        valid_from: 1,
                        valid_until: Some(50),
                        known_at: 100,
                    },
                    SymbolAssignment {
                        symbol: "BBB".into(),
                        valid_from: 50,
                        valid_until: None,
                        known_at: 100,
                    },
                ],
                lot_size: 1,
                tick_size: "0.01".into(),
                multiplier: "1".into(),
                expiry: None,
                exposure: None,
                factors: vec![],
                evidence_hashes: vec!["a".repeat(64)],
            }],
        }
    }
    #[test]
    fn ticker_changes_require_dated_identity_and_actual_knowledge() {
        let c = snapshot();
        assert_eq!(
            c.resolve("AAA", 49, 100, 200).unwrap().permanent_id,
            "issuer:one"
        );
        assert!(c.resolve("AAA", 50, 100, 200).is_err());
        assert!(c.resolve("BBB", 60, 99, 200).is_err());
        assert_eq!(
            c.resolve("BBB", 60, 100, 200).unwrap().permanent_id,
            "issuer:one"
        );
    }
    #[test]
    fn ticker_reuse_overlap_and_economic_identity_mutation_fail() {
        let c = snapshot();
        let mut n = c.clone();
        let mut other = n.instruments[0].clone();
        other.permanent_id = "issuer:two".into();
        n.instruments.push(other);
        assert!(n.validate(200).is_err());
        let mut n = c.clone();
        n.instruments[0].kind = InstrumentKind::Etf;
        assert!(n.compatible_identity(&c).is_err());
    }
    #[test]
    fn economic_exposure_requires_consistent_dated_evidence() {
        let mut c = snapshot();
        c.instruments[0].exposure = Some(DatedExposure {
            classification: "leveraged".into(),
            daily_leverage_bps: 30000,
            underlier: None,
            reset_frequency: "daily".into(),
            valid_from: 1,
            valid_until: None,
            known_at: 100,
            evidence_hash: "a".repeat(64),
        });
        assert!(c.validate(200).is_err());
        c.instruments[0].exposure.as_mut().unwrap().underlier = Some("declared-underlier".into());
        assert!(c.validate(200).is_ok());
        c.instruments[0].exposure.as_mut().unwrap().classification = "unlevered".into();
        assert!(c.validate(200).is_err());
    }
    #[test]
    fn futures_metadata_cannot_be_mistaken_for_cash_shares() {
        let mut c = snapshot();
        c.instruments[0].kind = InstrumentKind::Future;
        assert!(c.validate(200).is_err());
        c.instruments[0].expiry = Some(500);
        c.instruments[0].symbols[1].valid_until = Some(500);
        c.instruments[0].multiplier = "5".into();
        assert!(c.validate(200).is_ok());
        assert!(c.factors_at("issuer:one", 100, 100, 200).is_err());
    }
}
