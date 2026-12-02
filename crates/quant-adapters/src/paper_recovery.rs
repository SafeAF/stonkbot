//! Finite paper-only read/reconciliation capability. No order mutation methods.
use crate::{
    alpaca_broker::{self, PaperBroker},
    execution_cli::verify_loaded,
    service::Service,
    store::{self, Store},
};
use anyhow::{bail, Context, Result};
use quant_app::execution::{DispatchFence, ExecutionStore, LaneView, Receipt};
use quant_core::{
    execution::{Environment, Event, Lane},
    identity::{canonical, digest, identity, valid_digest},
    portfolio::ObservedMark,
    risk::OrderState,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    time::Duration,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecoveryPlan {
    pub schema: String,
    pub after: String,
    pub until: String,
    pub max_pages: usize,
    pub max_records: usize,
    pub max_wall_seconds: u64,
    pub client_order_ids: Vec<String>,
    #[serde(with = "quant_core::ledger::wire")]
    pub fee_micros: i128,
    pub marks: BTreeMap<String, ObservedMark>,
}
impl RecoveryPlan {
    fn id(&self) -> Result<String> {
        identity("paper-recovery-plan/1", self).map_err(anyhow::Error::msg)
    }
    fn validate(&self, lane: &Lane, at: i64) -> Result<()> {
        let begin = chrono::DateTime::parse_from_rfc3339(&self.after)?.timestamp();
        let end = chrono::DateTime::parse_from_rfc3339(&self.until)?.timestamp();
        if self.schema != "paper-recovery-plan/1"
            || begin < 0
            || end <= begin
            || end - begin > 366 * 86400
            || end > at + 5
            || !(1..=10).contains(&self.max_pages)
            || !(1..=1000).contains(&self.max_records)
            || !(1..=120).contains(&self.max_wall_seconds)
            || self.client_order_ids.is_empty()
            || self.client_order_ids.len() > 16
            || self.client_order_ids.windows(2).any(|w| w[0] >= w[1])
            || self.fee_micros < 0
            || self.marks.len() > 128
        {
            bail!("invalid bounded paper recovery plan");
        }
        for client in &self.client_order_ids {
            let order = lane
                .orders
                .get(client)
                .context("recovery selects an unknown client identity")?;
            if order.send_attempts != 1 {
                bail!("recovery requires an existing single-attempt submission");
            }
        }
        Ok(())
    }
}
pub(crate) struct RecoveryArgs {
    pub id: String,
    pub plan: PathBuf,
    pub expected_version: i64,
    pub event_id: String,
    pub confirm_account: String,
    pub resume: Option<String>,
}

trait RecoveryReader {
    async fn account(&self, expected: &str) -> Result<()>;
    async fn order(&self, client: &str) -> Result<Value>;
    async fn page(&self, after: &str, until: &str, cursor: Option<&str>) -> Result<Value>;
    async fn snapshot(&self) -> Result<Value>;
    fn captures(&self) -> Result<Vec<(String, String)>>;
}
impl RecoveryReader for PaperBroker {
    async fn account(&self, expected: &str) -> Result<()> {
        self.verify_account(expected).await
    }
    async fn order(&self, client: &str) -> Result<Value> {
        self.by_client(client).await
    }
    async fn page(&self, after: &str, until: &str, cursor: Option<&str>) -> Result<Value> {
        self.fills(after, until, cursor).await
    }
    async fn snapshot(&self) -> Result<Value> {
        self.snapshot().await
    }
    fn captures(&self) -> Result<Vec<(String, String)>> {
        self.take_captures()
    }
}

#[derive(Clone, Debug)]
struct StoredEvent {
    version: i64,
    event_id: String,
    event: Event,
    event_hash: String,
    previous_snapshot_hash: String,
    snapshot_hash: String,
    portfolio_previous_version: i64,
    portfolio_version: i64,
    portfolio_previous_hash: String,
    portfolio_snapshot_hash: String,
}
trait Journal {
    async fn view(&mut self) -> Result<LaneView>;
    async fn apply(&mut self, id: &str, event: Event) -> Result<Receipt>;
    async fn rows(&mut self, after: i64, through: i64) -> Result<Vec<StoredEvent>>;
}
struct DatabaseJournal {
    fence: DispatchFence,
    pool: PgPool,
    id: String,
}
impl Journal for DatabaseJournal {
    async fn view(&mut self) -> Result<LaneView> {
        self.fence.load().await
    }
    async fn apply(&mut self, id: &str, event: Event) -> Result<Receipt> {
        let view = self.fence.load().await?;
        self.fence.apply(view.version, id, event).await
    }
    async fn rows(&mut self, after: i64, through: i64) -> Result<Vec<StoredEvent>> {
        let rows=sqlx::query("SELECT version,event_id,event,event_hash,previous_snapshot_hash,snapshot_hash,portfolio_previous_version,portfolio_version,portfolio_previous_hash,portfolio_snapshot_hash FROM quant.execution_events WHERE lane_id=$1 AND version>$2 AND version<=$3 ORDER BY version LIMIT 400").bind(&self.id).bind(after).bind(through).fetch_all(&self.pool).await?;
        rows.into_iter()
            .map(|r| {
                Ok(StoredEvent {
                    version: r.try_get("version")?,
                    event_id: r.try_get("event_id")?,
                    event: serde_json::from_value(r.try_get("event")?)?,
                    event_hash: r.try_get("event_hash")?,
                    previous_snapshot_hash: r.try_get("previous_snapshot_hash")?,
                    snapshot_hash: r.try_get("snapshot_hash")?,
                    portfolio_previous_version: r.try_get("portfolio_previous_version")?,
                    portfolio_version: r.try_get("portfolio_version")?,
                    portfolio_previous_hash: r.try_get("portfolio_previous_hash")?,
                    portfolio_snapshot_hash: r.try_get("portfolio_snapshot_hash")?,
                })
            })
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    schema: String,
    lane_id: String,
    account_id: String,
    bundle_id: String,
    plan_id: String,
    after: String,
    until: String,
    previous: Option<String>,
    pages: usize,
    records: usize,
    input_cursor: Option<String>,
    next_cursor: Option<String>,
    history_complete: bool,
    page_body_digest: String,
    row_digests: Vec<String>,
    start_version: i64,
    start_snapshot_hash: String,
    start_portfolio_version: i64,
    start_portfolio_hash: String,
    end_version: i64,
    end_snapshot_hash: String,
    end_portfolio_version: i64,
    end_portfolio_hash: String,
    receipts: Vec<Receipt>,
}
#[derive(Clone, Debug, Serialize)]
struct RecoveryResult {
    schema: &'static str,
    lane_id: String,
    plan_id: String,
    status: &'static str,
    stop_reason: &'static str,
    pages_this_run: usize,
    total_pages: usize,
    total_records: usize,
    checkpoint: Option<String>,
    next_page_token: Option<String>,
    history_complete: bool,
    selected_terminal: bool,
    native_snapshot_reconciled: bool,
    halted: bool,
    version: i64,
    orders_submitted: u64,
    activation_performed: bool,
    rearm_performed: bool,
    qualified: bool,
    live_eligible: bool,
}
struct Progress {
    checkpoint: Option<String>,
    cursor: Option<String>,
    pages: usize,
    records: usize,
    history_complete: bool,
    pages_this_run: usize,
    seen_ids: BTreeSet<String>,
    last_time: Option<chrono::DateTime<chrono::FixedOffset>>,
    record_budget_exhausted: bool,
}
impl Progress {
    fn empty() -> Self {
        Self {
            checkpoint: None,
            cursor: None,
            pages: 0,
            records: 0,
            history_complete: false,
            pages_this_run: 0,
            seen_ids: BTreeSet::new(),
            last_time: None,
            record_budget_exhausted: false,
        }
    }
}

fn now() -> Result<i64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64)
}
fn event_id(base: &str, suffix: &str) -> String {
    format!("{base}-{suffix}")
}
async fn capture(
    journal: &mut impl Journal,
    objects: &Store,
    id: &str,
    kind: &str,
    value: &impl Serialize,
    at: i64,
) -> Result<String> {
    let hash = objects.publish(&canonical(value).map_err(anyhow::Error::msg)?)?;
    journal
        .apply(
            id,
            Event::Capture {
                capture_id: id.into(),
                digest: hash.clone(),
                evidence_kind: kind.into(),
                at,
            },
        )
        .await?;
    Ok(hash)
}
async fn drain(
    journal: &mut impl Journal,
    reader: &impl RecoveryReader,
    id: &str,
    at: i64,
) -> Result<Vec<String>> {
    let mut sources = vec![];
    for (i, (kind, digest)) in reader.captures()?.into_iter().enumerate() {
        if kind == "native_paper_response" {
            sources.push(digest.clone());
        }
        let id = event_id(id, &format!("capture-{i}"));
        journal
            .apply(
                &id,
                Event::Capture {
                    capture_id: id.clone(),
                    digest,
                    evidence_kind: kind,
                    at,
                },
            )
            .await?;
    }
    Ok(sources)
}
async fn kill(journal: &mut impl Journal, id: &str, reason: &str, at: i64) -> Result<()> {
    journal
        .apply(
            id,
            Event::Kill {
                reason: reason.into(),
                at,
            },
        )
        .await?;
    Ok(())
}

