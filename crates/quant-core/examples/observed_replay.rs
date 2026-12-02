//! Bounded stdin/stdout harness for the independent synthetic Python oracle.
//! No network, source store, credentials, portfolio, or execution capabilities.
use quant_core::{
    identity::canonical,
    market_bars::{reduce, snapshot_as_of, FiveMinuteRequest},
    market_stream::MinuteObservation,
    observed_strategy::{run, ObservedReplayPlan},
    strategy::Strategy,
};
use serde::Deserialize;
use std::io::{Read, Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    request: FiveMinuteRequest,
    minutes: Vec<MinuteObservation>,
    strategy: Strategy,
    replay_plan: ObservedReplayPlan,
    now_seconds: i64,
    #[serde(default)]
    snapshot_at_ns: Vec<i64>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("oracle case exceeds 8 MiB".into());
    }
    let case: Case = serde_json::from_slice(&bytes)?;
    if case.snapshot_at_ns.len() > 1000 {
        return Err("too many oracle snapshots".into());
    }
    let slots = case.request.calendar.sessions.iter().try_fold(
        0usize,
        |sum, session| -> Result<usize, Box<dyn std::error::Error>> {
            let duration = session
                .close
                .checked_sub(session.open)
                .ok_or("oracle session duration overflow")?;
            let buckets =
                usize::try_from(duration.checked_add(299).ok_or("oracle grid overflow")? / 300)?;
            sum.checked_add(buckets)
                .ok_or("oracle grid count overflow".into())
        },
    )?;
    let grid = slots
        .checked_mul(case.request.symbols.len())
        .ok_or("oracle grid count overflow")?;
    let selections = case
        .replay_plan
        .decisions
        .len()
        .checked_add(case.snapshot_at_ns.len())
        .ok_or("oracle selection overflow")?;
    if grid
        .checked_add(case.minutes.len())
        .and_then(|work| work.checked_mul(selections))
        .is_none_or(|work| work > 5_000_000)
    {
        return Err("oracle snapshots/replay exceed five million grid/transition steps".into());
    }
    let timeline = reduce(&case.request, &case.minutes, case.now_seconds)?;
    let report = run(
        &case.replay_plan,
        &case.strategy,
        &case.request.calendar,
        &timeline,
    )?;
    let snapshots = case
        .snapshot_at_ns
        .into_iter()
        .map(|at| snapshot_as_of(&timeline, at))
        .collect::<Result<Vec<_>, _>>()?;
    let result = serde_json::json!({"timeline":timeline,"report":report,"snapshots":snapshots});
    std::io::stdout().write_all(&canonical(&result)?)?;
    Ok(())
}
