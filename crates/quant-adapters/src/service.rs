use crate::store::{now, unique, Store};
use anyhow::{bail, Result};
use quant_app::registry::Registry;
use quant_core::{
    data::DatasetManifest,
    identity::{canonical, digest, identity},
    simulation::{self, BacktestResult, ExecutionConfig},
    statistics,
    strategy::Strategy,
};
use serde_json::{json, Value};
#[derive(Clone)]
pub struct Service {
    pub store: Store,
    pub registry: Registry,
    pub build_digest: String,
}
impl Service {
    pub async fn new(store: Store, url: &str) -> Result<Self> {
        let registry = Registry::connect(url).await?;
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(registry.pool())
            .await?;
        if !db.starts_with("kerrco_") {
            bail!("database identity must begin kerrco_; refusing unrelated target")
        };
        let exe = std::fs::read(std::env::current_exe()?)?;
        Ok(Self {
            store,
            registry,
            build_digest: digest(&exe),
        })
    }
    pub async fn import(&self, bytes: &[u8]) -> Result<String> {
        let (id, manifest) = self.store.import(bytes)?;
        self.registry
            .save_dataset(&id, &serde_json::to_value(&manifest)?)
            .await?;
        Ok(id)
    }
    fn check_action_basis(manifest: &DatasetManifest) -> Result<()> {
        if manifest.price_adjustment != "unadjusted"
            || !["synthetic_no_actions", "operator_asserted_action_free"]
                .contains(&manifest.corporate_action_basis.as_str())
        {
            bail!("replay requires unadjusted, explicitly action-free intervals; corporate-action histories/unknown adjustments are unsupported");
        }
        if manifest.corporate_action_basis == "synthetic_no_actions"
            && manifest.availability_basis != "synthetic_fixture"
        {
            bail!("synthetic action declaration requires synthetic data basis");
        }
        Ok(())
    }
    fn check_data_contract(manifest: &DatasetManifest, strategy: &Strategy) -> Result<()> {
        Self::check_action_basis(manifest)?;
        if strategy.frequency != manifest.frequency
            || strategy
                .universe
                .iter()
                .any(|symbol| !manifest.symbols.contains(symbol))
        {
            bail!("strategy requires unavailable instrument or dataset frequency");
        }
        Ok(())
    }
    pub async fn register(
        &self,
        dataset: &str,
        strategy: &Strategy,
        config: &ExecutionConfig,
    ) -> Result<String> {
        strategy.validate().map_err(anyhow::Error::msg)?;
        let (manifest, _) = self.store.dataset(dataset)?;
        Self::check_data_contract(&manifest, strategy)?;
        let sid = identity("strategy/1", strategy).map_err(anyhow::Error::msg)?;
        self.registry
            .save_strategy(&sid, &serde_json::to_value(strategy)?)
            .await?;
        let record = json!({"schema":"experiment/1","strategy":strategy,"execution":config,"build_digest":self.build_digest,"cargo_lock_digest":digest(include_bytes!("../../../Cargo.lock")),"dataset":dataset,"availability_basis":manifest.availability_basis,"status_claim":"exploratory_only","created_by":"local_operator","registered_before_result":true});
        let id = identity("experiment/1", &record).map_err(anyhow::Error::msg)?;
        self.registry
            .register_experiment(&id, &sid, dataset, &record)
            .await?;
        Ok(id)
    }
    pub async fn replay(
        &self,
        dataset: &str,
        strategy: &Strategy,
        config: &ExecutionConfig,
    ) -> Result<Value> {
        let experiment = self.register(dataset, strategy, config).await?;
        self.execute_registered(&experiment, dataset, strategy, config, None)
            .await
    }
    pub async fn execute_registered(
        &self,
        experiment: &str,
        dataset: &str,
        strategy: &Strategy,
        config: &ExecutionConfig,
        job: Option<(&str, &str, i64)>,
    ) -> Result<Value> {
        let attempt = format!("attempt-{}", unique());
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
        let result = (|| {
            let (manifest, bars) = self.store.dataset(dataset)?;
            Self::check_data_contract(&manifest, strategy)?;
            let result = simulation::run(strategy, &bars, config).map_err(anyhow::Error::msg)?;
            let summary = statistics::summarize(&result.returns).map_err(anyhow::Error::msg)?;
            let bytes = canonical(&result).map_err(anyhow::Error::msg)?;
            let result_hash = self.store.publish(&bytes)?;
            Ok::<_, anyhow::Error>((manifest, result, summary, result_hash, bytes))
        })();
        match result {
            Ok((manifest, result, summary, result_hash, bytes)) => {
                let receipt = json!({"schema":"research-receipt/1","experiment":experiment,"attempt":attempt,"dataset":dataset,"result_hash":result_hash,"strategy_digest":result.strategy_digest,"execution_digest":result.execution_digest,"build_digest":self.build_digest,"environment":"historical_hypothetical","data_basis":manifest.availability_basis,"summary":summary,"fills":result.fills.len(),"final_equity_micros":result.equity.last().map(|v|v.equity_micros),"outcome":"exploratory_complete","validation":"unqualified","live_eligible":false,"warnings":result.warnings});
                if let Some((id, worker, fence)) = job {
                    self.registry
                        .commit_job_result(id, worker, fence, &attempt, &receipt)
                        .await?;
                } else {
                    self.registry.finish_attempt(&attempt, Ok(&receipt)).await?;
                }
                let finding = json!({"schema":"research-finding/1","experiment":experiment,"result_hash":result_hash,"summary":summary,"outcome":"exploratory_observation","claim":"Deterministic historical replay completed; no alpha or eligibility conclusion.","limitations":receipt["warnings"],"qualified":false});
                let finding_id =
                    identity("research-finding/1", &finding).map_err(anyhow::Error::msg)?;
                self.registry
                    .save_finding(&finding_id, Some(experiment), &finding)
                    .await?;
                self.store.index("results", &result_hash, &bytes)?;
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
    pub async fn queue(
        &self,
        dataset: &str,
        strategies: &[Strategy],
        config: &ExecutionConfig,
    ) -> Result<Vec<String>> {
        if strategies.is_empty() || strategies.len() > 1000 {
            bail!("campaign must have 1..1000 explicit variants")
        }
        let mut plans = vec![];
        for strategy in strategies {
            let id = self.register(dataset, strategy, config).await?;
            plans.push((id, strategy));
        }
        let mut out = vec![];
        for (id, strategy) in plans {
            let payload = json!({"experiment":id,"dataset":dataset,"strategy":strategy,"config":config,"build_digest":self.build_digest});
            self.registry
                .enqueue_job(&id, "exploratory_replay", &payload, 3)
                .await?;
            out.push(id)
        }
        Ok(out)
    }
    pub async fn worker_once(&self, worker: &str) -> Result<Option<Value>> {
        let Some(job) = self.registry.claim_job(worker, 300).await? else {
            return Ok(None);
        };
        let result = async {
            if !["exploratory_replay", "exploratory_action_replay"].contains(&job.kind.as_str())
                || job.payload["build_digest"] != self.build_digest
            {
                bail!("job kind/build identity mismatch")
            }
            let dataset = job.payload["dataset"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("job dataset missing"))?;
            let experiment = job.payload["experiment"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("job experiment missing"))?;
            let strategy: Strategy = serde_json::from_value(job.payload["strategy"].clone())?;
            let config: ExecutionConfig = serde_json::from_value(job.payload["config"].clone())?;
            let evidence = if job.kind == "exploratory_action_replay" {
                Some(
                    job.payload["action_evidence"]
                        .as_str()
                        .ok_or_else(|| anyhow::anyhow!("job action evidence missing"))?,
                )
            } else {
                None
            };
            let registered = match evidence {
                Some(evidence) => {
                    let reviewed =
                        crate::actions::load(self.registry.pool(), &self.store, evidence, dataset)
                            .await?;
                    let stream = reviewed.stream.id().map_err(anyhow::Error::msg)?;
                    if job.payload["action_stream_digest"].as_str() != Some(stream.as_str()) {
                        bail!("job action stream identity mismatch");
                    }
                    self.register_action_replay(dataset, &strategy, &config, evidence)
                        .await?
                }
                None => self.register(dataset, &strategy, &config).await?,
            };
            if job.id != experiment || registered != experiment {
                bail!("worker payload differs from immutable experiment identity");
            }

            let owner = Some((job.id.as_str(), worker, job.fence));
            match evidence {
                Some(evidence) => {
                    self.execute_registered_actions(
                        experiment, dataset, &strategy, &config, evidence, owner,
                    )
                    .await
                }
                None => {
                    self.execute_registered(experiment, dataset, &strategy, &config, owner)
                        .await
                }
            }
        }
        .await;
        match result {
            Ok(v) => Ok(Some(v)),
            Err(e) => {
                let _ = self
                    .registry
                    .end_job(&job.id, worker, job.fence, Some(&e.to_string()))
                    .await;
                Err(e)
            }
        }
    }
    pub async fn result(&self, id: &str) -> Result<BacktestResult> {
        if !self.registry.accepted_artifact(id, false).await? {
            bail!("result has no accepted experiment receipt");
        }
        let r: BacktestResult = crate::store::json(&self.store.object(id)?)?;
        r.ledger.validate().map_err(anyhow::Error::msg)?;
        Ok(r)
    }
    pub fn report_artifact(&self, id: &str) -> Result<Value> {
        if !quant_core::identity::valid_digest(id) {
            bail!("invalid report identity");
        }
        let bytes = crate::store::read_bounded(
            &self.store.root.join("reports").join(format!("{id}.json")),
        )?;
        if digest(&bytes) != id {
            bail!("report checksum mismatch");
        }
        crate::store::json(&bytes)
    }
    pub async fn register_source(
        &self,
        source: &quant_core::research::SourceRecord,
    ) -> Result<String> {
        source.validate(now()).map_err(anyhow::Error::msg)?;
        let id = identity("research-source/1", source).map_err(anyhow::Error::msg)?;
        self.registry
            .save_source(&id, &serde_json::to_value(source)?)
            .await?;
        Ok(id)
    }
    pub async fn register_hypothesis(
        &self,
        hypothesis: &quant_core::research::Hypothesis,
    ) -> Result<Value> {
        hypothesis.validate().map_err(anyhow::Error::msg)?;
        for citation in &hypothesis.citations {
            let source: quant_core::research::SourceRecord =
                serde_json::from_value(self.registry.source(&citation.source_id).await?)?;
            source.validate(now()).map_err(anyhow::Error::msg)?;
            if !source.content.contains(&citation.excerpt) {
                bail!("citation excerpt is absent from immutable source");
            }
        }
        for parent in &hypothesis.parents {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant.hypotheses WHERE id=$1)")
                    .bind(parent)
                    .fetch_one(self.registry.pool())
                    .await?;
            if !exists {
                bail!("hypothesis parent does not exist");
            }
        }
        let mechanism = hypothesis.normalized_mechanism();
        let related:Vec<String>=sqlx::query_scalar("SELECT id FROM quant.hypotheses WHERE evidence->>'normalized_mechanism'=$1 ORDER BY id LIMIT 100").bind(&mechanism).fetch_all(self.registry.pool()).await?;
        let id = identity("hypothesis/1", hypothesis).map_err(anyhow::Error::msg)?;
        let evidence = json!({"hypothesis":hypothesis,"normalized_mechanism":mechanism,"evidence_claim":"operator_authored_unverified","live_eligible":false});
        self.registry
            .save_hypothesis(&id, &hypothesis.mechanism, &evidence)
            .await?;
        Ok(
            json!({"hypothesis":id,"exact_mechanism_matches":related,"semantic_deduplication":false}),
        )
    }
    pub async fn operator_report(&self) -> Result<Value> {
        let status = self.registry.dashboard().await?;
        let experiments = self.registry.list_experiments().await?;
        let report = json!({"schema":"operator-report/1","generated_at":now(),"build_digest":self.build_digest,"status":status,"recent_experiments":experiments,"experiment_listing_limit":500,"scientific_qualification":false,"live_eligible":false,"next_gate":"independent methodological and operating review; licensed real data","provider_spend":0,"limitations":["No paid/model or broker requests are enabled.","Synthetic fixture outputs test machinery; they provide no evidence of alpha.","No sealed holdout, calibrated selection policy, or OS-separated validator is qualified."]});
        let hash = self
            .store
            .publish(&canonical(&report).map_err(anyhow::Error::msg)?)?;
        self.store.index(
            "reports",
            &hash,
            &canonical(&report).map_err(anyhow::Error::msg)?,
        )?;
        Ok(json!({"report_hash":hash,"report":report}))
    }
    pub async fn walk_forward(
        &self,
        dataset: &str,
        candidate: &Strategy,
        baseline: &Strategy,
        config: &ExecutionConfig,
        schedule: &quant_core::validation::WalkForwardSchedule,
    ) -> Result<Value> {
        candidate.validate().map_err(anyhow::Error::msg)?;
        baseline.validate().map_err(anyhow::Error::msg)?;
        if candidate.universe != baseline.universe || candidate.frequency != baseline.frequency {
            bail!("walk-forward candidate/baseline support mismatch");
        }
        let (manifest, bars) = self.store.dataset(dataset)?;
        Self::check_data_contract(&manifest, candidate)?;
        Self::check_data_contract(&manifest, baseline)?;
        let mut sessions: Vec<_> = bars.iter().map(|b| b.session.clone()).collect();
        sessions.sort();
        sessions.dedup();
        let folds = schedule.folds(&sessions).map_err(anyhow::Error::msg)?;
        let work: usize = folds
            .iter()
            .map(|f| {
                bars.iter()
                    .filter(|b| {
                        b.session >= sessions[f.train_start] && b.session < sessions[f.train_end]
                    })
                    .count()
                    + 2 * bars
                        .iter()
                        .filter(|b| {
                            b.session >= sessions[f.test_start]
                                && b.session <= sessions[f.test_end - 1]
                        })
                        .count()
            })
            .sum();
        candidate
            .check_evaluation_budget(work)
            .map_err(anyhow::Error::msg)?;
        baseline
            .check_evaluation_budget(work)
            .map_err(anyhow::Error::msg)?;
        let sid = identity("strategy/1", candidate).map_err(anyhow::Error::msg)?;
        let bid = identity("strategy/1", baseline).map_err(anyhow::Error::msg)?;
        self.registry
            .save_strategy(&sid, &serde_json::to_value(candidate)?)
            .await?;
        self.registry
            .save_strategy(&bid, &serde_json::to_value(baseline)?)
            .await?;
        let definition = json!({"schema":"walk-forward-experiment/1","dataset":dataset,"candidate":candidate,"baseline":baseline,"execution":config,"schedule":schedule,"folds":folds,"build_digest":self.build_digest,"state_policy":"cold_start","refit_performed":false,"selection_performed":false,"sealed_holdout":false});
        let experiment =
            identity("walk-forward-experiment/1", &definition).map_err(anyhow::Error::msg)?;
        self.registry
            .register_experiment(&experiment, &sid, dataset, &definition)
            .await?;
        let attempt = format!("walk-forward-{}", unique());
        self.registry.start_attempt(&attempt, &experiment).await?;
        let mut reports = vec![];
        let mut failed = 0usize;
        for fold in &folds {
            let measured = (|| -> Result<Value> {
                let train: Vec<_> = bars
                    .iter()
                    .filter(|b| {
                        b.session >= sessions[fold.train_start]
                            && b.session < sessions[fold.train_end]
                    })
                    .cloned()
                    .collect();
                let test: Vec<_> = bars
                    .iter()
                    .filter(|b| {
                        b.session >= sessions[fold.test_start]
                            && b.session <= sessions[fold.test_end - 1]
                    })
                    .cloned()
                    .collect();
                let a = simulation::run(candidate, &train, config).map_err(anyhow::Error::msg)?;
                let b = simulation::run(candidate, &test, config).map_err(anyhow::Error::msg)?;
                let c = simulation::run(baseline, &test, config).map_err(anyhow::Error::msg)?;
                if b.equity
                    .iter()
                    .map(|p| p.at)
                    .ne(c.equity.iter().map(|p| p.at))
                {
                    bail!("unaligned fold evaluation timestamps");
                }
                let excess: Vec<_> = b
                    .returns
                    .iter()
                    .zip(&c.returns)
                    .map(|(a, b)| a - b)
                    .collect();
                Ok(
                    json!({"status":"measured","train":statistics::summarize(&a.returns).map_err(anyhow::Error::msg)?,"test":statistics::summarize(&b.returns).map_err(anyhow::Error::msg)?,"baseline":statistics::summarize(&c.returns).map_err(anyhow::Error::msg)?,"paired_excess_iid_psr_diagnostic":statistics::probabilistic_sharpe(&excess,0.).ok(),"test_fills":b.fills.len(),"test_result_hash":self.store.publish(&canonical(&b).map_err(anyhow::Error::msg)?)?}),
                )
            })();
            let measurement = match measured {
                Ok(v) => v,
                Err(e) => {
                    failed += 1;
                    json!({"status":"failed","error":e.to_string()})
                }
            };
            reports.push(json!({"fold":fold,"train_first":sessions[fold.train_start],"train_last":sessions[fold.train_end-1],"test_first":sessions[fold.test_start],"test_last":sessions[fold.test_end-1],"measurement":measurement}));
        }
        let last = folds.last().map_or(0, |f| f.test_end);
        let report = json!({"schema":"walk-forward-diagnostic/1","experiment":experiment,"attempt":attempt,"definition":definition,"folds":reports,"failed_folds":failed,"unmeasured_tail_sessions":sessions.len()-last,"refit_performed":false,"selection_performed":false,"aggregate_continuous_equity":null,"conclusion":if failed>0{"INVALID"}else{"INCONCLUSIVE"},"qualified":false,"live_eligible":false,"limitations":["Fixed candidate, no model fitting or parameter selection.","Each train/test run starts with cash; fold returns are not a continuous investable equity path and are not pooled.","No sealed holdout, leakage-qualified label model, dependence correction, or selection calibration.","Warmup is cold-start and unavailable indicators create no intent."]});
        let hash = self
            .store
            .publish(&canonical(&report).map_err(anyhow::Error::msg)?)?;
        self.registry.finish_attempt(&attempt,Ok(&json!({"report_hash":hash,"conclusion":report["conclusion"],"qualified":false}))).await?;
        self.store.index(
            "reports",
            &hash,
            &canonical(&report).map_err(anyhow::Error::msg)?,
        )?;
        Ok(report)
    }
    pub async fn validation_report(
        &self,
        dataset: &str,
        baseline: &Strategy,
        candidate: &Strategy,
        config: &ExecutionConfig,
        split_fraction: f64,
    ) -> Result<Value> {
        if !split_fraction.is_finite() || !(0.2..=0.8).contains(&split_fraction) {
            bail!("split fraction must be in 0.2..0.8")
        };
        candidate.validate().map_err(anyhow::Error::msg)?;
        baseline.validate().map_err(anyhow::Error::msg)?;
        if candidate.frequency != baseline.frequency || candidate.universe != baseline.universe {
            bail!("diagnostic candidate and baseline require identical ordered universe and frequency");
        }
        let candidate_id = identity("strategy/1", candidate).map_err(anyhow::Error::msg)?;
        let baseline_id = identity("strategy/1", baseline).map_err(anyhow::Error::msg)?;
        self.registry
            .save_strategy(&candidate_id, &serde_json::to_value(candidate)?)
            .await?;
        self.registry
            .save_strategy(&baseline_id, &serde_json::to_value(baseline)?)
            .await?;
        // Freeze the complete comparison before looking at any computed return.
        let definition = json!({"schema":"diagnostic-experiment/1","dataset":dataset,"candidate":candidate,"baseline":baseline,"execution":config,"split_fraction":split_fraction,"build_digest":self.build_digest,"cargo_lock_digest":digest(include_bytes!("../../../Cargo.lock")),"inference":"descriptive_only","holdout":"unsealed"});
        let experiment =
            identity("diagnostic-experiment/1", &definition).map_err(anyhow::Error::msg)?;
        self.registry
            .register_experiment(&experiment, &candidate_id, dataset, &definition)
            .await?;
        let attempt = format!("diagnostic-{}", unique());
        self.registry.start_attempt(&attempt, &experiment).await?;
        let calculated = (|| -> Result<Value> {
            let (manifest, bars) = self.store.dataset(dataset)?;
            Self::check_data_contract(&manifest, candidate)?;
            Self::check_data_contract(&manifest, baseline)?;
            let mut sessions: Vec<_> = bars.iter().map(|b| b.session.clone()).collect();
            sessions.sort();
            sessions.dedup();
            if sessions.len() < 10 {
                bail!("insufficient sessions for diagnostic split")
            };
            let cutoff = &sessions[(sessions.len() as f64 * split_fraction) as usize];
            let train: Vec<_> = bars
                .iter()
                .filter(|b| &b.session < cutoff)
                .cloned()
                .collect();
            let test: Vec<_> = bars
                .iter()
                .filter(|b| &b.session >= cutoff)
                .cloned()
                .collect();
            let a = simulation::run(candidate, &train, config).map_err(anyhow::Error::msg)?;
            let b = simulation::run(candidate, &test, config).map_err(anyhow::Error::msg)?;
            let bench = simulation::run(baseline, &test, config).map_err(anyhow::Error::msg)?;
            if b.equity
                .iter()
                .map(|p| p.at)
                .ne(bench.equity.iter().map(|p| p.at))
                || b.returns.len() != bench.returns.len()
            {
                bail!("candidate/baseline evaluation timestamps are not aligned");
            }
            let excess: Vec<_> = b
                .returns
                .iter()
                .zip(&bench.returns)
                .map(|(a, b)| a - b)
                .collect();
            let psr = statistics::probabilistic_sharpe(&excess, 0.).ok();
            Ok(
                json!({"schema":"diagnostic-validation/1","experiment":experiment,"attempt":attempt,"dataset":dataset,"data_basis":manifest.availability_basis,"candidate_digest":identity("strategy/1",candidate).map_err(anyhow::Error::msg)?,"baseline_digest":identity("strategy/1",baseline).map_err(anyhow::Error::msg)?,"split_at":cutoff,"train":statistics::summarize(&a.returns).map_err(anyhow::Error::msg)?,"test":statistics::summarize(&b.returns).map_err(anyhow::Error::msg)?,"benchmark":statistics::summarize(&bench.returns).map_err(anyhow::Error::msg)?,"iid_psr_excess_diagnostic":psr,"conclusion":"INCONCLUSIVE","qualified":false,"live_eligible":false,"limitations":["Diagnostic chronological split; no sealed holdout or approved inferential policy.","Candidate selection/search history is not corrected by this report.","Effective sample/dependence and original-provider vintages not independently qualified.","Cold-start indicators at split boundary; no forbidden carryover, reduced effective history."],"generated_at":now()}),
            )
        })();
        match calculated {
            Ok(report) => {
                let hash = self
                    .store
                    .publish(&canonical(&report).map_err(anyhow::Error::msg)?)?;
                self.registry.finish_attempt(&attempt, Ok(&json!({"report_hash":hash,"conclusion":"INCONCLUSIVE","qualified":false}))).await?;
                self.store.index(
                    "reports",
                    &hash,
                    &canonical(&report).map_err(anyhow::Error::msg)?,
                )?;
                Ok(report)
            }
            Err(error) => {
                self.registry
                    .finish_attempt(&attempt, Err(&error.to_string()))
                    .await?;
                Err(error)
            }
        }
    }
}
#[allow(dead_code)]
fn _manifest_contract(_: DatasetManifest) {}
