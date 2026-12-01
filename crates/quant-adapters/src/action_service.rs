//! Action-aware exploratory execution with the ordinary durable attempt fence.
//!
//! Reviewed evidence is not a scientific qualification. Exact evidence, coverage,
//! source and runner identities are frozen before any replay result is computed.
use crate::{
    actions::{self, ReviewedActionEvidence},
    service::Service,
    store::unique,
};
use anyhow::{bail, Result};
use quant_core::{
    data::DatasetManifest,
    identity::{canonical, digest, identity, valid_digest},
    simulation::{self, ExecutionConfig},
    statistics,
    strategy::Strategy,
};
use serde_json::{json, Value};

fn check_contract(
    dataset: &str,
    manifest: &DatasetManifest,
    strategy: &Strategy,
    evidence: &ReviewedActionEvidence,
) -> Result<()> {
    strategy.validate().map_err(anyhow::Error::msg)?;
    evidence.stream.validate().map_err(anyhow::Error::msg)?;
    if !valid_digest(dataset)
        || evidence.schema != "reviewed-action-evidence/1"
        || evidence.qualified
        || evidence.live_eligible
        || manifest.price_adjustment != "unadjusted"
        || evidence.stream.dataset_id != dataset
        || evidence.proposal.dataset_id != dataset
        || manifest.availability_basis != evidence.stream.availability_basis
        || manifest.symbols != evidence.stream.symbols
        || manifest.frequency != strategy.frequency
        || strategy
            .universe
            .iter()
            .any(|symbol| !manifest.symbols.contains(symbol))
        || manifest.earliest < evidence.stream.coverage_start
        || manifest.latest > evidence.stream.coverage_end
    {
        bail!("strategy, unadjusted dataset and reviewed action coverage must match exactly");
    }
    Ok(())
}

fn coverage(evidence: &ReviewedActionEvidence) -> Value {
    json!({
        "basis":evidence.stream.review.coverage_basis,
        "start":evidence.stream.coverage_start,
        "end":evidence.stream.coverage_end,
        "symbols":evidence.stream.symbols,
        "supported_action_coverage_attested":evidence.stream.review.supported_action_coverage_attested,
        "unsupported_actions_absent_attested":evidence.stream.review.unsupported_actions_absent_attested,
        "knowledge_limitations_accepted":evidence.stream.review.knowledge_limitations_accepted,
        "review_reference":evidence.stream.review.review_reference,
        "identity_continuity_reference":evidence.stream.review.identity_continuity_reference,
        "source_hashes":evidence.stream.source_hashes,
        "claim":"operator_reviewed_exploratory_corrected_history",
        "qualified":false
    })
}

fn definition(
    dataset: &str,
    manifest: &DatasetManifest,
    strategy: &Strategy,
    config: &ExecutionConfig,
    evidence: &ReviewedActionEvidence,
    evidence_id: &str,
    build_digest: &str,
) -> Result<Value> {
    check_contract(dataset, manifest, strategy, evidence)?;
    if !valid_digest(evidence_id) || evidence.id()? != evidence_id || !valid_digest(build_digest) {
        bail!("invalid frozen action evidence or runner identity");
    }
    Ok(json!({
        "schema":"experiment/1",
        "kind":"exploratory_action_replay",
        "strategy":strategy,
        "execution":config,
        "strategy_digest":identity("strategy/1",strategy).map_err(anyhow::Error::msg)?,
        "execution_digest":identity("execution/1",config).map_err(anyhow::Error::msg)?,
        "build_digest":build_digest,
        "cargo_lock_digest":digest(include_bytes!("../../../Cargo.lock")),
        "dataset":dataset,
        "availability_basis":manifest.availability_basis,
        "price_adjustment":manifest.price_adjustment,
        "action_evidence":evidence_id,
        "action_stream_digest":evidence.stream.id().map_err(anyhow::Error::msg)?,
        "action_proposal_digest":evidence.proposal.id()?,
        "action_attestation_digest":evidence.attestation.id()?,
        "acquisition":evidence.proposal.acquisition_id,
        "coverage":coverage(evidence),
        "status_claim":"exploratory_only",
        "created_by":"local_operator",
        "registered_before_result":true,
        "qualified":false,
        "live_eligible":false
    }))
}

impl Service {
    pub async fn register_action_replay(
        &self,
        dataset: &str,
        strategy: &Strategy,
        config: &ExecutionConfig,
        evidence: &str,
    ) -> Result<String> {
        let reviewed = actions::load(self.registry.pool(), &self.store, evidence, dataset).await?;
        let (manifest, _) = self.store.dataset(dataset)?;
        let record = definition(
            dataset,
            &manifest,
            strategy,
            config,
            &reviewed,
            evidence,
            &self.build_digest,
        )?;
        let sid = identity("strategy/1", strategy).map_err(anyhow::Error::msg)?;
        self.registry
            .save_strategy(&sid, &serde_json::to_value(strategy)?)
            .await?;
        let id = identity("experiment/1", &record).map_err(anyhow::Error::msg)?;
        self.registry
            .register_experiment(&id, &sid, dataset, &record)
            .await?;
        Ok(id)
    }