/// Check an immutable checkpoint against the actual replayed lane and journal,
/// including every page financial event and its exact native response bytes.
async fn resume_checkpoint(
    journal: &mut impl Journal,
    objects: &Store,
    plan: &RecoveryPlan,
    hash: &str,
) -> Result<Progress> {
    if !valid_digest(hash) {
        bail!("invalid recovery checkpoint digest");
    }
    let view = journal.view().await?;
    let mut current = Some(hash.to_owned());
    let mut seen = BTreeSet::new();
    let mut child: Option<Checkpoint> = None;
    let mut latest = None;
    let mut prior_ids = BTreeSet::new();
    let mut latest_time = None;
    while let Some(hash) = current {
        if seen.len() >= 11 || !seen.insert(hash.clone()) {
            bail!("recovery checkpoint chain exceeds its finite bound");
        }
        if !view.lane.captured_evidence.values().any(|h| h == &hash) {
            bail!("checkpoint absent from actual lane captures");
        }
        let bytes = objects.object(&hash)?;
        let checkpoint: Checkpoint = store::json(&bytes)?;
        let span = checkpoint
            .end_version
            .checked_sub(checkpoint.start_version)
            .context("checkpoint version span overflow")?;
        let capture_version = checkpoint
            .end_version
            .checked_add(1)
            .context("checkpoint capture version overflow")?;
        if canonical(&checkpoint).map_err(anyhow::Error::msg)? != bytes
            || checkpoint.schema != "paper-recovery-checkpoint/1"
            || checkpoint.lane_id != view.id
            || checkpoint.account_id != view.lane.definition.account_id
            || checkpoint.bundle_id
                != view
                    .lane
                    .definition
                    .bundle
                    .id()
                    .map_err(anyhow::Error::msg)?
            || checkpoint.plan_id != plan.id()?
            || checkpoint.after != plan.after
            || checkpoint.until != plan.until
            || checkpoint.pages == 0
            || checkpoint.pages > 11
            || checkpoint.records > plan.max_records
            || checkpoint.receipts.len() > 110
            || checkpoint.start_version < 0
            || checkpoint.end_version < checkpoint.start_version
            || span != checkpoint.receipts.len() as i64
            || checkpoint.row_digests.len() > 100
            || checkpoint.end_version >= view.version
        {
            bail!("checkpoint does not match exact frozen recovery scope or page effects");
        }
        let rows = journal
            .rows(checkpoint.start_version, capture_version)
            .await?;
        verify_checkpoint_rows(&checkpoint, &rows, &view.lane, objects, plan)?;
        let page: Vec<Value> = store::json(&objects.object(&checkpoint.page_body_digest)?)?;
        for row in &page {
            if !prior_ids.insert(
                row["id"]
                    .as_str()
                    .context("checkpoint execution identity absent")?
                    .to_owned(),
            ) {
                bail!("checkpoint chain repeats a historical activity");
            }
        }
        if latest.is_none() {
            latest_time = page.last().map(activity_time).transpose()?;
        }
        if let Some(child) = &child {
            if child.pages != checkpoint.pages + 1
                || child.records != checkpoint.records + child.row_digests.len()
                || child.input_cursor != checkpoint.next_cursor
                || checkpoint.history_complete
                || child.start_version <= checkpoint.end_version
            {
                bail!("checkpoint pagination chain is discontinuous");
            }
            let child_page: Vec<Value> = store::json(&objects.object(&child.page_body_digest)?)?;
            if let (Some(last), Some(first)) = (page.last(), child_page.first()) {
                if activity_time(last)? > activity_time(first)? {
                    bail!("checkpoint execution time regressed across pages");
                }
            }
        } else {
            latest = Some((hash.clone(), checkpoint.clone()));
        }
        current = checkpoint.previous.clone();
        child = Some(checkpoint);
    }
    let (_, first) = latest.as_ref().context("empty checkpoint chain")?;
    let oldest = child.context("empty checkpoint chain")?;
    if oldest.pages != 1
        || oldest.records != oldest.row_digests.len()
        || oldest.input_cursor.is_some()
    {
        bail!("checkpoint chain lacks its frozen first page");
    }
    Ok(Progress {
        checkpoint: Some(hash.into()),
        cursor: first.next_cursor.clone(),
        pages: first.pages,
        records: first.records,
        history_complete: first.history_complete,
        pages_this_run: 0,
        seen_ids: prior_ids,
        last_time: latest_time,
        record_budget_exhausted: false,
    })
}

fn verify_checkpoint_rows(
    c: &Checkpoint,
    rows: &[StoredEvent],
    lane: &Lane,
    objects: &Store,
    plan: &RecoveryPlan,
) -> Result<()> {
    if rows.len() != c.receipts.len() + 1 {
        bail!("checkpoint journal page is incomplete");
    }
    let raw: Vec<Value> = store::json(&objects.object(&c.page_body_digest)?)?;
    let page = json!({"schema":"alpaca-paper-fill-page/1","after":plan.after,"until":plan.until,"activities":raw,"next_page_token":c.next_cursor,"complete":c.history_complete});
    page_rows(
        &page,
        plan,
        c.input_cursor.as_deref(),
        &mut BTreeSet::new(),
        None,
    )?;
    if rows.len() != raw.len() + 4 {
        bail!("checkpoint must bind one request/response/status and every page execution");
    }
    let mut expected_query = vec![
        ("direction", "asc"),
        ("page_size", "100"),
        ("after", plan.after.as_str()),
        ("until", plan.until.as_str()),
    ];
    if let Some(cursor) = &c.input_cursor {
        expected_query.push(("page_token", cursor));
    }
    let mut evidence = vec![];
    for (row, kind) in
        rows.iter()
            .take(3)
            .zip(["http_request", "native_paper_response", "http_status"])
    {
        match &row.event {
            Event::Capture {
                digest,
                evidence_kind,
                ..
            } if evidence_kind == kind => evidence.push(digest.clone()),
            _ => bail!("checkpoint native transport capture order is incomplete"),
        }
    }
    let request: Value = store::json(&objects.object(&evidence[0])?)?;
    let status: Value = store::json(&objects.object(&evidence[2])?)?;
    if request["schema"] != "alpaca-paper-request/1"
        || request["environment"] != "alpaca_paper"
        || request["endpoint"] != "https://paper-api.alpaca.markets"
        || request["method"] != "GET"
        || request["path"] != "/v2/account/activities/FILL"
        || request["query"] != serde_json::to_value(expected_query)?
        || !request["body"].is_null()
        || evidence[1] != c.page_body_digest
        || status["schema"] != "alpaca-paper-response/1"
        || !status["status"]
            .as_u64()
            .is_some_and(|s| (200..300).contains(&s))
        || status["body_digest"] != c.page_body_digest
    {
        bail!("checkpoint transport evidence differs from exact paper endpoint/range/cursor or successful body");
    }
    if raw
        .iter()
        .map(|r| canonical(r).map(|bytes| digest(&bytes)))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(anyhow::Error::msg)?
        != c.row_digests
        || !lane.native_paper_responses.contains(&c.page_body_digest)
        || c.history_complete != (raw.len() < 100)
        || c.next_cursor
            != if raw.len() == 100 {
                Some(
                    raw.last()
                        .and_then(|v| v["id"].as_str())
                        .context("page cursor absent")?
                        .to_owned(),
                )
            } else {
                None
            }
    {
        bail!("checkpoint page bytes or pagination differs from native evidence");
    }
    let mut previous = c.start_snapshot_hash.clone();
    let mut pv = c.start_portfolio_version;
    let mut ph = c.start_portfolio_hash.clone();
    for (i, (row, receipt)) in rows.iter().zip(&c.receipts).enumerate() {
        if row.version
            != c.start_version
                .checked_add(i as i64 + 1)
                .context("checkpoint event version overflow")?
            || receipt.lane_id != c.lane_id
            || !receipt.newly_applied
            || row.version != receipt.version
            || row.event_id != receipt.event_id
            || row.event_hash != receipt.event_hash
            || row.event_hash
                != identity("execution-event/1", &row.event).map_err(anyhow::Error::msg)?
            || row.previous_snapshot_hash != previous
            || row.snapshot_hash != receipt.snapshot_hash
            || row.portfolio_previous_version != pv
            || row.portfolio_previous_hash != ph
            || row.portfolio_version != receipt.portfolio_version
            || row.portfolio_snapshot_hash != receipt.portfolio_snapshot_hash
        {
            bail!("checkpoint receipt differs from actual immutable page effects");
        }
        previous = row.snapshot_hash.clone();
        pv = row.portfolio_version;
        ph = row.portfolio_snapshot_hash.clone();
    }
    if previous != c.end_snapshot_hash
        || pv != c.end_portfolio_version
        || ph != c.end_portfolio_hash
    {
        bail!("checkpoint page effect endpoint mismatch");
    }
    let captured = rows.last().context("checkpoint capture absent")?;
    if captured.version
        != c.end_version
            .checked_add(1)
            .context("checkpoint capture version overflow")?
        || captured.previous_snapshot_hash != c.end_snapshot_hash
        || captured.portfolio_previous_version != c.end_portfolio_version
        || captured.portfolio_version != c.end_portfolio_version
        || captured.portfolio_previous_hash != c.end_portfolio_hash
        || captured.portfolio_snapshot_hash != c.end_portfolio_hash
        || !matches!(&captured.event,Event::Capture{digest:hash,evidence_kind,..} if evidence_kind=="paper_recovery_checkpoint"&&hash==&digest(&canonical(c).map_err(anyhow::Error::msg)?))
    {
        bail!("checkpoint is not the captured successor of its committed page");
    }
    let fills: Vec<_> = rows[..rows.len() - 1]
        .iter()
        .filter_map(|r| match &r.event {
            Event::Fill { .. } => Some(&r.event),
            _ => None,
        })
        .collect();
    if fills.len() != raw.len() {
        bail!("checkpoint does not contain every exact native page fill");
    }
    for (event, raw) in fills.iter().zip(&raw) {
        let mut expected =
            alpaca_broker::normalize_activity(lane, raw, plan.fee_micros, plan.marks.clone())?;
        if let Event::Fill { fill, .. } = &mut expected {
            fill.source_capture = Some(c.page_body_digest.clone());
        }
        if **event != expected {
            bail!("checkpoint financial event differs from the exact native execution");
        }
    }
    Ok(())
}

