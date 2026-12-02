//! Explicit fixed-source capture and exact offline extraction. Source values
//! remain in private objects; stdout contains only immutable metadata/counts.
use crate::{
    research_sources::{self, CaptureRequest, Extraction, NativeTransport, Transport},
    service::Service,
    store,
};
use anyhow::{bail, Result};
use clap::Subcommand;
use quant_app::evidence::EvidenceStore;
use quant_core::{
    identity::{canonical, valid_digest},
    research_series::{
        self, AsOfRequest, Availability, FeatureRequest, SeriesCapture, SeriesDataset,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum Command {
    Capture {
        input: PathBuf,
    },
    Extract {
        input: PathBuf,
        #[arg(long)]
        review_evidence: Option<PathBuf>,
    },
    Import {
        input: PathBuf,
        #[arg(long)]
        raw: PathBuf,
        #[arg(long)]
        captured_at: i64,
        #[arg(long)]
        review_evidence: Option<PathBuf>,
    },
    Merge {
        datasets: Vec<String>,
    },
    AsOf {
        input: PathBuf,
    },
    Features {
        input: PathBuf,
    },
    Show {
        dataset: String,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureArtifact {
    pub schema: String,
    pub request_id: String,
    pub request: CaptureRequest,
    pub raw_hash: String,
    pub captured_at: i64,
    pub runner_id: String,
    pub endpoint_provider: research_series::Provider,
    pub budget_pool: String,
    pub origin: String,
    pub actual_transport: bool,
    pub qualified: bool,
    pub live_eligible: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportInput {
    schema: String,
    request: CaptureRequest,
    extraction: Extraction,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtractInput {
    schema: String,
    capture_artifact: String,
    extraction: Extraction,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AsOfInput {
    schema: String,
    dataset_artifact: String,
    request: AsOfRequest,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FeatureInput {
    schema: String,
    dataset_artifact: String,
    request: FeatureRequest,
}
fn load<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    store::json(&store::read_bounded_limit(path, 262144)?)
}
async fn source_principal(s: &Service) -> Result<i64> {
    let (database,actor,now):(String,String,i64)=sqlx::query_as("SELECT current_database()::text,session_user::text,floor(extract(epoch FROM clock_timestamp()))::bigint").fetch_one(s.registry.pool()).await?;
    if database == "kerrco_quant_protected" && actor != "kerrco_source" {
        bail!("source capture/extraction requires actual isolated kerrco_source login");
    }
    Ok(now)
}
pub(crate) async fn capture_with_transport(
    s: &Service,
    request: &CaptureRequest,
    transport: &dyn Transport,
) -> Result<Value> {
    let now = source_principal(s).await?;
    request.validate_transport(now)?;
    // Admission covers the complete finite 30-second request and prevents a
    // response from silently crossing its explicitly frozen daily window.
    let evidence = EvidenceStore::new(s.registry.pool().clone());
    let request_id = evidence
        .reserve_source(request.budget_pool(), &serde_json::to_value(request)?)
        .await?;
    if request.id()? != request_id {
        bail!("source request/debit identity differs");
    }
    // The irreversible shared pool debit is committed before any transport.
    let bytes = match research_sources::fetch(request, transport).await {
        Ok(bytes) => bytes,
        Err(_) => {
            evidence.publish("research_source_capture",&json!({"schema":"research-source-capture-failure/1","request_id":request_id,"request":request,"failure":"transport_or_body_budget_failed","actual_transport":transport.actual_transport(),"allowance_refunded":false,"qualified":false,"live_eligible":false})).await?;
            bail!("fixed source capture failed; request_id={request_id}; allowance retained and no automatic retry");
        }
    };
    let captured_at = store::now();
    if request.validate(captured_at, captured_at).is_err() {
        evidence.publish("research_source_capture",&json!({"schema":"research-source-capture-failure/1","request_id":request_id,"request":request,"failure":"rights_or_window_expired_before_retention","actual_transport":transport.actual_transport(),"allowance_refunded":false,"qualified":false,"live_eligible":false})).await?;
        bail!("source rights/window expired before retention; request_id={request_id}; allowance retained");
    }
    let raw_hash = s.store.publish(&bytes)?;
    let capture = CaptureArtifact {
        schema: "research-source-capture/1".into(),
        request_id: request_id.clone(),
        request: request.clone(),
        raw_hash: raw_hash.clone(),
        captured_at,
        runner_id: s.build_digest.clone(),
        endpoint_provider: request.provider(),
        budget_pool: request.budget_pool().into(),
        origin: "application_transport_claim_unverified".into(),
        actual_transport: transport.actual_transport(),
        qualified: false,
        live_eligible: false,
    };
    let artifact = evidence
        .publish("research_source_capture", &capture)
        .await?;
    let object = s
        .store
        .publish(&canonical(&capture).map_err(anyhow::Error::msg)?)?;
    Ok(
        json!({"schema":"research-source-capture-receipt/1","capture_artifact":artifact,"capture_object_hash":object,"request_id":request_id,"raw_hash":raw_hash,"captured_at":captured_at,"bytes":bytes.len(),"endpoint_provider":request.provider(),"budget_pool":request.budget_pool(),"origin_evidence":"application_transport_claim_unverified","actual_transport":transport.actual_transport(),"allowance_refunded":false,"ai_use_permitted":false,"qualified":false,"live_eligible":false}),
    )
}
fn publish_review(s: &Service, path: Option<&Path>) -> Result<()> {
    if let Some(path) = path {
        s.store.publish(&store::read_bounded_limit(path, 262144)?)?;
    }
    Ok(())
}
fn verify_reviews(s: &Service, dataset: &SeriesDataset) -> Result<()> {
    for row in &dataset.observations {
        if let Availability::AttestedArchiveDay { evidence_hash, .. } = &row.availability {
            s.store.object_with_limit(evidence_hash, 262144)?;
        }
    }
    Ok(())
}
async fn save_dataset(
    s: &Service,
    evidence: &EvidenceStore,
    dataset: &SeriesDataset,
) -> Result<Value> {
    let id = dataset.id(store::now()).map_err(anyhow::Error::msg)?;
    verify_reviews(s, dataset)?;
    for capture in &dataset.captures {
        s.store
            .object_with_limit(&capture.raw_hash, 4 * 1024 * 1024)?;
    }
    let object = s
        .store
        .publish(&canonical(dataset).map_err(anyhow::Error::msg)?)?;
    let artifact = evidence.publish("research_series_dataset", dataset).await?;
    Ok(
        json!({"schema":"research-series-dataset-receipt/1","artifact_id":artifact,"dataset_id":id,"object_hash":object,"captures":dataset.captures.len(),"observations":dataset.observations.len(),"source_hashes":dataset.captures.iter().map(|c|&c.raw_hash).collect::<Vec<_>>(),"historical_availability_reconstructed":dataset.observations.iter().any(|r|matches!(r.availability,Availability::AttestedArchiveDay{..})),"ai_use_permitted":false,"source_text_quarantined":true,"original_publication_proven":false,"qualified":false,"live_eligible":false}),
    )
}
async fn dataset(s: &Service, evidence: &EvidenceStore, id: &str) -> Result<SeriesDataset> {
    if !valid_digest(id) {
        bail!("invalid series artifact identity");
    }
    // Resolve only the immutable rights/capture metadata first. Expired or
    // AI-enabled declarations fail before loading source values/objects.
    let metadata:Value=sqlx::query_scalar("SELECT payload#>'{content,captures}' FROM quant.evidence_artifacts WHERE id=$1 AND kind='research_series_dataset'").bind(id).fetch_one(s.registry.pool()).await?;
    let captures: Vec<SeriesCapture> = serde_json::from_value(metadata)?;
    if captures.is_empty() || captures.len() > 32 {
        bail!("invalid source capture metadata bounds");
    }
    for capture in &captures {
        capture.validate(store::now()).map_err(anyhow::Error::msg)?;
    }
    let value: SeriesDataset = evidence.load(id, "research_series_dataset").await?;
    value.validate(store::now()).map_err(anyhow::Error::msg)?;
    verify_reviews(s, &value)?;
    for capture in &value.captures {
        s.store
            .object_with_limit(&capture.raw_hash, 4 * 1024 * 1024)?;
    }
    Ok(value)
}
struct ExtractionContext<'a> {
    request: &'a CaptureRequest,
    selection: &'a Extraction,
    bytes: &'a [u8],
    captured_at: i64,
    origin: &'a str,
    capture_artifact: Option<&'a str>,
}
async fn extract_save(
    s: &Service,
    evidence: &EvidenceStore,
    context: ExtractionContext<'_>,
) -> Result<Value> {
    let raw_hash = s.store.publish(context.bytes)?;
    let mut proof = json!({"schema":"research-source-extraction-proof/1","request":context.request,"extraction":context.selection,"raw_hash":raw_hash,"captured_at":context.captured_at,"capture_artifact":context.capture_artifact,"origin_evidence":context.origin,"runner_id":s.build_digest,"normalizer_id":research_sources::normalizer_id()?,"actual_transport":false,"source_debits_added":0,"original_publication_proven":false,"qualified":false,"live_eligible":false});
    let normalized = match research_sources::extract(
        context.request,
        context.selection,
        context.bytes,
        context.captured_at,
        store::now(),
        context.origin,
    ) {
        Ok(value) => value,
        Err(_) => {
            proof["outcome"] = json!("extraction_rejected");
            let artifact = evidence.publish("research_source_capture", &proof).await?;
            s.store
                .publish(&canonical(&proof).map_err(anyhow::Error::msg)?)?;
            bail!("source extraction rejected; retained proof={artifact}; no provider request or new debit");
        }
    };
    let mut receipt = save_dataset(s, evidence, &normalized).await?;
    proof["outcome"] = json!("extracted_offline");
    proof["result"] = receipt.clone();
    let artifact = evidence.publish("research_source_capture", &proof).await?;
    let object = s
        .store
        .publish(&canonical(&proof).map_err(anyhow::Error::msg)?)?;
    receipt["extraction_proof"] = json!(artifact);
    receipt["extraction_proof_hash"] = json!(object);
    receipt["runner_id"] = json!(s.build_digest);
    receipt["normalizer_id"] = json!(research_sources::normalizer_id()?);
    receipt["actual_transport"] = json!(false);
    receipt["source_debits_added"] = json!(0);
    receipt["origin_evidence"] = json!(context.origin);
    Ok(receipt)
}
pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    let evidence = EvidenceStore::new(s.registry.pool().clone());
    match command {
        Command::Capture { input } => {
            capture_with_transport(s, &load::<CaptureRequest>(&input)?, &NativeTransport).await
        }
        Command::Import {
            input,
            raw,
            captured_at,
            review_evidence,
        } => {
            let input: ImportInput = load(&input)?;
            if input.schema != "research-source-import/1" {
                bail!("invalid source import schema");
            }
            input.request.validate(captured_at, store::now())?;
            publish_review(s, review_evidence.as_deref())?;
            let bytes = store::read_bounded_limit(&raw, input.request.maximum_bytes as u64)?;
            extract_save(
                s,
                &evidence,
                ExtractionContext {
                    request: &input.request,
                    selection: &input.extraction,
                    bytes: &bytes,
                    captured_at,
                    origin: "operator_declared_local_import",
                    capture_artifact: None,
                },
            )
            .await
        }
        Command::Extract {
            input,
            review_evidence,
        } => {
            source_principal(s).await?;
            let input: ExtractInput = load(&input)?;
            if input.schema != "research-source-extract/1" {
                bail!("invalid retained extraction schema");
            }
            let capture: CaptureArtifact = evidence
                .load(&input.capture_artifact, "research_source_capture")
                .await?;
            capture
                .request
                .validate(capture.captured_at, store::now())?;
            if capture.schema != "research-source-capture/1"
                || capture.endpoint_provider != capture.request.provider()
                || capture.budget_pool != capture.request.budget_pool()
                || capture.origin != "application_transport_claim_unverified"
                || capture.qualified
                || capture.live_eligible
                || capture.request.id()? != capture.request_id
                || !valid_digest(&capture.raw_hash)
                || !valid_digest(&capture.runner_id)
            {
                bail!("invalid retained capture/request identity");
            }
            let (provider,request,debited):(String,Value,i64)=sqlx::query_as("SELECT provider,request,floor(extract(epoch FROM created_at))::bigint FROM quant.evidence_source_requests WHERE id=$1").bind(&capture.request_id).fetch_one(s.registry.pool()).await?;
            if provider != capture.budget_pool
                || canonical(&request).map_err(anyhow::Error::msg)?
                    != canonical(&capture.request).map_err(anyhow::Error::msg)?
                || capture.captured_at < debited
            {
                bail!("retained capture differs from immutable original debit or predates it");
            }
            capture.request.validate(debited, store::now())?;
            publish_review(s, review_evidence.as_deref())?;
            let bytes = s
                .store
                .object_with_limit(&capture.raw_hash, capture.request.maximum_bytes)?;
            let mut receipt = extract_save(
                s,
                &evidence,
                ExtractionContext {
                    request: &capture.request,
                    selection: &input.extraction,
                    bytes: &bytes,
                    captured_at: capture.captured_at,
                    origin: "application_transport_claim_unverified",
                    capture_artifact: Some(&input.capture_artifact),
                },
            )
            .await?;
            receipt["capture_artifact"] = json!(input.capture_artifact);
            receipt["normalization_recomputed"] = json!(true);
            receipt["origin_evidence"] = json!(capture.origin);
            Ok(receipt)
        }
        Command::Merge { datasets } => {
            if datasets.is_empty() || datasets.len() > 32 {
                bail!("merge requires 1..32 explicit dataset artifact identities");
            }
            let mut inputs = Vec::new();
            let mut bytes = 0usize;
            for id in datasets {
                let value = dataset(s, &evidence, &id).await?;
                bytes = bytes
                    .checked_add(canonical(&value).map_err(anyhow::Error::msg)?.len())
                    .ok_or_else(|| anyhow::anyhow!("merge byte bound overflow"))?;
                if bytes > 32 * 1024 * 1024 {
                    bail!("merged input datasets exceed 32 MiB admission bound");
                }
                inputs.push(value);
            }
            save_dataset(
                s,
                &evidence,
                &SeriesDataset::merge(&inputs, store::now()).map_err(anyhow::Error::msg)?,
            )
            .await
        }
        Command::Show { dataset: id } => {
            save_dataset(s, &evidence, &dataset(s, &evidence, &id).await?).await
        }
        Command::AsOf { input } => {
            let input: AsOfInput = load(&input)?;
            if input.schema != "research-series-as-of-input/1" {
                bail!("invalid as-of input schema");
            }
            let dataset = dataset(s, &evidence, &input.dataset_artifact).await?;
            let snapshot = research_series::as_of(&dataset, &input.request, store::now())
                .map_err(anyhow::Error::msg)?;
            let object = s
                .store
                .publish(&canonical(&snapshot).map_err(anyhow::Error::msg)?)?;
            let artifact = evidence.publish("research_series_as_of", &snapshot).await?;
            Ok(
                json!({"schema":"research-series-as-of-receipt/1","artifact_id":artifact,"object_hash":object,"dataset_id":snapshot.dataset_id,"decision_at":snapshot.decision_at,"values":snapshot.values.len(),"usable_values":snapshot.values.iter().filter(|r|r.state==research_series::ValueState::Value).count(),"ai_use_permitted":false,"source_text_quarantined":true,"original_publication_proven":false,"qualified":false,"live_eligible":false}),
            )
        }
        Command::Features { input } => {
            let input: FeatureInput = load(&input)?;
            if input.schema != "research-series-feature-input/1" {
                bail!("invalid feature input schema");
            }
            let dataset = dataset(s, &evidence, &input.dataset_artifact).await?;
            let snapshot = research_series::feature(&dataset, &input.request, store::now())
                .map_err(anyhow::Error::msg)?;
            let object = s
                .store
                .publish(&canonical(&snapshot).map_err(anyhow::Error::msg)?)?;
            let artifact = evidence
                .publish("research_series_features", &snapshot)
                .await?;
            Ok(
                json!({"schema":"research-series-feature-receipt/1","artifact_id":artifact,"object_hash":object,"dataset_id":snapshot.dataset_id,"state":snapshot.state,"ai_use_permitted":false,"qualified":false,"live_eligible":false}),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quant_core::identity::digest;
    use quant_core::temporal::SourceRights;
    use std::{
        future::Future,
        pin::Pin,
        sync::atomic::{AtomicUsize, Ordering},
    };
    struct Mock {
        calls: AtomicUsize,
    }
    impl Transport for Mock {
        fn get<'a>(
            &'a self,
            _: &'a CaptureRequest,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + 'a>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(br#"{"synthetic":true}"#.to_vec()) })
        }
        fn actual_transport(&self) -> bool {
            false
        }
    }
    #[tokio::test]
    #[ignore = "requires dedicated disposable PostgreSQL; no external transport"]
    async fn postgres_research_source_shared_debit_before_mock_transport_and_no_retry() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").expect("test database URL");
        let state = std::env::temp_dir().join(format!("kerrco-series-{}", store::unique()));
        let service = Service::new(store::Store::open(&state).unwrap(), &url)
            .await
            .unwrap();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(service.registry.pool())
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        let now = store::now();
        let request = CaptureRequest {
            schema: "research-source-request/1".into(),
            source: research_sources::Source::SecCompanyfacts {
                cik: "0000000001".into(),
            },
            capture_window_start: now / 86400 * 86400,
            user_agent: "Synthetic source test tests@example.invalid".into(),
            rights: SourceRights {
                schema: "external-source-rights/1".into(),
                reference: format!("owned synthetic {}", store::unique()),
                asserted_by: "synthetic test".into(),
                expires_at: now + 3600,
                storage: true,
                research: true,
                ai_use: false,
                redistribution: false,
            },
            maximum_bytes: 4096,
        };
        let transport = Mock {
            calls: AtomicUsize::new(0),
        };
        let first = capture_with_transport(&service, &request, &transport)
            .await
            .unwrap();
        assert_eq!(first["actual_transport"], false);
        assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
        assert!(capture_with_transport(&service, &request, &transport)
            .await
            .is_err());
        assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM quant.evidence_source_requests WHERE id=$1 AND provider='sec_submissions'").bind(request.id().unwrap()).fetch_one(service.registry.pool()).await.unwrap();
        assert_eq!(count, 1);
        let saved: CaptureArtifact = EvidenceStore::new(service.registry.pool().clone())
            .load(
                first["capture_artifact"].as_str().unwrap(),
                "research_source_capture",
            )
            .await
            .unwrap();
        assert_eq!(saved.raw_hash, digest(br#"{"synthetic":true}"#));
        assert!(!saved.actual_transport);
        std::fs::remove_dir_all(state).unwrap();
    }
}
