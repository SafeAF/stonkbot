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
use std::{
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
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
    /// Re-normalize one retained source-capture claim without transport or debit.
    SourceRecover {
        capture: String,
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
fn source_bytes(path: &Path, maximum_bytes: usize) -> Result<Vec<u8>> {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        // Linux O_NOFOLLOW | O_NONBLOCK: reject special files after opening
        // without waiting for a FIFO writer or following a mutable symlink.
        .custom_flags(0o400000 | 0o4000)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > maximum_bytes as u64 {
        bail!("source raw object is not a regular file within its frozen byte budget");
    }
    let mut bytes = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take(maximum_bytes as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > maximum_bytes {
        bail!("source raw object exceeds its frozen byte budget");
    }
    Ok(bytes)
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
async fn recover_source(s: &Service, evidence: &EvidenceStore, artifact: &str) -> Result<Value> {
    let (database, actor): (String, String) =
        sqlx::query_as("SELECT current_database()::text,session_user::text")
            .fetch_one(s.registry.pool())
            .await?;
    if database == "kerrco_quant_protected" && actor != "kerrco_source" {
        bail!("retained source recovery requires the actual isolated kerrco_source login");
    }
    let capture = evidence.retained_source_capture(artifact).await?;
    let request: SourceRequest = serde_json::from_value(capture.request.clone())?;
    if request.provider() != capture.provider {
        bail!("retained source provider differs from original request");
    }
    let checked_at = store::now();
    // This deliberately precedes reading raw bytes or any reuse response.
    request.validate_retained(capture.captured_at, checked_at)?;
    request.validate_retained(capture.request_debited_at_floor_seconds, checked_at)?;
    let mut proof = json!({"schema":"retained-source-normalization-recovery/2",
        "capture_artifact":capture.artifact_id,"request_id":capture.request_id,
        "raw_hash":capture.raw_hash,"captured_at":capture.captured_at,
        "request_debited_at_floor_seconds":capture.request_debited_at_floor_seconds,
        "request_content_hash":digest(&canonical(&capture.request).map_err(anyhow::Error::msg)?),
        "runner_id":s.build_digest,"normalizer_id":external_sources::normalizer_id()?,
        "origin_evidence":"retained_artifact_transport_claim_unverified",
        "capture_time_basis":"retained_capture_claim_original_time",
        "availability_basis":"capture_only","actual_transport":false,
        "additional_provider_requests":0,"source_debits_added":0,
        "current_rights_policy":"revalidate_before_raw_read_and_every_reuse",
        "qualified":false,"live_eligible":false});
    let bytes = match source_bytes(
        &s.store.root.join("objects").join(&capture.raw_hash),
        request.limit(),
    )
    .and_then(|bytes| {
        if digest(&bytes) != capture.raw_hash {
            bail!("source raw object checksum differs");
        }
        Ok(bytes)
    }) {
        Ok(bytes) => bytes,
        Err(_) => {
            proof["outcome"] = json!("retained_raw_object_unavailable_corrupt_or_oversized");
            let (id, reused) = evidence.publish_source_recovery(&proof).await?;
            s.store
                .publish(&canonical(&proof).map_err(anyhow::Error::msg)?)?;
            bail!("retained source raw object unavailable, corrupt or oversized; recovery_artifact_id={id} reused={reused}; no provider request or debit");
        }
    };
    // Recompute even on repeats: a research-authored recovery artifact cannot
    // substitute a different dataset under this fixed program's identity.
    let dataset = match external_sources::normalize_retained(
        &request,
        &bytes,
        capture.captured_at,
        checked_at,
    ) {
        Ok(dataset) => dataset,
        Err(_) => {
            proof["outcome"] = json!("normalization_rejected_retained_bytes");
            let (id, reused) = evidence.publish_source_recovery(&proof).await?;
            s.store
                .publish(&canonical(&proof).map_err(anyhow::Error::msg)?)?;
            bail!("retained source normalization rejected; recovery_artifact_id={id} reused={reused}; no provider request or debit");
        }
    };
    let result = save_temporal(s, evidence, &dataset).await?;
    proof["outcome"] = json!("recovered_offline");
    proof["normalization_result"] = result.clone();
    let (id, reused) = evidence.publish_source_recovery(&proof).await?;
    let object = s
        .store
        .publish(&canonical(&proof).map_err(anyhow::Error::msg)?)?;
    Ok(
        json!({"recovery_artifact_id":id,"recovery_object_hash":object,"reused":reused,
        "normalization_recomputed":true,"rights_checked_at":checked_at,
        "capture_artifact":capture.artifact_id,"request_id":capture.request_id,
        "raw_hash":capture.raw_hash,"captured_at":capture.captured_at,
        "runner_id":s.build_digest,"normalizer_id":external_sources::normalizer_id()?,
        "request_debited_at_floor_seconds":capture.request_debited_at_floor_seconds,
        "origin_evidence":"retained_artifact_transport_claim_unverified",
        "actual_transport":false,"additional_provider_requests":0,"source_debits_added":0,
        "availability_basis":"capture_only","result":result,"qualified":false,"live_eligible":false}),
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
            request.validate_retained(captured_at, store::now())?;
            let bytes = source_bytes(&raw, request.limit())?;
            let dataset =
                external_sources::normalize_retained(&request, &bytes, captured_at, store::now())?;
            s.store.publish(&bytes)?;
            let mut receipt = save_temporal(s, &evidence, &dataset).await?;
            receipt["actual_transport"] = false.into();
            receipt["capture_time_basis"] = "operator_declared_local_import".into();
            receipt
        }
        Command::SourceRecover { capture } => recover_source(s, &evidence, &capture).await?,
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