async fn reconcile_order(
    journal: &mut impl Journal,
    reader: &impl RecoveryReader,
    client: &str,
    id: &str,
    at: i64,
) -> Result<()> {
    let raw = reader.order(client).await;
    drain(journal, reader, id, at).await?;
    let raw = raw.context("native original-client lookup failed")?;
    if raw["client_order_id"] != client {
        bail!("native lookup returned a different original client identity");
    }
    let lane = journal.view().await?.lane;
    for (i, event) in alpaca_broker::normalize_order(&lane, &raw, at)?
        .into_iter()
        .enumerate()
    {
        journal
            .apply(&event_id(id, &format!("event-{i}")), event)
            .await?;
    }
    Ok(())
}
fn activity_time(row: &Value) -> Result<chrono::DateTime<chrono::FixedOffset>> {
    Ok(chrono::DateTime::parse_from_rfc3339(
        row["transaction_time"]
            .as_str()
            .context("native execution time absent")?,
    )?)
}
fn page_rows<'a>(
    page: &'a Value,
    plan: &RecoveryPlan,
    cursor: Option<&str>,
    seen: &mut BTreeSet<String>,
    previous_time: Option<chrono::DateTime<chrono::FixedOffset>>,
) -> Result<&'a Vec<Value>> {
    let rows = page["activities"]
        .as_array()
        .context("native page activities absent")?;
    if rows.len() > 100
        || page["schema"] != "alpaca-paper-fill-page/1"
        || page["after"] != plan.after
        || page["until"] != plan.until
    {
        bail!("native page exceeds its finite record bound");
    }
    let begin = chrono::DateTime::parse_from_rfc3339(&plan.after)?;
    let end = chrono::DateTime::parse_from_rfc3339(&plan.until)?;
    let mut last = previous_time;
    for row in rows {
        let id = row["id"]
            .as_str()
            .context("native activity identity absent")?;
        let at = activity_time(row)?;
        if id.is_empty()
            || id.len() > 128
            || Some(id) == cursor
            || !seen.insert(id.to_owned())
            || at <= begin
            || at > end
            || last.is_some_and(|t| at < t)
        {
            bail!("native page has duplicate, out-of-order or out-of-range executions");
        }
        last = Some(at);
    }
    let expected = if rows.len() == 100 {
        rows.last().and_then(|v| v["id"].as_str())
    } else {
        None
    };
    if page["complete"].as_bool() != Some(rows.len() < 100)
        || page["next_page_token"].as_str() != expected
        || (expected.is_none() && !page["next_page_token"].is_null())
    {
        bail!("native page pagination proof is inconsistent");
    }
    Ok(rows)
}

