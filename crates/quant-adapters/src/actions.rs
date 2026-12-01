//! Audited action coverage for immutable acquired, unadjusted histories.
//!
//! An empty provider response is never an action-free certificate. This module
//! prepares evidence mechanically, then requires a separate explicit review.
use crate::{
    feeds::{AcquisitionOutput, FeedRequest, Provider},
    store::{json, now, Store},
};
use anyhow::{anyhow, bail, Result};
use chrono::{NaiveDate, TimeZone};
use chrono_tz::America::New_York;
use quant_core::{
    actions::{ActionKind, ActionReview, CorporateAction, CorporateActionStream},
    calendar::Calendar,
    data::{parse_date, DatasetInput},
    identity::{canonical, identity, valid_digest},
    ledger::{format_micros, parse_micros},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Row};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActionPage {
    pub request_ordinal: i32,
    pub raw_hash: String,
    pub received_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutsideScopeAction {
    pub source_id: String,
    pub source_hash: String,
    pub action_type: String,
    pub symbol: String,
    pub ex_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionProposal {
    pub schema: String,
    pub acquisition_id: String,
    pub acquisition_output_hash: String,
    pub dataset_id: String,
    pub input_hash: String,
    pub calendar_hash: String,
    pub provenance_hash: String,
    pub provider: Provider,
    pub symbols: Vec<String>,
    pub coverage_start: i64,
    pub coverage_end: i64,
    /// The endpoint filters process dates, not effective/ex dates.
    pub process_query_start: String,
    pub process_query_end: String,
    pub action_pages: Vec<ActionPage>,
    pub source_hashes: Vec<String>,
    pub events: Vec<CorporateAction>,
    pub outside_scope: Vec<OutsideScopeAction>,
    pub blockers: Vec<String>,
    pub limitations: Vec<String>,
}
impl ActionProposal {
    pub fn id(&self) -> Result<String> {
        identity("action-evidence-proposal/1", self).map_err(anyhow::Error::msg)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewAttestation {
    pub schema: String,
    pub proposal_id: String,
    pub reviewed_at: i64,
    pub reviewer: String,
    pub review_reference: String,
    pub process_date_coverage_reference: String,
    pub identity_continuity_reference: String,
    pub currency_reference: String,
    pub symbols: Vec<String>,
    pub coverage_start: i64,
    pub coverage_end: i64,
    /// Captured-only review deliberately makes neither completeness claim.
    pub coverage_basis: String,
    pub captured_records_reviewed: bool,
    pub knowledge_limitations_accepted: bool,
    pub effective_interval_complete_attested: bool,
    pub unsupported_actions_absent_attested: bool,
    pub corrected_history_acknowledged: bool,
}
impl ReviewAttestation {
    pub fn id(&self) -> Result<String> {
        identity("action-coverage-attestation/1", self).map_err(anyhow::Error::msg)
    }
    fn validate(&self, proposal: &ActionProposal, at: i64) -> Result<()> {
        if self.schema != "action-coverage-attestation/1"
            || self.proposal_id != proposal.id()?
            || self.reviewed_at
                < proposal
                    .action_pages
                    .iter()
                    .map(|p| p.received_at)
                    .max()
                    .unwrap_or(i64::MAX)
            || self.reviewed_at > at
            || self.symbols != proposal.symbols
            || self.coverage_start != proposal.coverage_start
            || self.coverage_end != proposal.coverage_end
            || !self.captured_records_reviewed
            || !self.corrected_history_acknowledged
            || [
                &self.reviewer,
                &self.review_reference,
                &self.process_date_coverage_reference,
                &self.identity_continuity_reference,
                &self.currency_reference,
            ]
            .iter()
            .any(|s| s.trim().is_empty() || s.len() > 2048 || s.chars().any(char::is_control))
        {
            bail!("action review must cover the exact proposal, interval, identity, currency and process-date limitations");
        }
        match self.coverage_basis.as_str() {
            "operator_attested_complete"
                if self.effective_interval_complete_attested
                    && self.unsupported_actions_absent_attested => {}
            "captured_provider_records_only"
                if !self.effective_interval_complete_attested
                    && !self.unsupported_actions_absent_attested
                    && self.knowledge_limitations_accepted => {}
            _ => bail!("coverage basis and explicit completeness attestations disagree"),
        }
        if !proposal.blockers.is_empty() {
            bail!(
                "unsupported or incomplete provider actions cannot be overridden by an attestation"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedActionEvidence {
    pub schema: String,
    pub proposal: ActionProposal,
    pub attestation: ReviewAttestation,
    pub stream: CorporateActionStream,
    pub qualified: bool,
    pub live_eligible: bool,
}
impl ReviewedActionEvidence {
    pub fn id(&self) -> Result<String> {
        identity("reviewed-action-evidence/1", self).map_err(anyhow::Error::msg)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Provenance {
    schema: String,
    acquisition_id: String,
    request: FeedRequest,
    pages: Vec<ProvenancePage>,
    input_hash: String,
    calendar_hash: String,
    qualified: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProvenancePage {
    cursor: crate::feeds::Cursor,
    raw_hash: String,
    received_at: i64,
}

/// Prepare a proposal from retained immutable acquisition receipts. This never
/// grants coverage, independent qualification, trading rights, or eligibility.
pub async fn prepare(
    pool: &PgPool,
    store: &Store,
    acquisition: &str,
    dataset: &str,
) -> Result<ActionProposal> {
    if !valid_digest(acquisition) || !valid_digest(dataset) {
        bail!("invalid acquisition/dataset identity");
    }
    crate::feeds::verify_normalization(pool, store, acquisition).await?;
    let row = sqlx::query("SELECT request,state,output_hash FROM quant.acquisitions WHERE id=$1")
        .bind(acquisition)
        .fetch_one(pool)
        .await?;
    if row.get::<String, _>("state") != "completed" {
        bail!("only completed acquisitions have action evidence");
    }
    let output_hash: String = row
        .try_get::<Option<String>, _>("output_hash")?
        .ok_or_else(|| anyhow!("completed acquisition is missing its output identity"))?;
    let request_value: Value = row.get("request");
    let request: FeedRequest = serde_json::from_value(request_value.clone())?;
    if request.id()? != acquisition {
        bail!("acquisition request identity mismatch");
    }
    if request.provider != Provider::Alpaca {
        bail!("action normalization currently supports Alpaca only");
    }
    let output: AcquisitionOutput = json(&store.object(&output_hash)?)?;
    if output.schema != "feed-output/1" || output.acquisition_id != acquisition || output.qualified
    {
        bail!("acquisition output identity or qualification mismatch");
    }
    let provenance: Provenance = json(&store.object(&output.provenance_hash)?)?;
    if provenance.schema != "feed-provenance/1"
        || provenance.acquisition_id != acquisition
        || serde_json::to_value(&provenance.request)? != request_value
        || provenance.input_hash != output.input_hash
        || provenance.calendar_hash != output.calendar_hash
        || provenance.qualified
    {
        bail!("acquisition provenance differs from frozen request/output");
    }
    let (manifest, bars) = store.dataset(dataset)?;
    let mut input: DatasetInput = json(&store.object(&output.input_hash)?)?;
    input.normalize(now()).map_err(anyhow::Error::msg)?;
    let calendar: Calendar = json(&store.object(&output.calendar_hash)?)?;
    calendar.validate(now()).map_err(anyhow::Error::msg)?;
    calendar
        .coverage(&bars, manifest.frequency, now())
        .map_err(anyhow::Error::msg)?;
    if manifest.raw_hash != output.input_hash
        || input.bars != bars
        || input.frequency != manifest.frequency
        || input.corporate_action_basis != manifest.corporate_action_basis
        || input.calendar_reference != manifest.calendar_reference
        || serde_json::to_value(&input.license)? != serde_json::to_value(&manifest.license)?
        || input.availability_basis != "provider_corrected_history"
        || manifest.availability_basis != "provider_corrected_history"
        || input.price_adjustment != "unadjusted"
        || manifest.price_adjustment != "unadjusted"
        || identity("feed-calendar/1", &calendar).map_err(anyhow::Error::msg)?
            != manifest.calendar_reference
    {
        bail!("dataset is not the exact unadjusted corrected-history acquisition output");
    }
    let saved_manifest: Value =
        sqlx::query_scalar("SELECT manifest FROM quant.datasets WHERE id=$1")
            .bind(dataset)
            .fetch_one(pool)
            .await?;
    if saved_manifest != serde_json::to_value(&manifest)? {
        bail!("registered dataset differs from immutable artifact");
    }
    let rows = sqlx::query("SELECT request_ordinal,cursor_in,raw_hash,received_at FROM quant.acquisition_pages WHERE acquisition_id=$1 AND accepted ORDER BY request_ordinal")
        .bind(acquisition).fetch_all(pool).await?;
    if rows.len() != provenance.pages.len()
        || rows.is_empty()
        || rows.len() > 1000
        || rows.len() > request.limits.max_pages as usize
    {
        bail!("page provenance does not match acquisition receipts");
    }
    let mut pages = vec![];
    for (row, p) in rows.iter().zip(&provenance.pages) {
        let cursor: Value = row.get("cursor_in");
        let hash: String = row.get("raw_hash");
        let received_at: i64 = row.get("received_at");
        if cursor != serde_json::to_value(&p.cursor)?
            || hash != p.raw_hash
            || received_at != p.received_at
        {
            bail!("raw page provenance differs from database receipt");
        }
        // Check every archived page, including calendar and bars, before accepting
        // the aggregate provenance as intact.
        let raw = store.object(&hash)?;
        if p.cursor.phase == "actions" {
            pages.push((
                ActionPage {
                    request_ordinal: row.get("request_ordinal"),
                    raw_hash: hash,
                    received_at,
                },
                raw,
            ));
        }
    }
    if pages.is_empty() {
        bail!("acquisition did not retain a corporate-action response");
    }
    let mut symbols = manifest.symbols.clone();
    symbols.sort();
    symbols.dedup();
    let mut requested = request.symbols.clone();
    requested.sort();
    if symbols != requested {
        bail!("acquisition and dataset symbols differ");
    }
    let mut source_hashes = vec![
        output_hash.clone(),
        output.input_hash.clone(),
        output.calendar_hash.clone(),
        output.provenance_hash.clone(),
    ];
    source_hashes.extend(pages.iter().map(|(p, _)| p.raw_hash.clone()));
    source_hashes.sort();
    source_hashes.dedup();
    let normalized = normalize_pages(
        &pages,
        &calendar,
        &symbols,
        manifest.earliest,
        manifest.latest,
    )?;
    Ok(ActionProposal{
        schema:"action-evidence-proposal/1".into(),acquisition_id:acquisition.into(),acquisition_output_hash:output_hash,
        dataset_id:dataset.into(),input_hash:output.input_hash,calendar_hash:output.calendar_hash,provenance_hash:output.provenance_hash,
        provider:request.provider,symbols,coverage_start:manifest.earliest,coverage_end:manifest.latest,
        process_query_start:request.start_date,process_query_end:request.end_date,
        action_pages:pages.into_iter().map(|(p,_)|p).collect(),source_hashes,events:normalized.events,
        outside_scope:normalized.outside_scope,blockers:normalized.blockers,
        limitations:vec![
            "Alpaca start/end select process_date, not effective/ex date. Empty responses and complete pagination cannot establish effective-date completeness.".into(),
            "Operator review must separately establish all supported actions and absence of unsupported events for the exact dataset interval and security identities.".into(),
            "Corrected history is hypothetical research evidence, not historical publication evidence or independent validation. Source pay dates have no observed credit time: gross USD cash becomes available at the next America/New_York midnight after the stated pay date as an explicit conservative modeling rule. Actual brokerage credit delays, withholding, fractional shares and due bills are unsupported.".into(),
        ],
    })
}

/// Review only after an operator has actually examined the proposal and cited
/// evidence. The database enforces the actual login identity independently.
pub async fn review(
    pool: &PgPool,
    store: &Store,
    proposal: &ActionProposal,
    attestation: &ReviewAttestation,
) -> Result<ReviewedActionEvidence> {
    let fresh = prepare(pool, store, &proposal.acquisition_id, &proposal.dataset_id).await?;
    if canonical(&fresh).map_err(anyhow::Error::msg)?
        != canonical(proposal).map_err(anyhow::Error::msg)?
    {
        bail!("proposal differs from recomputed retained acquisition evidence");
    }
    attestation.validate(&fresh, now())?;
    let stream = make_stream(&fresh, attestation)?;
    let (_, bars) = store.dataset(&fresh.dataset_id)?;
    stream
        .validate_for(&bars, &fresh.symbols)
        .map_err(anyhow::Error::msg)?;
    let evidence = ReviewedActionEvidence {
        schema: "reviewed-action-evidence/1".into(),
        proposal: fresh,
        attestation: attestation.clone(),
        stream,
        qualified: false,
        live_eligible: false,
    };
    let id = evidence.id()?;
    sqlx::query("SELECT quant.review_action_evidence($1,$2,$3)")
        .bind(&id)
        .bind(&evidence.proposal.dataset_id)
        .bind(serde_json::to_value(&evidence)?)
        .execute(pool)
        .await?;
    Ok(evidence)
}

fn make_stream(
    proposal: &ActionProposal,
    attestation: &ReviewAttestation,
) -> Result<CorporateActionStream> {
    let stream = CorporateActionStream {
        schema: "corporate-action-stream/1".into(),
        dataset_id: proposal.dataset_id.clone(),
        price_adjustment: "unadjusted".into(),
        availability_basis: "provider_corrected_history".into(),
        coverage_start: proposal.coverage_start,
        coverage_end: proposal.coverage_end,
        symbols: proposal.symbols.clone(),
        source_hashes: proposal.source_hashes.clone(),
        review: ActionReview {
            reviewed_at: attestation.reviewed_at,
            review_reference: format!("action-coverage-attestation/{}", attestation.id()?),
            identity_continuity_reference: attestation.identity_continuity_reference.clone(),
            coverage_basis: attestation.coverage_basis.clone(),
            knowledge_limitations_accepted: attestation.knowledge_limitations_accepted,
            supported_action_coverage_attested: attestation.effective_interval_complete_attested,
            unsupported_actions_absent_attested: attestation.unsupported_actions_absent_attested,
        },
        events: proposal.events.clone(),
    };
    Ok(stream)
}

/// Resolve a previously reviewed immutable record; return only a stream bound
/// to the caller's exact dataset. The service freezes this identity in the
/// experiment before replay and checks the record again before execution.
pub async fn load(
    pool: &PgPool,
    store: &Store,
    id: &str,
    dataset: &str,
) -> Result<ReviewedActionEvidence> {
    if !valid_digest(id) || !valid_digest(dataset) {
        bail!("invalid reviewed action evidence identity");
    }
    let value: Value = sqlx::query_scalar(
        "SELECT payload FROM quant.action_evidence WHERE id=$1 AND dataset_id=$2",
    )
    .bind(id)
    .bind(dataset)
    .fetch_one(pool)
    .await?;
    let evidence: ReviewedActionEvidence = serde_json::from_value(value)?;
    if evidence.schema != "reviewed-action-evidence/1"
        || evidence.id()? != id
        || evidence.qualified
        || evidence.live_eligible
        || evidence.stream.dataset_id != dataset
        || evidence.proposal.dataset_id != dataset
    {
        bail!("reviewed action evidence identity mismatch");
    }
    evidence.attestation.validate(&evidence.proposal, now())?;
    let fresh = prepare(pool, store, &evidence.proposal.acquisition_id, dataset).await?;
    if fresh.id()? != evidence.proposal.id()? {
        bail!("reviewed acquisition evidence differs from retained content");
    }
    let expected = make_stream(&evidence.proposal, &evidence.attestation)?;
    if canonical(&expected).map_err(anyhow::Error::msg)?
        != canonical(&evidence.stream).map_err(anyhow::Error::msg)?
    {
        bail!("reviewed action stream differs from its captured records and attestation");
    }
    let (_, bars) = store.dataset(dataset)?;
    evidence
        .stream
        .validate_for(&bars, &evidence.proposal.symbols)
        .map_err(anyhow::Error::msg)?;
    // Reconstructing the stream is checked by the core runner too. The record's
    // content identity, rather than a mutable filename, is frozen in research.
    Ok(evidence)
}

struct Normalized {
    events: Vec<CorporateAction>,
    outside_scope: Vec<OutsideScopeAction>,
    blockers: Vec<String>,
}

fn normalize_pages(
    pages: &[(ActionPage, Vec<u8>)],
    calendar: &Calendar,
    symbols: &[String],
    start: i64,
    end: i64,
) -> Result<Normalized> {
    let sessions: BTreeMap<_, _> = calendar
        .sessions
        .iter()
        .map(|s| (s.date.as_str(), s.open))
        .collect();
    let mut events = vec![];
    let mut outside_scope = vec![];
    let mut blockers = BTreeSet::new();
    let mut records = BTreeMap::<String, Vec<u8>>::new();
    for (page, raw) in pages {
        // Preserve the original decimal lexemes, rather than parsing a floating
        // number and silently rounding it to six decimal places.
        let value = exact_numbers(raw)?;
        let groups = value
            .get("corporate_actions")
            .and_then(Value::as_object)
            .ok_or_else(|| anyhow!("missing corporate_actions object"))?;
        for (kind, group) in groups {
            let group = group
                .as_array()
                .ok_or_else(|| anyhow!("invalid corporate-action group"))?;
            for record in group {
                let result = (|| -> Result<Option<CorporateAction>> {
                    if !["forward_splits", "reverse_splits", "cash_dividends"]
                        .contains(&kind.as_str())
                    {
                        bail!("unsupported populated action group: {kind}");
                    }
                    let allowed = [
                        "id",
                        "symbol",
                        "cusip",
                        "isin",
                        "currency",
                        "rate",
                        "special",
                        "foreign",
                        "process_date",
                        "ex_date",
                        "record_date",
                        "payable_date",
                        "due_bill_on_date",
                        "due_bill_off_date",
                        "sub_type",
                        "new_rate",
                        "old_rate",
                        "due_bill_redemption_date",
                        "new_symbol",
                        "new_cusip",
                        "old_cusip",
                        "new_isin",
                        "old_isin",
                    ];
                    if record
                        .as_object()
                        .ok_or_else(|| anyhow!("action record is not an object"))?
                        .keys()
                        .any(|key| !allowed.contains(&key.as_str()))
                    {
                        bail!("unrecognized action record fields require adapter review");
                    }
                    let source_id = text(record, "id")?.to_owned();
                    if source_id.is_empty()
                        || source_id.len() > 256
                        || source_id.chars().any(char::is_control)
                    {
                        bail!("invalid action source identifier");
                    }
                    let record_bytes = canonical(&(kind, record)).map_err(anyhow::Error::msg)?;
                    if let Some(old) = records.insert(source_id.clone(), record_bytes.clone()) {
                        if old != record_bytes {
                            bail!("conflicting provider action identifier");
                        }
                        return Ok(None);
                    }
                    let symbol = text(record, "symbol")?.to_owned();
                    if !symbols.contains(&symbol) {
                        bail!("action symbol differs from requested security identity");
                    }
                    let ex_date = text(record, "ex_date")?.to_owned();
                    parse_date(&ex_date).map_err(anyhow::Error::msg)?;
                    parse_date(text(record, "process_date")?).map_err(anyhow::Error::msg)?;
                    for field in [
                        "due_bill_on_date",
                        "due_bill_off_date",
                        "due_bill_redemption_date",
                    ] {
                        if record
                            .get(field)
                            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
                        {
                            bail!("due-bill actions are unsupported");
                        }
                    }
                    let ex_midnight = local_midnight(&ex_date)?;
                    let effective_at = match sessions.get(ex_date.as_str()) {
                        Some(at) => *at,
                        None if ex_midnight < start || ex_midnight > end => {
                            outside_scope.push(OutsideScopeAction {
                                source_id,
                                source_hash: page.raw_hash.clone(),
                                action_type: kind.clone(),
                                symbol,
                                ex_date,
                            });
                            return Ok(None);
                        }
                        None => bail!("effective action date has no declared regular session"),
                    };
                    if effective_at < start || effective_at >= end {
                        outside_scope.push(OutsideScopeAction {
                            source_id,
                            source_hash: page.raw_hash.clone(),
                            action_type: kind.clone(),
                            symbol,
                            ex_date,
                        });
                        return Ok(None);
                    }
                    let event = if kind == "cash_dividends" {
                        if record.get("special").and_then(Value::as_bool) != Some(false)
                            || record.get("foreign").and_then(Value::as_bool) != Some(false)
                            || record
                                .get("sub_type")
                                .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
                        {
                            bail!("only ordinary domestic cash dividends are supported");
                        }
                        if record
                            .get("currency")
                            .is_some_and(|v| v.as_str() != Some("USD") && v.as_str() != Some(""))
                        {
                            bail!("non-USD or unknown explicit dividend currency is unsupported");
                        }
                        // Older Alpaca records omit currency. This is never
                        // treated as proof of USD; review cites currency evidence.
                        let amount = exact_micros(text(record, "rate")?)?;
                        if amount <= 0 {
                            bail!("cash dividend amount must be positive exact micro-dollars");
                        }
                        let payable_at = contractual_pay_boundary(text(record, "payable_date")?)?;
                        if payable_at < effective_at {
                            bail!("dividend payment precedes ex-date entitlement boundary");
                        }
                        ActionKind::CashDividend {
                            amount_per_share: format_micros(amount),
                            payable_at,
                        }
                    } else {
                        for (old_field, new_field) in
                            [("old_cusip", "new_cusip"), ("old_isin", "new_isin")]
                        {
                            let nonempty = |field: &str| -> Result<Option<&str>> {
                                match record.get(field) {
                                    None | Some(Value::Null) => Ok(None),
                                    Some(Value::String(s)) if s.is_empty() => Ok(None),
                                    Some(Value::String(s)) => Ok(Some(s.as_str())),
                                    _ => bail!("invalid split security identifier"),
                                }
                            };
                            let old = nonempty(old_field)?;
                            let new = nonempty(new_field)?;
                            if old != new {
                                bail!("changed or partial split security identity is unsupported");
                            }
                        }
                        if record.get("new_symbol").is_some_and(|v| {
                            !v.is_null()
                                && v.as_str() != Some("")
                                && v.as_str() != Some(symbol.as_str())
                        }) {
                            bail!("split changes instrument identity");
                        }
                        let new = exact_micros(text(record, "new_rate")?)?;
                        let old = exact_micros(text(record, "old_rate")?)?;
                        if new <= 0 || old <= 0 {
                            bail!("split ratio must be positive and exact");
                        }
                        let g = gcd(new as u128, old as u128);
                        let numerator = u64::try_from(new as u128 / g)?;
                        let denominator = u64::try_from(old as u128 / g)?;
                        if (kind == "forward_splits" && numerator <= denominator)
                            || (kind == "reverse_splits" && numerator >= denominator)
                        {
                            bail!("split direction disagrees with ratio");
                        }
                        ActionKind::Split {
                            numerator,
                            denominator,
                        }
                    };
                    Ok(Some(CorporateAction {
                        source_id,
                        source_hash: page.raw_hash.clone(),
                        symbol,
                        effective_at,
                        event,
                    }))
                })();
                match result {
                    Ok(Some(e)) => events.push(e),
                    Ok(None) => {}
                    Err(e) => {
                        blockers.insert(e.to_string());
                    }
                }
                if records.len() > 100_000
                    || events.len() > 100_000
                    || outside_scope.len() > 100_000
                    || blockers.len() > 1000
                {
                    bail!("action evidence resource bound exceeded");
                }
            }
        }
    }
    events.sort_by(|a, b| {
        (&a.effective_at, &a.symbol, &a.source_id).cmp(&(&b.effective_at, &b.symbol, &b.source_id))
    });
    outside_scope.sort_by(|a, b| {
        (&a.ex_date, &a.symbol, &a.source_id).cmp(&(&b.ex_date, &b.symbol, &b.source_id))
    });
    Ok(Normalized {
        events,
        outside_scope,
        blockers: blockers.into_iter().collect(),
    })
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("missing or invalid action field: {key}"))
}
fn local_midnight(date: &str) -> Result<i64> {
    parse_date(date).map_err(anyhow::Error::msg)?;
    let d = NaiveDate::parse_from_str(date, "%Y-%m-%d")?;
    New_York
        .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .map(|d| d.timestamp())
        .ok_or_else(|| anyhow!("ambiguous action date boundary"))
}
fn contractual_pay_boundary(date: &str) -> Result<i64> {
    parse_date(date).map_err(anyhow::Error::msg)?;
    let next = NaiveDate::parse_from_str(date, "%Y-%m-%d")?
        .succ_opt()
        .ok_or_else(|| anyhow!("pay date overflow"))?;
    local_midnight(&next.format("%Y-%m-%d").to_string())
}
fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}
fn exact_micros(value: &str) -> Result<i128> {
    let normalized = if value.contains('.') {
        value.trim_end_matches('0').trim_end_matches('.')
    } else {
        value
    };
    parse_micros(normalized).map_err(anyhow::Error::msg)
}

/// Convert numeric JSON tokens to quoted exact lexemes after strict validation.
/// Corporate-action numeric fields then pass the exact decimal parser; no f64
/// conversion, rounding, exponent interpretation, or truncation is permitted.
pub(crate) fn exact_numbers(raw: &[u8]) -> Result<Value> {
    let _: Value = json(raw)?;
    let mut out = Vec::with_capacity(raw.len());
    let mut at = 0;
    let mut quoted = false;
    let mut escaped = false;
    while at < raw.len() {
        let c = raw[at];
        if quoted {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == b'"' {
                quoted = false;
            }
            at += 1;
        } else if c == b'"' {
            quoted = true;
            out.push(c);
            at += 1;
        } else if c == b'-' || c.is_ascii_digit() {
            let begin = at;
            while at < raw.len()
                && !matches!(raw[at], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n')
            {
                at += 1;
            }
            out.push(b'"');
            out.extend_from_slice(&raw[begin..at]);
            out.push(b'"');
        } else {
            out.push(c);
            at += 1;
        }
    }
    json(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quant_core::{calendar::Session, data::LicenseDeclaration, identity::digest};
    use serde_json::json as j;
    fn calendar() -> Calendar {
        Calendar {
            schema: "session-calendar/1".into(),
            name: "test-calendar".into(),
            timezone_reference: "America/New_York".into(),
            source_reference: "synthetic".into(),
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
            sessions: ["2024-03-08", "2024-03-11", "2024-03-12"]
                .iter()
                .map(|date| Session {
                    date: (*date).into(),
                    open: local_midnight(date).unwrap() + 9 * 3600 + 1800,
                    close: local_midnight(date).unwrap() + 16 * 3600,
                })
                .collect(),
        }
    }
    fn page(v: Value) -> (ActionPage, Vec<u8>) {
        let raw = serde_json::to_vec(&v).unwrap();
        (
            ActionPage {
                request_ordinal: 3,
                raw_hash: digest(&raw),
                received_at: 1711000000,
            },
            raw,
        )
    }
    fn normalize(v: Value) -> Normalized {
        let c = calendar();
        normalize_pages(
            &[page(v)],
            &c,
            &["SPY".into()],
            c.sessions[0].open,
            c.sessions[2].close,
        )
        .unwrap()
    }
    fn split() -> Value {
        j!({"id":"split-one","symbol":"SPY","ex_date":"2024-03-11","process_date":"2024-03-12","new_rate":1.5,"old_rate":1})
    }
    fn dividend() -> Value {
        j!({"id":"dividend-one","symbol":"SPY","ex_date":"2024-03-11","process_date":"2024-03-12","rate":1.234567,"payable_date":"2024-03-15","special":false,"foreign":false,"currency":"USD"})
    }
    #[test]
    fn preserves_decimal_lexemes_and_rejects_sub_micro_rounding() {
        let v = exact_numbers(
            br#"{"rate":1.2345670000000001,"ratio":1.5000000,"text":"rate: 1.2 \\"}"#,
        )
        .unwrap();
        assert_eq!(v["rate"], "1.2345670000000001");
        assert!(exact_micros(v["rate"].as_str().unwrap()).is_err());
        assert_eq!(
            exact_micros(v["ratio"].as_str().unwrap()).unwrap(),
            1_500_000
        );
        assert!(exact_micros("1e-6").is_err());
        assert!(exact_numbers(br#"{"rate":1,"rate":2}"#).is_err());
    }
    #[test]
    fn actual_ex_date_drives_exact_split_not_process_date() {
        let n = normalize(j!({"corporate_actions":{"forward_splits":[split(),split()]}}));
        assert!(n.blockers.is_empty());
        assert_eq!(n.events.len(), 1);
        assert_eq!(n.events[0].effective_at, calendar().sessions[1].open);
        assert!(matches!(
            n.events[0].event,
            ActionKind::Split {
                numerator: 3,
                denominator: 2
            }
        ));
    }
    #[test]
    fn dividend_retains_exact_amount_and_actual_payment_date() {
        let n = normalize(j!({"corporate_actions":{"cash_dividends":[dividend()]}}));
        assert!(n.blockers.is_empty());
        match &n.events[0].event {
            ActionKind::CashDividend {
                amount_per_share,
                payable_at,
            } => {
                assert_eq!(amount_per_share, "1.234567");
                assert_eq!(*payable_at, local_midnight("2024-03-16").unwrap());
                assert!(*payable_at > n.events[0].effective_at);
            }
            _ => panic!("expected cash dividend"),
        }
    }
    #[test]
    fn unsupported_due_bill_foreign_currency_and_action_groups_block() {
        for (field, value) in [
            ("due_bill_on_date", j!("2024-03-08")),
            ("foreign", j!(true)),
            ("special", j!(true)),
            ("currency", j!("EUR")),
            ("payable_date", Value::Null),
        ] {
            let mut d = dividend();
            d[field] = value;
            assert!(
                !normalize(j!({"corporate_actions":{"cash_dividends":[d]}}))
                    .blockers
                    .is_empty(),
                "{field}"
            );
        }
        assert!(
            !normalize(j!({"corporate_actions":{"spin_offs":[{"id":"spin"}]}}))
                .blockers
                .is_empty()
        );
    }
    #[test]
    fn conflicting_provider_id_and_wrong_symbol_block() {
        let mut other = split();
        other["new_rate"] = j!(2);
        assert!(
            !normalize(j!({"corporate_actions":{"forward_splits":[split(),other]}}))
                .blockers
                .is_empty()
        );
        let mut wrong = split();
        wrong["symbol"] = j!("QQQ");
        assert!(
            !normalize(j!({"corporate_actions":{"forward_splits":[wrong]}}))
                .blockers
                .is_empty()
        );
        let cross = normalize(
            j!({"corporate_actions":{"forward_splits":[split()],"cash_dividends":[split()]}}),
        );
        assert!(cross
            .blockers
            .iter()
            .any(|s| s.contains("conflicting provider action identifier")));
    }
    #[test]
    fn changed_and_partial_split_identifiers_block() {
        for (old, new) in [
            (j!("old"), j!("new")),
            (j!("old"), Value::Null),
            (Value::Null, j!("new")),
        ] {
            let mut s = split();
            s["old_cusip"] = old;
            s["new_cusip"] = new;
            assert!(!normalize(j!({"corporate_actions":{"forward_splits":[s]}}))
                .blockers
                .is_empty());
        }
        let mut s = split();
        s["old_isin"] = j!("same");
        s["new_isin"] = j!("same");
        assert!(normalize(j!({"corporate_actions":{"forward_splits":[s]}}))
            .blockers
            .is_empty());
    }
    #[test]
    fn pay_date_is_conservatively_end_of_local_day_and_respects_dst() {
        assert_eq!(
            contractual_pay_boundary("2024-03-10").unwrap(),
            local_midnight("2024-03-11").unwrap()
        );
        assert_eq!(
            contractual_pay_boundary("2024-03-10").unwrap() - local_midnight("2024-03-10").unwrap(),
            23 * 3600
        );
        assert_eq!(
            contractual_pay_boundary("2024-11-03").unwrap() - local_midnight("2024-11-03").unwrap(),
            25 * 3600
        );
    }
    #[test]
    fn empty_snapshot_does_not_supply_complete_coverage_claim() {
        let n = normalize(j!({"corporate_actions":{"cash_dividends":[]}}));
        assert!(n.events.is_empty());
        assert!(n.blockers.is_empty());
        let proposal = proposal(vec![]);
        let mut review = attestation(&proposal);
        assert!(review.validate(&proposal, 1712000000).is_ok());
        review.effective_interval_complete_attested = true;
        assert!(review.validate(&proposal, 1712000000).is_err());
        review.coverage_basis = "operator_attested_complete".into();
        review.unsupported_actions_absent_attested = true;
        assert!(review.validate(&proposal, 1712000000).is_ok());
        review.proposal_id = digest(b"different");
        assert!(review.validate(&proposal, 1712000000).is_err());
    }
    #[test]
    fn outside_effective_scope_is_retained_and_unsupported_cannot_be_overridden() {
        let mut old = split();
        old["ex_date"] = j!("2024-03-07");
        let n = normalize(j!({"corporate_actions":{"forward_splits":[old]}}));
        assert!(n.events.is_empty());
        assert_eq!(n.outside_scope.len(), 1);
        let p = proposal(vec!["unsupported".into()]);
        assert!(attestation(&p).validate(&p, 1712000000).is_err());
    }
    fn proposal(blockers: Vec<String>) -> ActionProposal {
        ActionProposal {
            schema: "action-evidence-proposal/1".into(),
            acquisition_id: digest(b"a"),
            acquisition_output_hash: digest(b"o"),
            dataset_id: digest(b"d"),
            input_hash: digest(b"i"),
            calendar_hash: digest(b"c"),
            provenance_hash: digest(b"p"),
            provider: Provider::Alpaca,
            symbols: vec!["SPY".into()],
            coverage_start: calendar().sessions[0].open,
            coverage_end: calendar().sessions[2].close,
            process_query_start: "2024-03-08".into(),
            process_query_end: "2024-03-12".into(),
            action_pages: vec![ActionPage {
                request_ordinal: 3,
                raw_hash: digest(b"raw"),
                received_at: 1711000000,
            }],
            source_hashes: vec![digest(b"raw")],
            events: vec![],
            outside_scope: vec![],
            blockers,
            limitations: vec!["captured only".into()],
        }
    }
    fn attestation(p: &ActionProposal) -> ReviewAttestation {
        ReviewAttestation {
            schema: "action-coverage-attestation/1".into(),
            proposal_id: p.id().unwrap(),
            reviewed_at: 1711000001,
            reviewer: "test operator".into(),
            review_reference: "test-only structural review".into(),
            process_date_coverage_reference: "unknown effective coverage; process query only"
                .into(),
            identity_continuity_reference: "synthetic identity".into(),
            currency_reference: "synthetic USD".into(),
            symbols: p.symbols.clone(),
            coverage_start: p.coverage_start,
            coverage_end: p.coverage_end,
            coverage_basis: "captured_provider_records_only".into(),
            captured_records_reviewed: true,
            knowledge_limitations_accepted: true,
            effective_interval_complete_attested: false,
            unsupported_actions_absent_attested: false,
            corrected_history_acknowledged: true,
        }
    }

    #[tokio::test]
    #[ignore = "requires disposable KERRCO_TEST_DATABASE_URL and migration 12; synthetic data only"]
    async fn postgres_action_review_authority_frozen_replay_and_job_receipts() {
        use crate::feeds::{Cursor, Entitlement, Limits};
        use crate::service::Service;
        use quant_core::{
            data::{Bar, Frequency},
            simulation::{ActionBacktestResult, ExecutionConfig},
            strategy::{Condition, Expr, Strategy, Unit},
        };
        use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
        let registry = quant_app::registry::Registry::connect(&url).await.unwrap();
        let pool = registry.pool();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        sqlx::raw_sql("DO $$DECLARE r text;BEGIN FOREACH r IN ARRAY ARRAY['kerrco_research','kerrco_validation_operator'] LOOP IF NOT EXISTS(SELECT 1 FROM pg_roles WHERE rolname=r) THEN EXECUTE format('CREATE ROLE %I LOGIN NOSUPERUSER NOCREATEROLE NOCREATEDB NOREPLICATION NOBYPASSRLS',r);ELSE EXECUTE format('ALTER ROLE %I LOGIN',r);END IF;END LOOP;END$$;GRANT USAGE ON SCHEMA quant TO kerrco_research,kerrco_validation_operator;GRANT SELECT ON quant.datasets,quant.acquisitions,quant.acquisition_pages,quant.action_evidence TO kerrco_research,kerrco_validation_operator;GRANT EXECUTE ON FUNCTION quant.review_action_evidence(text,text,jsonb) TO kerrco_validation_operator;")
            .execute(pool).await.unwrap();
        let operator = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(
                url.parse::<PgConnectOptions>()
                    .unwrap()
                    .username("kerrco_validation_operator"),
            )
            .await
            .unwrap();
        let researcher = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(
                url.parse::<PgConnectOptions>()
                    .unwrap()
                    .username("kerrco_research"),
            )
            .await
            .unwrap();
        let path =
            std::env::temp_dir().join(format!("kerrco-actions-test-{}", crate::store::unique()));
        let store = Store::open(&path).unwrap();
        let mut c = calendar();
        c.license.reference = crate::store::unique();
        c.license.expires_at = Some(now() + 3600);
        let mut bars = vec![];
        for (i, s) in c.sessions.iter().enumerate() {
            for n in 0..3 {
                let price = if i == 0 { "10" } else { "9" };
                bars.push(Bar {
                    symbol: "SPY".into(),
                    session: s.date.clone(),
                    start: s.open + n * 300,
                    end: s.open + (n + 1) * 300,
                    available_at: s.open + (n + 1) * 300,
                    open: price.into(),
                    high: price.into(),
                    low: price.into(),
                    close: price.into(),
                    volume: 10000,
                });
            }
        }
        let mut input = DatasetInput {
            schema: "dataset-input/1".into(),
            frequency: Frequency::FiveMinute,
            availability_basis: "provider_corrected_history".into(),
            calendar_reference: identity("feed-calendar/1", &c).unwrap(),
            corporate_action_basis: "actions_present".into(),
            price_adjustment: "unadjusted".into(),
            license: c.license.clone(),
            bars,
        };
        input.normalize(now()).unwrap();
        let service = Service::new(store.clone(), &url).await.unwrap();
        let dataset = service.import(&canonical(&input).unwrap()).await.unwrap();
        let (manifest, normalized_bars) = store.dataset(&dataset).unwrap();
        let request = FeedRequest {
            schema: "feed-request/1".into(),
            provider: Provider::Alpaca,
            symbols: vec!["SPY".into()],
            start_date: "2024-03-08".into(),
            end_date: "2024-03-12".into(),
            frequency: Frequency::FiveMinute,
            entitlement: Entitlement {
                reference: crate::store::unique(),
                attested_at: now() - 1,
                expires_at: now() + 3600,
                history_start: "2024-03-08".into(),
                history_end: "2024-03-12".into(),
                feed: "iex".into(),
                minimum_delay_seconds: 900,
                license: c.license.clone(),
            },
            limits: Limits::default(),
            calendar: Some(c.clone()),
        };
        let acquisition = request.id().unwrap();
        request.validate(now()).unwrap();
        let provider_bars:Vec<_>=input.bars.iter().map(|b|j!({
            "t":chrono::DateTime::from_timestamp(b.start,0).unwrap().to_rfc3339(),
            "o":parse_micros(&b.open).unwrap()/1_000_000,"h":parse_micros(&b.high).unwrap()/1_000_000,
            "l":parse_micros(&b.low).unwrap()/1_000_000,"c":parse_micros(&b.close).unwrap()/1_000_000,"v":b.volume,
        })).collect();
        let raw_bars =
            canonical(&j!({"bars":{"SPY":provider_bars},"next_page_token":null})).unwrap();
        let raw_bars_hash = store.publish(&raw_bars).unwrap();
        let mut d = dividend();
        d["rate"] = j!(1);
        d["payable_date"] = j!("2024-03-12");
        let raw_actions =
            canonical(&j!({"corporate_actions":{"cash_dividends":[d]},"next_page_token":null}))
                .unwrap();
        let raw_actions_hash = store.publish(&raw_actions).unwrap();
        let calendar_hash = store.publish(&canonical(&c).unwrap()).unwrap();
        let cursors = [
            Cursor {
                phase: "bars".into(),
                symbol_index: 0,
                token: None,
            },
            Cursor {
                phase: "actions".into(),
                symbol_index: 0,
                token: None,
            },
        ];
        let at = now();
        let provenance = j!({"schema":"feed-provenance/1","acquisition_id":acquisition,"request":request,"pages":[
            {"cursor":cursors[0],"raw_hash":raw_bars_hash,"received_at":at},
            {"cursor":cursors[1],"raw_hash":raw_actions_hash,"received_at":at}],
            "input_hash":manifest.raw_hash,"calendar_hash":calendar_hash,"qualified":false});
        let provenance_hash = store.publish(&canonical(&provenance).unwrap()).unwrap();
        let output = AcquisitionOutput {
            schema: "feed-output/1".into(),
            acquisition_id: acquisition.clone(),
            input_hash: manifest.raw_hash.clone(),
            calendar_hash,
            provenance_hash,
            coverage: c
                .coverage(&normalized_bars, Frequency::FiveMinute, now())
                .unwrap(),
            action_records: 1,
            qualified: false,
            limitations: vec!["synthetic acquisition fixture; no provider calls".into()],
        };
        let output_hash = store.publish(&canonical(&output).unwrap()).unwrap();
        sqlx::query("INSERT INTO quant.acquisitions(id,request,state,cursor,requests_used,bytes_received,output_hash) VALUES($1,$2,'completed',$3,2,$4,$5)")
            .bind(&acquisition).bind(serde_json::to_value(&request).unwrap()).bind(j!({"phase":"done","symbol_index":0,"token":null}))
            .bind((raw_bars.len()+raw_actions.len())as i64).bind(&output_hash).execute(pool).await.unwrap();
        for (i, (hash, raw)) in [
            (&raw_bars_hash, &raw_bars),
            (&raw_actions_hash, &raw_actions),
        ]
        .iter()
        .enumerate()
        {
            sqlx::query("INSERT INTO quant.acquisition_pages(acquisition_id,request_ordinal,cursor_in,raw_hash,status,bytes,received_at,accepted)VALUES($1,$2,$3,$4,200,$5,$6,true)")
                .bind(&acquisition).bind(i as i32+1).bind(serde_json::to_value(&cursors[i]).unwrap()).bind(hash).bind(raw.len()as i64).bind(at).execute(pool).await.unwrap();
        }
        let p = prepare(pool, &store, &acquisition, &dataset).await.unwrap();
        assert!(p.blockers.is_empty());
        assert_eq!(p.events.len(), 1);
        let mut a = attestation(&p);
        a.reviewed_at = now();
        assert!(
            review(pool, &store, &p, &a).await.is_err(),
            "administrator is not the operator session login"
        );
        assert!(
            review(&researcher, &store, &p, &a).await.is_err(),
            "research cannot approve actions"
        );
        assert!(sqlx::query("SET ROLE kerrco_validation_operator")
            .execute(&researcher)
            .await
            .is_err());
        let objects_before = std::fs::read_dir(store.root.join("objects"))
            .unwrap()
            .count();
        let e = review(&operator, &store, &p, &a).await.unwrap();
        let evidence = e.id().unwrap();
        assert_eq!(
            std::fs::read_dir(store.root.join("objects"))
                .unwrap()
                .count(),
            objects_before,
            "operator does not write research files"
        );
        assert_eq!(
            review(&operator, &store, &p, &a)
                .await
                .unwrap()
                .id()
                .unwrap(),
            evidence
        );
        assert_eq!(
            load(&researcher, &store, &evidence, &dataset)
                .await
                .unwrap()
                .id()
                .unwrap(),
            evidence
        );
        let reviewer: String =
            sqlx::query_scalar("SELECT reviewed_by::text FROM quant.action_evidence WHERE id=$1")
                .bind(&evidence)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(reviewer, "kerrco_validation_operator");
        assert!(sqlx::query("UPDATE quant.action_evidence SET coverage_basis='operator_attested_complete' WHERE id=$1").bind(&evidence).execute(pool).await.is_err());
        assert!(sqlx::query("DELETE FROM quant.action_evidence WHERE id=$1")
            .bind(&evidence)
            .execute(pool)
            .await
            .is_err());
        let strategy = Strategy {
            schema: "strategy/1".into(),
            name: format!("action fixture {}", crate::store::unique()),
            frequency: Frequency::FiveMinute,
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
        };
        let config = ExecutionConfig::default();
        let experiment = service
            .register_action_replay(&dataset, &strategy, &config, &evidence)
            .await
            .unwrap();
        let receipt = service
            .replay_actions(&dataset, &strategy, &config, &evidence)
            .await
            .unwrap();
        assert_eq!(receipt["experiment"], experiment);
        assert_eq!(receipt["action_evidence"], evidence);
        assert_eq!(receipt["qualified"], false);
        assert_eq!(receipt["live_eligible"], false);
        assert_eq!(
            receipt["coverage"]["basis"],
            "captured_provider_records_only"
        );
        let report: ActionBacktestResult = json(
            &store
                .object(receipt["action_result_hash"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(!report.qualified);
        assert!(!report.live_eligible);
        assert!(!report.actions.is_empty());
        assert_eq!(receipt["report_hash"], receipt["action_result_hash"]);
        let mut queued = strategy.clone();
        queued.name.push_str(" queued");
        let ids = service
            .queue_actions(&dataset, &[queued.clone()], &config, &evidence)
            .await
            .unwrap();
        sqlx::query("UPDATE quant.jobs SET priority=1000000000 WHERE id=$1")
            .bind(&ids[0])
            .execute(pool)
            .await
            .unwrap();
        let worker = service
            .worker_once("synthetic-action-worker")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(worker["experiment"], ids[0]);
        assert!(worker["action_result_hash"].as_str().is_some());
        queued.name.push_str(" cancelled lease");
        let cancelled = service
            .queue_actions(&dataset, &[queued.clone()], &config, &evidence)
            .await
            .unwrap();
        sqlx::query("UPDATE quant.jobs SET priority=1000000000 WHERE id=$1")
            .bind(&cancelled[0])
            .execute(pool)
            .await
            .unwrap();
        let stale = registry
            .claim_job("synthetic-stale-action-worker", 300)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stale.id, cancelled[0]);
        registry.cancel_job(&stale.id).await.unwrap();
        assert!(service
            .execute_registered_actions(
                &stale.id,
                &dataset,
                &queued,
                &config,
                &evidence,
                Some((&stale.id, "synthetic-stale-action-worker", stale.fence))
            )
            .await
            .is_err());
        let attempted: i64 =
            sqlx::query_scalar("SELECT count(*) FROM quant.attempts WHERE experiment_id=$1")
                .bind(&stale.id)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(attempted, 0);
        operator.close().await;
        researcher.close().await;
        std::fs::remove_dir_all(path).unwrap();
    }
}
