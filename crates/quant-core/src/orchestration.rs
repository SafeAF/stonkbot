//! Finite research authority. These records grant no validation or execution rights.
use crate::{
    identity::{identity, valid_digest},
    research::{Citation, Hypothesis},
    simulation::ExecutionConfig,
    strategy::Strategy,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

fn bounded(s: &str, n: usize) -> Result<(), String> {
    if s.trim().is_empty() || s.len() > n || s.contains('\0') {
        return Err("missing or oversized orchestration text".into());
    }
    Ok(())
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Seat {
    ChiefOfStaff,
    AlphaResearcher,
    QuantDeveloper,
    IndependentValidator,
    RiskManager,
    ExecutionTrader,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mandate {
    pub schema: String,
    pub seat: Seat,
    pub capabilities: Vec<String>,
    pub forbidden: Vec<String>,
    pub data_scope: String,
    pub approval_authority: bool,
}
/// Server-owned capability descriptions, never caller-supplied tool grants.
pub fn mandate(seat: Seat) -> Mandate {
    let capabilities: &[&str] = match seat {
        Seat::ChiefOfStaff => &[
            "finite_schedule",
            "reserve_budget",
            "cancel",
            "evidence_report",
        ],
        Seat::AlphaResearcher => &["grounded_hypothesis_proposal", "duplicate_search"],
        Seat::QuantDeveloper => &["typed_strategy_registration", "bounded_exploratory_replay"],
        Seat::IndependentValidator => &["protected_validation_gateway_only"],
        Seat::RiskManager => &["deterministic_risk_interpreter_only"],
        Seat::ExecutionTrader => &["separately_authorized_gateway_only"],
    };
    Mandate {
        schema: "research-mandate/1".into(),
        seat,
        capabilities: capabilities.iter().map(|x| (*x).into()).collect(),
        forbidden: [
            "raw_holdout",
            "broker_credentials",
            "shell",
            "sql",
            "arbitrary_url",
            "policy_override",
            "capital_approval",
            "scientific_promotion",
        ]
        .iter()
        .map(|x| (*x).into())
        .collect(),
        data_scope: "public_research_catalog_only".into(),
        approval_authority: false,
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResearchBudget {
    pub max_trials: u32,
    pub max_job_attempts: u32,
    pub max_wall_seconds: u32,
    pub max_artifact_bytes: u64,
}
impl ResearchBudget {
    pub fn validate(&self, n: usize) -> Result<(), String> {
        if !(1..=32).contains(&self.max_trials)
            || n == 0
            || n > self.max_trials as usize
            || self.max_job_attempts < n as u32 * 3
            || self.max_job_attempts > 96
            || !(1..=3600).contains(&self.max_wall_seconds)
            || !(1024..=268_435_456).contains(&self.max_artifact_bytes)
        {
            return Err("campaign exceeds finite trial/attempt/time/artifact bounds".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignPlan {
    pub schema: String,
    pub question: String,
    pub mechanism: String,
    pub discriminating_result: String,
    pub failure_conditions: Vec<String>,
    pub dataset: String,
    pub action_evidence: Option<String>,
    pub strategies: Vec<Strategy>,
    pub execution: ExecutionConfig,
    pub citations: Vec<Citation>,
    pub parents: Vec<String>,
    pub budget: ResearchBudget,
    pub stop_rule: String,
    pub mode: String,
}
impl CampaignPlan {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "research-campaign-plan/1"
            || self.mode != "deterministic_only"
            || self.stop_rule != "all_registered_trials_terminal_or_budget_or_deadline"
            || !valid_digest(&self.dataset)
            || self
                .action_evidence
                .as_ref()
                .is_some_and(|x| !valid_digest(x))
            || self.parents.len() > 32
            || self.parents.iter().any(|x| !valid_digest(x))
            || self.citations.len() > 32
            || self.failure_conditions.is_empty()
            || self.failure_conditions.len() > 16
        {
            return Err("invalid finite campaign authority/schema".into());
        }
        bounded(&self.question, 4096)?;
        bounded(&self.mechanism, 8192)?;
        bounded(&self.discriminating_result, 4096)?;
        for x in &self.failure_conditions {
            bounded(x, 2048)?;
        }
        for x in &self.citations {
            if !valid_digest(&x.source_id) {
                return Err("invalid citation identity".into());
            }
            bounded(&x.excerpt, 8192)?;
            bounded(&x.interpretation, 4096)?;
        }
        self.budget.validate(self.strategies.len())?;
        let mut seen = BTreeSet::new();
        for strategy in &self.strategies {
            strategy.validate()?;
            if !seen.insert(strategy_fingerprint(strategy)?) {
                return Err(
                    "campaign has structurally identical strategies (names do not create trials)"
                        .into(),
                );
            }
        }
        Ok(())
    }
    pub fn id(&self, build: &str) -> Result<String, String> {
        self.validate()?;
        if !valid_digest(build) {
            return Err("invalid campaign build digest".into());
        }
        identity("research-campaign/1", &(self, build))
    }
    /// Explicit exposure/rule fingerprint ignores display names, never evidence scope.
    pub fn structural_id(&self) -> Result<String, String> {
        let mut strategies = self
            .strategies
            .iter()
            .map(strategy_fingerprint)
            .collect::<Result<Vec<_>, _>>()?;
        strategies.sort();
        identity(
            "research-campaign-structure/1",
            &(
                &self.dataset,
                &self.action_evidence,
                &self.execution,
                strategies,
            ),
        )
    }
}
pub fn strategy_fingerprint(strategy: &Strategy) -> Result<String, String> {
    let mut value = serde_json::to_value(strategy).map_err(|x| x.to_string())?;
    value
        .as_object_mut()
        .ok_or("strategy must be an object")?
        .remove("name");
    identity("strategy-structure/1", &value)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchedulePolicy {
    pub schema: String,
    pub not_before: i64,
    pub deadline: i64,
    pub max_attempts: u32,
    pub max_pending_jobs: u32,
    pub max_store_bytes: u64,
}
impl SchedulePolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "research-schedule/1"
            || self.not_before < 0
            || self.deadline <= self.not_before
            || self.deadline - self.not_before > 31 * 86400
            || !(1..=3).contains(&self.max_attempts)
            || self.max_pending_jobs > 1000
            || !(1024..=1_099_511_627_776).contains(&self.max_store_bytes)
        {
            return Err("invalid finite UTC schedule/backpressure policy".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Openai,
    Xai,
    Ollama,
    Fixture,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceSchedule {
    pub schema: String,
    pub provider: Provider,
    pub model: String,
    pub reference: String,
    pub valid_until: i64,
    pub input_nanousd_per_token: u64,
    pub output_nanousd_per_token: u64,
}
impl PriceSchedule {
    pub fn cost(&self, input: u64, output: u64) -> Result<i64, String> {
        let n = u128::from(input)
            .checked_mul(u128::from(self.input_nanousd_per_token))
            .and_then(|a| {
                u128::from(output)
                    .checked_mul(u128::from(self.output_nanousd_per_token))
                    .and_then(|b| a.checked_add(b))
            })
            .ok_or("price overflow")?;
        i64::try_from(n.div_ceil(1000)).map_err(|_| "price overflow".into())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelRequest {
    pub schema: String,
    pub task_id: String,
    pub campaign_id: String,
    pub seat: Seat,
    pub provider: Provider,
    pub model: String,
    /// Operator attestation that the separately managed Ollama server has cloud
    /// features disabled. A loopback URL alone does not establish local inference.
    #[serde(default)]
    pub local_only_attested: bool,
    pub question: String,
    pub source_ids: Vec<String>,
    /// task, seat, campaign, provider, UTC-day and UTC-month account IDs.
    pub budget_accounts: Vec<String>,
    pub max_input_tokens: u32,
    pub max_output_tokens: u32,
    pub timeout_seconds: u32,
    pub max_response_bytes: u32,
    pub price: PriceSchedule,
}
impl ModelRequest {
    pub fn validate(&self, now: i64) -> Result<(), String> {
        if self.schema != "research-model-request/1"
            || self.seat != Seat::AlphaResearcher
            || !valid_digest(&self.task_id)
            || !valid_digest(&self.campaign_id)
            || self.source_ids.is_empty()
            || self.source_ids.len() > 16
            || self.source_ids.iter().any(|x| !valid_digest(x))
            || self.source_ids.iter().collect::<BTreeSet<_>>().len() != self.source_ids.len()
            || self.budget_accounts.len() != 6
            || self.budget_accounts.iter().collect::<BTreeSet<_>>().len() != 6
            || self
                .budget_accounts
                .iter()
                .any(|x| x.is_empty() || x.len() > 128)
            || !(4096..=131072).contains(&self.max_input_tokens)
            || !(128..=8192).contains(&self.max_output_tokens)
            || !(1..=120).contains(&self.timeout_seconds)
            || !(1024..=1_048_576).contains(&self.max_response_bytes)
            || self.price.schema != "model-price-schedule/1"
            || self.price.provider != self.provider
            || self.price.model != self.model
            || self.price.valid_until <= now
            || self.price.valid_until > now + 31 * 86400
        {
            return Err("invalid model authority/budget/capability envelope".into());
        }
        bounded(&self.question, 8192)?;
        bounded(&self.model, 128)?;
        bounded(&self.price.reference, 2048)?;
        if !self
            .model
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || b"-_:./".contains(&x))
        {
            return Err("invalid model identifier".into());
        }
        if self.provider == Provider::Ollama
            && (!self.local_only_attested || self.model.to_ascii_lowercase().contains("cloud"))
        {
            return Err(
                "Ollama requires an explicitly attested local-only server and a non-cloud model"
                    .into(),
            );
        }
        if self.provider != Provider::Ollama && self.local_only_attested {
            return Err("local-only attestation applies only to Ollama".into());
        }
        if matches!(self.provider, Provider::Openai | Provider::Xai)
            && (self.price.input_nanousd_per_token == 0 || self.price.output_nanousd_per_token == 0)
        {
            return Err("hosted call requires positive operator-maintained prices".into());
        }
        if matches!(self.provider, Provider::Ollama | Provider::Fixture)
            && (self.price.input_nanousd_per_token != 0 || self.price.output_nanousd_per_token != 0)
        {
            return Err("local/fixture requests require zero provider monetary price".into());
        }
        self.price
            .cost(self.max_input_tokens as u64, self.max_output_tokens as u64)?;
        Ok(())
    }
    pub fn id(&self) -> Result<String, String> {
        identity("research-model-request/1", self)
    }
}
/// Strict sole model output: an unapproved hypothesis. No executable tool grammar.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelProposal {
    pub schema: String,
    pub hypothesis: Hypothesis,
    pub limitations: Vec<String>,
    pub qualified: bool,
    pub live_eligible: bool,
}
impl ModelProposal {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "research-model-proposal/1"
            || self.qualified
            || self.live_eligible
            || self.limitations.is_empty()
            || self.limitations.len() > 16
        {
            return Err("model proposal cannot grant qualification/capital authority".into());
        }
        self.hypothesis.validate()?;
        if self.hypothesis.citations.is_empty() {
            return Err("model proposal needs grounded citations".into());
        }
        for x in &self.limitations {
            bounded(x, 4096)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::Frequency,
        strategy::{Condition, Expr, Unit},
    };
    fn strategy() -> Strategy {
        Strategy {
            schema: "strategy/1".into(),
            name: "a".into(),
            frequency: Frequency::Daily,
            universe: vec!["SPY".into()],
            signal: Condition::Gt {
                left: Expr::Constant {
                    value: "1".into(),
                    unit: Unit::Ratio,
                },
                right: Expr::Constant {
                    value: "0".into(),
                    unit: Unit::Ratio,
                },
            },
            on_true_bps: 1000,
            on_false_bps: 0,
            max_holding_bars: None,
        }
    }
    #[test]
    fn duplicate_names_do_not_create_new_trials() {
        let a = strategy();
        let mut b = a.clone();
        b.name = "a renamed mechanism".into();
        assert_eq!(
            strategy_fingerprint(&a).unwrap(),
            strategy_fingerprint(&b).unwrap()
        );
        b.on_true_bps = 500;
        assert_ne!(
            strategy_fingerprint(&a).unwrap(),
            strategy_fingerprint(&b).unwrap()
        );
    }
    #[test]
    fn seats_have_no_shell_capital_or_holdout_authority() {
        for seat in [
            Seat::ChiefOfStaff,
            Seat::AlphaResearcher,
            Seat::QuantDeveloper,
            Seat::IndependentValidator,
            Seat::RiskManager,
            Seat::ExecutionTrader,
        ] {
            let m = mandate(seat);
            assert!(!m.approval_authority);
            assert!(m.forbidden.contains(&"raw_holdout".to_string()));
            assert!(m.forbidden.contains(&"shell".to_string()));
        }
    }
    #[test]
    fn schedules_are_finite_and_prices_round_up() {
        let mut s = SchedulePolicy {
            schema: "research-schedule/1".into(),
            not_before: 1,
            deadline: 60,
            max_attempts: 1,
            max_pending_jobs: 2,
            max_store_bytes: 1024,
        };
        s.validate().unwrap();
        s.deadline = 32 * 86400;
        assert!(s.validate().is_err());
        let p = PriceSchedule {
            schema: "model-price-schedule/1".into(),
            provider: Provider::Fixture,
            model: "fixture".into(),
            reference: "test".into(),
            valid_until: 10,
            input_nanousd_per_token: 1,
            output_nanousd_per_token: 999,
        };
        assert_eq!(p.cost(1, 1).unwrap(), 1);
        assert_eq!(p.cost(1, 2).unwrap(), 2);
    }
    #[test]
    fn strict_output_rejects_tools_and_promotion() {
        assert!(
            serde_json::from_value::<ModelProposal>(serde_json::json!({"tool":"shell"})).is_err()
        );
        assert!(ResearchBudget {
            max_trials: 32,
            max_job_attempts: 96,
            max_wall_seconds: 3601,
            max_artifact_bytes: 1024
        }
        .validate(1)
        .is_err());
    }
}