async fn run(
    journal: &mut impl Journal,
    objects: &Store,
    reader: &impl RecoveryReader,
    plan: &RecoveryPlan,
    base: &str,
    progress: &mut Progress,
    clock: &impl Fn() -> Result<i64>,
) -> Result<(bool, bool)> {
    let view = journal.view().await?;
    let account = reader.account(&view.lane.definition.account_id).await;
    drain(journal, reader, &event_id(base, "account"), clock()?).await?;
    account.context("native recovery account authentication failed")?;
    for (i, client) in plan.client_order_ids.iter().enumerate() {
        let lane = journal.view().await?.lane;
        let order = &lane.orders[client];
        if order.broker_order_id.is_none()
            || matches!(
                order.state,
                OrderState::Unknown | OrderState::PotentiallySent
            )
        {
            reconcile_order(
                journal,
                reader,
                client,
                &event_id(base, &format!("pre-{i}")),
                clock()?,
            )
            .await?;
        }
    }
    let mut seen = progress.seen_ids.clone();
    if let Some(cursor) = &progress.cursor {
        seen.insert(cursor.clone());
    }
    while !progress.history_complete
        && progress.pages_this_run < plan.max_pages
        && progress.records <= plan.max_records
    {
        let start = journal.view().await?;
        let page_id = event_id(base, &format!("page-{}", progress.pages));
        let fetched = reader
            .page(&plan.after, &plan.until, progress.cursor.as_deref())
            .await;
        let sources = drain(journal, reader, &page_id, clock()?).await?;
        let page = fetched.context("native recovery page transport failed")?;
        let source = sources
            .last()
            .context("native recovery page source absent")?
            .clone();
        let rows = page_rows(
            &page,
            plan,
            progress.cursor.as_deref(),
            &mut seen,
            progress.last_time,
        )?;
        let raw: Vec<Value> = store::json(&objects.object(&source)?)?;
        if raw != *rows {
            bail!("normalized recovery page differs from captured native bytes");
        }
        if progress.records + rows.len() > plan.max_records {
            progress.record_budget_exhausted = true;
            break;
        }
        for (i, row) in rows.iter().enumerate() {
            let lane = journal.view().await?.lane;
            let mut event =
                alpaca_broker::normalize_activity(&lane, row, plan.fee_micros, plan.marks.clone())?;
            if let Event::Fill { fill, .. } = &mut event {
                if !plan.client_order_ids.contains(&fill.client_order_id) {
                    bail!("native fill lies outside selected recovery client identities");
                }
                fill.source_capture = Some(source.clone());
            }
            journal
                .apply(&event_id(&page_id, &format!("fill-{i}")), event)
                .await?;
        }
        let end = journal.view().await?;
        let events = journal.rows(start.version, end.version).await?;
        let receipts = events
            .iter()
            .map(|row| Receipt {
                newly_applied: true,
                lane_id: start.id.clone(),
                event_id: row.event_id.clone(),
                version: row.version,
                event_hash: row.event_hash.clone(),
                snapshot_hash: row.snapshot_hash.clone(),
                portfolio_version: row.portfolio_version,
                portfolio_snapshot_hash: row.portfolio_snapshot_hash.clone(),
            })
            .collect();
        let checkpoint = Checkpoint {
            schema: "paper-recovery-checkpoint/1".into(),
            lane_id: start.id,
            account_id: start.lane.definition.account_id,
            bundle_id: start
                .lane
                .definition
                .bundle
                .id()
                .map_err(anyhow::Error::msg)?,
            plan_id: plan.id()?,
            after: plan.after.clone(),
            until: plan.until.clone(),
            previous: progress.checkpoint.clone(),
            pages: progress.pages + 1,
            records: progress.records + rows.len(),
            input_cursor: progress.cursor.clone(),
            next_cursor: page["next_page_token"].as_str().map(str::to_owned),
            history_complete: page["complete"] == true,
            page_body_digest: source,
            row_digests: rows
                .iter()
                .map(|r| Ok(digest(&canonical(r).map_err(anyhow::Error::msg)?)))
                .collect::<Result<_>>()?,
            start_version: start.version,
            start_snapshot_hash: start.snapshot_hash,
            start_portfolio_version: start.portfolio_version,
            start_portfolio_hash: start.portfolio_snapshot_hash,
            end_version: end.version,
            end_snapshot_hash: end.snapshot_hash,
            end_portfolio_version: end.portfolio_version,
            end_portfolio_hash: end.portfolio_snapshot_hash,
            receipts,
        };
        let hash = capture(
            journal,
            objects,
            &event_id(&page_id, "checkpoint"),
            "paper_recovery_checkpoint",
            &checkpoint,
            clock()?,
        )
        .await?;
        progress.checkpoint = Some(hash);
        progress.pages += 1;
        progress.pages_this_run += 1;
        progress.records = checkpoint.records;
        progress.cursor = checkpoint.next_cursor;
        progress.history_complete = checkpoint.history_complete;
        progress.seen_ids = seen.clone();
        if let Some(last) = rows.last() {
            progress.last_time = Some(activity_time(last)?);
        }
    }
    // A full page at the budget boundary is explicitly incomplete. Do not
    // mistake unqueried history for proof that missing fills do not exist.
    if !progress.history_complete {
        return Ok((false, false));
    }
    for (i, client) in plan.client_order_ids.iter().enumerate() {
        reconcile_order(
            journal,
            reader,
            client,
            &event_id(base, &format!("post-{i}")),
            clock()?,
        )
        .await?;
    }
    let before = journal.view().await?;
    let snapshot = reader.snapshot().await;
    drain(journal, reader, &event_id(base, "snapshot"), clock()?).await?;
    let health = alpaca_broker::normalize_health(
        &snapshot.context("native final account snapshot failed")?,
        clock()?,
        before
            .lane
            .health
            .as_ref()
            .context("existing feed observation absent")?
            .feed_observed_at,
    )?;
    journal
        .apply(
            &event_id(base, "observe"),
            Event::Observe {
                health,
                at: clock()?,
            },
        )
        .await?;
    let after = journal.view().await?;
    let reconciled = after.lane.incidents.len() == before.lane.incidents.len();
    let terminal = plan.client_order_ids.iter().all(|client| {
        matches!(
            after.lane.orders[client].state,
            OrderState::Filled | OrderState::Canceled | OrderState::Rejected
        )
    });
    Ok((terminal, reconciled))
}

