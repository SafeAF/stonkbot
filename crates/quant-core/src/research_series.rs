//! Exact, rights-aware exploratory macro/fundamental series. No model or capital
//! capability. Archive-day availability is an operator attestation, not proof of
//! original publication or measured delivery.
use crate::{
    data::parse_date,
    identity::{canonical, identity, valid_digest},
    temporal::SourceRights,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_OBSERVATIONS: usize = 10_000;
pub const MAX_DATASET_BYTES: usize = 16 * 1024 * 1024;
fn bounded(value: &str, maximum: usize) -> bool {
    !value.trim().is_empty() && value.len() <= maximum && !value.chars().any(char::is_control)
}

/// Canonical signed base-ten coefficient and scale. No float conversion or
/// rounding occurs at extraction; trailing zeroes and signed zero normalize.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ExactDecimal {
    pub coefficient: String,
    pub scale: u8,
}
impl ExactDecimal {
    pub fn parse(token: &str) -> Result<Self, String> {
        if token.is_empty() || token.len() > 96 || token.starts_with('+') || token.trim() != token {
            return Err("invalid bounded decimal token".into());
        }
        let (negative, token) = token
            .strip_prefix('-')
            .map_or((false, token), |s| (true, s));
        let (mantissa, exponent) = match token.split_once(['e', 'E']) {
            Some((m, e)) => (m, e.parse::<i32>().map_err(|_| "invalid decimal exponent")?),
            None => (token, 0),
        };
        if exponent.unsigned_abs() > 38 {
            return Err("decimal exponent exceeds bound".into());
        }
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        if whole.is_empty()
            || (mantissa.contains('.') && fraction.is_empty())
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|c| c.is_ascii_digit())
            || whole.len() + fraction.len() > 38
            || (whole.len() > 1 && whole.starts_with('0'))
        {
            return Err("invalid exact decimal digits".into());
        }
        let mut digits = format!("{whole}{fraction}")
            .trim_start_matches('0')
            .to_owned();
        if digits.is_empty() {
            return Ok(Self {
                coefficient: "0".into(),
                scale: 0,
            });
        }
        let mut scale =
            i32::try_from(fraction.len()).map_err(|_| "decimal scale overflow")? - exponent;
        while scale > 0 && digits.ends_with('0') {
            digits.pop();
            scale -= 1;
        }
        if scale < 0 {
            let count = usize::try_from(-scale).map_err(|_| "decimal scale overflow")?;
            if digits.len() + count > 38 {
                return Err("decimal precision exceeds 38 digits".into());
            }
            digits.extend(std::iter::repeat_n('0', count));
            scale = 0;
        }
        if scale > 18 || digits.len() > 38 {
            return Err("decimal precision/scale exceeds 38/18 bound".into());
        }
        let coefficient = if negative {
            format!("-{digits}")
        } else {
            digits
        };
        coefficient
            .parse::<i128>()
            .map_err(|_| "decimal coefficient overflow")?;
        Ok(Self {
            coefficient,
            scale: u8::try_from(scale).map_err(|_| "decimal scale overflow")?,
        })
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.scale > 18
            || self.coefficient.len() > 39
            || self.coefficient.parse::<i128>().is_err()
            || Self::parse(&self.text())? != *self
        {
            return Err("noncanonical exact decimal".into());
        }
        Ok(())
    }
    pub fn text(&self) -> String {
        let (sign, digits) = self
            .coefficient
            .strip_prefix('-')
            .map_or(("", self.coefficient.as_str()), |d| ("-", d));
        if self.scale == 0 {
            return self.coefficient.clone();
        }
        let scale = self.scale as usize;
        if digits.len() <= scale {
            format!("{sign}0.{}{digits}", "0".repeat(scale - digits.len()))
        } else {
            format!(
                "{sign}{}.{}",
                &digits[..digits.len() - scale],
                &digits[digits.len() - scale..]
            )
        }
    }
    fn aligned(&self, scale: u8) -> Result<i128, String> {
        self.coefficient
            .parse::<i128>()
            .map_err(|_| "invalid coefficient")?
            .checked_mul(
                10i128
                    .checked_pow(u32::from(scale - self.scale))
                    .ok_or("decimal alignment overflow")?,
            )
            .ok_or("decimal alignment overflow".into())
    }
    fn subtract(&self, other: &Self) -> Result<Self, String> {
        let scale = self.scale.max(other.scale);
        let value = self
            .aligned(scale)?
            .checked_sub(other.aligned(scale)?)
            .ok_or("decimal subtraction overflow")?;
        Self::parse(
            &Self {
                coefficient: value.to_string(),
                scale,
            }
            .text(),
        )
    }
    fn ratio(&self, other: &Self) -> Result<Self, String> {
        let a = self
            .coefficient
            .parse::<i128>()
            .map_err(|_| "invalid numerator")?;
        let b = other
            .coefficient
            .parse::<i128>()
            .map_err(|_| "invalid denominator")?;
        if b == 0 {
            return Err("zero denominator".into());
        }
        // Produce at most 30 decimal digits using bounded long division.
        // Modular repeated addition keeps every intermediate below the divisor,
        // avoiding overflow from numerator*10^scale for valid large facts.
        fn next_digit(remainder: u128, divisor: u128) -> (u128, u128) {
            let mut accumulated = 0;
            let mut digit = 0;
            for _ in 0..10 {
                if accumulated >= divisor - remainder {
                    accumulated -= divisor - remainder;
                    digit += 1;
                } else {
                    accumulated += remainder;
                }
            }
            (digit, accumulated)
        }
        let denominator = b.unsigned_abs();
        let mut quotient = a.unsigned_abs() / denominator;
        let mut remainder = a.unsigned_abs() % denominator;
        let shift = 12i32 + i32::from(other.scale) - i32::from(self.scale);
        if shift >= 0 {
            for _ in 0..shift {
                let (digit, next) = next_digit(remainder, denominator);
                remainder = next;
                quotient = quotient
                    .checked_mul(10)
                    .and_then(|q| q.checked_add(digit))
                    .ok_or("ratio output overflow")?;
            }
        } else {
            quotient /= 10u128
                .checked_pow((-shift) as u32)
                .ok_or("ratio scale overflow")?;
        }
        let magnitude = i128::try_from(quotient).map_err(|_| "ratio output overflow")?;
        let value = if (a < 0) != (b < 0) {
            -magnitude
        } else {
            magnitude
        };
        Self::parse(
            &Self {
                coefficient: value.to_string(),
                scale: 12,
            }
            .text(),
        )
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    SecCompanyfacts,
    BlsArchive,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeriesCapture {
    pub provider: Provider,
    pub raw_hash: String,
    pub captured_at: i64,
    pub source_reference: String,
    pub origin: String,
    pub rights: SourceRights,
}
impl SeriesCapture {
    pub fn id(&self) -> Result<String, String> {
        identity("research-series-capture/1", self)
    }
    pub fn validate(&self, now: i64) -> Result<(), String> {
        self.rights.validate(now)?;
        if self.rights.ai_use
            || !valid_digest(&self.raw_hash)
            || self.captured_at < 0
            || self.captured_at > now
            || !bounded(&self.source_reference, 2048)
            || !matches!(
                self.origin.as_str(),
                "operator_declared_local_import" | "application_transport_claim_unverified"
            )
        {
            return Err("invalid capture or forbidden model disclosure rights".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct SeriesKey {
    pub provider: Provider,
    pub entity: String,
    pub concept: String,
    pub unit: String,
}
impl SeriesKey {
    fn validate(&self) -> Result<(), String> {
        if !bounded(&self.entity, 64) || !bounded(&self.concept, 256) || !bounded(&self.unit, 64) {
            Err("invalid bounded series identity/units".into())
        } else {
            Ok(())
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct Period {
    pub start: Option<String>,
    pub end: String,
}
impl Period {
    fn validate(&self) -> Result<(), String> {
        let end = parse_date(&self.end)?;
        if self
            .start
            .as_ref()
            .is_some_and(|s| parse_date(s).map_or(true, |start| start > end))
        {
            return Err("invalid statement/economic period".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "basis", rename_all = "snake_case", deny_unknown_fields)]
pub enum Availability {
    CaptureOnly,
    AttestedArchiveDay {
        published_date: String,
        review_reference: String,
        reviewed_by: String,
        evidence_hash: String,
        no_later_reissue_identified: bool,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub key: SeriesKey,
    pub period: Period,
    pub edition_date: String,
    pub accession: Option<String>,
    pub form: Option<String>,
    pub capture_id: String,
    pub source_locator: String,
    pub available_at: i64,
    pub availability: Availability,
    pub value: Option<ExactDecimal>,
}
impl Observation {
    pub fn id(&self) -> Result<String, String> {
        identity("research-series-observation/1", self)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeriesDataset {
    pub schema: String,
    pub captures: Vec<SeriesCapture>,
    pub observations: Vec<Observation>,
    pub trust: String,
    pub original_publication_proven: bool,
    pub qualified: bool,
    pub live_eligible: bool,
}
impl SeriesDataset {
    pub fn validate(&self, now: i64) -> Result<(), String> {
        if self.schema != "research-series-dataset/1"
            || self.trust != "untrusted_source_data_quarantined"
            || self.original_publication_proven
            || self.qualified
            || self.live_eligible
            || self.captures.is_empty()
            || self.captures.len() > 32
            || self.observations.is_empty()
            || self.observations.len() > MAX_OBSERVATIONS
            || canonical(self)?.len() > MAX_DATASET_BYTES
        {
            return Err("invalid bounded exploratory series dataset".into());
        }
        let mut captures = BTreeMap::new();
        let mut prior = None;
        for capture in &self.captures {
            capture.validate(now)?;
            let id = capture.id()?;
            if prior.as_ref().is_some_and(|p| p >= &id)
                || captures.insert(id.clone(), capture).is_some()
            {
                return Err("capture identities must be unique and sorted".into());
            }
            prior = Some(id);
        }
        let mut ids = BTreeSet::new();
        for row in &self.observations {
            row.key.validate()?;
            row.period.validate()?;
            let capture = captures
                .get(&row.capture_id)
                .ok_or("observation capture missing")?;
            let edition = parse_date(&row.edition_date)?;
            if row.key.provider != capture.provider
                || edition > capture.captured_at
                || parse_date(&row.period.end)? > edition
                || row.available_at < 0
                || row.available_at > capture.captured_at
                || !bounded(&row.source_locator, 1024)
                || row.accession.as_ref().is_some_and(|s| !bounded(s, 64))
                || row.form.as_ref().is_some_and(|s| !bounded(s, 32))
                || !ids.insert(row.id()?)
            {
                return Err("invalid observation chronology/identity/provenance".into());
            }
            if let Some(value) = &row.value {
                value.validate()?;
            }
            match &row.availability {
                Availability::CaptureOnly if row.available_at == capture.captured_at => {}
                Availability::AttestedArchiveDay {
                    published_date,
                    review_reference,
                    reviewed_by,
                    evidence_hash,
                    no_later_reissue_identified,
                } if capture.provider == Provider::BlsArchive
                    && published_date == &row.edition_date
                    && *no_later_reissue_identified
                    && bounded(review_reference, 2048)
                    && bounded(reviewed_by, 256)
                    && valid_digest(evidence_hash)
                    && row.available_at
                        == edition
                            .checked_add(129600)
                            .ok_or("archive day availability overflow")? => {}
                _ => {
                    return Err(
                        "unproved availability backdating or invalid archival attestation".into(),
                    )
                }
            }
        }
        Ok(())
    }
    pub fn id(&self, now: i64) -> Result<String, String> {
        self.validate(now)?;
        identity("research-series-dataset/1", self)
    }
    pub fn merge(datasets: &[Self], now: i64) -> Result<Self, String> {
        if datasets.is_empty() || datasets.len() > 32 {
            return Err("merge needs 1..32 datasets".into());
        }
        let mut captures = BTreeMap::new();
        let mut observations = BTreeMap::new();
        for dataset in datasets {
            dataset.validate(now)?;
            for capture in &dataset.captures {
                captures.insert(capture.id()?, capture.clone());
                if captures.len() > 32 {
                    return Err("merged capture bound exceeded".into());
                }
            }
            for row in &dataset.observations {
                observations.insert(row.id()?, row.clone());
                if observations.len() > MAX_OBSERVATIONS {
                    return Err("merged observation bound exceeded".into());
                }
            }
        }
        let result = Self {
            schema: "research-series-dataset/1".into(),
            captures: captures.into_values().collect(),
            observations: observations.into_values().collect(),
            trust: "untrusted_source_data_quarantined".into(),
            original_publication_proven: false,
            qualified: false,
            live_eligible: false,
        };
        result.validate(now)?;
        Ok(result)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsOfRequest {
    pub schema: String,
    pub dataset_id: String,
    pub decision_at: i64,
    pub maximum_knowledge_age_seconds: i64,
    pub maximum_period_age_days: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ValueState {
    Value,
    Missing,
    Ambiguous,
    StaleKnowledge,
    StalePeriod,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AsOfValue {
    pub key: SeriesKey,
    pub period: Period,
    pub edition_date: String,
    pub available_at: i64,
    pub observation_ids: Vec<String>,
    pub source_hashes: Vec<String>,
    pub state: ValueState,
    pub value: Option<ExactDecimal>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsOfSnapshot {
    pub schema: String,
    pub request_id: String,
    pub dataset_id: String,
    pub decision_at: i64,
    pub values: Vec<AsOfValue>,
    pub quarantined_source_text_excluded: bool,
    pub ai_use_permitted: bool,
    pub original_publication_proven: bool,
    pub qualified: bool,
    pub live_eligible: bool,
}
pub fn as_of(
    dataset: &SeriesDataset,
    request: &AsOfRequest,
    now: i64,
) -> Result<AsOfSnapshot, String> {
    if request.schema != "research-series-as-of-request/1"
        || request.dataset_id != dataset.id(now)?
        || request.decision_at < 0
        || request.decision_at > now
        || !(1..=315360000).contains(&request.maximum_knowledge_age_seconds)
        || !(1..=36500).contains(&request.maximum_period_age_days)
    {
        return Err("invalid series as-of request/bounds".into());
    }
    let captures = dataset
        .captures
        .iter()
        .map(|c| Ok((c.id()?, c)))
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    let mut groups = BTreeMap::<(&SeriesKey, &Period), Vec<&Observation>>::new();
    for row in &dataset.observations {
        if row.available_at < request.decision_at {
            groups.entry((&row.key, &row.period)).or_default().push(row);
        }
    }
    let mut values = vec![];
    for ((key, period), rows) in groups {
        // Filing/release edition is primary: importing an older filing later
        // cannot erase an already-known newer edition. Within an edition the
        // latest capture may expose a correction, without backdating it.
        let rank = rows
            .iter()
            .map(|r| (&r.edition_date, r.available_at))
            .max()
            .ok_or("empty as-of group")?;
        let selected = rows
            .into_iter()
            .filter(|r| (&r.edition_date, r.available_at) == rank)
            .collect::<Vec<_>>();
        let first = selected[0];
        let mut state = if selected.iter().any(|r| r.value != first.value) {
            ValueState::Ambiguous
        } else if first.value.is_none() {
            ValueState::Missing
        } else {
            ValueState::Value
        };
        if request.decision_at - first.available_at > request.maximum_knowledge_age_seconds {
            state = ValueState::StaleKnowledge;
        }
        let period_end = parse_date(&period.end)?
            .checked_add(86400)
            .ok_or("period-end overflow")?;
        if request.decision_at.saturating_sub(period_end) > request.maximum_period_age_days * 86400
        {
            state = ValueState::StalePeriod;
        }
        let mut ids = selected
            .iter()
            .map(|r| r.id())
            .collect::<Result<Vec<_>, _>>()?;
        ids.sort();
        let source_hashes = selected
            .iter()
            .map(|r| captures[&r.capture_id].raw_hash.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        values.push(AsOfValue {
            key: key.clone(),
            period: period.clone(),
            edition_date: first.edition_date.clone(),
            available_at: first.available_at,
            observation_ids: ids,
            source_hashes,
            value: if state == ValueState::Value {
                first.value.clone()
            } else {
                None
            },
            state,
        });
    }
    Ok(AsOfSnapshot {
        schema: "research-series-as-of/1".into(),
        request_id: identity("research-series-as-of-request/1", request)?,
        dataset_id: request.dataset_id.clone(),
        decision_at: request.decision_at,
        values,
        quarantined_source_text_excluded: true,
        ai_use_permitted: false,
        original_publication_proven: false,
        qualified: false,
        live_eligible: false,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub key: SeriesKey,
    pub period: Period,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Feature {
    Level { left: Selection },
    Difference { left: Selection, right: Selection },
    Ratio { left: Selection, right: Selection },
    PercentChange { left: Selection, right: Selection },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureRequest {
    pub schema: String,
    pub as_of: AsOfRequest,
    pub feature: Feature,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureSnapshot {
    pub schema: String,
    pub request_id: String,
    pub dataset_id: String,
    pub state: String,
    pub value: Option<ExactDecimal>,
    pub units: String,
    pub observation_ids: Vec<String>,
    pub source_hashes: Vec<String>,
    pub rounding: String,
    pub ai_use_permitted: bool,
    pub qualified: bool,
    pub live_eligible: bool,
}
pub fn feature(
    dataset: &SeriesDataset,
    request: &FeatureRequest,
    now: i64,
) -> Result<FeatureSnapshot, String> {
    if request.schema != "research-series-feature-request/1" {
        return Err("invalid series feature schema".into());
    }
    let snapshot = as_of(dataset, &request.as_of, now)?;
    let (left, right) = match &request.feature {
        Feature::Level { left } => (left, None),
        Feature::Difference { left, right }
        | Feature::Ratio { left, right }
        | Feature::PercentChange { left, right } => (left, Some(right)),
    };
    left.key.validate()?;
    left.period.validate()?;
    if let Some(right) = right {
        right.key.validate()?;
        right.period.validate()?;
        if right.key.unit != left.key.unit {
            return Err("feature units differ".into());
        }
        match request.feature {
            Feature::Ratio { .. } if right.period != left.period => {
                return Err("ratio needs identical statement periods".into())
            }
            Feature::Difference { .. } | Feature::PercentChange { .. }
                if right.key != left.key
                    || right.period.end >= left.period.end
                    || right.period.start.is_some() != left.period.start.is_some() =>
            {
                return Err(
                    "change needs same series/period class and a strictly earlier baseline".into(),
                )
            }
            _ => {}
        }
    }
    let selections = std::iter::once(left).chain(right).collect::<Vec<_>>();
    let selected = selections
        .iter()
        .map(|selection| {
            snapshot
                .values
                .iter()
                .find(|v| v.key == selection.key && v.period == selection.period)
        })
        .collect::<Vec<_>>();
    let mut state = "value".to_string();
    if selected.iter().any(|v| v.is_none()) {
        state = "unavailable".into();
    } else if selected
        .iter()
        .any(|v| v.is_some_and(|v| v.state != ValueState::Value))
    {
        state = "blocked_input".into();
    }
    let mut value = None;
    if state == "value" {
        let a = selected[0]
            .and_then(|r| r.value.as_ref())
            .ok_or("missing feature operand")?;
        let result = match &request.feature {
            Feature::Level { .. } => Ok(a.clone()),
            Feature::Difference { .. } => a.subtract(
                selected[1]
                    .and_then(|r| r.value.as_ref())
                    .ok_or("missing baseline")?,
            ),
            Feature::Ratio { .. } => a.ratio(
                selected[1]
                    .and_then(|r| r.value.as_ref())
                    .ok_or("missing ratio denominator")?,
            ),
            Feature::PercentChange { .. } => {
                let b = selected[1]
                    .and_then(|r| r.value.as_ref())
                    .ok_or("missing baseline")?;
                a.subtract(b).and_then(|v| v.ratio(b))
            }
        };
        match result {
            Ok(v) => value = Some(v),
            Err(_) => state = "undefined_or_overflow".into(),
        }
    }
    let ids = selected
        .iter()
        .flatten()
        .flat_map(|v| v.observation_ids.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let hashes = selected
        .iter()
        .flatten()
        .flat_map(|v| v.source_hashes.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(FeatureSnapshot {
        schema: "research-series-feature/1".into(),
        request_id: identity("research-series-feature-request/1", request)?,
        dataset_id: request.as_of.dataset_id.clone(),
        state,
        value,
        units: if matches!(
            request.feature,
            Feature::Ratio { .. } | Feature::PercentChange { .. }
        ) {
            "ratio".into()
        } else {
            left.key.unit.clone()
        },
        observation_ids: ids,
        source_hashes: hashes,
        rounding: "exact_level_difference; ratio_truncated_toward_zero_at_12_decimal_places".into(),
        ai_use_permitted: false,
        qualified: false,
        live_eligible: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_decimal_lexical_precision_and_checked_ratios() {
        for (input, output) in [
            (
                "123456789012345678.123456789",
                "123456789012345678.123456789",
            ),
            ("1.2300e2", "123"),
            ("-0.0", "0"),
            ("5e-7", "0.0000005"),
        ] {
            assert_eq!(ExactDecimal::parse(input).unwrap().text(), output);
        }
        for input in [
            "NaN",
            "inf",
            "01",
            "+1",
            "1.",
            "1e100",
            "0.0000000000000000001",
        ] {
            assert!(ExactDecimal::parse(input).is_err(), "{input}");
        }
        assert_eq!(
            ExactDecimal::parse("-1")
                .unwrap()
                .ratio(&ExactDecimal::parse("3").unwrap())
                .unwrap()
                .text(),
            "-0.333333333333"
        );
        assert_eq!(
            ExactDecimal::parse("10000000000000000000000000000000000000")
                .unwrap()
                .ratio(&ExactDecimal::parse("10000000000000000000000000000000000000").unwrap())
                .unwrap()
                .text(),
            "1"
        );
        assert!(ExactDecimal::parse("1")
            .unwrap()
            .ratio(&ExactDecimal::parse("0").unwrap())
            .is_err());
    }
    fn fixture() -> SeriesDataset {
        let capture = SeriesCapture {
            provider: Provider::SecCompanyfacts,
            raw_hash: "a".repeat(64),
            captured_at: 1700000200,
            source_reference: "owned synthetic".into(),
            origin: "operator_declared_local_import".into(),
            rights: SourceRights {
                schema: "external-source-rights/1".into(),
                reference: "synthetic".into(),
                asserted_by: "test".into(),
                expires_at: 1800000000,
                storage: true,
                research: true,
                ai_use: false,
                redistribution: false,
            },
        };
        let row = Observation {
            key: SeriesKey {
                provider: Provider::SecCompanyfacts,
                entity: "0000000001".into(),
                concept: "us-gaap:Assets".into(),
                unit: "USD".into(),
            },
            period: Period {
                start: None,
                end: "2023-10-31".into(),
            },
            edition_date: "2023-11-01".into(),
            accession: Some("0000000001-23-000001".into()),
            form: Some("10-K".into()),
            capture_id: capture.id().unwrap(),
            source_locator: "/synthetic/0".into(),
            available_at: capture.captured_at,
            availability: Availability::CaptureOnly,
            value: Some(ExactDecimal::parse("12.123456789012").unwrap()),
        };
        SeriesDataset {
            schema: "research-series-dataset/1".into(),
            captures: vec![capture],
            observations: vec![row],
            trust: "untrusted_source_data_quarantined".into(),
            original_publication_proven: false,
            qualified: false,
            live_eligible: false,
        }
    }
    fn request(dataset: &SeriesDataset, at: i64) -> AsOfRequest {
        AsOfRequest {
            schema: "research-series-as-of-request/1".into(),
            dataset_id: dataset.id(1700000400).unwrap(),
            decision_at: at,
            maximum_knowledge_age_seconds: 1000,
            maximum_period_age_days: 365,
        }
    }
    #[test]
    fn strict_capture_revisions_ambiguity_missing_and_current_rights() {
        let first = fixture();
        let mut second = first.clone();
        second.captures[0].captured_at = 1700000300;
        second.captures[0].raw_hash = "b".repeat(64);
        second.observations[0].capture_id = second.captures[0].id().unwrap();
        second.observations[0].available_at = 1700000300;
        second.observations[0].value = Some(ExactDecimal::parse("14.5").unwrap());
        let merged = SeriesDataset::merge(&[first, second], 1700000400).unwrap();
        assert_eq!(
            as_of(&merged, &request(&merged, 1700000200), 1700000400)
                .unwrap()
                .values
                .len(),
            0
        );
        assert_eq!(
            as_of(&merged, &request(&merged, 1700000300), 1700000400)
                .unwrap()
                .values[0]
                .value
                .as_ref()
                .unwrap()
                .text(),
            "12.123456789012"
        );
        assert_eq!(
            as_of(&merged, &request(&merged, 1700000301), 1700000400)
                .unwrap()
                .values[0]
                .value
                .as_ref()
                .unwrap()
                .text(),
            "14.5"
        );
        let mut ambiguous = merged.clone();
        let mut conflict = ambiguous
            .observations
            .iter()
            .find(|r| r.available_at == 1700000300)
            .unwrap()
            .clone();
        conflict.source_locator = "/synthetic/conflict".into();
        conflict.value = Some(ExactDecimal::parse("99").unwrap());
        ambiguous.observations.push(conflict);
        assert_eq!(
            as_of(&ambiguous, &request(&ambiguous, 1700000301), 1700000400)
                .unwrap()
                .values[0]
                .state,
            ValueState::Ambiguous
        );
        let mut missing = merged.clone();
        for row in &mut missing.observations {
            if row.available_at == 1700000300 {
                row.value = None;
            }
        }
        assert_eq!(
            as_of(&missing, &request(&missing, 1700000301), 1700000400)
                .unwrap()
                .values[0]
                .state,
            ValueState::Missing
        );
        let mut forbidden = merged.clone();
        forbidden.captures[0].rights.ai_use = true;
        assert!(forbidden.validate(1700000400).is_err());
        assert!(merged.validate(1800000000).is_err());
        let mut age = request(&merged, 1700000301);
        age.maximum_knowledge_age_seconds = 1;
        assert_eq!(
            as_of(&merged, &age, 1700000400).unwrap().values[0].state,
            ValueState::Value
        );
        age.maximum_period_age_days = 1;
        assert_eq!(
            as_of(&merged, &age, 1700000400).unwrap().values[0].state,
            ValueState::StalePeriod
        );
    }
    #[test]
    fn exact_feature_arithmetic_and_period_units_are_explicit() {
        let mut dataset = fixture();
        let mut prior = dataset.observations[0].clone();
        prior.period.end = "2023-09-30".into();
        prior.source_locator = "/synthetic/prior".into();
        prior.value = Some(ExactDecimal::parse("10").unwrap());
        dataset.observations.push(prior.clone());
        dataset.observations[0].value = Some(ExactDecimal::parse("12").unwrap());
        let left = Selection {
            key: dataset.observations[0].key.clone(),
            period: dataset.observations[0].period.clone(),
        };
        let right = Selection {
            key: prior.key,
            period: prior.period,
        };
        let mut r = FeatureRequest {
            schema: "research-series-feature-request/1".into(),
            as_of: request(&dataset, 1700000300),
            feature: Feature::PercentChange {
                left: left.clone(),
                right: right.clone(),
            },
        };
        assert_eq!(
            feature(&dataset, &r, 1700000400)
                .unwrap()
                .value
                .unwrap()
                .text(),
            "0.2"
        );
        r.feature = Feature::Difference {
            left: left.clone(),
            right: right.clone(),
        };
        assert_eq!(
            feature(&dataset, &r, 1700000400)
                .unwrap()
                .value
                .unwrap()
                .text(),
            "2"
        );
        r.feature = Feature::Ratio { left, right };
        assert!(feature(&dataset, &r, 1700000400).is_err());
    }
    #[test]
    fn archive_day_requires_explicit_no_known_later_reissue_and_delays_whole_day() {
        let mut dataset = fixture();
        dataset.captures[0].provider = Provider::BlsArchive;
        let row = &mut dataset.observations[0];
        row.key.provider = Provider::BlsArchive;
        row.capture_id = dataset.captures[0].id().unwrap();
        row.accession = None;
        row.form = None;
        row.available_at = parse_date(&row.edition_date).unwrap() + 129600;
        row.availability = Availability::AttestedArchiveDay {
            published_date: row.edition_date.clone(),
            review_reference: "synthetic review".into(),
            reviewed_by: "test".into(),
            evidence_hash: "c".repeat(64),
            no_later_reissue_identified: false,
        };
        assert!(dataset.validate(1700000400).is_err());
        if let Availability::AttestedArchiveDay {
            no_later_reissue_identified,
            ..
        } = &mut dataset.observations[0].availability
        {
            *no_later_reissue_identified = true;
        }
        dataset.validate(1700000400).unwrap();
        let available = dataset.observations[0].available_at;
        assert!(as_of(&dataset, &request(&dataset, available), 1700000400)
            .unwrap()
            .values
            .is_empty());
        assert_eq!(
            as_of(&dataset, &request(&dataset, available + 1), 1700000400)
                .unwrap()
                .values
                .len(),
            1
        );
        assert!(!dataset.original_publication_proven);
    }
}
