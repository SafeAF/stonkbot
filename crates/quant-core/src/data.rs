use crate::{
    identity::{valid_digest, valid_symbol},
    ledger::parse_micros,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    Daily,
    Hourly,
    FiveMinute,
}
impl Frequency {
    pub fn seconds(self) -> i64 {
        match self {
            Self::Daily => 86400,
            Self::Hourly => 3600,
            Self::FiveMinute => 300,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Bar {
    pub symbol: String,
    pub session: String,
    pub start: i64,
    pub end: i64,
    pub available_at: i64,
    pub open: String,
    pub high: String,
    pub low: String,
    pub close: String,
    pub volume: u64,
}
impl Bar {
    pub fn prices(&self) -> Result<[i128; 4], String> {
        Ok([
            parse_micros(&self.open)?,
            parse_micros(&self.high)?,
            parse_micros(&self.low)?,
            parse_micros(&self.close)?,
        ])
    }
    pub fn validate(&self, frequency: Frequency) -> Result<(), String> {
        if !valid_symbol(&self.symbol) {
            return Err("invalid instrument symbol".into());
        }
        if self.session.len() != 10 || parse_date(&self.session).is_err() {
            return Err("session must be YYYY-MM-DD".into());
        }
        if self.start < 0 || self.end <= self.start || self.available_at < self.end {
            return Err("bar violates event/availability chronology".into());
        }
        if self.end - self.start > frequency.seconds() {
            return Err("bar exceeds frequency duration".into());
        }
        let [o, h, l, c] = self.prices()?;
        if l <= 0 || h < l || o < l || o > h || c < l || c > h {
            return Err("invalid OHLC relationship".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LicenseDeclaration {
    pub source: String,
    pub reference: String,
    pub permitted_use: String,
    pub storage_permitted: bool,
    pub research_permitted: bool,
    pub ai_use_permitted: bool,
    pub redistribution_permitted: bool,
    pub expires_at: Option<i64>,
}
impl LicenseDeclaration {
    pub fn validate(&self, now: i64) -> Result<(), String> {
        if self.source.is_empty()
            || self.source.len() > 256
            || self.reference.is_empty()
            || self.reference.len() > 2048
            || self.permitted_use.is_empty()
            || self.permitted_use.len() > 2048
        {
            return Err("incomplete license declaration".into());
        }
        if !self.storage_permitted || !self.research_permitted {
            return Err("source lacks declared storage/research permission".into());
        }
        if self.expires_at.is_some_and(|t| t <= now) {
            return Err("source declaration expired".into());
        }
        Ok(())
    }
}
fn is_unknown(value: &str) -> bool {
    value == "unknown"
}
fn unknown() -> String {
    "unknown".into()
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatasetInput {
    pub schema: String,
    pub frequency: Frequency,
    pub availability_basis: String,
    pub calendar_reference: String,
    #[serde(default = "unknown", skip_serializing_if = "is_unknown")]
    pub corporate_action_basis: String,
    #[serde(default = "unknown", skip_serializing_if = "is_unknown")]
    pub price_adjustment: String,
    pub license: LicenseDeclaration,
    pub bars: Vec<Bar>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatasetManifest {
    pub schema: String,
    pub raw_hash: String,
    pub normalized_hash: String,
    pub parquet_hash: String,
    pub frequency: Frequency,
    pub availability_basis: String,
    pub calendar_reference: String,
    #[serde(default = "unknown", skip_serializing_if = "is_unknown")]
    pub corporate_action_basis: String,
    #[serde(default = "unknown", skip_serializing_if = "is_unknown")]
    pub price_adjustment: String,
    pub license: LicenseDeclaration,
    pub rows: usize,
    pub symbols: Vec<String>,
    pub earliest: i64,
    pub latest: i64,
    pub quality: QualityReport,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct QualityReport {
    pub duplicate_count: usize,
    pub sessions_per_symbol: BTreeMap<String, usize>,
    pub warnings: Vec<String>,
}
impl DatasetInput {
    pub fn normalize(&mut self, now: i64) -> Result<QualityReport, String> {
        if self.schema != "dataset-input/1" || self.bars.is_empty() || self.bars.len() > 2_000_000 {
            return Err("unsupported schema or row count (1..2,000,000)".into());
        }
        self.license.validate(now)?;
        if ![
            "synthetic_no_actions",
            "operator_asserted_action_free",
            "actions_present",
            "unknown",
        ]
        .contains(&self.corporate_action_basis.as_str())
            || ![
                "unadjusted",
                "split_adjusted",
                "total_return_adjusted",
                "unknown",
            ]
            .contains(&self.price_adjustment.as_str())
        {
            return Err("unknown corporate-action/price-adjustment declaration".into());
        }

        if ![
            "synthetic_fixture",
            "provider_corrected_history",
            "observed_delivery",
            "historical_publication_evidence",
        ]
        .contains(&self.availability_basis.as_str())
        {
            return Err("unknown availability basis".into());
        }
        if self.calendar_reference.is_empty() || self.calendar_reference.len() > 1024 {
            return Err("calendar reference required".into());
        }
        let mut report = QualityReport::default();
        self.bars
            .sort_by(|a, b| (&a.symbol, a.start, a.end).cmp(&(&b.symbol, b.start, b.end)));
        let mut unique = Vec::with_capacity(self.bars.len());
        let mut seen = BTreeSet::new();
        for bar in &self.bars {
            bar.validate(self.frequency)?;
            let mut normalized = bar.clone();
            let prices = bar.prices()?;
            normalized.open = crate::ledger::format_micros(prices[0]);
            normalized.high = crate::ledger::format_micros(prices[1]);
            normalized.low = crate::ledger::format_micros(prices[2]);
            normalized.close = crate::ledger::format_micros(prices[3]);

            if let Some(prev) = unique.last() {
                let prev: &Bar = prev;
                if prev.symbol == bar.symbol && prev.start == bar.start {
                    if prev == &normalized {
                        report.duplicate_count += 1;
                        continue;
                    } else {
                        return Err("conflicting duplicate bar".into());
                    }
                }
                if prev.symbol == bar.symbol && prev.end > bar.start {
                    return Err("overlapping bars".into());
                }
            }
            if seen.insert((bar.symbol.clone(), bar.session.clone())) {
                *report
                    .sessions_per_symbol
                    .entry(bar.symbol.clone())
                    .or_default() += 1;
            }
            unique.push(normalized);
        }
        self.bars = unique;
        report.warnings.push("Calendar reference is operator-supplied; exchange-calendar completeness is not independently certified.".into());
        if self.availability_basis == "synthetic_fixture" {
            report
                .warnings
                .push("Synthetic fixture: no historical market or alpha evidence.".into());
        }
        if self.availability_basis == "provider_corrected_history" {
            report.warnings.push(
                "Corrected history does not establish original point-in-time vintages.".into(),
            );
        }
        Ok(report)
    }
}
impl DatasetManifest {
    pub fn validate(&self, now: i64) -> Result<(), String> {
        if self.schema != "dataset-manifest/1"
            || !valid_digest(&self.raw_hash)
            || !valid_digest(&self.normalized_hash)
            || !valid_digest(&self.parquet_hash)
            || self.rows == 0
            || self.rows > 2_000_000
            || self.symbols.is_empty()
            || self.symbols.iter().any(|s| !valid_symbol(s))
            || self.latest < self.earliest
        {
            return Err("invalid dataset manifest".into());
        }
        self.license.validate(now)
    }
}
/// Gregorian date -> UTC midnight seconds. Only explicit UTC timestamps are admitted.
pub fn parse_date(s: &str) -> Result<i64, String> {
    let b = s.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || b.iter()
            .enumerate()
            .any(|(i, c)| i != 4 && i != 7 && !c.is_ascii_digit())
    {
        return Err("invalid date".into());
    }
    let year: i64 = s[0..4].parse().map_err(|_| "year")?;
    let month: i64 = s[5..7].parse().map_err(|_| "month")?;
    let day: i64 = s[8..10].parse().map_err(|_| "day")?;
    if !(1970..=2200).contains(&year) || !(1..=12).contains(&month) {
        return Err("date out of range".into());
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day < 1 || day > days[(month - 1) as usize] {
        return Err("invalid day".into());
    }
    let y = year - i64::from(month <= 2);
    let era = y / 400;
    let yoe = y - era * 400;
    let m = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Ok((era * 146097 + doe - 719468) * 86400)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(parse_date("1970-01-01").unwrap(), 0);
        assert_eq!(parse_date("2024-02-29").unwrap(), 1709164800);
        assert!(parse_date("2023-02-29").is_err());
        assert!(parse_date("2024-13-01").is_err());
    }
    #[test]
    fn equivalent_decimal_duplicates_are_deduplicated() {
        let b = Bar {
            symbol: "SPY".into(),
            session: "2024-01-02".into(),
            start: 1,
            end: 2,
            available_at: 2,
            open: "10".into(),
            high: "10".into(),
            low: "10".into(),
            close: "10".into(),
            volume: 1,
        };
        let mut duplicate = b.clone();
        duplicate.open = "10.000000".into();
        let mut input = DatasetInput {
            schema: "dataset-input/1".into(),
            frequency: Frequency::Daily,
            availability_basis: "synthetic_fixture".into(),
            calendar_reference: "test".into(),
            corporate_action_basis: "synthetic_no_actions".into(),
            price_adjustment: "unadjusted".into(),
            license: LicenseDeclaration {
                source: "test".into(),
                reference: "test".into(),
                permitted_use: "tests".into(),
                storage_permitted: true,
                research_permitted: true,
                ai_use_permitted: true,
                redistribution_permitted: false,
                expires_at: None,
            },
            bars: vec![b, duplicate],
        };
        assert_eq!(input.normalize(0).unwrap().duplicate_count, 1);
        assert_eq!(input.bars.len(), 1);
    }
    #[test]
    fn lookahead_bar_rejected() {
        let b = Bar {
            symbol: "SPY".into(),
            session: "2024-01-02".into(),
            start: 1,
            end: 2,
            available_at: 1,
            open: "10".into(),
            high: "11".into(),
            low: "9".into(),
            close: "10".into(),
            volume: 10,
        };
        assert!(b.validate(Frequency::Daily).is_err());
    }
}
