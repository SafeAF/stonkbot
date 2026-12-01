//! Explicit UTC session fixtures; timezone conversion is supplied by the calendar source.
use crate::data::{parse_date, Bar, Frequency, LicenseDeclaration};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub date: String,
    pub open: i64,
    pub close: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calendar {
    pub schema: String,
    pub name: String,
    pub timezone_reference: String,
    pub source_reference: String,
    pub license: LicenseDeclaration,
    pub sessions: Vec<Session>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Coverage {
    pub schema: String,
    pub observed_bars: usize,
    pub expected_bars: usize,
    pub missing_bars: usize,
    pub missing_examples: Vec<String>,
    pub qualified: bool,
    pub limitations: Vec<String>,
}
impl Calendar {
    pub fn validate(&self, now: i64) -> Result<(), String> {
        if self.schema != "session-calendar/1"
            || self.name.is_empty()
            || self.name.len() > 256
            || self.timezone_reference.is_empty()
            || self.timezone_reference.len() > 256
            || self.source_reference.is_empty()
            || self.source_reference.len() > 2048
            || self.sessions.is_empty()
            || self.sessions.len() > 100_000
        {
            return Err("invalid calendar schema/provenance/bounds".into());
        }
        self.license.validate(now)?;
        let mut dates = BTreeSet::new();
        for session in &self.sessions {
            parse_date(&session.date)?;
            if session.open < 0
                || session.close <= session.open
                || session.close - session.open > 86400
                || !dates.insert(&session.date)
            {
                return Err("invalid/duplicate calendar session".into());
            }
        }
        if self
            .sessions
            .windows(2)
            .any(|w| w[0].close > w[1].open || w[0].date >= w[1].date)
        {
            return Err("calendar sessions must be chronological and nonoverlapping".into());
        }
        Ok(())
    }
    pub fn coverage(
        &self,
        bars: &[Bar],
        frequency: Frequency,
        now: i64,
    ) -> Result<Coverage, String> {
        self.validate(now)?;
        if bars.is_empty() || bars.len() > 2_000_000 {
            return Err("calendar coverage input bound".into());
        }
        let sessions: BTreeMap<_, _> = self.sessions.iter().map(|s| (s.date.as_str(), s)).collect();
        let symbols: BTreeSet<_> = bars.iter().map(|b| b.symbol.as_str()).collect();
        let mut observed = BTreeSet::new();
        for bar in bars {
            bar.validate(frequency)?;
            let session = sessions
                .get(bar.session.as_str())
                .ok_or("bar has no declared session (holiday/outside calendar)")?;
            if bar.start < session.open || bar.end > session.close {
                return Err("bar extends outside declared session".into());
            }
            let duration = frequency.seconds();
            let expected_end = if frequency == Frequency::Daily {
                session.close
            } else {
                (bar.start + duration).min(session.close)
            };
            if (frequency == Frequency::Daily && bar.start != session.open)
                || (frequency != Frequency::Daily && (bar.start - session.open) % duration != 0)
                || bar.end != expected_end
            {
                return Err("bar does not match declared session grid".into());
            }
            if !observed.insert((bar.symbol.as_str(), bar.start)) {
                return Err("duplicate calendar bar".into());
            }
        }
        let mut expected = 0usize;
        let mut missing = 0usize;
        let mut examples = vec![];
        for symbol in symbols {
            for session in &self.sessions {
                let mut start = session.open;
                while start < session.close {
                    expected = expected
                        .checked_add(1)
                        .ok_or("calendar capacity overflow")?;
                    if expected > 2_000_000 {
                        return Err("calendar coverage exceeds two million expected bars".into());
                    }
                    if !observed.contains(&(symbol, start)) {
                        missing += 1;
                        if examples.len() < 100 {
                            examples.push(format!("{symbol}/{}@{start}", session.date));
                        }
                    }
                    if frequency == Frequency::Daily {
                        break;
                    }
                    start = start
                        .checked_add(frequency.seconds())
                        .ok_or("calendar time overflow")?;
                }
            }
        }
        Ok(Coverage{schema:"calendar-coverage/1".into(),observed_bars:bars.len(),expected_bars:expected,missing_bars:missing,missing_examples:examples,qualified:false,limitations:vec!["Source calendar and instrument lifetime/halts require independent verification; a missing expected interval is not automatically a provider error.".into(),"UTC times are source-supplied. This check does not infer holidays, certify timezone rules, or model corporate actions.".into()]})
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationTimes {
    pub event_end: i64,
    pub published_at: Option<i64>,
    pub ingested_at: i64,
    pub strategy_available_at: i64,
    pub basis: String,
}
impl ObservationTimes {
    pub fn validate(&self) -> Result<(), String> {
        if self.event_end < 0
            || self.ingested_at < self.event_end
            || self.strategy_available_at < self.event_end
            || self.published_at.is_some_and(|p| p < self.event_end)
        {
            return Err("invalid observation chronology".into());
        }
        match self.basis.as_str() {
            "observed_delivery"
                if self.strategy_available_at >= self.ingested_at
                    && self
                        .published_at
                        .is_none_or(|p| self.strategy_available_at >= p) =>
            {
                Ok(())
            }
            "historical_publication_evidence"
                if self
                    .published_at
                    .is_some_and(|p| self.strategy_available_at >= p) =>
            {
                Ok(())
            }
            _ => Err("availability basis lacks required timestamp evidence".into()),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn calendar() -> Calendar {
        let t = parse_date("2024-03-08").unwrap();
        Calendar {
            schema: "session-calendar/1".into(),
            name: "DST/early-close test only".into(),
            timezone_reference: "America/New_York source-supplied UTC".into(),
            source_reference: "synthetic calendar fixture".into(),
            license: LicenseDeclaration {
                source: "synthetic".into(),
                reference: "test".into(),
                permitted_use: "test".into(),
                storage_permitted: true,
                research_permitted: true,
                ai_use_permitted: true,
                redistribution_permitted: true,
                expires_at: None,
            },
            sessions: vec![
                Session {
                    date: "2024-03-08".into(),
                    open: t + 14 * 3600 + 1800,
                    close: t + 21 * 3600,
                },
                Session {
                    date: "2024-03-11".into(),
                    open: t + 3 * 86400 + 13 * 3600 + 1800,
                    close: t + 3 * 86400 + 17 * 3600,
                },
            ],
        }
    }
    #[test]
    fn explicit_dst_weekend_and_early_close_grid() {
        let c = calendar();
        let mut bars = vec![];
        for s in &c.sessions {
            let mut start = s.open;
            while start < s.close {
                bars.push(Bar {
                    symbol: "SPY".into(),
                    session: s.date.clone(),
                    start,
                    end: (start + 3600).min(s.close),
                    available_at: (start + 3600).min(s.close),
                    open: "1".into(),
                    high: "1".into(),
                    low: "1".into(),
                    close: "1".into(),
                    volume: 1,
                });
                start += 3600;
            }
        }
        let good = c.coverage(&bars, Frequency::Hourly, 0).unwrap();
        assert_eq!(good.expected_bars, 11);
        assert_eq!(good.missing_bars, 0);
        bars.remove(0);
        assert_eq!(
            c.coverage(&bars, Frequency::Hourly, 0)
                .unwrap()
                .missing_bars,
            1
        );
        bars[0].session = "2024-03-09".into();
        assert!(c.coverage(&bars, Frequency::Hourly, 0).is_err());
    }
    #[test]
    fn ingestion_and_historical_publication_have_distinct_authority() {
        let mut t = ObservationTimes {
            event_end: 10,
            published_at: Some(12),
            ingested_at: 100,
            strategy_available_at: 12,
            basis: "historical_publication_evidence".into(),
        };
        assert!(t.validate().is_ok());
        t.basis = "observed_delivery".into();
        assert!(t.validate().is_err());
        t.strategy_available_at = 100;
        assert!(t.validate().is_ok());
    }
}
