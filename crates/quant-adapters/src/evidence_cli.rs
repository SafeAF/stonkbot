//! Executable exploratory evidence workflows. Licensing-sensitive source values
//! stay in local artifacts; CLI receipts expose identities/counts, not raw text.
use crate::{
    external_sources::{self, SourceRequest},
    service::Service,
    store::{self, read_bounded},
};
use anyhow::{bail, Context, Result};
use clap::Subcommand;
use quant_app::evidence::{CalibrationStart, EvidenceStore};
use quant_core::{
    calibration::{self, CalibrationPlan, CalibrationReport},
    features::{self, FeatureRequest},
    identity::{canonical, digest, identity},
    temporal::{MonitorEvent, ProspectivePlan, TemporalDataset},
};
use serde_json::{json, Value};
use std::path::PathBuf;
#[derive(Subcommand)]
pub enum Command {
    List,
    CalibrationRegister {
        input: PathBuf,
    },
    CalibrationRun {
        id: String,
    },
    CalibrationShow {
        artifact: String,
    },
    TemporalImport {
        input: PathBuf,
        #[arg(long)]
        source: Vec<PathBuf>,
    },
    TemporalAsOf {
        id: String,
        #[arg(long)]
        decision_at: i64,
        #[arg(long)]
        maximum_age: i64,
        #[arg(long, default_value_t = false)]
        for_ai: bool,
    },
    SourceFetch {
        input: PathBuf,
    },
    SourceImport {
        input: PathBuf,
        #[arg(long)]
        raw: PathBuf,
        #[arg(long)]
        captured_at: i64,
    },
    MonitorRegister {
        input: PathBuf,
    },
    MonitorEvent {
        id: String,
        #[arg(long)]
        expected_version: i64,
        input: PathBuf,
    },
    MonitorShow {
        id: String,
    },
    Features {
        input: PathBuf,
    },
}
fn load<T: serde::de::DeserializeOwned>(p: &std::path::Path) -> Result<T> {
    store::json(&read_bounded(p)?)
}
async fn save_temporal(
    s: &Service,
    evidence: &EvidenceStore,
    dataset: &TemporalDataset,
) -> Result<Value> {
    let now = store::now();
    let dataset_id = dataset.id(now).map_err(anyhow::Error::msg)?;
    for hash in &dataset.raw_source_hashes {
        s.store.object(hash)?;
    }
    let artifact = evidence.publish("temporal_dataset", dataset).await?;
    let object = s
        .store
        .publish(&canonical(dataset).map_err(anyhow::Error::msg)?)?;
    Ok(
        json!({"artifact_id":artifact,"dataset_id":dataset_id,"object_hash":object,"source":dataset.source,"records":dataset.records.len(),"source_hashes":dataset.raw_source_hashes,"ai_use_permitted":dataset.rights.ai_use,"source_text_quarantined":true,"qualified":false,"live_eligible":false}),
    )
}
pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    let evidence = EvidenceStore::new(s.registry.pool().clone());
    Ok(match command {
        Command::List => json!({"artifacts":evidence.list().await?}),
        Command::CalibrationRegister { input } => {
            let plan: CalibrationPlan = load(&input)?;
            let id = evidence.register_calibration(&plan).await?;
            json!({"plan_id":id,"complete_program_identity":plan.program.id().map_err(anyhow::Error::msg)?,"runner_id":calibration::runner_id().map_err(anyhow::Error::msg)?,"calibration_worlds":plan.calibration_seeds.len()*2,"final_worlds":plan.final_seeds.len()*2,"frozen_before_execution":true,"qualified":false,"live_eligible":false})
        }
        Command::CalibrationRun { id } => match evidence.begin_calibration(&id).await? {
            CalibrationStart::Completed(receipt) => receipt,
            CalibrationStart::Ready(plan) => {
                let report = tokio::task::spawn_blocking(move || calibration::run(&plan))
                    .await?
                    .map_err(anyhow::Error::msg)?;
                let artifact = evidence.finish_calibration(&report).await?;
                let object = s
                    .store
                    .publish(&canonical(&report).map_err(anyhow::Error::msg)?)?;
                json!({"artifact_id":artifact,"report_hash":object,"report":report,"reused":false})
            }
        },
        Command::CalibrationShow { artifact } => {
            let report: CalibrationReport = evidence.load(&artifact, "calibration_report").await?;
            json!({"artifact_id":artifact,"report":report,"content_checksum_verified":true,"qualified":false,"live_eligible":false})
        }
        Command::TemporalImport { input, source } => {
            let dataset: TemporalDataset = load(&input)?;
            dataset.validate(store::now()).map_err(anyhow::Error::msg)?;
            for path in source {
                let bytes = read_bounded(&path)?;
                let hash = digest(&bytes);
                if !dataset.raw_source_hashes.contains(&hash) {
                    bail!("provided source bytes do not match frozen raw hash set");
                }
                s.store.publish(&bytes)?;
            }
            save_temporal(s, &evidence, &dataset).await?
        }
        Command::TemporalAsOf {
            id,
            decision_at,
            maximum_age,
            for_ai,
        } => {
            let dataset: TemporalDataset = evidence.load(&id, "temporal_dataset").await?;
            for hash in &dataset.raw_source_hashes {
                s.store.object(hash)?;
            }
            let values = dataset
                .as_of(decision_at, maximum_age, store::now(), for_ai)
                .map_err(anyhow::Error::msg)?;
            let snapshot = json!({"schema":"temporal-as-of-snapshot/1","dataset_artifact_id":id,"dataset_id":dataset.id(store::now()).map_err(anyhow::Error::msg)?,"decision_at":decision_at,"maximum_age":maximum_age,"for_ai":for_ai,"values":values,"qualified":false,"live_eligible":false});
            let artifact = evidence.publish("temporal_as_of", &snapshot).await?;
            let object = s
                .store
                .publish(&canonical(&snapshot).map_err(anyhow::Error::msg)?)?;
            json!({"artifact_id":artifact,"snapshot_hash":object,"records":values.len(),"quarantined_text_excluded":true,"qualified":false,"live_eligible":false})
        }
        Command::SourceFetch { input } => {
            let (database, actor): (String, String) =
                sqlx::query_as("SELECT current_database()::text,session_user::text")
                    .fetch_one(s.registry.pool())
                    .await?;
            if database == "kerrco_quant_protected" && actor != "kerrco_source" {
                bail!("external transport requires the actual isolated kerrco_source login");
            }
            let request: SourceRequest = load(&input)?;
            request.validate(store::now())?;
            let request_id = evidence
                .reserve_source(request.provider(), &serde_json::to_value(&request)?)
                .await?;
            let bytes = external_sources::fetch(&request).await?;
            let captured = store::now();
            request.validate(captured)?;
            let raw_hash = s.store.publish(&bytes)?;
            evidence.publish("source_acquisition", &json!({"schema":"fixed-source-capture/1","request_id":request_id,"raw_hash":raw_hash,"captured_at":captured,"actual_transport":true,"normalization_state":"captured_before_normalization","qualified":false,"live_eligible":false})).await?;
            let dataset = external_sources::normalize(&request, &bytes, captured)
                .with_context(|| format!("source normalization failed; retained raw_hash={raw_hash} captured_at={captured}; no automatic retry"))?;
            let mut receipt = save_temporal(s, &evidence, &dataset).await?;
            receipt["request_id"] = request_id.into();
            receipt["raw_hash"] = raw_hash.into();
            receipt["captured_at"] = captured.into();
            receipt["actual_transport"] = true.into();
            evidence.publish("source_acquisition", &receipt).await?;
            receipt
        }
        Command::SourceImport {
            input,
            raw,
            captured_at,
        } => {
            let request: SourceRequest = load(&input)?;
            request.validate(store::now())?;
            if captured_at > store::now() {
                bail!("source capture cannot be in the future");
            }
            let bytes = read_bounded(&raw)?;
            let dataset = external_sources::normalize(&request, &bytes, captured_at)?;
            s.store.publish(&bytes)?;
            let mut receipt = save_temporal(s, &evidence, &dataset).await?;
            receipt["actual_transport"] = false.into();
            receipt["capture_time_basis"] = "operator_declared_local_import".into();
            receipt
        }
        Command::MonitorRegister { input } => {
            let plan: ProspectivePlan = load(&input)?;
            let id = evidence.register_monitor(&plan).await?;
            json!({"plan_id":id,"planned_looks":plan.looks.len(),"frozen_before_first_look":true,"qualified":false,"live_eligible":false})
        }
        Command::MonitorEvent {
            id,
            expected_version,
            input,
        } => {
            let event: MonitorEvent = load(&input)?;
            let (version, snapshot) = evidence
                .monitor_event(&id, expected_version, &event)
                .await?;
            let artifact = evidence.publish("monitor_snapshot", &snapshot).await?;
            s.store
                .publish(&canonical(&snapshot).map_err(anyhow::Error::msg)?)?;
            json!({"version":version,"artifact_id":artifact,"snapshot":snapshot})
        }
        Command::MonitorShow { id } => {
            let snapshot = evidence.monitor_snapshot(&id).await?;
            let artifact = evidence.publish("monitor_snapshot", &snapshot).await?;
            json!({"artifact_id":artifact,"snapshot":snapshot})
        }
        Command::Features { input } => {
            let request: FeatureRequest = load(&input)?;
            let (manifest, bars) = s.store.dataset(&request.dataset_id)?;
            manifest
                .license
                .validate(store::now())
                .map_err(anyhow::Error::msg)?;
            if request.frequency != manifest.frequency {
                bail!("feature frequency differs from dataset");
            }
            let snapshot = features::compute(&request, &bars).map_err(anyhow::Error::msg)?;
            let artifact = evidence.publish("ohlcv_features", &snapshot).await?;
            let object = s
                .store
                .publish(&canonical(&snapshot).map_err(anyhow::Error::msg)?)?;
            json!({"artifact_id":artifact,"snapshot_hash":object,"request_id":identity("ohlcv-feature-request/1",&request).map_err(anyhow::Error::msg)?,"observations":snapshot.observations,"qualified":false,"live_eligible":false})
        }
    })
}
