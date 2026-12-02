//! Receive-time minute observations. These records grant no execution authority.
use crate::identity::{identity, valid_digest, valid_symbol};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MINUTE_NS: i64 = 60_000_000_000;
pub const MAX_SNAPSHOT_OBSERVATIONS: usize = 100_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MinuteKind {
    Original,
    Revision,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MinuteObservation {
    pub schema: String,
    pub symbol: String,
    /// Start of the provider's UTC minute interval, not publication time.
    pub event_at_ns: i64,
    /// Actual complete-message receipt time; never replaced by event time.
    pub captured_at_ns: i64,
    #[serde(with = "crate::ledger::wire")]
    pub open_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub high_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub low_micros: i128,
    #[serde(with = "crate::ledger::wire")]
    pub close_micros: i128,
    pub volume: u64,
    pub kind: MinuteKind,
    pub raw_hash: String,
}

impl MinuteObservation {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "minute-observation/1"
            || !valid_symbol(&self.symbol)
            || !valid_digest(&self.raw_hash)
            || self.event_at_ns < 0
            || self.event_at_ns % MINUTE_NS != 0
            || self
                .event_at_ns
                .checked_add(MINUTE_NS)
                .is_none_or(|end| end >= self.captured_at_ns)
        {
            return Err("invalid minute identity or incomplete/future minute at capture".into());
        }
        if self.low_micros <= 0
            || self.high_micros < self.low_micros
            || !(self.low_micros..=self.high_micros).contains(&self.open_micros)
            || !(self.low_micros..=self.high_micros).contains(&self.close_micros)
        {
            return Err("minute observation violates positive exact OHLC bounds".into());
        }
        Ok(())
    }

    pub fn id(&self) -> Result<String, String> {
        self.validate()?;
        identity("minute-observation/1", self)
    }
}

/// Latest observed version per symbol/minute strictly before the decision.
/// Input order never supplies temporal authority; equal-time conflicts fail.
/// Returned records keep the original receipt timestamp, kind and raw identity.
pub fn snapshot_as_of(
    observations: &[MinuteObservation],
    decision_at_ns: i64,
) -> Result<Vec<MinuteObservation>, String> {
    if decision_at_ns < 0 || observations.len() > MAX_SNAPSHOT_OBSERVATIONS {
        return Err("invalid bounded minute snapshot decision/input count".into());
    }
    let mut latest: BTreeMap<(&str, i64), &MinuteObservation> = BTreeMap::new();
    let mut seen: BTreeMap<(&str, i64, i64), &MinuteObservation> = BTreeMap::new();
    for observation in observations {
        observation.validate()?;
        if observation.captured_at_ns >= decision_at_ns {
            continue;
        }
        let timestamp_key = (
            observation.symbol.as_str(),
            observation.event_at_ns,
            observation.captured_at_ns,
        );
        if seen
            .insert(timestamp_key, observation)
            .is_some_and(|old| old != observation)
        {
            return Err("conflicting minute observations share one capture timestamp".into());
        }
        let key = (observation.symbol.as_str(), observation.event_at_ns);
        if let Some(old) = latest.get(&key) {
            if old.captured_at_ns >= observation.captured_at_ns {
                continue;
            }
        }
        latest.insert(key, observation);
    }
    Ok(latest.into_values().cloned().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn observation() -> MinuteObservation {
        MinuteObservation {
            schema: "minute-observation/1".into(),
            symbol: "AAA".into(),
            event_at_ns: MINUTE_NS,
            captured_at_ns: 2 * MINUTE_NS + 1,
            open_micros: 10_000_000,
            high_micros: 12_000_000,
            low_micros: 9_000_000,
            close_micros: 11_000_000,
            volume: 7,
            kind: MinuteKind::Original,
            raw_hash: "a".repeat(64),
        }
    }
    #[test]
    fn late_revisions_never_change_original_availability_or_boundary() {
        let original = observation();
        let mut revision = original.clone();
        revision.kind = MinuteKind::Revision;
        revision.captured_at_ns += MINUTE_NS;
        revision.close_micros = 12_000_000;
        revision.raw_hash = "b".repeat(64);
        let all = vec![revision.clone(), original.clone(), original.clone()];
        assert!(snapshot_as_of(&all, original.captured_at_ns)
            .unwrap()
            .is_empty());
        assert_eq!(
            snapshot_as_of(&all, revision.captured_at_ns).unwrap(),
            vec![original.clone()]
        );
        assert_eq!(
            snapshot_as_of(&all, revision.captured_at_ns + 1).unwrap(),
            vec![revision.clone()]
        );
        assert_eq!(original.captured_at_ns, 2 * MINUTE_NS + 1);
        assert_ne!(original.id().unwrap(), revision.id().unwrap());
        let wire = serde_json::to_value(&original).unwrap();
        assert_eq!(wire["open_micros"], "10000000");
        assert_eq!(
            serde_json::from_value::<MinuteObservation>(wire).unwrap(),
            original
        );
    }
    #[test]
    fn incomplete_future_unaligned_and_overflowing_minutes_are_denied() {
        let mut o = observation();
        o.captured_at_ns = 2 * MINUTE_NS;
        assert!(o.validate().is_err());
        o.captured_at_ns -= 1;
        assert!(o.validate().is_err());
        o = observation();
        o.event_at_ns += 1;
        assert!(o.validate().is_err());
        o.event_at_ns = i64::MAX - i64::MAX % MINUTE_NS;
        o.captured_at_ns = i64::MAX;
        assert!(o.validate().is_err());
        o = observation();
        o.low_micros = 0;
        assert!(o.validate().is_err());
        o = observation();
        o.high_micros = o.close_micros - 1;
        assert!(o.validate().is_err());
    }
    #[test]
    fn snapshots_ignore_valid_future_values_and_reject_visible_equal_time_conflicts() {
        let original = observation();
        let mut future = original.clone();
        future.captured_at_ns += MINUTE_NS;
        future.close_micros = i128::MAX;
        future.high_micros = i128::MAX;
        assert_eq!(
            snapshot_as_of(&[future.clone(), original.clone()], future.captured_at_ns).unwrap(),
            vec![original.clone()]
        );
        let mut conflict = original.clone();
        conflict.volume += 1;
        assert!(snapshot_as_of(
            &[original.clone(), conflict.clone()],
            original.captured_at_ns + 1
        )
        .is_err());
        assert!(snapshot_as_of(
            &[future.clone(), original.clone(), conflict.clone()],
            future.captured_at_ns + 1
        )
        .is_err());
        assert!(snapshot_as_of(
            &[original.clone(), conflict, future.clone()],
            future.captured_at_ns + 1
        )
        .is_err());
        assert!(snapshot_as_of(&[original], -1).is_err());
    }
}
