//! Bounded research records. Text and citations are evidence, never instructions.
use crate::{data::LicenseDeclaration, identity::valid_digest};
use serde::{Deserialize, Serialize};

fn text(value: &str, max: usize) -> Result<(), String> {
    if value.trim().is_empty() || value.len() > max || value.contains('\0') {
        return Err("missing or oversized research text".into());
    }
    Ok(())
}
fn list(values: &[String]) -> Result<(), String> {
    if values.is_empty() || values.len() > 64 {
        return Err("research list requires 1..64 items".into());
    }
    for value in values {
        text(value, 4096)?;
    }
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRecord {
    pub schema: String,
    pub title: String,
    pub uri: String,
    pub content: String,
    pub license: LicenseDeclaration,
}
impl SourceRecord {
    pub fn validate(&self, now: i64) -> Result<(), String> {
        if self.schema != "research-source/1" {
            return Err("unsupported source schema".into());
        }
        text(&self.title, 512)?;
        text(&self.uri, 2048)?;
        text(&self.content, 1_000_000)?;
        self.license.validate(now)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stance {
    Supports,
    Contradicts,
    Context,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Citation {
    pub source_id: String,
    pub excerpt: String,
    pub stance: Stance,
    pub interpretation: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hypothesis {
    pub schema: String,
    pub title: String,
    pub mechanism: String,
    pub speculation: String,
    pub citations: Vec<Citation>,
    pub required_data: Vec<String>,
    pub expected_holding_period: String,
    pub applicable_regimes: Vec<String>,
    pub expected_transaction_frequency: String,
    pub failure_conditions: Vec<String>,
    pub experimental_design: String,
    pub parents: Vec<String>,
}
impl Hypothesis {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "hypothesis/1" {
            return Err("unsupported hypothesis schema".into());
        }
        text(&self.title, 512)?;
        text(&self.mechanism, 16384)?;
        text(&self.speculation, 16384)?;
        text(&self.expected_holding_period, 1024)?;
        text(&self.expected_transaction_frequency, 1024)?;
        text(&self.experimental_design, 16384)?;
        list(&self.required_data)?;
        list(&self.applicable_regimes)?;
        list(&self.failure_conditions)?;
        if self.citations.len() > 64
            || self.parents.len() > 64
            || self.parents.iter().any(|p| !valid_digest(p))
        {
            return Err("invalid research references".into());
        }
        for c in &self.citations {
            if !valid_digest(&c.source_id) {
                return Err("invalid citation identity".into());
            }
            text(&c.excerpt, 8192)?;
            text(&c.interpretation, 4096)?;
        }
        Ok(())
    }
    pub fn normalized_mechanism(&self) -> String {
        self.mechanism
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    }
}
