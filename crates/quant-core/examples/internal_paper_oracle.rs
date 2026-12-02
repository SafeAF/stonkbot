//! Finite stdin/stdout harness for synthetic internal-paper differential tests.
//! No source store, database, credentials, network or broker capabilities.
use quant_core::{
    calendar::Calendar,
    identity::canonical,
    internal_paper::{run, InternalPaperPlan, PaperTick},
    market_stream::MinuteObservation,
    strategy::Strategy,
};
use serde::Deserialize;
use std::io::{Read, Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    plan: InternalPaperPlan,
    strategy: Strategy,
    calendar: Calendar,
    minutes: Vec<MinuteObservation>,
    ticks: Vec<PaperTick>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("internal paper case exceeds 8 MiB".into());
    }
    let case: Case = serde_json::from_slice(&bytes)?;
    let report = run(
        &case.plan,
        &case.strategy,
        &case.calendar,
        &case.minutes,
        &case.ticks,
    )?;
    std::io::stdout().write_all(&canonical(&report)?)?;
    Ok(())
}
