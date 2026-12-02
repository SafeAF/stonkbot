//! Finite JSON reference harness, without network/database/model capabilities.
use quant_core::{
    identity::canonical,
    research_series::{self, AsOfRequest, FeatureRequest, SeriesDataset},
};
use serde::Deserialize;
use std::io::{Read, Write};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    dataset: SeriesDataset,
    as_of: AsOfRequest,
    features: Vec<FeatureRequest>,
    now: i64,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("reference input exceeds 4 MiB".into());
    }
    let case: Case = serde_json::from_slice(&bytes)?;
    if case.features.len() > 32 || case.dataset.observations.len() > 1000 {
        return Err("reference case exceeds finite feature/observation bounds".into());
    }
    let as_of = research_series::as_of(&case.dataset, &case.as_of, case.now)?;
    let features = case
        .features
        .iter()
        .map(|r| research_series::feature(&case.dataset, r, case.now))
        .collect::<Result<Vec<_>, _>>()?;
    std::io::stdout().write_all(&canonical(
        &serde_json::json!({"as_of":as_of,"features":features}),
    )?)?;
    Ok(())
}
