//! Explicit execution controls; dormant live routing requires separate authority.
use crate::{
    alpaca_broker::{self, PaperBroker},
    service::Service,
    store::{self, read_bounded},
};
use anyhow::{bail, Context, Result};
use clap::Subcommand;
use quant_app::execution::{verify_ed25519, AcceptanceBinding, ExecutionStore, HumanAcceptance};
use quant_core::{
    execution::{CapitalGrant, Environment, Event, Lane, LaneDefinition, LoadedBundle},
    identity::{canonical, digest},
    portfolio::{ObservedMark, Portfolio, PortfolioEvent, PortfolioPolicy},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command as Process,
};
#[derive(Subcommand)]
pub enum Command {
    RecoverPaper {
        id: String,
        plan: PathBuf,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        confirm_account: String,
        #[arg(long)]
        resume: Option<String>,
    },
    PollFills {
        id: String,
        after: String,
        until: String,
        marks: PathBuf,
        #[arg(long)]
        page_token: Option<String>,
        /// Resolve one ambiguous submission by its original client identity.
        #[arg(long)]
        resolve_client_order_id: Option<String>,
        #[arg(long)]
        fee_micros: String,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        confirm_account: String,
    },
    Kill {
        id: String,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        reason: String,
    },
    Revoke {
        id: String,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        reason: String,
    },
    Create {
        input: PathBuf,
    },
    Show {
        id: String,
    },
    List,
    Apply {
        id: String,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        input: PathBuf,
    },
    Activate {
        id: String,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        at: i64,
        #[arg(long)]
        confirm_account: String,
        #[arg(long)]
        enable_paper_trading: bool,
        #[arg(long)]
        grant: Option<PathBuf>,
    },
    ArmLiveController {
        id: String,
        grant: PathBuf,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        at: i64,
        #[arg(long)]
        confirm_account: String,
        #[arg(long)]
        enable_signed_live_controller: bool,
    },
    Send {
        id: String,
        client_order_id: String,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        at: i64,
        #[arg(long)]
        enable_paper_orders: bool,
        #[arg(long)]
        enable_live_transport: bool,
        #[arg(long)]
        confirm_account: String,
    },
    Cancel {
        id: String,
        client_order_id: String,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        at: i64,
        #[arg(long)]
        enable_paper_orders: bool,
        #[arg(long)]
        enable_live_transport: bool,
        #[arg(long)]
        confirm_account: String,
    },
    Reconcile {
        id: String,
        input: PathBuf,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        at: i64,
    },
    ObserveSnapshot {
        id: String,
        input: PathBuf,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        #[arg(long)]
        at: i64,
        #[arg(long)]
        feed_observed_at: i64,
    },
    ImportActivity {
        id: String,
        input: PathBuf,
        marks: PathBuf,
        #[arg(long)]
        fee_micros: String,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
    },
    ImportTrade {
        id: String,
        input: PathBuf,
        marks: PathBuf,
        #[arg(long)]
        fee_micros: String,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
    },
    Qualification {
        id: String,
        #[arg(long)]
        at: i64,
    },
    VerifyBundle {
        input: PathBuf,
    },
    TrustKey {
        input: PathBuf,
        #[arg(long)]
        operator_install_trust_anchor: bool,
    },
    RevokeKey {
        key_id: String,
        #[arg(long)]
        reason: String,
    },
    InstallAcceptance {
        input: PathBuf,
        #[arg(long)]
        signature_hex: String,
    },
    VerifyGrant {
        grant: PathBuf,
        #[arg(long)]
        signature_hex: String,
    },
    BrokerRead {
        #[command(subcommand)]
        command: ReadCommand,
    },
    FaultHarness {
        input: PathBuf,
    },
}
#[derive(Subcommand)]
pub enum ReadCommand {
    Fills {
        after: String,
        until: String,
        #[arg(long)]
        page_token: Option<String>,
    },
    Account,
    Asset {
        symbol: String,
    },
    Snapshot,
    Order {
        client_order_id: String,
    },
}
#[allow(clippy::too_many_arguments)]
async fn capture_file(
    store: &ExecutionStore,
    s: &Service,
    id: &str,
    version: i64,
    event_id: &str,
    input: &Path,
    at: i64,
    kind: &str,
) -> Result<i64> {
    bounded_event_id(event_id)?;
    let bytes = read_bounded(input)?;
    let digest = s.store.publish(&bytes)?;
    let receipt = store
        .apply(
            id,
            version,
            &format!("{event_id}-capture"),
            Event::Capture {
                capture_id: format!("{event_id}-capture"),
                digest,
                evidence_kind: kind.into(),
                at,
            },
        )
        .await?;
    Ok(receipt.version)
}
fn load<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T> {
    store::json(&read_bounded(p)?)
}
fn bounded_event_id(event_id: &str) -> Result<()> {
    if event_id.is_empty()
        || event_id.len() > 64
        || !event_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
    {
        bail!("execution command event identity must be a bounded 64-character identifier");
    }
    Ok(())
}
async fn captured_apply(
    store: &ExecutionStore,
    id: &str,
    version: i64,
    event_id: &str,
    event: Result<Event>,
    at: i64,
) -> Result<Value> {
    match event {
        Ok(event) => match store.apply(id, version, event_id, event).await {
            Ok(receipt) => Ok(json!({"accepted":true,"receipt":receipt})),
            Err(_) => {
                let current = store.load(id).await?;
                let receipt=store.apply(id,current.version,&format!("{event_id}-denied"),Event::Kill{reason:"captured broker financial event denied; exact ledger reconciliation required".into(),at}).await?;
                Ok(json!({"accepted":false,"halted":true,"receipt":receipt}))
            }
        },
        Err(_) => {
            let receipt=store.apply(id,version,&format!("{event_id}-denied"),Event::Kill{reason:"captured broker event malformed or unsupported; operator incident review required".into(),at}).await?;
            Ok(json!({"accepted":false,"halted":true,"receipt":receipt}))
        }
    }
}
fn current_network_time(at: i64) -> Result<()> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    if now.abs_diff(at) > 5 {
        bail!("network execution time must be within five seconds of the current clock");
    }
    Ok(())
}
async fn native_preflight(
    fence: &mut quant_app::execution::DispatchFence,
    broker: &PaperBroker,
    mut version: i64,
    event_id: &str,
    feed_at: i64,
) -> Result<(i64, i64)> {
    let snapshot = broker.snapshot().await;
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    for (i, (kind, digest)) in broker.take_captures()?.into_iter().enumerate() {
        let receipt = fence
            .apply(
                version,
                &format!("{event_id}-preflight-capture-{i}"),
                Event::Capture {
                    capture_id: format!("{event_id}-preflight-capture-{i}"),
                    digest,
                    evidence_kind: kind,
                    at,
                },
            )
            .await?;
        version = receipt.version;
    }
    let health = snapshot.and_then(|raw| alpaca_broker::normalize_health(&raw, at, feed_at));
    let observation=match health {
        Ok(health)=>Event::Observe{health,at},
        Err(_)=>Event::Kill{reason:"native account preflight failed authentication or normalization; incident review required".into(),at},
    };
    let receipt = fence
        .apply(version, &format!("{event_id}-preflight"), observation)
        .await?;
    Ok((receipt.version, at))
}
fn transport_guard(lane: &Lane, account: &str, paper: bool, live: bool, at: i64) -> Result<()> {
    if live {
        if paper {
            bail!("paper and live transport flags are mutually exclusive");
        }
        alpaca_broker::live_scope(lane, account, true, at)
    } else {
        network_guard(lane, account, paper)
    }
}
fn transport(s: &Service, lane: &Lane, account: &str, live: bool, at: i64) -> Result<PaperBroker> {
    if live {
        PaperBroker::from_live_environment(s.store.clone(), lane, account, true, at)
    } else {
        PaperBroker::from_environment(s.store.clone())
    }
}
fn network_guard(lane: &Lane, account: &str, enabled: bool) -> Result<()> {
    if !enabled
        || lane.definition.environment != Environment::AlpacaPaper
        || lane.definition.account_id != account
    {
        bail!("paper transport requires explicit flag and exact paper account; live transport disabled");
    }
    Ok(())
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BundleArtifact {
    digest: String,
    dependencies: Vec<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BundleRoot {
    schema: String,
    artifacts: BTreeMap<String, BundleArtifact>,
}
pub(crate) fn verify_loaded(s: &Service, b: &LoadedBundle) -> Result<Value> {
    b.id().map_err(anyhow::Error::msg)?;
    let bytes = s.store.object(&b.root_digest)?;
    let root: BundleRoot = store::json(&bytes)?;
    if root.schema != "execution-root/1"
        || canonical(&root).map_err(anyhow::Error::msg)? != bytes
        || root.artifacts.len() != b.artifacts.len()
    {
        bail!("loaded root closure schema/canonical identity mismatch");
    }
    if b.artifacts.get("execution_binary") != Some(&s.build_digest) {
        bail!("loaded executable is outside the frozen transitive bundle");
    }
    for (name, h) in &b.artifacts {
        let a = root
            .artifacts
            .get(name)
            .context("artifact absent from root closure")?;
        if a.digest != *h || a.dependencies.iter().any(|x| !b.artifacts.contains_key(x)) {
            bail!("transitive bundle dependency mismatch");
        }
        if name != "execution_binary" {
            s.store.object(h)?;
        }
    }
    Ok(
        json!({"bundle_id":b.id().map_err(anyhow::Error::msg)?,"root_digest":b.root_digest,"loaded_artifacts":b.artifacts.len(),"binary_digest":s.build_digest,"qualified":false,"live_eligible":false}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FaultHarness {
    definition: LaneDefinition,
    #[serde(with = "quant_core::ledger::wire")]
    initial_cash: i128,
    portfolio_events: Vec<PortfolioEvent>,
    events: Vec<Event>,
    expected_rejections: Vec<usize>,
}
fn fault_harness(input: FaultHarness) -> Result<Value> {
    if input.definition.environment != Environment::Offline
        || input.events.len() > 1000
        || input.portfolio_events.len() > 1000
    {
        bail!("fault harness accepts bounded offline fixtures only");
    }
    let mut portfolio = Portfolio::new(input.initial_cash, PortfolioPolicy::default())
        .map_err(anyhow::Error::msg)?;
    for (i, e) in input.portfolio_events.into_iter().enumerate() {
        portfolio
            .apply(&format!("fixture-{i}"), e)
            .map_err(anyhow::Error::msg)?;
    }
    let mut lane = Lane::new(input.definition).map_err(anyhow::Error::msg)?;
    let mut rejected = vec![];
    for (i, e) in input.events.iter().enumerate() {
        let previous = (lane.clone(), portfolio.clone());
        match lane.apply(&mut portfolio, e, &format!("fault-{i}")) {
            Ok(_) => {
                if input.expected_rejections.contains(&i) {
                    bail!("fault event {i} unexpectedly accepted");
                }
            }
            Err(_) => {
                if !input.expected_rejections.contains(&i) {
                    bail!("fault event {i} unexpectedly denied");
                }
                if previous != (lane.clone(), portfolio.clone()) {
                    bail!("denied fault event mutated state");
                }
                rejected.push(i);
            }
        }
    }
    portfolio.validate().map_err(anyhow::Error::msg)?;
    Ok(
        json!({"schema":"execution-fault-harness/1","events":input.events.len(),"expected_rejections":rejected,"lane_hash":digest(&canonical(&lane).map_err(anyhow::Error::msg)?),"portfolio_hash":digest(&canonical(&portfolio).map_err(anyhow::Error::msg)?),"qualified":false,"live_eligible":false}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrustKey {
    key_id: String,
    public_key_pem: String,
    purposes: Vec<String>,
}
/// Actual Ed25519 verification, never a string comparison or synthetic acceptance.
fn inspect_ed25519_key(pem: &str) -> Result<()> {
    if pem.len() > 4096 || !pem.starts_with("-----BEGIN PUBLIC KEY-----") {
        bail!("invalid public key PEM");
    }
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "kerrco-ed25519-key-{}-{suffix}",
        std::process::id()
    ));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    f.write_all(pem.as_bytes())?;
    f.sync_all()?;
    drop(f);
    let result = Process::new("/usr/bin/openssl")
        .args(["pkey", "-pubin", "-in"])
        .arg(&path)
        .args(["-text", "-noout"])
        .env_clear()
        .output();
    let cleanup = fs::remove_file(path);
    let out = result?;
    cleanup?;
    if !out.status.success() || !String::from_utf8_lossy(&out.stdout).contains("ED25519") {
        bail!("authority key must be Ed25519");
    }
    Ok(())
}
pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    let store = ExecutionStore::new(s.registry.pool().clone());
    Ok(match command {
        Command::RecoverPaper {
            id,
            plan,
            expected_version,
            event_id,
            confirm_account,
            resume,
        } => {
            crate::paper_recovery::execute(
                s,
                crate::paper_recovery::RecoveryArgs {
                    id,
                    plan,
                    expected_version,
                    event_id,
                    confirm_account,
                    resume,
                },
            )
            .await?
        }
        Command::Kill {
            id,
            event_id,
            reason,
        } => {
            bounded_event_id(&event_id)?;
            let at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs() as i64;
            serde_json::to_value(store.halt(&id, &event_id, &reason, at, false).await?)?
        }
        Command::Revoke {
            id,
            event_id,
            reason,
        } => {
            bounded_event_id(&event_id)?;
            let at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs() as i64;
            serde_json::to_value(store.halt(&id, &event_id, &reason, at, true).await?)?
        }

        Command::Create { input } => {
            serde_json::to_value(store.create(load::<LaneDefinition>(&input)?).await?)?
        }
        Command::Show { id } => serde_json::to_value(store.load_consistent(&id).await?)?,
        Command::List => serde_json::to_value(store.list().await?)?,
        Command::Apply {
            id,
            expected_version,
            event_id,
            input,
        } => {
            let event: Event = load(&input)?;
            let lane = store.load(&id).await?.lane;
            if lane.definition.environment != Environment::Offline
                && (matches!(event, Event::Capture { .. })
                    || matches!(&event,Event::Fill{fill,..} if fill.source_capture.is_some()))
            {
                bail!("native transport evidence cannot be supplied through generic controls");
            }
            if lane.definition.environment != Environment::Offline
                && matches!(
                    event,
                    Event::Activate { .. } | Event::BeginSend { .. } | Event::RequestCancel { .. }
                )
            {
                bail!("real paper dispatch/activation requires its explicit flagged command");
            }
            if event.risk_admission_at().is_some()
                && lane.definition.environment != Environment::Offline
            {
                verify_loaded(s, &lane.definition.bundle)?;
            }
            serde_json::to_value(store.apply(&id, expected_version, &event_id, event).await?)?
        }
        Command::Activate {
            id,
            expected_version,
            event_id,
            at,
            confirm_account,
            enable_paper_trading,
            grant,
        } => {
            let mut fence = store.dispatch_fence(&id).await?;
            let initial = fence.load().await?;
            if initial.version != expected_version {
                bail!("activation compare-and-swap conflict");
            }
            let lane = initial.lane;
            network_guard(&lane, &confirm_account, enable_paper_trading)?;
            bounded_event_id(&event_id)?;
            current_network_time(at)?;
            verify_loaded(s, &lane.definition.bundle)?;
            let grant = grant
                .as_ref()
                .map(|p| load::<CapitalGrant>(p))
                .transpose()?;
            if grant.is_some() {
                bail!("paper activation cannot use a live grant");
            }
            let broker = PaperBroker::from_environment(s.store.clone())?;
            let feed_at = lane
                .health
                .as_ref()
                .context("current feed observation required before activation")?
                .feed_observed_at;
            let (version, at) =
                native_preflight(&mut fence, &broker, expected_version, &event_id, feed_at).await?;
            serde_json::to_value(
                fence
                    .apply(version, &event_id, Event::Activate { grant, at })
                    .await?,
            )?
        }
        Command::ArmLiveController {
            id,
            grant,
            expected_version,
            event_id,
            at,
            confirm_account,
            enable_signed_live_controller,
        } => {
            bounded_event_id(&event_id)?;
            current_network_time(at)?;
            let mut fence = store.dispatch_fence(&id).await?;
            let initial = fence.load().await?;
            if initial.version != expected_version {
                bail!("controller activation compare-and-swap conflict");
            }
            let lane = initial.lane;
            if !enable_signed_live_controller
                || lane.definition.environment != Environment::Live
                || lane.definition.account_id != confirm_account
            {
                bail!("arming requires an exact live lane/account and explicit signed-controller flag");
            }
            verify_loaded(s, &lane.definition.bundle)?;
            let grant: CapitalGrant = load(&grant)?;
            fence.authorize_activation(&grant, at).await?;
            let broker = PaperBroker::from_live_cleanup_environment(
                s.store.clone(),
                &lane,
                &confirm_account,
                true,
            )?;
            let feed_at = lane
                .health
                .as_ref()
                .context("current feed observation required before activation")?
                .feed_observed_at;
            let (version, at) =
                native_preflight(&mut fence, &broker, expected_version, &event_id, feed_at).await?;
            let receipt = fence
                .apply(
                    version,
                    &event_id,
                    Event::Activate {
                        grant: Some(grant),
                        at,
                    },
                )
                .await?;
            json!({"receipt":receipt,"signed_controller_armed":true,"live_order_transport_available":true,"live_transport_enabled_by_default":false,"orders_submitted":0})
        }
        Command::Send {
            id,
            client_order_id,
            expected_version,
            event_id,
            at,
            enable_paper_orders,
            enable_live_transport,
            confirm_account,
        } => {
            let mut fence = store.dispatch_fence(&id).await?;
            let initial = fence.load().await?;
            if initial.version != expected_version {
                bail!("send compare-and-swap conflict before transport");
            }
            let lane = initial.lane;
            let pending = lane
                .orders
                .get(&client_order_id)
                .context("unknown reserved client identity")?;
            if pending.state != quant_core::risk::OrderState::Reserved || pending.send_attempts != 0
            {
                bail!("existing submission must be reconciled, never resent");
            }
            transport_guard(
                &lane,
                &confirm_account,
                enable_paper_orders,
                enable_live_transport,
                at,
            )?;
            bounded_event_id(&event_id)?;
            current_network_time(at)?;
            verify_loaded(s, &lane.definition.bundle)?;
            // A stale/revoked live controller cannot make even the preflight
            // account request through the new-risk capability.
            if lane.definition.environment == Environment::Live {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_secs() as i64;
                fence.authorize_transport(now).await?;
            }
            let broker = transport(s, &lane, &confirm_account, enable_live_transport, at)?;
            // Refresh actual account/positions/open orders/clock through native
            // HTTP. Operator-supplied snapshots cannot carry new risk across
            // this boundary on their own.
            let feed_at = lane
                .health
                .as_ref()
                .context("feed observation absent")?
                .feed_observed_at;
            let (version, snapshot_at) =
                native_preflight(&mut fence, &broker, expected_version, &event_id, feed_at).await?;
            if fence.load().await?.lane.killed {
                return Ok(
                    json!({"lane_id":id,"transport_skipped":true,"reason":"native account preflight halted the lane","reservations_retained":true,"orders_submitted":0}),
                );
            }
            // The irreversible network boundary follows a committed send marker.
            let begun = fence
                .apply(
                    version,
                    &event_id,
                    Event::BeginSend {
                        client_order_id: client_order_id.clone(),
                        at: snapshot_at,
                    },
                )
                .await?;
            // Exact retry returns the receipt but must never resend a committed marker.
            if !begun.newly_applied || begun.version != version + 1 {
                bail!("send marker already exists; reconcile by client ID instead of retrying transport");
            }
            let current = fence.load().await?;
            if current.lane.killed || !current.lane.activated {
                return Ok(
                    json!({"send_marker":begun,"transport_skipped":true,"reason":"lane halted after durable send intent; reconcile the retained commitment","reservations_retained":true}),
                );
            }
            let transport_at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs() as i64;
            let deadline = fence.authorize_transport(transport_at).await;
            if deadline.is_err() {
                return Ok(
                    json!({"send_marker":begun,"transport_skipped":true,"reason":"current account/feed/session/grant/readiness no longer authorizes transport; retained commitment requires reconciliation","reservations_retained":true}),
                );
            }
            let order = current
                .lane
                .orders
                .get(&client_order_id)
                .context("missing durable order")?;
            let observed = match broker.send_limit(order, deadline?).await {
                Ok(v) => match alpaca_broker::normalize_order(&current.lane, &v, at) {
                    Ok(events) => events,
                    Err(_) => vec![Event::Unknown {
                        client_order_id: client_order_id.clone(),
                        reason: "paper order response failed frozen-intent reconciliation".into(),
                        at,
                    }],
                },
                Err(_) => vec![Event::Unknown {
                    client_order_id: client_order_id.clone(),
                    reason:
                        "paper submission outcome unknown; reconcile by client ID, never resubmit"
                            .into(),
                    at,
                }],
            };
            let mut version = current.version;
            let mut receipts = vec![];
            for (i, (kind, digest)) in broker.take_captures()?.into_iter().enumerate() {
                let r = fence
                    .apply(
                        version,
                        &format!("{event_id}-capture-{i}"),
                        Event::Capture {
                            capture_id: format!("{event_id}-capture-{i}"),
                            digest,
                            evidence_kind: kind,
                            at,
                        },
                    )
                    .await?;
                version = r.version;
                receipts.push(r);
            }

            for (i, e) in observed.into_iter().enumerate() {
                let r = fence
                    .apply(version, &format!("{event_id}-response-{i}"), e)
                    .await?;
                version = r.version;
                receipts.push(r);
            }
            let final_view = fence.load().await?;
            let final_order = final_view
                .lane
                .orders
                .get(&client_order_id)
                .context("durable order absent after transport")?;
            json!({"send_marker":begun,"receipts":receipts,"client_order_id":client_order_id,"order_state":final_order.state,"halted":final_view.lane.killed,"transport_attempted":true,"environment":current.lane.definition.environment,"qualified":false,"live_eligible":false})
        }
        Command::Cancel {
            id,
            client_order_id,
            expected_version,
            event_id,
            at,
            enable_paper_orders,
            enable_live_transport,
            confirm_account,
        } => {
            let mut fence = store.dispatch_fence(&id).await?;
            let lane = fence.load().await?.lane;
            if enable_live_transport {
                if enable_paper_orders
                    || lane.definition.environment != Environment::Live
                    || lane.definition.account_id != confirm_account
                {
                    bail!("cleanup requires exact live account and a single explicit live flag");
                }
            } else {
                network_guard(&lane, &confirm_account, enable_paper_orders)?;
            }
            bounded_event_id(&event_id)?;
            current_network_time(at)?;
            let bid = lane
                .orders
                .get(&client_order_id)
                .and_then(|o| o.broker_order_id.as_ref())
                .context("resolved broker order ID required")?
                .clone();
            let broker = if enable_live_transport {
                PaperBroker::from_live_cleanup_environment(
                    s.store.clone(),
                    &lane,
                    &confirm_account,
                    true,
                )?
            } else {
                PaperBroker::from_environment(s.store.clone())?
            };
            broker.verify_account(&confirm_account).await?;
            let receipt = fence
                .apply(
                    expected_version,
                    &event_id,
                    Event::RequestCancel {
                        client_order_id,
                        at,
                    },
                )
                .await?;
            if !receipt.newly_applied || receipt.version != expected_version + 1 {
                bail!("cancel marker already exists; reconcile before another cancellation");
            }
            let accepted = broker.cancel(&bid).await.is_ok();
            let mut version = receipt.version;
            let mut captures = vec![];
            for (i, (kind, digest)) in broker.take_captures()?.into_iter().enumerate() {
                let r = fence
                    .apply(
                        version,
                        &format!("{event_id}-capture-{i}"),
                        Event::Capture {
                            capture_id: format!("{event_id}-capture-{i}"),
                            digest,
                            evidence_kind: kind,
                            at,
                        },
                    )
                    .await?;
                version = r.version;
                captures.push(r);
            }
            json!({"receipt":receipt,"captures":captures,"cancel_request_transport_succeeded":accepted,"terminal_cancellation_confirmed":false,"reservations_retained":true})
        }
        Command::Reconcile {
            id,
            input,
            expected_version,
            event_id,
            at,
        } => {
            let mut view = store.load(&id).await?;
            if view.version != expected_version {
                bail!("execution version conflict");
            }
            view.version = capture_file(
                &store,
                s,
                &id,
                view.version,
                &event_id,
                &input,
                at,
                "polled_order",
            )
            .await?;
            let normalized = (|| {
                let raw: Value = load(&input)?;
                alpaca_broker::normalize_order(&view.lane, &raw, at)
            })();
            let events=match normalized {Ok(events)=>events,Err(_)=>vec![Event::Kill{reason:"captured broker order cannot reconcile; exact executions or operator review required".into(),at}]};
            let mut receipts = vec![];
            for (i, e) in events.into_iter().enumerate() {
                let r = store
                    .apply(&id, view.version, &format!("{event_id}-{i}"), e)
                    .await?;
                view.version = r.version;
                receipts.push(r);
            }
            json!({"receipts":receipts,"qualified":false,"live_eligible":false})
        }
        Command::ObserveSnapshot {
            id,
            input,
            expected_version,
            event_id,
            at,
            feed_observed_at,
        } => {
            let expected_version = capture_file(
                &store,
                s,
                &id,
                expected_version,
                &event_id,
                &input,
                at,
                "account_snapshot",
            )
            .await?;
            let event = (|| {
                let raw: Value = load(&input)?;
                Ok(Event::Observe {
                    health: alpaca_broker::normalize_health(&raw, at, feed_observed_at)?,
                    at,
                })
            })();
            captured_apply(&store, &id, expected_version, &event_id, event, at).await?
        }
        Command::ImportActivity {
            id,
            input,
            marks,
            fee_micros,
            expected_version,
            event_id,
        } => {
            let lane = store.load(&id).await?.lane;
            let at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs() as i64;
            let version = capture_file(
                &store,
                s,
                &id,
                expected_version,
                &event_id,
                &input,
                at,
                "fill_activity",
            )
            .await?;
            let event = (|| {
                let raw: Value = load(&input)?;
                alpaca_broker::normalize_activity(
                    &lane,
                    &raw,
                    fee_micros.parse()?,
                    load::<BTreeMap<String, ObservedMark>>(&marks)?,
                )
            })();
            captured_apply(&store, &id, version, &event_id, event, at).await?
        }
        Command::ImportTrade {
            id,
            input,
            marks,
            fee_micros,
            expected_version,
            event_id,
        } => {
            let lane = store.load(&id).await?.lane;
            let capture_at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs() as i64;
            let expected_version = capture_file(
                &store,
                s,
                &id,
                expected_version,
                &event_id,
                &input,
                capture_at,
                "trade_update",
            )
            .await?;
            let event = (|| {
                let raw: Value = load(&input)?;
                alpaca_broker::normalize_trade(
                    &lane,
                    &raw,
                    fee_micros.parse()?,
                    load::<BTreeMap<String, ObservedMark>>(&marks)?,
                )
            })();
            captured_apply(&store, &id, expected_version, &event_id, event, capture_at).await?
        }
        Command::PollFills {
            id,
            after,
            until,
            marks,
            page_token,
            resolve_client_order_id,
            fee_micros,
            expected_version,
            event_id,
            confirm_account,
        } => {
            bounded_event_id(&event_id)?;
            let mut fence = store.dispatch_fence(&id).await?;
            let mut view = fence.load().await?;
            if view.version != expected_version
                || view.lane.definition.environment != Environment::AlpacaPaper
                || view.lane.definition.account_id != confirm_account
            {
                bail!("native fill polling requires exact paper lane/account/version");
            }
            verify_loaded(s, &view.lane.definition.bundle)?;
            let marks: BTreeMap<String, ObservedMark> = load(&marks)?;
            let fee: i128 = fee_micros.parse()?;
            let config_hash = view
                .lane
                .definition
                .bundle
                .artifacts
                .get("execution_config")
                .context("native operating poll requires frozen execution configuration")?;
            let config: quant_core::simulation::ExecutionConfig =
                store::json(&s.store.object(config_hash)?)?;
            let declared_fee =
                quant_core::ledger::parse_micros(&config.fee).map_err(anyhow::Error::msg)?;
            if fee < declared_fee || fee < 0 {
                bail!("poll fee cannot understate the frozen execution cost model");
            }
            if let Some(client) = &resolve_client_order_id {
                let order = view
                    .lane
                    .orders
                    .get(client)
                    .context("unknown original client identity")?;
                if order.send_attempts != 1 {
                    bail!("lookup recovery requires an existing single-attempt submission");
                }
            }
            let broker = PaperBroker::from_environment(s.store.clone())?;
            let fetched = alpaca_broker::poll_fills_once(
                &broker,
                &confirm_account,
                resolve_client_order_id.as_deref(),
                &after,
                &until,
                page_token.as_deref(),
            )
            .await;
            let captures = broker.take_captures()?;
            let source = captures
                .iter()
                .rev()
                .find(|(kind, _)| kind == "native_paper_response")
                .map(|(_, hash)| hash.clone());
            let at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs() as i64;
            for (i, (kind, digest)) in captures.into_iter().enumerate() {
                let receipt = fence
                    .apply(
                        view.version,
                        &format!("{event_id}-capture-{i}"),
                        Event::Capture {
                            capture_id: format!("{event_id}-capture-{i}"),
                            digest,
                            evidence_kind: kind,
                            at,
                        },
                    )
                    .await?;
                view.version = receipt.version;
            }
            let (resolved, page) = match fetched {
                Ok(v) => v,
                Err(_) => {
                    fence.apply(view.version,&format!("{event_id}-transport-failed"),Event::Kill{reason:"native history transport failed; retained captures require incident review".into(),at}).await?;
                    return Ok(
                        json!({"lane_id":id,"transport_failed":true,"halted":true,"orders_submitted":0,"qualified":false,"live_eligible":false}),
                    );
                }
            };
            let source = source.context("native FILL response capture absent")?;
            if let Some(raw) = resolved {
                let events = match alpaca_broker::normalize_order(&view.lane, &raw, at) {
                    Ok(events) => events,
                    Err(_) => vec![Event::Kill {
                        reason: "native client lookup cannot reconcile exact frozen intent".into(),
                        at,
                    }],
                };
                for (i, event) in events.into_iter().enumerate() {
                    let receipt = fence
                        .apply(view.version, &format!("{event_id}-lookup-{i}"), event)
                        .await?;
                    view.version = receipt.version;
                }
            }
            let activities = page["activities"]
                .as_array()
                .context("native fill page missing activities")?;
            let mut applied = 0usize;
            for (i, activity) in activities.iter().enumerate() {
                view = fence.load().await?;
                let mut event = match alpaca_broker::normalize_activity(
                    &view.lane,
                    activity,
                    fee,
                    marks.clone(),
                ) {
                    Ok(e) => e,
                    Err(_) => {
                        fence.apply(view.version,&format!("{event_id}-invalid-{i}"),Event::Kill{reason:"native FILL history cannot reconcile; resolve exact client/order identity before resuming".into(),at}).await?;
                        break;
                    }
                };
                if let Event::Fill { fill, .. } = &mut event {
                    fill.source_capture = Some(source.clone());
                }
                match fence
                    .apply(view.version, &format!("{event_id}-fill-{i}"), event)
                    .await
                {
                    Ok(_) => applied += 1,
                    Err(_) => {
                        let current = fence.load().await?;
                        fence.apply(current.version,&format!("{event_id}-denied-{i}"),Event::Kill{reason:"native FILL history denied; incident reconciliation required".into(),at}).await?;
                        break;
                    }
                }
            }
            let final_view = fence.load().await?;
            json!({"lane_id":id,"applied_records":applied,"returned_records":activities.len(),"source_capture":source,"next_page_token":page["next_page_token"],"complete":page["complete"],"halted":final_view.lane.killed,"orders_submitted":0,"qualified":false,"live_eligible":false})
        }
        Command::Qualification { id, at } => serde_json::to_value(
            store
                .load_consistent(&id)
                .await?
                .lane
                .report(at)
                .map_err(anyhow::Error::msg)?,
        )?,
        Command::VerifyBundle { input } => verify_loaded(s, &load::<LoadedBundle>(&input)?)?,
        Command::TrustKey {
            input,
            operator_install_trust_anchor,
        } => {
            if !operator_install_trust_anchor {
                bail!("operator trust-anchor installation requires the explicit flag and a genuine human public key");
            }
            let key: TrustKey = load(&input)?;
            if key.key_id.is_empty()
                || key.key_id.len() > 128
                || !key
                    .key_id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-.:".contains(&c))
            {
                bail!("invalid authority key identity");
            }
            inspect_ed25519_key(&key.public_key_pem)?;
            if key.purposes.is_empty()
                || key.purposes.len() > 3
                || key
                    .purposes
                    .iter()
                    .any(|p| !["scientific", "operating", "capital"].contains(&p.as_str()))
                || key
                    .purposes
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != key.purposes.len()
            {
                bail!("authority key requires explicit unique scientific, operating or capital purposes");
            }
            let count=sqlx::query("INSERT INTO quant.execution_authority_keys(key_id,public_key_pem,purposes)VALUES($1,$2,$3) ON CONFLICT DO NOTHING").bind(&key.key_id).bind(&key.public_key_pem).bind(&key.purposes).execute(s.registry.pool()).await?.rows_affected();
            let row = sqlx::query(
                "SELECT public_key_pem,enabled,purposes FROM quant.execution_authority_keys WHERE key_id=$1",
            )
            .bind(&key.key_id)
            .fetch_one(s.registry.pool())
            .await?;
            if row.try_get::<String, _>("public_key_pem")? != key.public_key_pem
                || row.try_get::<Vec<String>, _>("purposes")? != key.purposes
            {
                bail!("immutable authority public key conflict");
            }
            json!({"key_id":key.key_id,"inserted":count==1,"enabled":row.try_get::<bool,_>("enabled")?,"activated":false})
        }
        Command::RevokeKey { key_id, reason } => {
            if reason.trim().is_empty() || reason.len() > 1024 {
                bail!("revocation requires an incident reference");
            }
            let mut tx = s.registry.pool().begin().await?;
            let count=sqlx::query("UPDATE quant.execution_authority_keys SET enabled=false WHERE key_id=$1 AND enabled").bind(&key_id).execute(&mut *tx).await?.rows_affected();
            sqlx::query("INSERT INTO quant.audit(action,entity_id,detail)VALUES('execution_authority_key_revoked',$1,$2)").bind(&key_id).bind(json!({"reason":reason})).execute(&mut *tx).await?;
            tx.commit().await?;
            json!({"key_id":key_id,"newly_revoked":count==1,"new_execution_authority_denied":true})
        }
        Command::InstallAcceptance {
            input,
            signature_hex,
        } => {
            let acceptance: HumanAcceptance = load(&input)?;
            if acceptance.schema != "human-evidence-acceptance/1"
                || !["scientific", "operating"].contains(&acceptance.kind.as_str())
                || acceptance.environment != Environment::Live
                || !acceptance.accepted
                || acceptance.reviewed_at < 0
                || acceptance.expires_at <= acceptance.reviewed_at
                || !quant_core::identity::valid_digest(&acceptance.bundle_id)
                || !quant_core::identity::valid_digest(&acceptance.report_digest)
                || acceptance.account_id.is_empty()
                || acceptance.review_reference.trim().is_empty()
                || acceptance.review_reference.len() > 1024
            {
                bail!("invalid exact human evidence acceptance");
            }
            // Require the actual referenced report bytes to exist; a claimed receipt is insufficient.
            s.store.object(&acceptance.report_digest)?;
            if acceptance.bundle.id().map_err(anyhow::Error::msg)? != acceptance.bundle_id {
                bail!("signed acceptance bundle identity mismatch");
            }
            verify_loaded(s, &acceptance.bundle)?;
            let names = if acceptance.kind == "scientific" {
                vec![
                    "scientific_report",
                    "validation_request",
                    "confirmation_policy",
                    "reviewed_calibration",
                    "strategy_spec",
                    "execution_config",
                ]
            } else {
                vec!["operating_report"]
            };
            let mut objects = BTreeMap::new();
            for name in names {
                let digest = acceptance
                    .bundle
                    .artifacts
                    .get(name)
                    .context("required typed acceptance artifact absent")?;
                let bytes = s.store.object(digest)?;
                let value: Value = store::json(&bytes)?;
                if canonical(&value).map_err(anyhow::Error::msg)? != bytes {
                    bail!("acceptance artifact is not canonical JSON");
                }
                objects.insert(name.into(), value);
            }
            let binding = AcceptanceBinding {
                bundle: acceptance.bundle.clone(),
                objects,
            };
            store
                .validate_binding(
                    &binding,
                    &acceptance.kind,
                    &acceptance.report_digest,
                    acceptance.reviewed_at,
                )
                .await?;

            let pem:String=sqlx::query_scalar("SELECT public_key_pem FROM quant.execution_authority_keys WHERE key_id=$1 AND enabled AND $2=ANY(purposes)").bind(&acceptance.signer_key_id).bind(&acceptance.kind).fetch_optional(s.registry.pool()).await?.context("acceptance signer absent or revoked")?;
            let mut message = b"kerrco-human-evidence-acceptance/1\0".to_vec();
            message.extend(canonical(&acceptance).map_err(anyhow::Error::msg)?);
            verify_ed25519(&pem, &message, &signature_hex)?;
            let id = quant_core::identity::identity("human-evidence-acceptance/1", &acceptance)
                .map_err(anyhow::Error::msg)?;
            let detail =
                json!({"acceptance":acceptance,"signature_hex":signature_hex,"binding":binding});
            sqlx::query("INSERT INTO quant.execution_authority_receipts(id,kind,bundle_id,account_id,environment,accepted,expires_at,detail)VALUES($1,$2,$3,$4,'live',true,$5,$6) ON CONFLICT DO NOTHING").bind(&id).bind(&acceptance.kind).bind(&acceptance.bundle_id).bind(&acceptance.account_id).bind(acceptance.expires_at).bind(detail).execute(s.registry.pool()).await?;
            json!({"acceptance_id":id,"signature_verified":true,"accepted_by_human":true,"platform_qualified":false,"activated":false})
        }
        Command::VerifyGrant {
            grant,
            signature_hex,
        } => {
            let g: CapitalGrant = load(&grant)?;
            let row=sqlx::query("SELECT public_key_pem FROM quant.execution_authority_keys WHERE key_id=$1 AND enabled AND 'capital'=ANY(purposes)").bind(&g.signer_key_id).fetch_optional(s.registry.pool()).await?.context("authority key absent or revoked")?;
            let pem: String = row.try_get("public_key_pem")?;
            let mut message = b"kerrco-human-capital-grant/1\0".to_vec();
            message.extend(canonical(&g).map_err(anyhow::Error::msg)?);
            verify_ed25519(&pem, &message, &signature_hex)?;
            let id = g.id().map_err(anyhow::Error::msg)?;
            sqlx::query("INSERT INTO quant.execution_grants(id,grant_document,signature_hex,key_id)VALUES($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING").bind(&id).bind(serde_json::to_value(&g)?).bind(signature_hex).bind(&g.signer_key_id).execute(s.registry.pool()).await?;
            json!({"grant_id":id,"signature_verified":true,"activated":false,"qualified":false,"live_eligible":false})
        }
        Command::BrokerRead { command } => {
            let broker = PaperBroker::from_environment(s.store.clone())?;
            let response = match command {
                ReadCommand::Fills {
                    after,
                    until,
                    page_token,
                } => broker.fills(&after, &until, page_token.as_deref()).await?,
                ReadCommand::Account => broker.account().await?,
                ReadCommand::Asset { symbol } => broker.asset(&symbol).await?,
                ReadCommand::Snapshot => broker.snapshot().await?,
                ReadCommand::Order { client_order_id } => {
                    broker.by_client(&client_order_id).await?
                }
            };
            json!({"response":response,"captures":broker.take_captures()?,"environment":"alpaca_paper","orders_submitted":0})
        }
        Command::FaultHarness { input } => fault_harness(load(&input)?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;
    #[test]
    fn actual_detached_ed25519_accepts_exact_message_and_rejects_mutation() {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "kerrco-signature-test-{}-{suffix}",
            std::process::id()
        ));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let private = dir.join("private.pem");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&private)
            .unwrap();
        assert!(Process::new("/usr/bin/openssl")
            .args(["genpkey", "-algorithm", "ED25519", "-out"])
            .arg(&private)
            .env_clear()
            .output()
            .unwrap()
            .status
            .success());
        let public = Process::new("/usr/bin/openssl")
            .args(["pkey", "-in"])
            .arg(&private)
            .arg("-pubout")
            .env_clear()
            .output()
            .unwrap();
        assert!(public.status.success());
        let pem = String::from_utf8(public.stdout).unwrap();
        fs::write(
            dir.join("message"),
            b"kerrco-human-capital-grant/1\0exact fixture",
        )
        .unwrap();
        assert!(Process::new("/usr/bin/openssl")
            .args(["pkeyutl", "-sign", "-inkey"])
            .arg(&private)
            .args(["-rawin", "-in"])
            .arg(dir.join("message"))
            .arg("-out")
            .arg(dir.join("signature"))
            .env_clear()
            .output()
            .unwrap()
            .status
            .success());
        let signature = hex::encode(fs::read(dir.join("signature")).unwrap());
        let message = fs::read(dir.join("message")).unwrap();
        verify_ed25519(&pem, &message, &signature).unwrap();
        inspect_ed25519_key(&pem).unwrap();
        assert!(verify_ed25519(&pem, b"substituted account or bundle", &signature).is_err());
        let mut invalid = hex::decode(&signature).unwrap();
        invalid[0] ^= 1;
        assert!(verify_ed25519(&pem, &message, &hex::encode(invalid)).is_err());
        assert!(verify_ed25519(&pem, &message, "00").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