pub(crate) async fn execute(service: &Service, args: RecoveryArgs) -> Result<Value> {
    if args.event_id.is_empty()
        || args.event_id.len() > 40
        || !args
            .event_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.:".contains(&c))
    {
        bail!("recovery event identity must be a bounded 40-character identifier");
    }
    let plan: RecoveryPlan = store::json(&store::read_bounded(&args.plan)?)?;
    let execution = ExecutionStore::new(service.registry.pool().clone());
    let fence = execution.dispatch_fence(&args.id).await?;
    let mut journal = DatabaseJournal {
        fence,
        pool: service.registry.pool().clone(),
        id: args.id.clone(),
    };
    let initial = journal.view().await?;
    if initial.version != args.expected_version
        || initial.lane.definition.environment != Environment::AlpacaPaper
        || initial.lane.definition.account_id != args.confirm_account
    {
        bail!("recovery requires exact paper lane/account/version");
    }
    plan.validate(&initial.lane, now()?)?;
    verify_loaded(service, &initial.lane.definition.bundle)?;
    let config = initial
        .lane
        .definition
        .bundle
        .artifacts
        .get("execution_config")
        .context("frozen execution configuration absent")?;
    let config: quant_core::simulation::ExecutionConfig =
        store::json(&service.store.object(config)?)?;
    if plan.fee_micros
        < quant_core::ledger::parse_micros(&config.fee).map_err(anyhow::Error::msg)?
    {
        bail!("recovery fee cannot understate frozen modeled cost");
    }
    let mut progress = match &args.resume {
        Some(hash) => resume_checkpoint(&mut journal, &service.store, &plan, hash).await?,
        None => Progress::empty(),
    };
    capture(
        &mut journal,
        &service.store,
        &event_id(&args.event_id, "plan"),
        "paper_recovery_plan",
        &plan,
        now()?,
    )
    .await?;
    let broker = PaperBroker::from_environment(service.store.clone())?;
    let outcome = tokio::time::timeout(
        Duration::from_secs(plan.max_wall_seconds),
        run(
            &mut journal,
            &service.store,
            &broker,
            &plan,
            &args.event_id,
            &mut progress,
            &now,
        ),
    )
    .await;
    let (status, terminal, snapshot) = match outcome {
        Ok(Ok((terminal, snapshot))) => (
            if progress.history_complete && terminal && snapshot {
                "reconciled_terminal"
            } else {
                "partial"
            },
            terminal,
            snapshot,
        ),
        Ok(Err(_)) | Err(_) => {
            drain(
                &mut journal,
                &broker,
                &event_id(&args.event_id, "failure"),
                now()?,
            )
            .await?;
            kill(&mut journal,&event_id(&args.event_id,"halt"),"bounded native paper recovery failed or timed out; retained evidence and exact ledger require incident review",now()?).await?;
            ("halted_error", false, false)
        }
    };
    let final_view = journal.view().await?;
    let report = RecoveryResult {
        schema: "paper-recovery-result/1",
        lane_id: args.id,
        plan_id: plan.id()?,
        status,
        stop_reason: if status == "halted_error" {
            "transport_or_reconciliation_failure"
        } else if !progress.history_complete {
            if progress.record_budget_exhausted {
                "record_budget_exhausted"
            } else {
                "page_budget_exhausted"
            }
        } else if !snapshot {
            "account_or_feed_not_reconciled"
        } else if !terminal {
            "selected_orders_not_terminal"
        } else {
            "selected_orders_reconciled"
        },
        pages_this_run: progress.pages_this_run,
        total_pages: progress.pages,
        total_records: progress.records,
        checkpoint: progress.checkpoint,
        next_page_token: progress.cursor,
        history_complete: progress.history_complete,
        selected_terminal: terminal,
        native_snapshot_reconciled: snapshot,
        halted: final_view.lane.killed,
        version: final_view.version + 1,
        orders_submitted: 0,
        activation_performed: false,
        rearm_performed: false,
        qualified: false,
        live_eligible: false,
    };
    let hash = capture(
        &mut journal,
        &service.store,
        &event_id(&args.event_id, "result"),
        "paper_recovery_result",
        &report,
        now()?,
    )
    .await?;
    Ok(json!({"report":report,"report_digest":hash}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quant_core::{
        execution::{Health, LaneDefinition, LoadedBundle, PaperSession},
        portfolio::{OrderAllocation, Portfolio, PortfolioPolicy, SharedOrder, HOUSE},
    };
    use std::cell::RefCell;
    #[test]
    fn recovery_cli_accepts_only_its_read_reconciliation_contract() {
        use clap::Parser;
        let lane = "a".repeat(64);
        let resume = "b".repeat(64);
        let argv = vec![
            "kerrco",
            "execution",
            "recover-paper",
            lane.as_str(),
            "/inbox/recovery.json",
            "--expected-version",
            "7",
            "--event-id",
            "recovery-a",
            "--confirm-account",
            "OFFLINE-ACCOUNT",
            "--resume",
            resume.as_str(),
        ];
        let parsed = crate::Args::try_parse_from(argv.clone()).unwrap();
        assert!(matches!(
            parsed.command,
            crate::Command::Execution {
                command: crate::execution_cli::Command::RecoverPaper {
                    expected_version: 7,
                    ..
                }
            }
        ));
        for flag in [
            "--enable-paper-orders",
            "--enable-live-transport",
            "--enable-paper-trading",
        ] {
            let mut invalid = argv.clone();
            invalid.push(flag);
            assert!(crate::Args::try_parse_from(invalid).is_err());
        }
    }

    struct MemoryJournal {
        view: LaneView,
        portfolio: Portfolio,
        rows: Vec<StoredEvent>,
        crash_after_fill_once: bool,
    }
    impl Journal for MemoryJournal {
        async fn view(&mut self) -> Result<LaneView> {
            Ok(self.view.clone())
        }
        async fn apply(&mut self, id: &str, event: Event) -> Result<Receipt> {
            let event_hash = identity("execution-event/1", &event).map_err(anyhow::Error::msg)?;
            if let Some(old) = self.rows.iter().find(|row| row.event_id == id) {
                if old.event != event {
                    bail!("conflicting fixture event");
                }
                return Ok(Receipt {
                    newly_applied: false,
                    lane_id: self.view.id.clone(),
                    event_id: id.into(),
                    version: old.version,
                    event_hash: old.event_hash.clone(),
                    snapshot_hash: old.snapshot_hash.clone(),
                    portfolio_version: old.portfolio_version,
                    portfolio_snapshot_hash: old.portfolio_snapshot_hash.clone(),
                });
            }
            self.view
                .lane
                .apply(&mut self.portfolio, &event, id)
                .map_err(anyhow::Error::msg)?;
            let next = identity("execution-lane-snapshot/1", &self.view.lane).unwrap();
            let ph = identity("internal-paper-portfolio-snapshot/1", &self.portfolio).unwrap();
            let row = StoredEvent {
                version: self.view.version + 1,
                event_id: id.into(),
                event: event.clone(),
                event_hash: event_hash.clone(),
                previous_snapshot_hash: self.view.snapshot_hash.clone(),
                snapshot_hash: next.clone(),
                portfolio_previous_version: self.view.portfolio_version,
                portfolio_version: self.portfolio.journals.len() as i64,
                portfolio_previous_hash: self.view.portfolio_snapshot_hash.clone(),
                portfolio_snapshot_hash: ph.clone(),
            };
            self.view.version = row.version;
            self.view.snapshot_hash = next;
            self.view.portfolio_version = row.portfolio_version;
            self.view.portfolio_snapshot_hash = ph;
            self.rows.push(row.clone());
            if self.crash_after_fill_once && matches!(event, Event::Fill { .. }) {
                self.crash_after_fill_once = false;
                bail!("synthetic crash after committed fill before checkpoint");
            }
            Ok(Receipt {
                newly_applied: true,
                lane_id: self.view.id.clone(),
                event_id: id.into(),
                version: row.version,
                event_hash,
                snapshot_hash: row.snapshot_hash,
                portfolio_version: row.portfolio_version,
                portfolio_snapshot_hash: row.portfolio_snapshot_hash,
            })
        }
        async fn rows(&mut self, after: i64, through: i64) -> Result<Vec<StoredEvent>> {
            Ok(self
                .rows
                .iter()
                .filter(|r| r.version > after && r.version <= through)
                .cloned()
                .collect())
        }
    }
    struct Objects {
        path: PathBuf,
        store: Store,
    }
    impl Objects {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "kerrco-paper-recovery-{}-{}",
                std::process::id(),
                crate::store::unique()
            ));
            let store = Store::open(&path).unwrap();
            Self { path, store }
        }
    }
    impl Drop for Objects {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
    async fn fixture(quantity: u64, unknown: bool) -> (MemoryJournal, RecoveryPlan, String) {
        let definition = LaneDefinition {
            schema: "broker-execution-lane/1".into(),
            account_id: "offline-fixture-account".into(),
            environment: Environment::Offline,
            portfolio_id: "1".repeat(64),
            bundle: LoadedBundle {
                schema: "loaded-execution-bundle/1".into(),
                root_digest: "2".repeat(64),
                artifacts: BTreeMap::from([("execution_binary".into(), "3".repeat(64))]),
            },
            capital_ceiling: 1_000_000_000,
            symbols: vec!["SPY".into()],
            max_account_age_seconds: 30,
            max_feed_age_seconds: 30,
            max_orders: 10,
            session: PaperSession {
                starts_at: 100,
                expires_at: 1000,
                look_schedule: vec![200, 1000],
                minimum_fills: 1,
                max_slippage_bps: 50,
                max_cost_bps: 60,
            },
        };
        let lane = Lane::new(definition).unwrap();
        let portfolio = Portfolio::new(1_000_000_000, PortfolioPolicy::default()).unwrap();
        let mut journal = MemoryJournal {
            view: LaneView {
                id: lane.definition.id().unwrap(),
                version: 0,
                snapshot_hash: identity("execution-lane-snapshot/1", &lane).unwrap(),
                portfolio_version: 0,
                portfolio_snapshot_hash: identity(
                    "internal-paper-portfolio-snapshot/1",
                    &portfolio,
                )
                .unwrap(),
                lane,
            },
            portfolio,
            rows: vec![],
            crash_after_fill_once: false,
        };
        journal
            .apply(
                "initial-health",
                Event::Observe {
                    health: Health {
                        account_id: "offline-fixture-account".into(),
                        observed_at: 100,
                        feed_observed_at: 100,
                        authenticated: true,
                        active: true,
                        trading_blocked: false,
                        market_open: true,
                        cash: 1_000_000_000,
                        holdings: BTreeMap::new(),
                        open_client_ids: BTreeSet::new(),
                        full_snapshot: true,
                    },
                    at: 100,
                },
            )
            .await
            .unwrap();
        journal
            .apply(
                "initial-activate",
                Event::Activate {
                    grant: None,
                    at: 100,
                },
            )
            .await
            .unwrap();
        let marks = BTreeMap::from([(
            "SPY".into(),
            ObservedMark {
                price: 1_000_000,
                observed_at: 100,
            },
        )]);
        journal
            .apply(
                "initial-reserve",
                Event::Reserve {
                    order: SharedOrder {
                        id: "fixture-order".into(),
                        symbol: "SPY".into(),
                        buy: true,
                        bound_micros: 1_010_000,
                        fee_bound_micros: 0,
                        allocations: vec![OrderAllocation {
                            sleeve: HOUSE.into(),
                            intent_id: "fixture-intent".into(),
                            quantity,
                            filled: 0,
                        }],
                        state: OrderState::Reserved,
                    },
                    limit_micros: 1_000_000,
                    decision_micros: 1_000_000,
                    marks: marks.clone(),
                    at: 100,
                },
            )
            .await
            .unwrap();
        let client = journal.view.lane.orders.keys().next().unwrap().clone();
        journal
            .apply(
                "initial-send",
                Event::BeginSend {
                    client_order_id: client.clone(),
                    at: 101,
                },
            )
            .await
            .unwrap();
        journal
            .apply(
                "initial-outcome",
                if unknown {
                    Event::Unknown {
                        client_order_id: client.clone(),
                        reason: "synthetic offline timeout".into(),
                        at: 102,
                    }
                } else {
                    Event::Acknowledge {
                        client_order_id: client.clone(),
                        broker_order_id: "fixture-broker-order".into(),
                        at: 102,
                    }
                },
            )
            .await
            .unwrap();
        let plan = RecoveryPlan {
            schema: "paper-recovery-plan/1".into(),
            after: "1970-01-01T00:01:40Z".into(),
            until: "1970-01-01T00:01:49Z".into(),
            max_pages: 1,
            max_records: 1000,
            max_wall_seconds: 30,
            client_order_ids: vec![client.clone()],
            fee_micros: 0,
            marks,
        };
        (journal, plan, client)
    }
    struct FakeReader {
        objects: Store,
        client: String,
        quantity: u64,
        filled: u64,
        status: &'static str,
        pages: RefCell<Vec<Vec<Value>>>,
        calls: RefCell<Vec<String>>,
        pending: RefCell<Vec<(String, String)>>,
    }
    impl FakeReader {
        fn new(
            objects: &Store,
            client: &str,
            quantity: u64,
            filled: u64,
            status: &'static str,
            pages: Vec<Vec<Value>>,
        ) -> Self {
            Self {
                objects: objects.clone(),
                client: client.into(),
                quantity,
                filled,
                status,
                pages: RefCell::new(pages),
                calls: RefCell::new(vec![]),
                pending: RefCell::new(vec![]),
            }
        }
        fn response(&self, value: &Value) -> Result<()> {
            let hash = self.objects.publish(&canonical(value).unwrap())?;
            self.pending
                .borrow_mut()
                .push(("native_paper_response".into(), hash));
            Ok(())
        }
    }
    impl RecoveryReader for FakeReader {
        async fn account(&self, expected: &str) -> Result<()> {
            assert_eq!(expected, "offline-fixture-account");
            self.calls.borrow_mut().push("account".into());
            self.response(&json!({"fixture":true,"id":expected}))
        }
        async fn order(&self, client: &str) -> Result<Value> {
            assert_eq!(client, self.client);
            self.calls.borrow_mut().push("order".into());
            let value = json!({"id":"fixture-broker-order","client_order_id":client,"symbol":"SPY","asset_class":"us_equity","qty":self.quantity.to_string(),"filled_qty":self.filled.to_string(),"side":"buy","type":"limit","time_in_force":"day","extended_hours":false,"limit_price":"1.00","status":self.status,"legs":null});
            self.response(&value)?;
            Ok(value)
        }
        async fn page(&self, after: &str, until: &str, cursor: Option<&str>) -> Result<Value> {
            self.calls
                .borrow_mut()
                .push(format!("page:{}", cursor.unwrap_or("FIRST")));
            let rows = {
                let mut pages = self.pages.borrow_mut();
                if pages.is_empty() {
                    bail!("unexpected fake page request");
                }
                pages.remove(0)
            };
            let mut query = vec![
                ("direction", "asc"),
                ("page_size", "100"),
                ("after", after),
                ("until", until),
            ];
            if let Some(cursor) = cursor {
                query.push(("page_token", cursor));
            }
            let request = json!({"schema":"alpaca-paper-request/1","environment":"alpaca_paper","endpoint":"https://paper-api.alpaca.markets","method":"GET","path":"/v2/account/activities/FILL","query":query,"body":null});
            let request = self.objects.publish(&canonical(&request).unwrap())?;
            self.pending
                .borrow_mut()
                .push(("http_request".into(), request));
            self.response(&json!(rows))?;
            let body = self.pending.borrow().last().unwrap().1.clone();
            let status = self.objects.publish(
                &canonical(
                    &json!({"schema":"alpaca-paper-response/1","status":200,"body_digest":body}),
                )
                .unwrap(),
            )?;
            self.pending
                .borrow_mut()
                .push(("http_status".into(), status));
            let token = if rows.len() == 100 {
                rows.last().unwrap()["id"].as_str()
            } else {
                None
            };
            Ok(
                json!({"schema":"alpaca-paper-fill-page/1","after":after,"until":until,"activities":rows,"next_page_token":token,"complete":token.is_none()}),
            )
        }
        async fn snapshot(&self) -> Result<Value> {
            self.calls.borrow_mut().push("snapshot".into());
            let cash =
                quant_core::ledger::format_micros(1_000_000_000 - self.filled as i128 * 1_000_000);
            let value = json!({"schema":"alpaca-paper-account-snapshot/1","account":{"id":"offline-fixture-account","status":"ACTIVE","trading_blocked":false,"account_blocked":false,"trade_suspended_by_user":false,"cash":cash},"positions":[{"symbol":"SPY","asset_class":"us_equity","side":"long","qty":self.filled.to_string()}],"orders":[],"clock":{"is_open":true}});
            self.response(&value)?;
            Ok(value)
        }
        fn captures(&self) -> Result<Vec<(String, String)>> {
            Ok(std::mem::take(&mut *self.pending.borrow_mut()))
        }
    }
    fn activities(start: u64, end: u64) -> Vec<Value> {
        (start..end).map(|i|json!({"id":format!("19700101000143000::fixture-{i:04}"),"activity_type":"FILL","type":"fill","order_id":"fixture-broker-order","symbol":"SPY","side":"buy","qty":"1","cum_qty":(i+1).to_string(),"price":"1.00","transaction_time":"1970-01-01T00:01:43Z"})).collect()
    }

    #[tokio::test]
    async fn exact_unknown_fills_terminal_relookup_and_restart_preserve_kill_and_cash() {
        let objects = Objects::new();
        let (mut journal, plan, client) = fixture(2, true).await;
        plan.validate(&journal.view.lane, 110).unwrap();
        let reader = FakeReader::new(
            &objects.store,
            &client,
            2,
            2,
            "filled",
            vec![activities(0, 2)],
        );
        let mut progress = Progress::empty();
        assert_eq!(
            run(
                &mut journal,
                &objects.store,
                &reader,
                &plan,
                "first",
                &mut progress,
                &|| Ok(110)
            )
            .await
            .unwrap(),
            (true, true)
        );
        assert_eq!(
            *reader.calls.borrow(),
            ["account", "order", "page:FIRST", "order", "snapshot"]
        );
        assert_eq!(journal.view.lane.orders[&client].state, OrderState::Filled);
        assert!(journal.view.lane.killed);
        assert_eq!(journal.portfolio.aggregate.cash, 998_000_000);
        assert_eq!(journal.view.lane.fills.len(), 2);
        let hash = progress.checkpoint.unwrap();
        let mut resumed = resume_checkpoint(&mut journal, &objects.store, &plan, &hash)
            .await
            .unwrap();
        let restart = FakeReader::new(&objects.store, &client, 2, 2, "filled", vec![]);
        let before = journal.portfolio.clone();
        assert_eq!(
            run(
                &mut journal,
                &objects.store,
                &restart,
                &plan,
                "restart",
                &mut resumed,
                &|| Ok(110)
            )
            .await
            .unwrap(),
            (true, true)
        );
        assert_eq!(*restart.calls.borrow(), ["account", "order", "snapshot"]);
        assert_eq!(journal.portfolio, before);
        assert!(journal.view.lane.killed);
        assert!(
            !journal
                .view
                .lane
                .report(1000)
                .unwrap()
                .eligible_for_human_operating_review
        );
    }
    #[tokio::test]
    async fn partial_cancel_releases_remaining_reservation_only_after_terminal_lookup() {
        let objects = Objects::new();
        let (mut journal, plan, client) = fixture(5, true).await;
        let reader = FakeReader::new(
            &objects.store,
            &client,
            5,
            2,
            "canceled",
            vec![activities(0, 2)],
        );
        let mut progress = Progress::empty();
        assert_eq!(
            run(
                &mut journal,
                &objects.store,
                &reader,
                &plan,
                "cancel-recovery",
                &mut progress,
                &|| Ok(110)
            )
            .await
            .unwrap(),
            (true, true)
        );
        assert_eq!(
            journal.view.lane.orders[&client].state,
            OrderState::Canceled
        );
        assert_eq!(journal.portfolio.reserved_cash().unwrap(), 0);
        assert_eq!(journal.portfolio.aggregate.cash, 998_000_000);
        let cancel = journal
            .rows
            .iter()
            .position(|r| matches!(r.event, Event::CancelConfirmed { .. }))
            .unwrap();
        let fill = journal
            .rows
            .iter()
            .rposition(|r| matches!(r.event, Event::Fill { .. }))
            .unwrap();
        assert!(cancel > fill);
    }
    #[tokio::test]
    async fn page_budget_is_partial_and_actual_checkpoint_resumes_next_cursor() {
        let objects = Objects::new();
        let (mut journal, plan, client) = fixture(101, false).await;
        let reader = FakeReader::new(
            &objects.store,
            &client,
            101,
            101,
            "filled",
            vec![activities(0, 100)],
        );
        let mut progress = Progress::empty();
        assert_eq!(
            run(
                &mut journal,
                &objects.store,
                &reader,
                &plan,
                "page-one",
                &mut progress,
                &|| Ok(110)
            )
            .await
            .unwrap(),
            (false, false)
        );
        assert!(!progress.history_complete);
        assert_eq!(progress.records, 100);
        assert_eq!(*reader.calls.borrow(), ["account", "page:FIRST"]);
        assert_eq!(
            journal.view.lane.orders[&client].state,
            OrderState::PartFilled
        );
        assert!(journal.portfolio.reserved_cash().unwrap() > 0);
        let mut resumed = resume_checkpoint(
            &mut journal,
            &objects.store,
            &plan,
            &progress.checkpoint.unwrap(),
        )
        .await
        .unwrap();
        let second = FakeReader::new(
            &objects.store,
            &client,
            101,
            101,
            "filled",
            vec![activities(100, 101)],
        );
        assert_eq!(
            run(
                &mut journal,
                &objects.store,
                &second,
                &plan,
                "page-two",
                &mut resumed,
                &|| Ok(110)
            )
            .await
            .unwrap(),
            (true, true)
        );
        assert_eq!(
            second.calls.borrow()[1],
            "page:19700101000143000::fixture-0099"
        );
        assert_eq!(resumed.records, 101);
        assert_eq!(resumed.pages, 2);
        assert_eq!(journal.portfolio.aggregate.cash, 899_000_000);
        assert_eq!(journal.view.lane.fills.len(), 101);
        assert!(!journal.view.lane.killed);
        resume_checkpoint(
            &mut journal,
            &objects.store,
            &plan,
            resumed.checkpoint.as_ref().unwrap(),
        )
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn crash_after_committed_fill_before_checkpoint_replays_without_second_cash_debit() {
        let objects = Objects::new();
        let (mut journal, plan, client) = fixture(2, false).await;
        journal.crash_after_fill_once = true;
        let reader = FakeReader::new(
            &objects.store,
            &client,
            2,
            2,
            "filled",
            vec![activities(0, 2)],
        );
        let mut progress = Progress::empty();
        assert!(run(
            &mut journal,
            &objects.store,
            &reader,
            &plan,
            "crash",
            &mut progress,
            &|| Ok(110)
        )
        .await
        .is_err());
        assert_eq!(journal.portfolio.aggregate.cash, 999_000_000);
        assert!(progress.checkpoint.is_none());
        kill(&mut journal, "crash-halt", "synthetic offline crash", 110)
            .await
            .unwrap();
        let restart = FakeReader::new(
            &objects.store,
            &client,
            2,
            2,
            "filled",
            vec![activities(0, 2)],
        );
        assert_eq!(
            run(
                &mut journal,
                &objects.store,
                &restart,
                &plan,
                "retry",
                &mut progress,
                &|| Ok(110)
            )
            .await
            .unwrap(),
            (true, true)
        );
        assert_eq!(journal.portfolio.aggregate.cash, 998_000_000);
        assert_eq!(journal.view.lane.fills.len(), 2);
        assert_eq!(journal.view.lane.orders[&client].send_attempts, 1);
        assert!(journal.view.lane.killed);
        resume_checkpoint(
            &mut journal,
            &objects.store,
            &plan,
            progress.checkpoint.as_ref().unwrap(),
        )
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn forged_scope_and_uncaptured_or_modified_checkpoint_are_denied() {
        let objects = Objects::new();
        let (mut journal, plan, client) = fixture(1, false).await;
        let reader = FakeReader::new(
            &objects.store,
            &client,
            1,
            1,
            "filled",
            vec![activities(0, 1)],
        );
        let mut progress = Progress::empty();
        run(
            &mut journal,
            &objects.store,
            &reader,
            &plan,
            "proof",
            &mut progress,
            &|| Ok(110),
        )
        .await
        .unwrap();
        let original = progress.checkpoint.unwrap();
        let mut c: Checkpoint = store::json(&objects.store.object(&original).unwrap()).unwrap();
        c.end_portfolio_hash = "9".repeat(64);
        let forged = objects.store.publish(&canonical(&c).unwrap()).unwrap();
        assert!(
            resume_checkpoint(&mut journal, &objects.store, &plan, &forged)
                .await
                .is_err()
        );
        journal
            .apply(
                "forged-capture",
                Event::Capture {
                    capture_id: "forged-capture".into(),
                    digest: forged.clone(),
                    evidence_kind: "paper_recovery_checkpoint".into(),
                    at: 110,
                },
            )
            .await
            .unwrap();
        assert!(
            resume_checkpoint(&mut journal, &objects.store, &plan, &forged)
                .await
                .is_err()
        );
        let mut changed = plan.clone();
        changed.fee_micros = 1;
        assert!(
            resume_checkpoint(&mut journal, &objects.store, &changed, &original)
                .await
                .is_err()
        );
        for (i, (start, end)) in [(i64::MIN, i64::MAX), (-1, 0), (0, i64::MAX)]
            .into_iter()
            .enumerate()
        {
            let mut extreme: Checkpoint =
                store::json(&objects.store.object(&original).unwrap()).unwrap();
            extreme.start_version = start;
            extreme.end_version = end;
            let hash = objects
                .store
                .publish(&canonical(&extreme).unwrap())
                .unwrap();
            let id = format!("extreme-version-{i}");
            journal
                .apply(
                    &id,
                    Event::Capture {
                        capture_id: id.clone(),
                        digest: hash.clone(),
                        evidence_kind: "paper_recovery_checkpoint".into(),
                        at: 110,
                    },
                )
                .await
                .unwrap();
            assert!(
                resume_checkpoint(&mut journal, &objects.store, &plan, &hash)
                    .await
                    .is_err()
            );
        }
    }
    #[tokio::test]
    async fn duplicate_foreign_out_of_range_and_invalid_budget_fail_before_new_financial_effects() {
        let objects = Objects::new();
        let (mut journal, mut plan, client) = fixture(2, false).await;
        plan.max_pages = 0;
        assert!(plan.validate(&journal.view.lane, 110).is_err());
        plan.max_pages = 1;
        let mut duplicate = activities(0, 2);
        duplicate[1] = duplicate[0].clone();
        let reader = FakeReader::new(&objects.store, &client, 2, 2, "filled", vec![duplicate]);
        let before = journal.portfolio.clone();
        let mut progress = Progress::empty();
        assert!(run(
            &mut journal,
            &objects.store,
            &reader,
            &plan,
            "duplicate",
            &mut progress,
            &|| Ok(110)
        )
        .await
        .is_err());
        assert_eq!(journal.portfolio, before);
        let mut row = activities(0, 1);
        row[0]["transaction_time"] = json!("1970-01-01T00:01:39Z");
        let reader = FakeReader::new(&objects.store, &client, 2, 2, "filled", vec![row]);
        assert!(run(
            &mut journal,
            &objects.store,
            &reader,
            &plan,
            "outside",
            &mut progress,
            &|| Ok(110)
        )
        .await
        .is_err());
        assert_eq!(journal.portfolio, before);
        let mut row = activities(0, 1);
        row[0]["order_id"] = json!("foreign-broker-order");
        let reader = FakeReader::new(&objects.store, &client, 2, 2, "filled", vec![row]);
        assert!(run(
            &mut journal,
            &objects.store,
            &reader,
            &plan,
            "foreign",
            &mut progress,
            &|| Ok(110)
        )
        .await
        .is_err());
        assert_eq!(journal.portfolio, before);
        plan.max_records = 1;
        let reader = FakeReader::new(
            &objects.store,
            &client,
            2,
            2,
            "filled",
            vec![activities(0, 2)],
        );
        let mut limited = Progress::empty();
        assert_eq!(
            run(
                &mut journal,
                &objects.store,
                &reader,
                &plan,
                "record-limit",
                &mut limited,
                &|| Ok(110)
            )
            .await
            .unwrap(),
            (false, false)
        );
        assert!(limited.record_budget_exhausted);
        assert!(limited.checkpoint.is_none());
        assert_eq!(journal.portfolio, before);
    }
    #[tokio::test]
    async fn bounded_timeout_releases_pending_read_and_retains_cash_reservations_and_stop() {
        let objects = Objects::new();
        let (mut journal, plan, client) = fixture(2, false).await;
        let fake = FakeReader::new(&objects.store, &client, 2, 2, "filled", vec![]);
        struct Pending<'a>(&'a FakeReader);
        impl RecoveryReader for Pending<'_> {
            async fn account(&self, a: &str) -> Result<()> {
                self.0.account(a).await
            }
            async fn order(&self, c: &str) -> Result<Value> {
                self.0.order(c).await
            }
            async fn page(&self, _: &str, _: &str, _: Option<&str>) -> Result<Value> {
                self.0.calls.borrow_mut().push("pending-page".into());
                let request = self
                    .0
                    .objects
                    .publish(&canonical(&json!({"offline_pending_request":true})).unwrap())?;
                self.0
                    .pending
                    .borrow_mut()
                    .push(("http_request".into(), request));
                std::future::pending().await
            }
            async fn snapshot(&self) -> Result<Value> {
                self.0.snapshot().await
            }
            fn captures(&self) -> Result<Vec<(String, String)>> {
                self.0.captures()
            }
        }
        let reader = Pending(&fake);
        let before = journal.portfolio.clone();
        let mut progress = Progress::empty();
        let result = tokio::time::timeout(
            Duration::from_millis(5),
            run(
                &mut journal,
                &objects.store,
                &reader,
                &plan,
                "bounded",
                &mut progress,
                &|| Ok(110),
            ),
        )
        .await;
        assert!(result.is_err());
        drain(&mut journal, &reader, "bounded-failure", 110)
            .await
            .unwrap();
        kill(
            &mut journal,
            "bounded-halt",
            "synthetic offline timeout",
            110,
        )
        .await
        .unwrap();
        assert_eq!(journal.portfolio, before);
        assert!(journal.view.lane.killed);
        assert!(progress.checkpoint.is_none());
        assert_eq!(*fake.calls.borrow(), ["account", "pending-page"]);
        assert_eq!(journal.view.lane.orders[&client].send_attempts, 1);
    }
    #[tokio::test]
    #[ignore = "requires dedicated local KERRCO_TEST_DATABASE_URL; no provider calls"]
    async fn postgres_checkpoint_proof_and_committed_fill_restart_are_atomic_and_idempotent() {
        use quant_app::{
            portfolio::{PortfolioDefinition, PortfolioStore},
            registry::Registry,
        };
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
        let registry = Registry::connect(&url).await.unwrap();
        let database: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(registry.pool())
            .await
            .unwrap();
        assert_eq!(database, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        let objects = Objects::new();
        let (memory, mut plan, _) = fixture(2, false).await;
        let portfolios = PortfolioStore::new(registry.pool().clone());
        let portfolio = portfolios
            .create(PortfolioDefinition {
                schema: "internal-paper-portfolio/1".into(),
                name: format!("offline-recovery-{}", crate::store::unique()),
                initial_cash: 1_000_000_000,
                policy: PortfolioPolicy::default(),
            })
            .await
            .unwrap();
        let mut definition = memory.view.lane.definition.clone();
        definition.portfolio_id = portfolio.id.clone();
        definition.account_id = format!("offline-recovery-{}", crate::store::unique());
        let store = ExecutionStore::new(registry.pool().clone());
        let lane = store.create(definition.clone()).await.unwrap();
        for (i, row) in memory.rows.iter().take(3).enumerate() {
            let mut event = row.event.clone();
            if let Event::Observe { health, .. } = &mut event {
                health.account_id = definition.account_id.clone();
            }
            store
                .apply(&lane.id, i as i64, &format!("setup-{i}"), event)
                .await
                .unwrap();
        }
        let client = store
            .load(&lane.id)
            .await
            .unwrap()
            .lane
            .orders
            .keys()
            .next()
            .unwrap()
            .clone();
        store
            .apply(
                &lane.id,
                3,
                "setup-send",
                Event::BeginSend {
                    client_order_id: client.clone(),
                    at: 101,
                },
            )
            .await
            .unwrap();
        store
            .apply(
                &lane.id,
                4,
                "setup-ack",
                Event::Acknowledge {
                    client_order_id: client.clone(),
                    broker_order_id: "fixture-broker-order".into(),
                    at: 102,
                },
            )
            .await
            .unwrap();
        plan.client_order_ids = vec![client.clone()];
        let mut journal = DatabaseJournal {
            fence: store.dispatch_fence(&lane.id).await.unwrap(),
            pool: registry.pool().clone(),
            id: lane.id.clone(),
        };
        struct Crash<'a> {
            journal: &'a mut DatabaseJournal,
            once: bool,
        }
        impl Journal for Crash<'_> {
            async fn view(&mut self) -> Result<LaneView> {
                self.journal.view().await
            }
            async fn apply(&mut self, id: &str, event: Event) -> Result<Receipt> {
                let fill = matches!(event, Event::Fill { .. });
                let receipt = self.journal.apply(id, event).await?;
                if fill && self.once {
                    self.once = false;
                    bail!("synthetic process loss after committed database fill");
                }
                Ok(receipt)
            }
            async fn rows(&mut self, after: i64, through: i64) -> Result<Vec<StoredEvent>> {
                self.journal.rows(after, through).await
            }
        }
        // Only the account identity differs from the pure fake. This adapter
        // translates its fixed fixture identity without credentials/network.
        struct AccountFake<'a> {
            fake: &'a FakeReader,
            account: &'a str,
        }
        impl RecoveryReader for AccountFake<'_> {
            async fn account(&self, expected: &str) -> Result<()> {
                assert_eq!(expected, self.account);
                self.fake
                    .response(&json!({"offline_fixture":true,"id":expected}))
            }
            async fn order(&self, c: &str) -> Result<Value> {
                self.fake.order(c).await
            }
            async fn page(&self, a: &str, u: &str, c: Option<&str>) -> Result<Value> {
                self.fake.page(a, u, c).await
            }
            async fn snapshot(&self) -> Result<Value> {
                let mut value = self.fake.snapshot().await?;
                value["account"]["id"] = json!(self.account);
                self.fake.response(&value)?;
                Ok(value)
            }
            fn captures(&self) -> Result<Vec<(String, String)>> {
                self.fake.captures()
            }
        }
        let first = FakeReader::new(
            &objects.store,
            &client,
            2,
            2,
            "filled",
            vec![activities(0, 2)],
        );
        let first = AccountFake {
            fake: &first,
            account: &definition.account_id,
        };
        let mut progress = Progress::empty();
        assert!(run(
            &mut Crash {
                journal: &mut journal,
                once: true
            },
            &objects.store,
            &first,
            &plan,
            "actual-crash",
            &mut progress,
            &|| Ok(110)
        )
        .await
        .is_err());
        assert!(progress.checkpoint.is_none());
        kill(
            &mut journal,
            "actual-crash-halt",
            "synthetic offline process loss",
            110,
        )
        .await
        .unwrap();
        drop(journal);
        let before = portfolios.load(&portfolio.id).await.unwrap();
        assert_eq!(before.portfolio.aggregate.cash, 999_000_000);
        let mut journal = DatabaseJournal {
            fence: store.dispatch_fence(&lane.id).await.unwrap(),
            pool: registry.pool().clone(),
            id: lane.id.clone(),
        };
        let second = FakeReader::new(
            &objects.store,
            &client,
            2,
            2,
            "filled",
            vec![activities(0, 2)],
        );
        let second = AccountFake {
            fake: &second,
            account: &definition.account_id,
        };
        assert_eq!(
            run(
                &mut journal,
                &objects.store,
                &second,
                &plan,
                "actual-restart",
                &mut progress,
                &|| Ok(110)
            )
            .await
            .unwrap(),
            (true, true)
        );
        let checkpoint = progress.checkpoint.unwrap();
        let resumed = resume_checkpoint(&mut journal, &objects.store, &plan, &checkpoint)
            .await
            .unwrap();
        assert!(resumed.history_complete);
        assert_eq!(resumed.records, 2);
        let mut bad = plan.clone();
        bad.until = "1970-01-01T00:01:48Z".into();
        assert!(
            resume_checkpoint(&mut journal, &objects.store, &bad, &checkpoint)
                .await
                .is_err()
        );
        let final_view = journal.view().await.unwrap();
        assert!(final_view.lane.killed);
        assert_eq!(final_view.lane.orders[&client].send_attempts, 1);
        assert_eq!(final_view.lane.fills.len(), 2);
        drop(journal);
        let after = portfolios.load(&portfolio.id).await.unwrap();
        assert_eq!(after.portfolio.aggregate.cash, 998_000_000);
        assert_eq!(
            after.portfolio.journals.len(),
            before.portfolio.journals.len() + 1
        );
        assert!(
            !final_view
                .lane
                .report(1000)
                .unwrap()
                .eligible_for_human_operating_review
        );
    }
}
