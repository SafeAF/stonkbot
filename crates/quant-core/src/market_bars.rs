//! Causal regular-session five-minute versions from captured minute evidence.
//! Missing intervals and invalid later versions never become imputed bars.
use crate::{
    calendar::Calendar,
    data::{Bar, Frequency},
    identity::{identity, valid_digest, valid_symbol},
    ledger::format_micros,
    market_stream::{MinuteObservation, MAX_SNAPSHOT_OBSERVATIONS},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const SECOND_NS: i64 = 1_000_000_000;
const BUCKET_SECONDS: i64 = 300;
type Key = (String, i64);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiveMinuteRequest {
    pub schema: String,
    pub symbols: Vec<String>,
    pub calendar: Calendar,
}
impl FiveMinuteRequest {
    pub fn id(&self) -> Result<String, String> {
        identity("observed-five-minute-request/1", self)
    }
    fn validate_structure(&self) -> Result<(), String> {
        if self.schema != "observed-five-minute-request/1"
            || self.symbols.is_empty()
            || self.symbols.len() > 16
            || self.symbols.iter().any(|s| !valid_symbol(s))
            || self.symbols.windows(2).any(|w| w[0] >= w[1])
            || self.calendar.sessions.len() > 32
        {
            return Err("invalid bounded observed five-minute request".into());
        }
        // Structural parsing uses the earliest supported epoch, not a fresh
        // permission assertion. Actual reduction separately checks current use.
        self.calendar.validate(0)?;
        for session in &self.calendar.sessions {
            if session.open % 60 != 0 || session.close.checked_mul(SECOND_NS).is_none() {
                return Err(
                    "session open must be UTC-minute aligned with bounded nanosecond times".into(),
                );
            }
        }
        Ok(())
    }
    pub fn validate(&self, now_seconds: i64) -> Result<(), String> {
        self.validate_structure()?;
        if now_seconds < 0 {
            return Err("negative reduction rights-check time".into());
        }
        self.calendar.license.validate(now_seconds)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GapReason {
    MissingConstituents,
    PartialSessionBucket,
    VolumeOverflow,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct IntervalGap {
    pub symbol: String,
    pub session: String,
    pub start: i64,
    pub end: i64,
    pub reason: GapReason,
    pub missing_minute_starts: Vec<i64>,
}
impl IntervalGap {
    fn validate(&self) -> Result<(), String> {
        if !valid_symbol(&self.symbol)
            || crate::data::parse_date(&self.session).is_err()
            || self.start < 0
            || self.start % 60 != 0
            || self.end <= self.start
            || self.end - self.start > BUCKET_SECONDS
            || self.end.checked_mul(SECOND_NS).is_none()
            || self.missing_minute_starts.len() > 5
            || self.missing_minute_starts.windows(2).any(|w| w[0] >= w[1])
            || self
                .missing_minute_starts
                .iter()
                .any(|t| *t < self.start || *t >= self.end || (*t - self.start) % 60 != 0)
            || (self.reason == GapReason::PartialSessionBucket)
                != (self.end - self.start < BUCKET_SECONDS)
            || (self.reason == GapReason::MissingConstituents
                && self.missing_minute_starts.is_empty())
            || (self.reason == GapReason::VolumeOverflow && !self.missing_minute_starts.is_empty())
        {
            return Err("invalid observed five-minute interval gap".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BarVersion {
    pub schema: String,
    pub request_id: String,
    pub bar: Bar,
    pub available_at_ns: i64,
    /// Exactly five identities in ascending constituent minute order.
    pub constituent_observation_ids: Vec<String>,
    pub previous_transition: Option<String>,
}
impl BarVersion {
    pub fn id(&self) -> Result<String, String> {
        self.validate()?;
        identity("observed-five-minute-bar-version/1", self)
    }
    pub fn validate(&self) -> Result<(), String> {
        self.bar.validate(Frequency::FiveMinute)?;
        if self.schema != "observed-five-minute-bar-version/1"
            || !valid_digest(&self.request_id)
            || self.bar.end - self.bar.start != BUCKET_SECONDS
            || self.bar.start % 60 != 0
            || self
                .bar
                .end
                .checked_mul(SECOND_NS)
                .is_none_or(|end| end >= self.available_at_ns)
            || self.available_at_ns < 0
            || self.bar.available_at != self.available_at_ns / SECOND_NS + 1
            || self.constituent_observation_ids.len() != 5
            || !valid_ids(&self.constituent_observation_ids)
            || self
                .previous_transition
                .as_ref()
                .is_some_and(|v| !valid_digest(v))
        {
            return Err("invalid complete five-minute version or conservative availability".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockedVersion {
    pub schema: String,
    pub request_id: String,
    pub interval: IntervalGap,
    pub available_at_ns: i64,
    pub constituent_observation_ids: Vec<String>,
    pub previous_transition: Option<String>,
}
impl BlockedVersion {
    pub fn id(&self) -> Result<String, String> {
        self.interval.validate()?;
        if self.schema != "observed-five-minute-blocked-version/1"
            || !valid_digest(&self.request_id)
            || self.available_at_ns < 0
            || self.constituent_observation_ids.len() > 5
            || !valid_ids(&self.constituent_observation_ids)
            || self
                .previous_transition
                .as_ref()
                .is_some_and(|v| !valid_digest(v))
            || (self.interval.reason == GapReason::MissingConstituents
                && self.constituent_observation_ids.len()
                    + self.interval.missing_minute_starts.len()
                    != 5)
            || (self.interval.reason == GapReason::VolumeOverflow
                && self.constituent_observation_ids.len() != 5)
        {
            return Err("invalid blocked five-minute version".into());
        }
        identity("observed-five-minute-blocked-version/1", self)
    }
}
fn valid_ids(ids: &[String]) -> bool {
    ids.iter().all(|id| valid_digest(id)) && ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "state",
    content = "version",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum BucketVersion {
    Complete(BarVersion),
    Blocked(BlockedVersion),
}
impl BucketVersion {
    pub fn id(&self) -> Result<String, String> {
        match self {
            Self::Complete(v) => v.id(),
            Self::Blocked(v) => v.id(),
        }
    }
    pub fn available_at_ns(&self) -> i64 {
        match self {
            Self::Complete(v) => v.available_at_ns,
            Self::Blocked(v) => v.available_at_ns,
        }
    }
    fn key(&self) -> Key {
        match self {
            Self::Complete(v) => (v.bar.symbol.clone(), v.bar.start),
            Self::Blocked(v) => (v.interval.symbol.clone(), v.interval.start),
        }
    }
    fn previous(&self) -> Option<&str> {
        match self {
            Self::Complete(v) => v.previous_transition.as_deref(),
            Self::Blocked(v) => v.previous_transition.as_deref(),
        }
    }
    fn request(&self) -> &str {
        match self {
            Self::Complete(v) => &v.request_id,
            Self::Blocked(v) => &v.request_id,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiveMinuteTimeline {
    pub schema: String,
    pub request_id: String,
    pub request: FiveMinuteRequest,
    pub versions: Vec<BucketVersion>,
    /// Final-state missing/blocked intervals, not an historical coverage claim.
    pub missing_intervals: Vec<IntervalGap>,
    pub out_of_session_observation_ids: Vec<String>,
    pub partial_bucket_observation_ids: Vec<String>,
    pub exact_duplicates_reused: usize,
    pub qualified: bool,
    pub live_eligible: bool,
    pub continuous_coverage_established: bool,
}
impl FiveMinuteTimeline {
    pub fn id(&self) -> Result<String, String> {
        identity("observed-five-minute-timeline/1", self)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiveMinuteSnapshot {
    pub schema: String,
    pub request_id: String,
    pub decision_at_ns: i64,
    pub versions: Vec<BarVersion>,
    pub missing_intervals: Vec<IntervalGap>,
    pub qualified: bool,
    pub live_eligible: bool,
    pub continuous_coverage_established: bool,
}
impl FiveMinuteSnapshot {
    pub fn id(&self) -> Result<String, String> {
        identity("observed-five-minute-snapshot/1", self)
    }
}

#[derive(Clone)]
struct Grid {
    symbol: String,
    session: String,
    start: i64,
    end: i64,
}
impl Grid {
    fn partial(&self) -> bool {
        self.end - self.start < BUCKET_SECONDS
    }
    fn starts(&self) -> Vec<i64> {
        (0..5)
            .map(|n| self.start + n * 60)
            .filter(|t| *t < self.end)
            .collect()
    }
    fn gap(&self, reason: GapReason, missing_minute_starts: Vec<i64>) -> IntervalGap {
        IntervalGap {
            symbol: self.symbol.clone(),
            session: self.session.clone(),
            start: self.start,
            end: self.end,
            reason,
            missing_minute_starts,
        }
    }
}
fn grids(request: &FiveMinuteRequest) -> Result<BTreeMap<Key, Grid>, String> {
    let mut result = BTreeMap::new();
    for symbol in &request.symbols {
        for session in &request.calendar.sessions {
            let mut start = session.open;
            while start < session.close {
                let end = start
                    .checked_add(BUCKET_SECONDS)
                    .ok_or("five-minute time overflow")?
                    .min(session.close);
                result.insert(
                    (symbol.clone(), start),
                    Grid {
                        symbol: symbol.clone(),
                        session: session.date.clone(),
                        start,
                        end,
                    },
                );
                start = end;
            }
        }
    }
    Ok(result)
}

/// Construct the full immutable transition timeline, grouping equal receive
/// times before reduction. Later numerical failure becomes a later blocker.
pub fn reduce(
    request: &FiveMinuteRequest,
    observations: &[MinuteObservation],
    now_seconds: i64,
) -> Result<FiveMinuteTimeline, String> {
    request.validate(now_seconds)?;
    if observations.len() > MAX_SNAPSHOT_OBSERVATIONS {
        return Err("minute reduction exceeds 100000 observations".into());
    }
    let request_id = request.id()?;
    let grid = grids(request)?;
    let mut unique = BTreeMap::new();
    let mut duplicate_count = 0;
    for observation in observations {
        observation.validate()?;
        if !request.symbols.contains(&observation.symbol) {
            return Err("minute observation outside requested symbol universe".into());
        }
        let key = (
            observation.symbol.as_str(),
            observation.event_at_ns,
            observation.captured_at_ns,
        );
        if let Some(old) = unique.insert(key, observation) {
            if old != observation {
                return Err("conflicting minute observations share one capture timestamp".into());
            }
            duplicate_count += 1;
        }
    }
    let mut ordered: Vec<_> = unique
        .into_values()
        .map(|o| Ok((o, o.id()?)))
        .collect::<Result<_, String>>()?;
    ordered.sort_by(|(a, _), (b, _)| {
        (a.captured_at_ns, &a.symbol, a.event_at_ns).cmp(&(
            b.captured_at_ns,
            &b.symbol,
            b.event_at_ns,
        ))
    });
    let mut current: BTreeMap<Key, (&MinuteObservation, String)> = BTreeMap::new();
    let mut previous: BTreeMap<Key, String> = BTreeMap::new();
    let mut final_state: BTreeMap<Key, BucketVersion> = BTreeMap::new();
    let mut versions = Vec::new();
    let mut outside = Vec::new();
    let mut partial = Vec::new();
    let mut offset = 0;
    while offset < ordered.len() {
        let capture = ordered[offset].0.captured_at_ns;
        let through =
            offset + ordered[offset..].partition_point(|(o, _)| o.captured_at_ns == capture);
        let mut touched = BTreeSet::new();
        for (observation, id) in &ordered[offset..through] {
            let second = observation.event_at_ns / SECOND_NS;
            let end = second.checked_add(60).ok_or("minute interval overflow")?;
            let Some(session) = request
                .calendar
                .sessions
                .iter()
                .find(|s| s.open <= second && end <= s.close)
            else {
                outside.push(id.clone());
                continue;
            };
            let bucket = session.open + (second - session.open) / BUCKET_SECONDS * BUCKET_SECONDS;
            let key = (observation.symbol.clone(), bucket);
            if grid[&key].partial() {
                partial.push(id.clone());
                continue;
            }
            current.insert(
                (observation.symbol.clone(), second),
                (*observation, id.clone()),
            );
            touched.insert(key);
        }
        for key in touched {
            let interval = &grid[&key];
            let starts = interval.starts();
            let mut selected = Vec::new();
            let mut ids = Vec::new();
            let mut missing = Vec::new();
            for start in starts {
                match current.get(&(interval.symbol.clone(), start)) {
                    Some((observation, id)) => {
                        selected.push(*observation);
                        ids.push(id.clone());
                    }
                    None => missing.push(start),
                }
            }
            let prior = previous.get(&key).cloned();
            let version = if !missing.is_empty() {
                BucketVersion::Blocked(BlockedVersion {
                    schema: "observed-five-minute-blocked-version/1".into(),
                    request_id: request_id.clone(),
                    interval: interval.gap(GapReason::MissingConstituents, missing),
                    available_at_ns: capture,
                    constituent_observation_ids: ids,
                    previous_transition: prior,
                })
            } else if let Some(volume) = selected
                .iter()
                .try_fold(0u64, |sum, o| sum.checked_add(o.volume))
            {
                let available_at_ns = selected
                    .iter()
                    .map(|o| o.captured_at_ns)
                    .max()
                    .ok_or("empty five-minute selection")?;
                let bar = Bar {
                    symbol: interval.symbol.clone(),
                    session: interval.session.clone(),
                    start: interval.start,
                    end: interval.end,
                    available_at: available_at_ns / SECOND_NS + 1,
                    open: format_micros(selected[0].open_micros),
                    high: format_micros(selected.iter().map(|o| o.high_micros).max().unwrap()),
                    low: format_micros(selected.iter().map(|o| o.low_micros).min().unwrap()),
                    close: format_micros(selected[4].close_micros),
                    volume,
                };
                BucketVersion::Complete(BarVersion {
                    schema: "observed-five-minute-bar-version/1".into(),
                    request_id: request_id.clone(),
                    bar,
                    available_at_ns,
                    constituent_observation_ids: ids,
                    previous_transition: prior,
                })
            } else {
                BucketVersion::Blocked(BlockedVersion {
                    schema: "observed-five-minute-blocked-version/1".into(),
                    request_id: request_id.clone(),
                    interval: interval.gap(GapReason::VolumeOverflow, vec![]),
                    available_at_ns: capture,
                    constituent_observation_ids: ids,
                    previous_transition: prior,
                })
            };
            previous.insert(key.clone(), version.id()?);
            final_state.insert(key, version.clone());
            versions.push(version);
        }
        offset = through;
    }
    let missing_intervals = gaps(&grid, &final_state, None)?;
    Ok(FiveMinuteTimeline {
        schema: "observed-five-minute-timeline/1".into(),
        request_id,
        request: request.clone(),
        versions,
        missing_intervals,
        out_of_session_observation_ids: outside,
        partial_bucket_observation_ids: partial,
        exact_duplicates_reused: duplicate_count,
        qualified: false,
        live_eligible: false,
        continuous_coverage_established: false,
    })
}
fn gaps(
    grid: &BTreeMap<Key, Grid>,
    state: &BTreeMap<Key, BucketVersion>,
    decision: Option<i64>,
) -> Result<Vec<IntervalGap>, String> {
    let mut missing = Vec::new();
    for (key, interval) in grid {
        if decision.is_some_and(|at| {
            interval
                .end
                .checked_mul(SECOND_NS)
                .is_none_or(|end| end > at)
        }) {
            continue;
        }
        match state.get(key) {
            Some(BucketVersion::Complete(_)) => {}
            Some(BucketVersion::Blocked(block)) => missing.push(block.interval.clone()),
            None => missing.push(interval.gap(
                if interval.partial() {
                    GapReason::PartialSessionBucket
                } else {
                    GapReason::MissingConstituents
                },
                if interval.partial() {
                    vec![]
                } else {
                    interval.starts()
                },
            )),
        }
    }
    Ok(missing)
}

/// Select complete versions strictly available before this exact decision.
/// A later blocker suppresses an obsolete complete bar after the blocker, while
/// decisions before that blocker keep their original immutable version.
pub fn snapshot_as_of(
    timeline: &FiveMinuteTimeline,
    decision_at_ns: i64,
) -> Result<FiveMinuteSnapshot, String> {
    timeline.request.validate_structure()?;
    if decision_at_ns < 0
        || timeline.schema != "observed-five-minute-timeline/1"
        || timeline.request_id != timeline.request.id()?
        || timeline.versions.len() > MAX_SNAPSHOT_OBSERVATIONS
        || timeline.qualified
        || timeline.live_eligible
        || timeline.continuous_coverage_established
    {
        return Err(
            "invalid observed five-minute timeline/snapshot bounds or authority flags".into(),
        );
    }
    // Calendar rights were checked by reduction; selecting historical versions
    // does not invent a new wall-clock license attestation.
    let grid = grids(&timeline.request)?;
    let mut state = BTreeMap::new();
    let mut previous: BTreeMap<Key, (i64, String)> = BTreeMap::new();
    let mut last_capture = -1;
    for version in &timeline.versions {
        let id = version.id()?;
        let key = version.key();
        let interval = grid
            .get(&key)
            .ok_or("bar version outside frozen session grid")?;
        let matches = match version {
            BucketVersion::Complete(v) => {
                v.bar.session == interval.session
                    && v.bar.end == interval.end
                    && !interval.partial()
            }
            BucketVersion::Blocked(v) => {
                v.interval.session == interval.session && v.interval.end == interval.end
            }
        };
        let prior = previous.get(&key);
        if !matches
            || version.request() != timeline.request_id
            || version.available_at_ns() < last_capture
            || prior.is_some_and(|(time, _)| *time >= version.available_at_ns())
            || version.previous() != prior.map(|(_, id)| id.as_str())
        {
            return Err(
                "five-minute transition identity/order/lineage differs from frozen grid".into(),
            );
        }
        last_capture = version.available_at_ns();
        previous.insert(key.clone(), (last_capture, id));
        if version.available_at_ns() < decision_at_ns {
            state.insert(key, version.clone());
        }
    }
    let missing_intervals = gaps(&grid, &state, Some(decision_at_ns))?;
    let versions = state
        .into_values()
        .filter_map(|v| match v {
            BucketVersion::Complete(v) => Some(v),
            BucketVersion::Blocked(_) => None,
        })
        .collect();
    Ok(FiveMinuteSnapshot {
        schema: "observed-five-minute-snapshot/1".into(),
        request_id: timeline.request_id.clone(),
        decision_at_ns,
        versions,
        missing_intervals,
        qualified: false,
        live_eligible: false,
        continuous_coverage_established: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{calendar::Session, data::LicenseDeclaration, market_stream::MinuteKind};
    fn request(duration: i64) -> FiveMinuteRequest {
        let open = crate::data::parse_date("2024-01-02").unwrap() + 14 * 3600 + 32 * 60;
        FiveMinuteRequest {
            schema: "observed-five-minute-request/1".into(),
            symbols: vec!["AAA".into()],
            calendar: Calendar {
                schema: "session-calendar/1".into(),
                name: "owned synthetic session".into(),
                timezone_reference: "explicit fixture UTC; no exchange claim".into(),
                source_reference: "owned fixture".into(),
                license: LicenseDeclaration {
                    source: "synthetic".into(),
                    reference: "owned fixture".into(),
                    permitted_use: "software testing".into(),
                    storage_permitted: true,
                    research_permitted: true,
                    ai_use_permitted: false,
                    redistribution_permitted: false,
                    expires_at: None,
                },
                sessions: vec![Session {
                    date: "2024-01-02".into(),
                    open,
                    close: open + duration,
                }],
            },
        }
    }
    fn minutes(request: &FiveMinuteRequest) -> Vec<MinuteObservation> {
        let open = request.calendar.sessions[0].open;
        (0..5)
            .map(|n| MinuteObservation {
                schema: "minute-observation/1".into(),
                symbol: "AAA".into(),
                event_at_ns: (open + n * 60) * SECOND_NS,
                captured_at_ns: (open + (n + 1) * 60) * SECOND_NS + 1,
                open_micros: 10_000_000 + n as i128 * 1_000_000,
                high_micros: 12_000_000 + n as i128 * 1_000_000,
                low_micros: 9_000_000 + n as i128 * 1_000_000,
                close_micros: 11_000_000 + n as i128 * 1_000_000,
                volume: (n + 1) as u64,
                kind: MinuteKind::Original,
                raw_hash: format!("{:064x}", n + 1),
            })
            .collect()
    }
    fn complete(timeline: &FiveMinuteTimeline) -> Vec<&BarVersion> {
        timeline
            .versions
            .iter()
            .filter_map(|v| match v {
                BucketVersion::Complete(v) => Some(v),
                _ => None,
            })
            .collect()
    }
    #[test]
    fn exact_five_constituents_create_ohlcv_and_conservative_second_availability() {
        let r = request(300);
        let m = minutes(&r);
        let timeline = reduce(&r, &m, 0).unwrap();
        let all = complete(&timeline);
        assert_eq!(all.len(), 1);
        let v = all[0];
        assert_eq!(
            (
                v.bar.open.as_str(),
                v.bar.high.as_str(),
                v.bar.low.as_str(),
                v.bar.close.as_str(),
                v.bar.volume
            ),
            ("10.000000", "16.000000", "9.000000", "15.000000", 15)
        );
        assert_eq!(v.bar.start, r.calendar.sessions[0].open);
        assert_eq!(v.available_at_ns, m[4].captured_at_ns);
        assert_eq!(v.bar.available_at, r.calendar.sessions[0].close + 1);
        assert_eq!(
            v.constituent_observation_ids,
            m.iter().map(|o| o.id().unwrap()).collect::<Vec<_>>()
        );
        assert!(timeline.missing_intervals.is_empty());
        assert!(!timeline.continuous_coverage_established);
        assert!(snapshot_as_of(&timeline, v.available_at_ns)
            .unwrap()
            .versions
            .is_empty());
        assert_eq!(
            snapshot_as_of(&timeline, v.available_at_ns + 1)
                .unwrap()
                .versions[0]
                .id()
                .unwrap(),
            v.id().unwrap()
        );
        let at_second = snapshot_as_of(&timeline, v.bar.available_at * SECOND_NS).unwrap();
        assert_eq!(at_second.versions.len(), 1);
    }
    #[test]
    fn missing_constituent_is_not_imputed_and_late_completion_is_not_backdated() {
        let r = request(300);
        let mut m = minutes(&r);
        let mut late = m.remove(2);
        let missing = reduce(&r, &m, 0).unwrap();
        assert!(complete(&missing).is_empty());
        assert_eq!(
            missing.missing_intervals[0].missing_minute_starts,
            vec![r.calendar.sessions[0].open + 120]
        );
        late.captured_at_ns = m[3].captured_at_ns + 20 * SECOND_NS;
        m.push(late.clone());
        let final_t = reduce(&r, &m, 0).unwrap();
        assert_eq!(complete(&final_t)[0].available_at_ns, late.captured_at_ns);
        assert!(snapshot_as_of(&final_t, late.captured_at_ns)
            .unwrap()
            .versions
            .is_empty());
        assert_eq!(
            snapshot_as_of(&final_t, late.captured_at_ns + 1)
                .unwrap()
                .versions
                .len(),
            1
        );
    }
    #[test]
    fn revision_before_completion_uses_latest_visible_constituent_then_retains_later_version() {
        let r = request(300);
        let mut m = minutes(&r);
        let mut early = m[0].clone();
        early.kind = MinuteKind::Revision;
        early.captured_at_ns = m[2].captured_at_ns;
        early.high_micros = 50_000_000;
        early.raw_hash = "e".repeat(64);
        m.push(early.clone());
        let t = reduce(&r, &m, 0).unwrap();
        assert_eq!(complete(&t).len(), 1);
        assert_eq!(complete(&t)[0].bar.high, "50.000000");
        assert_eq!(
            complete(&t)[0].constituent_observation_ids[0],
            early.id().unwrap()
        );
        let original_id = complete(&t)[0].id().unwrap();
        let mut late = early;
        late.captured_at_ns = m[4].captured_at_ns + SECOND_NS;
        late.high_micros = 60_000_000;
        late.raw_hash = "f".repeat(64);
        m.push(late.clone());
        m.reverse();
        let revised = reduce(&r, &m, 0).unwrap();
        assert_eq!(complete(&revised).len(), 2);
        assert_eq!(
            snapshot_as_of(&revised, late.captured_at_ns)
                .unwrap()
                .versions[0]
                .id()
                .unwrap(),
            original_id
        );
        assert_eq!(
            snapshot_as_of(&revised, late.captured_at_ns + 1)
                .unwrap()
                .versions[0]
                .bar
                .high,
            "60.000000"
        );
    }
    #[test]
    fn future_volume_overflow_blocks_future_selection_without_poisoning_earlier_versions() {
        let r = request(300);
        let mut m = minutes(&r);
        let prior = reduce(&r, &m, 0).unwrap();
        let prior_id = complete(&prior)[0].id().unwrap();
        let mut poison = m[0].clone();
        poison.kind = MinuteKind::Revision;
        poison.volume = u64::MAX;
        poison.captured_at_ns = m[4].captured_at_ns + SECOND_NS;
        poison.raw_hash = "c".repeat(64);
        m.push(poison.clone());
        let t = reduce(&r, &m, 0).unwrap();
        assert_eq!(
            snapshot_as_of(&t, poison.captured_at_ns).unwrap().versions[0]
                .id()
                .unwrap(),
            prior_id
        );
        let blocked = snapshot_as_of(&t, poison.captured_at_ns + 1).unwrap();
        assert!(blocked.versions.is_empty());
        assert_eq!(
            blocked.missing_intervals[0].reason,
            GapReason::VolumeOverflow
        );
        let mut recovered = poison.clone();
        recovered.captured_at_ns += SECOND_NS;
        recovered.volume = 1;
        recovered.raw_hash = "d".repeat(64);
        m.push(recovered.clone());
        let restored = reduce(&r, &m, 0).unwrap();
        assert_eq!(
            snapshot_as_of(&restored, poison.captured_at_ns)
                .unwrap()
                .versions[0]
                .id()
                .unwrap(),
            prior_id
        );
        assert!(snapshot_as_of(&restored, recovered.captured_at_ns)
            .unwrap()
            .versions
            .is_empty());
        let new = snapshot_as_of(&restored, recovered.captured_at_ns + 1).unwrap();
        assert_eq!(new.versions[0].bar.volume, 15);
        assert_ne!(new.versions[0].id().unwrap(), prior_id);
    }
    #[test]
    fn equal_time_conflicts_fail_and_exact_duplicate_order_does_not_change_versions() {
        let r = request(300);
        let mut m = minutes(&r);
        let t = reduce(&r, &m, 0).unwrap();
        m.push(m[0].clone());
        m.reverse();
        let duplicates = reduce(&r, &m, 0).unwrap();
        assert_eq!(duplicates.exact_duplicates_reused, 1);
        assert_eq!(
            t.versions
                .iter()
                .map(|v| v.id().unwrap())
                .collect::<Vec<_>>(),
            duplicates
                .versions
                .iter()
                .map(|v| v.id().unwrap())
                .collect::<Vec<_>>()
        );
        let mut conflict = m[0].clone();
        conflict.volume += 1;
        m.push(conflict);
        assert!(reduce(&r, &m, 0).is_err());
    }
    #[test]
    fn session_open_anchor_partial_tail_and_outside_minutes_are_explicit() {
        let r = request(420);
        let mut m = minutes(&r);
        let mut tail = m[0].clone();
        tail.event_at_ns = (r.calendar.sessions[0].open + 300) * SECOND_NS;
        tail.captured_at_ns = tail.event_at_ns + 60 * SECOND_NS + 1;
        tail.raw_hash = "d".repeat(64);
        m.push(tail);
        let mut outside = m[0].clone();
        outside.event_at_ns -= 60 * SECOND_NS;
        outside.captured_at_ns = m[0].captured_at_ns;
        outside.raw_hash = "b".repeat(64);
        m.push(outside);
        let t = reduce(&r, &m, 0).unwrap();
        assert_eq!(complete(&t).len(), 1);
        assert_eq!(t.partial_bucket_observation_ids.len(), 1);
        assert_eq!(t.out_of_session_observation_ids.len(), 1);
        assert_eq!(t.missing_intervals.len(), 1);
        assert_eq!(
            t.missing_intervals[0].reason,
            GapReason::PartialSessionBucket
        );
        assert_eq!(
            t.missing_intervals[0].end - t.missing_intervals[0].start,
            120
        );
        let close = r.calendar.sessions[0].close * SECOND_NS;
        assert_eq!(
            snapshot_as_of(&t, close).unwrap().missing_intervals[0].reason,
            GapReason::PartialSessionBucket
        );
        let short = request(120);
        assert!(complete(&reduce(&short, &[], 0).unwrap()).is_empty());
        assert_eq!(
            reduce(&short, &[], 0).unwrap().missing_intervals[0].reason,
            GapReason::PartialSessionBucket
        );
    }
    #[test]
    fn bounds_rights_and_time_unit_overflow_fail_without_partial_output() {
        let mut r = request(300);
        let m = minutes(&r);
        r.calendar.sessions[0].open += 1;
        assert!(reduce(&r, &m, 0).is_err());
        r = request(300);
        r.symbols.push("AAA".into());
        assert!(reduce(&r, &m, 0).is_err());
        r = request(300);
        r.calendar.license.expires_at = Some(1);
        assert!(reduce(&r, &m, 1).is_err());
        r = request(300);
        r.calendar.sessions[0].close = i64::MAX;
        assert!(reduce(&r, &m, 0).is_err());
        let t = reduce(&request(300), &m, 0).unwrap();
        assert!(snapshot_as_of(&t, -1).is_err());
        let mut bad = t.clone();
        bad.versions.reverse();
        assert!(snapshot_as_of(&bad, i64::MAX).is_err());
        let mut oversized = t.clone();
        oversized.request.calendar.sessions =
            vec![oversized.request.calendar.sessions[0].clone(); 33];
        oversized.request_id = oversized.request.id().unwrap();
        assert!(snapshot_as_of(&oversized, i64::MAX).is_err());
    }
}