    pub async fn replay_actions(
        &self,
        dataset: &str,
        strategy: &Strategy,
        config: &ExecutionConfig,
        evidence: &str,
    ) -> Result<Value> {
        let experiment = self
            .register_action_replay(dataset, strategy, config, evidence)
            .await?;
        self.execute_registered_actions(&experiment, dataset, strategy, config, evidence, None)
            .await
    }

    pub async fn execute_registered_actions(
        &self,
        experiment: &str,
        dataset: &str,
        strategy: &Strategy,
        config: &ExecutionConfig,
        evidence: &str,
        job: Option<(&str, &str, i64)>,
    ) -> Result<Value> {
        let attempt = format!("action-attempt-{}", unique());
        if let Some((id, worker, fence)) = job {
            if id != experiment {
                bail!("job/experiment identity mismatch");
            }
            self.registry
                .start_job_attempt(&attempt, experiment, worker, fence)
                .await?;
        } else {
            self.registry.start_attempt(&attempt, experiment).await?;
        }
        let result = async {
            let reviewed =
                actions::load(self.registry.pool(), &self.store, evidence, dataset).await?;
            let (manifest, bars) = self.store.dataset(dataset)?;
            let record = definition(
                dataset,
                &manifest,
                strategy,
                config,
                &reviewed,
                evidence,
                &self.build_digest,
            )?;
            let expected = identity("experiment/1", &record).map_err(anyhow::Error::msg)?;
            if expected != experiment {
                bail!("action replay differs from its frozen experiment identity");
            }
            // Compare the retained immutable definition as well as its digest;
            // a direct caller cannot execute under an unrelated registered row.
            let sid = identity("strategy/1", strategy).map_err(anyhow::Error::msg)?;
            self.registry
                .register_experiment(experiment, &sid, dataset, &record)
                .await?;
            let result = simulation::run_with_actions(strategy, &bars, config, &reviewed.stream)
                .map_err(anyhow::Error::msg)?;
            if result.qualified || result.live_eligible || result.backtest.live_eligible {
                bail!("exploratory action replay cannot grant qualification or live eligibility");
            }
            let summary =
                statistics::summarize(&result.backtest.returns).map_err(anyhow::Error::msg)?;
            // Keep the existing result contract for UI, result loading and
            // backup checks. The complete action wrapper is a separate report.
            let bytes = canonical(&result.backtest).map_err(anyhow::Error::msg)?;
            let result_hash = self.store.publish(&bytes)?;
            let action_bytes = canonical(&result).map_err(anyhow::Error::msg)?;
            let action_result_hash = self.store.publish(&action_bytes)?;
            Ok::<_, anyhow::Error>((
                manifest,
                reviewed,
                result,
                summary,
                result_hash,
                bytes,
                action_result_hash,
                action_bytes,
            ))
        }
        .await;
        match result {
            Ok((
                manifest,
                reviewed,
                result,
                summary,
                result_hash,
                bytes,
                action_result_hash,
                action_bytes,
            )) => {
                let receipt = json!({
                    "schema":"research-receipt/1",
                    "kind":"exploratory_action_replay",
                    "experiment":experiment,
                    "attempt":attempt,
                    "dataset":dataset,
                    "result_hash":result_hash,
                    "action_result_hash":action_result_hash,
                    "report_hash":action_result_hash,
                    "action_evidence":evidence,
                    "action_stream_digest":result.actions_digest,
                    "coverage":coverage(&reviewed),
                    "action_receipts":result.actions.len(),
                    "strategy_digest":result.backtest.strategy_digest,
                    "execution_digest":result.backtest.execution_digest,
                    "build_digest":self.build_digest,
                    "environment":"historical_hypothetical",
                    "data_basis":manifest.availability_basis,
                    "summary":summary,
                    "fills":result.backtest.fills.len(),
                    "final_equity_micros":result.backtest.equity.last().map(|v|v.equity_micros.to_string()),
                    "outcome":"exploratory_complete",
                    "validation":"unqualified",
                    "qualified":false,
                    "live_eligible":false,
                    "warnings":result.backtest.warnings
                });
                if let Some((id, worker, fence)) = job {
                    self.registry
                        .commit_job_result(id, worker, fence, &attempt, &receipt)
                        .await?;
                } else {
                    self.registry.finish_attempt(&attempt, Ok(&receipt)).await?;
                }
                let finding = json!({
                    "schema":"research-finding/1",
                    "experiment":experiment,
                    "result_hash":result_hash,
                    "action_result_hash":action_result_hash,
                    "action_evidence":evidence,
                    "action_stream_digest":result.actions_digest,
                    "coverage":coverage(&reviewed),
                    "summary":summary,
                    "outcome":"exploratory_observation",
                    "claim":"Deterministic corrected-history replay with reviewed captured action evidence; no alpha or eligibility conclusion.",
                    "limitations":receipt["warnings"],
                    "qualified":false,
                    "live_eligible":false
                });
                let finding_id =
                    identity("research-finding/1", &finding).map_err(anyhow::Error::msg)?;
                self.registry
                    .save_finding(&finding_id, Some(experiment), &finding)
                    .await?;
                self.store.index("results", &result_hash, &bytes)?;
                self.store
                    .index("reports", &action_result_hash, &action_bytes)?;
                Ok(receipt)
            }
            Err(error) => {
                let message = error.to_string();
                if let Some((id, worker, fence)) = job {
                    self.registry
                        .end_job(id, worker, fence, Some(&message))
                        .await?;
                } else {
                    self.registry
                        .finish_attempt(&attempt, Err(&message))
                        .await?;
                }
                Err(error)
            }
        }
    }

    pub async fn queue_actions(
        &self,
        dataset: &str,
        strategies: &[Strategy],
        config: &ExecutionConfig,
        evidence: &str,
    ) -> Result<Vec<String>> {
        if strategies.is_empty() || strategies.len() > 1000 {
            bail!("campaign must have 1..1000 explicit variants");
        }
        let mut plans = Vec::with_capacity(strategies.len());
        // Register every explicit variant before enqueueing any execution.
        for strategy in strategies {
            let id = self
                .register_action_replay(dataset, strategy, config, evidence)
                .await?;
            plans.push((id, strategy));
        }
        let reviewed = actions::load(self.registry.pool(), &self.store, evidence, dataset).await?;
        let stream_id = reviewed.stream.id().map_err(anyhow::Error::msg)?;
        let mut ids = Vec::with_capacity(plans.len());
        for (id, strategy) in plans {
            let payload = json!({
                "experiment":id,
                "dataset":dataset,
                "strategy":strategy,
                "config":config,
                "action_evidence":evidence,
                "action_stream_digest":stream_id,
                "build_digest":self.build_digest
            });
            self.registry
                .enqueue_job(&id, "exploratory_action_replay", &payload, 3)
                .await?;
            ids.push(id);
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{ActionProposal, ReviewAttestation};
    use quant_core::{
        actions::{ActionReview, CorporateActionStream},
        data::{Frequency, LicenseDeclaration, QualityReport},
    };

    fn fixture() -> (String, DatasetManifest, Strategy, ReviewedActionEvidence) {
        let dataset = "a".repeat(64);
        let source = "b".repeat(64);
        let manifest = DatasetManifest {
            schema: "dataset-manifest/1".into(),
            raw_hash: source.clone(),
            normalized_hash: source.clone(),
            parquet_hash: source.clone(),
            frequency: Frequency::Daily,
            availability_basis: "synthetic_fixture".into(),
            calendar_reference: "synthetic".into(),
            corporate_action_basis: "unknown".into(),
            price_adjustment: "unadjusted".into(),
            license: LicenseDeclaration {
                source: "synthetic".into(),
                reference: "test".into(),
                permitted_use: "test".into(),
                storage_permitted: true,
                research_permitted: true,
                ai_use_permitted: true,
                redistribution_permitted: false,
                expires_at: None,
            },
            rows: 4,
            symbols: vec!["SPY".into()],
            earliest: 20,
            latest: 80,
            quality: QualityReport::default(),
        };
        let mut strategy: Strategy =
            serde_json::from_slice(include_bytes!("../../../tests/fixtures/buy-hold.json"))
                .unwrap();
        strategy.universe = vec!["SPY".into()];
        let proposal = ActionProposal {
            schema: "action-evidence-proposal/1".into(),
            acquisition_id: source.clone(),
            acquisition_output_hash: source.clone(),
            dataset_id: dataset.clone(),
            input_hash: source.clone(),
            calendar_hash: source.clone(),
            provenance_hash: source.clone(),
            provider: crate::feeds::Provider::Alpaca,
            symbols: vec!["SPY".into()],
            coverage_start: 10,
            coverage_end: 100,
            process_query_start: "2024-01-02".into(),
            process_query_end: "2024-01-03".into(),
            action_pages: vec![],
            source_hashes: vec![source.clone()],
            events: vec![],
            outside_scope: vec![],
            blockers: vec![],
            limitations: vec!["synthetic".into()],
        };
        let attestation = ReviewAttestation {
            schema: "action-coverage-attestation/1".into(),
            proposal_id: proposal.id().unwrap(),
            reviewed_at: 101,
            reviewer: "synthetic operator".into(),
            review_reference: "synthetic".into(),
            process_date_coverage_reference: "synthetic".into(),
            identity_continuity_reference: "synthetic".into(),
            currency_reference: "synthetic USD".into(),
            symbols: vec!["SPY".into()],
            coverage_start: 10,
            coverage_end: 100,
            coverage_basis: "captured_provider_records_only".into(),
            captured_records_reviewed: true,
            knowledge_limitations_accepted: true,
            effective_interval_complete_attested: false,
            unsupported_actions_absent_attested: false,
            corrected_history_acknowledged: true,
        };
        let stream = CorporateActionStream {
            schema: "corporate-action-stream/1".into(),
            dataset_id: dataset.clone(),
            price_adjustment: "unadjusted".into(),
            availability_basis: "synthetic_fixture".into(),
            coverage_start: 10,
            coverage_end: 100,
            symbols: vec!["SPY".into()],
            source_hashes: vec![source],
            review: ActionReview {
                reviewed_at: 101,
                review_reference: "synthetic".into(),
                identity_continuity_reference: "synthetic".into(),
                coverage_basis: "captured_provider_records_only".into(),
                knowledge_limitations_accepted: true,
                supported_action_coverage_attested: false,
                unsupported_actions_absent_attested: false,
            },
            events: vec![],
        };
        (
            dataset,
            manifest,
            strategy,
            ReviewedActionEvidence {
                schema: "reviewed-action-evidence/1".into(),
                proposal,
                attestation,
                stream,
                qualified: false,
                live_eligible: false,
            },
        )
    }

    #[test]
    fn frozen_definition_binds_review_coverage_model_and_build() {
        let (dataset, manifest, strategy, evidence) = fixture();
        let config = ExecutionConfig::default();
        let id = evidence.id().unwrap();
        let record = definition(
            &dataset,
            &manifest,
            &strategy,
            &config,
            &evidence,
            &id,
            &"c".repeat(64),
        )
        .unwrap();
        let frozen = identity("experiment/1", &record).unwrap();
        assert_eq!(record["action_evidence"], id);
        assert_eq!(record["qualified"], false);
        assert_eq!(record["live_eligible"], false);
        assert_eq!(
            record["coverage"]["supported_action_coverage_attested"],
            false
        );
        let mut altered = evidence.clone();
        altered.stream.review.review_reference = "different synthetic review".into();
        let changed = definition(
            &dataset,
            &manifest,
            &strategy,
            &config,
            &altered,
            &altered.id().unwrap(),
            &"c".repeat(64),
        )
        .unwrap();
        assert_ne!(frozen, identity("experiment/1", &changed).unwrap());
        assert!(definition(
            &dataset,
            &manifest,
            &strategy,
            &config,
            &altered,
            &id,
            &"c".repeat(64)
        )
        .is_err());
        let changed = definition(
            &dataset,
            &manifest,
            &strategy,
            &config,
            &evidence,
            &id,
            &"d".repeat(64),
        )
        .unwrap();
        assert_ne!(frozen, identity("experiment/1", &changed).unwrap());
        let mut other = config.clone();
        other.fee = "1.00".into();
        let changed = definition(
            &dataset,
            &manifest,
            &strategy,
            &other,
            &evidence,
            &id,
            &"c".repeat(64),
        )
        .unwrap();
        assert_ne!(frozen, identity("experiment/1", &changed).unwrap());
    }

    #[test]
    fn action_contract_refuses_unrelated_or_qualified_inputs() {
        let (dataset, manifest, strategy, evidence) = fixture();
        check_contract(&dataset, &manifest, &strategy, &evidence).unwrap();
        let mut wrong = manifest.clone();
        wrong.price_adjustment = "split_adjusted".into();
        assert!(check_contract(&dataset, &wrong, &strategy, &evidence).is_err());
        let mut wrong = manifest.clone();
        wrong.latest = 101;
        assert!(check_contract(&dataset, &wrong, &strategy, &evidence).is_err());
        let mut wrong = manifest.clone();
        wrong.availability_basis = "provider_corrected_history".into();
        assert!(check_contract(&dataset, &wrong, &strategy, &evidence).is_err());
        let mut wrong = evidence.clone();
        wrong.live_eligible = true;
        assert!(check_contract(&dataset, &manifest, &strategy, &wrong).is_err());
        let mut wrong = evidence.clone();
        wrong.qualified = true;
        assert!(check_contract(&dataset, &manifest, &strategy, &wrong).is_err());
        let mut wrong = evidence.clone();
        wrong.stream.dataset_id = "d".repeat(64);
        assert!(check_contract(&dataset, &manifest, &strategy, &wrong).is_err());
        let mut wrong = strategy.clone();
        wrong.universe = vec!["IEF".into()];
        assert!(check_contract(&dataset, &manifest, &wrong, &evidence).is_err());
    }
}
