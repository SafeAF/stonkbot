//! Bounded paper trade-update evidence. This capability has no order mutations.
use crate::{alpaca_broker::PaperBroker, credentials, feeds::Credentials, service::Service, store};
use anyhow::{bail, Context, Result};
use clap::Subcommand;
use futures_util::{SinkExt, StreamExt};
use quant_app::{
    execution::ExecutionStore,
    paper_stream::{acquire_gate, PaperStreamStore},
};
use quant_core::{
    data::LicenseDeclaration,
    execution::{Environment, Lane},
    identity::{canonical, identity, valid_digest},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::{timeout_at, Instant};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Message},
};

const ENDPOINT: &str = "wss://paper-api.alpaca.markets/stream";
const NS: i64 = 1_000_000_000;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub lane_id: String,
    pub account_id: String,
    pub bundle_id: String,
    pub build_hash: String,
    pub not_before: i64,
    pub expires_at: i64,
    pub license: LicenseDeclaration,
    pub max_connections: u32,
    pub max_wall_seconds: u64,
    pub max_frames: u32,
    pub max_frame_bytes: usize,
    pub max_total_bytes: u64,
    pub maximum_idle_seconds: u64,
    pub minimum_interval_seconds: u64,
    pub predecessor_plan_id: Option<String>,
}
impl Plan {
    fn id(&self) -> Result<String> {
        identity("paper-stream-plan/1", self).map_err(anyhow::Error::msg)
    }
    fn validate(&self, lane: &Lane, at: i64, capture: bool, build: &str) -> Result<()> {
        if self.schema != "paper-stream-plan/1"
            || !valid_digest(&self.lane_id)
            || self.lane_id != lane.definition.id().map_err(anyhow::Error::msg)?
            || lane.definition.environment != Environment::AlpacaPaper
            || self.account_id != lane.definition.account_id
            || self.bundle_id != lane.definition.bundle.id().map_err(anyhow::Error::msg)?
            || self.build_hash != build
            || !valid_digest(build)
            || self.not_before < 0
            || self.expires_at <= self.not_before
            || self
                .expires_at
                .checked_sub(self.not_before)
                .is_none_or(|n| n > 86400)
            || self.expires_at.checked_mul(NS).is_none()
            || !(1..=8).contains(&self.max_connections)
            || !(1..=3600).contains(&self.max_wall_seconds)
            || !(1..=10000).contains(&self.max_frames)
            || !(1024..=262144).contains(&self.max_frame_bytes)
            || !(1024..=67108864).contains(&self.max_total_bytes)
            || self.max_total_bytes < self.max_frame_bytes as u64
            || !(1..=120).contains(&self.maximum_idle_seconds)
            || !(1..=300).contains(&self.minimum_interval_seconds)
            || self.license.ai_use_permitted
            || self.license.redistribution_permitted
            || self.license.expires_at.is_none_or(|e| e < self.expires_at)
            || self
                .predecessor_plan_id
                .as_ref()
                .is_some_and(|p| !valid_digest(p))
        {
            bail!("invalid exact bounded private paper observation plan");
        }
        self.license.validate(at).map_err(anyhow::Error::msg)?;
        if capture && (at < self.not_before || at >= self.expires_at) {
            bail!("paper observation outside frozen window");
        }
        Ok(())
    }
}
#[derive(Subcommand)]
pub enum Command {
    Register {
        input: PathBuf,
    },
    Capture {
        plan: String,
        #[arg(long)]
        confirm_account: String,
    },
    Status {
        plan: Option<String>,
    },
    Close {
        attempt: String,
    },
    LinkRecovery {
        plan: String,
        recovery_result: String,
    },
    Handoff {
        input: PathBuf,
        #[arg(long)]
        recovery_link: String,
    },
}
fn now_ns() -> Result<i64> {
    Ok(i64::try_from(
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
    )?)
}
#[derive(Default)]
struct Protocol {
    phase: u8,
}
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Listen,
    Update,
}
impl Protocol {
    fn point(&mut self, bytes: &[u8], lane: &Lane) -> Result<Option<Next>> {
        let v: Value = store::json(bytes)?;
        match v["stream"].as_str(){
            Some("authorization") if self.phase==0 && v["data"]["status"]=="authorized" && v["data"]["action"]=="authenticate"=>{self.phase=1;Ok(Some(Next::Listen))},
            Some("listening") if self.phase==1 && v["data"]["streams"]==json!(["trade_updates"])=>{self.phase=2;Ok(None)},
            Some("trade_updates") if self.phase==2=>{
                let event=v["data"]["event"].as_str().context("trade update event absent")?;
                if !["new","fill","partial_fill","canceled","expired","done_for_day","accepted","rejected","pending_new","stopped","pending_cancel","pending_replace","calculated","suspended","order_replace_rejected","order_cancel_rejected"].contains(&event){bail!("unsupported paper update requires incident review");}
                let o=&v["data"]["order"];
                let client=o["client_order_id"].as_str().context("paper update client identity absent")?;
                let known=lane.orders.get(client).context("foreign paper order requires reconciliation")?;
                if o["id"].as_str().is_none_or(|s|s.is_empty()||s.len()>128) || o["symbol"]!=known.symbol
                    || o["asset_class"]!="us_equity" || o["side"]!=if known.buy{"buy"}else{"sell"}
                    || known.broker_order_id.as_ref().is_some_and(|id|o["id"]!=*id){bail!("paper update order scope differs");}
                if matches!(event,"fill"|"partial_fill") {
                    for field in ["qty","price","timestamp"] {if v["data"][field].as_str().is_none(){bail!("exact fill metadata absent; REST recovery required");}}
                    let qty=v["data"]["qty"].as_str().unwrap();
                    if qty.is_empty()||!qty.bytes().all(|c|c.is_ascii_digit())||qty.parse::<u64>()?==0{bail!("unsupported fractional/invalid paper fill");}
                    if quant_core::ledger::parse_micros(v["data"]["price"].as_str().unwrap()).map_err(anyhow::Error::msg)?<=0 {bail!("invalid paper fill price");}
                    chrono::DateTime::parse_from_rfc3339(v["data"]["timestamp"].as_str().unwrap())?;
                }
                Ok(Some(Next::Update))
            },
            _=>bail!("paper authorization/subscription/protocol rejected; retained evidence requires recovery"),
        }
    }
}

async fn run_connection(
    s: &Service,
    plan: &Plan,
    id: &str,
    attempt: &str,
    keys: &Credentials,
    lane: &Lane,
    endpoint: &str,
) -> Result<&'static str> {
    let registry = PaperStreamStore::new(s.registry.pool());
    let remaining = u64::try_from(
        plan.expires_at
            .checked_mul(NS)
            .context("paper expiry overflow")?
            .checked_sub(now_ns()?)
            .context("paper expiry overflow")?,
    )?;
    let end = Instant::now()
        + Duration::from_nanos(remaining).min(Duration::from_secs(plan.max_wall_seconds));
    let handshake = end.min(Instant::now() + Duration::from_secs(10));
    let mut config = WebSocketConfig::default();
    config.max_message_size = Some(plan.max_frame_bytes);
    config.max_frame_size = Some(plan.max_frame_bytes);
    let (mut socket, _) = timeout_at(
        handshake,
        connect_async_with_config(endpoint, Some(config), true),
    )
    .await
    .map_err(|_| anyhow::anyhow!("paper websocket connect timed out"))?
    .map_err(|_| anyhow::anyhow!("fixed paper websocket connection failed"))?;
    let (key, secret) = keys.alpaca_pair()?;
    let mut protocol = Protocol::default();
    timeout_at(
        handshake,
        socket.send(Message::Text(
            json!({"action":"auth","key":key,"secret":secret})
                .to_string()
                .into(),
        )),
    )
    .await
    .map_err(|_| anyhow::anyhow!("paper auth deadline expired"))?
    .map_err(|_| anyhow::anyhow!("paper auth transport failed"))?;
    loop {
        plan.validate(lane, store::now(), true, &s.build_digest)?;
        if Instant::now() >= end {
            return Ok("bounded_window_complete");
        }
        let (frames, bytes) = registry.usage(id).await?;
        if frames >= i64::from(plan.max_frames) || bytes >= i64::try_from(plan.max_total_bytes)? {
            return Ok("capture_allowance_exhausted");
        }
        let deadline = end.min(Instant::now() + Duration::from_secs(plan.maximum_idle_seconds));
        let deadline = if protocol.phase < 2 {
            deadline.min(handshake)
        } else {
            deadline
        };
        let incoming = tokio::select! {r=timeout_at(deadline,socket.next())=>match r{Ok(v)=>v,Err(_)=>return Ok(if Instant::now()>=end{"bounded_window_complete"}else{"idle_or_handshake_timeout"})},signal=tokio::signal::ctrl_c()=>{signal?;return Ok("operator_interrupted");}};
        let message = incoming
            .context("paper websocket disconnected without close")?
            .map_err(|_| anyhow::anyhow!("paper websocket framing/transport failed"))?;
        let received = now_ns()?;
        plan.validate(lane, received.div_euclid(NS), true, &s.build_digest)?;
        let payload = message.clone().into_data();
        keys.reject_reflected_credentials(&payload)?;
        if payload.len() > plan.max_frame_bytes
            || bytes
                .checked_add(i64::try_from(payload.len())?)
                .is_none_or(|n| n > plan.max_total_bytes as i64)
        {
            bail!("paper stream payload exceeds remaining frozen allowance");
        }
        let raw = s.store.publish(&payload)?;
        match message {
            Message::Ping(data) => {
                registry
                    .append(attempt, received, &raw, payload.len(), "control")
                    .await?;
                timeout_at(end, socket.send(Message::Pong(data)))
                    .await
                    .map_err(|_| anyhow::anyhow!("paper pong deadline expired"))?
                    .map_err(|_| anyhow::anyhow!("paper pong failed"))?;
            }
            Message::Pong(_) => {
                registry
                    .append(attempt, received, &raw, payload.len(), "control")
                    .await?
            }
            Message::Close(_) => {
                registry
                    .append(attempt, received, &raw, payload.len(), "control")
                    .await?;
                return Ok("provider_closed");
            }
            Message::Binary(_) | Message::Text(_) => {
                let current = ExecutionStore::new(s.registry.pool().clone())
                    .load_consistent(&plan.lane_id)
                    .await?;
                let parsed = protocol.point(&payload, &current.lane);
                let disposition = match &parsed {
                    Ok(Some(Next::Update)) => "trade_update",
                    Ok(_) => "control",
                    Err(_) => "rejected",
                };
                registry
                    .append(attempt, received, &raw, payload.len(), disposition)
                    .await?;
                if let Some(Next::Listen) = parsed? {
                    timeout_at(
                        handshake,
                        socket.send(Message::Text(
                            json!({"action":"listen","data":{"streams":["trade_updates"]}})
                                .to_string()
                                .into(),
                        )),
                    )
                    .await
                    .map_err(|_| anyhow::anyhow!("paper listen deadline expired"))?
                    .map_err(|_| anyhow::anyhow!("paper listen transport failed"))?;
                }
            }
            _ => bail!("unsupported paper websocket frame"),
        }
    }
}

fn recovery_success(report: &Value, lane: &Lane, version: i64, last_capture_ns: i64) -> Result<()> {
    if report["schema"] != "paper-recovery-result/1"
        || report["lane_id"] != lane.definition.id().map_err(anyhow::Error::msg)?
        || report["status"] != "reconciled_terminal"
        || report["history_complete"] != true
        || report["selected_terminal"] != true
        || report["native_snapshot_reconciled"] != true
        || report["orders_submitted"] != 0
        || report["activation_performed"] != false
        || report["rearm_performed"] != false
        || report["qualified"] != false
        || report["live_eligible"] != false
        || report["version"].as_i64() != Some(version)
        || last_capture_ns < 0
    {
        bail!("paper handoff requires exact successful bounded recovery receipt");
    }
    if lane.orders.values().any(|o| {
        !matches!(
            o.state,
            quant_core::risk::OrderState::Filled
                | quant_core::risk::OrderState::Canceled
                | quant_core::risk::OrderState::Rejected
        )
    }) {
        bail!("observation handoff requires every existing order terminal; no reservations may be abandoned");
    }
    Ok(())
}
async fn link_recovery(s: &Service, plan_id: &str, result_hash: &str) -> Result<Value> {
    let registry = PaperStreamStore::new(s.registry.pool());
    registry.principal().await?;
    let plan: Plan = serde_json::from_value(registry.plan(plan_id).await?)?;
    let execution = ExecutionStore::new(s.registry.pool().clone());
    let view = execution.load_consistent(&plan.lane_id).await?;
    plan.validate(&view.lane, store::now(), false, &s.build_digest)?;
    let frames = registry.frames(plan_id).await?;
    let last = frames
        .last()
        .context("paper recovery linkage requires captured evidence")?
        .received_at_ns;
    let report: Value = store::json(&s.store.object_with_limit(result_hash, 65536)?)?;
    recovery_success(&report, &view.lane, view.version, last)?;
    let capture:Option<(Value,String)>=sqlx::query_as("SELECT event,event_id FROM quant.execution_events WHERE lane_id=$1 AND version=$2 AND event->>'kind'='capture' AND event->>'evidence_kind'='paper_recovery_result' AND event->>'digest'=$3").bind(&plan.lane_id).bind(view.version).bind(result_hash).fetch_optional(s.registry.pool()).await?;
    let (event, event_id) =
        capture.context("recovery result is not the exact current immutable lane capture")?;
    if event["at"]
        .as_i64()
        .and_then(|t| t.checked_mul(NS))
        .is_none_or(|at| at < last)
    {
        bail!("recovery predates the closed observation prefix");
    }
    let base = event_id
        .strip_suffix("-result")
        .context("recovery result event identity absent")?;
    let plan_hash:String=sqlx::query_scalar("SELECT event->>'digest' FROM quant.execution_events WHERE lane_id=$1 AND event_id=$2 AND event->>'kind'='capture' AND event->>'evidence_kind'='paper_recovery_plan'").bind(&plan.lane_id).bind(format!("{base}-plan")).fetch_one(s.registry.pool()).await?;
    let recovery: crate::paper_recovery::RecoveryPlan =
        store::json(&s.store.object_with_limit(&plan_hash, 65536)?)?;
    if report["plan_id"]
        != identity("paper-recovery-plan/1", &recovery).map_err(anyhow::Error::msg)?
    {
        bail!("recovery result differs from its actual captured plan");
    }
    let begin = chrono::DateTime::parse_from_rfc3339(&recovery.after)?;
    let until = chrono::DateTime::parse_from_rfc3339(&recovery.until)?;
    for f in &frames {
        plan.validate(&view.lane, store::now(), false, &s.build_digest)?;
        let bytes = s
            .store
            .object_with_limit(&f.raw_hash, plan.max_frame_bytes)?;
        plan.validate(&view.lane, store::now(), false, &s.build_digest)?;
        if bytes.len() != f.bytes as usize {
            bail!("paper frame byte count differs");
        }
        if f.disposition == "trade_update" {
            let v: Value = store::json(&bytes)?;
            let client = v["data"]["order"]["client_order_id"]
                .as_str()
                .context("paper receipt client absent")?;
            if !recovery.client_order_ids.iter().any(|id| id == client) {
                bail!("recovery omitted a captured client identity");
            }
            if let Some(t) = v["data"]["timestamp"].as_str() {
                let t = chrono::DateTime::parse_from_rfc3339(t)?;
                if t <= begin || t > until {
                    bail!("captured execution lies outside recovery range");
                }
            }
        }
    }
    plan.validate(&view.lane, store::now(), false, &s.build_digest)?;
    let prefix = identity("paper-stream-prefix/1", &frames).map_err(anyhow::Error::msg)?;
    let record = json!({"schema":"paper-stream-recovery-link/1","plan_id":plan_id,"lane_id":plan.lane_id,"frame_count":frames.len(),"last_capture_ns":last,"prefix_hash":prefix,"recovery_result_hash":result_hash,"recovery_capture_version":view.version,"lane_snapshot_hash":view.snapshot_hash,"portfolio_version":view.portfolio_version,"portfolio_snapshot_hash":view.portfolio_snapshot_hash,"source_ai_use_permitted":false,"qualified":false,"live_eligible":false});
    let id = registry.link(&record).await?;
    Ok(
        json!({"schema":"paper-stream-recovery-linked/1","link_id":id,"plan_id":plan_id,"prefix_hash":prefix,"reconciliation_required":false,"activation_performed":false,"rearm_performed":false,"qualified":false,"live_eligible":false}),
    )
}

pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    let registry = PaperStreamStore::new(s.registry.pool());
    registry.principal().await?;
    match command {
        Command::Register { input } => {
            let plan: Plan = store::json(&store::read_bounded_limit(&input, 65536)?)?;
            let view = ExecutionStore::new(s.registry.pool().clone())
                .load_consistent(&plan.lane_id)
                .await?;
            plan.validate(&view.lane, store::now(), false, &s.build_digest)?;
            let expected = plan.id()?;
            let id = registry.register(&serde_json::to_value(plan)?).await?;
            if id != expected {
                bail!("paper plan canonical identity changed");
            }
            Ok(
                json!({"plan_id":id,"provider_requests":0,"source_ai_use_permitted":false,"qualified":false,"live_eligible":false}),
            )
        }
        Command::Status { plan } => registry.status(plan.as_deref()).await,
        Command::Close { attempt } => {
            let mut gate = s.registry.pool().acquire().await?;
            gate.close_on_drop();
            acquire_gate(&mut gate).await?;
            registry.close(&attempt).await
        }
        Command::LinkRecovery {
            plan,
            recovery_result,
        } => link_recovery(s, &plan, &recovery_result).await,
        Command::Handoff {
            input,
            recovery_link,
        } => {
            let plan: Plan = store::json(&store::read_bounded_limit(&input, 65536)?)?;
            let prior = plan
                .predecessor_plan_id
                .as_deref()
                .context("observation handoff predecessor absent")?;
            let link = registry.recovery_link(&recovery_link).await?;
            if link["plan_id"] != prior {
                bail!("handoff recovery link differs from predecessor");
            }
            let frames = registry.frames(prior).await?;
            if link["prefix_hash"]
                != identity("paper-stream-prefix/1", &frames).map_err(anyhow::Error::msg)?
            {
                bail!("handoff receipt prefix changed");
            }
            let view = ExecutionStore::new(s.registry.pool().clone())
                .load_consistent(&plan.lane_id)
                .await?;
            plan.validate(&view.lane, store::now(), false, &s.build_digest)?;
            let id = registry.register(&serde_json::to_value(&plan)?).await?;
            registry.handoff(prior, &id, &recovery_link).await
        }
        Command::Capture {
            plan,
            confirm_account,
        } => {
            let definition: Plan = serde_json::from_value(registry.plan(&plan).await?)?;
            let view = ExecutionStore::new(s.registry.pool().clone())
                .load_consistent(&definition.lane_id)
                .await?;
            definition.validate(&view.lane, store::now(), true, &s.build_digest)?;
            if definition.account_id != confirm_account {
                bail!("paper capture requires explicit exact account confirmation");
            }
            let keys = credentials::alpaca()?;
            keys.reject_reflected_credentials(
                &canonical(&definition).map_err(anyhow::Error::msg)?,
            )?;
            let mut gate = s.registry.pool().acquire().await?;
            gate.close_on_drop();
            acquire_gate(&mut gate).await?;
            let attempt = registry.reserve(&plan, &s.build_digest).await?;
            let mut actual_transport_attempted = false;
            let result=tokio::time::timeout(Duration::from_secs(definition.max_wall_seconds+2),async {
                let broker=PaperBroker::from_environment(s.store.clone())?;
                definition.validate(&view.lane,store::now(),true,&s.build_digest)?;
                actual_transport_attempted=true;
                let authenticated=broker.verify_account(&confirm_account).await;
                // Retain the native HTTP account preflight privately, but do not
                // relabel it a financial observation or refresh feed health.
                let captures=broker.take_captures()?;
                let receipt=s.store.publish(&canonical(&json!({"schema":"paper-stream-account-preflight/1","attempt":attempt,"plan_id":plan,"captures":captures,"account_matched":authenticated.is_ok(),"source_ai_use_permitted":false})).map_err(anyhow::Error::msg)?)?;
                registry.preflight(&attempt,&receipt,authenticated.is_ok()).await?;
                authenticated?;
                definition.validate(&view.lane,store::now(),true,&s.build_digest)?;
                run_connection(s,&definition,&plan,&attempt,&keys,&view.lane,ENDPOINT).await
            }).await;
            let outcome = match result {
                Ok(Ok(outcome)) => outcome,
                _ => "capture_failed",
            };
            registry.finish(&attempt, outcome).await?;
            Ok(
                json!({"schema":"paper-stream-capture/1","plan_id":plan,"attempt":attempt,"outcome":outcome,"actual_transport_attempted":actual_transport_attempted,"reconciliation_required":true,"automatic_reconnect":false,"orders_submitted":0,"activation_performed":false,"source_ai_use_permitted":false,"qualified":false,"live_eligible":false}),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quant_core::{
        execution::{BrokerOrder, LaneDefinition, LoadedBundle, PaperSession},
        risk::OrderState,
    };
    use std::collections::BTreeMap;
    fn lane() -> Lane {
        let mut lane = Lane::new(LaneDefinition {
            schema: "broker-execution-lane/1".into(),
            account_id: "synthetic-paper-account".into(),
            environment: Environment::AlpacaPaper,
            portfolio_id: "1".repeat(64),
            bundle: LoadedBundle {
                schema: "loaded-execution-bundle/1".into(),
                root_digest: "2".repeat(64),
                artifacts: BTreeMap::from([("execution_binary".into(), "3".repeat(64))]),
            },
            capital_ceiling: 1_000_000_000,
            symbols: vec!["AAA".into()],
            max_account_age_seconds: 30,
            max_feed_age_seconds: 30,
            max_orders: 10,
            session: PaperSession {
                starts_at: 100,
                expires_at: 1000,
                look_schedule: vec![200, 1000],
                minimum_fills: 1,
                max_slippage_bps: 10,
                max_cost_bps: 10,
            },
        })
        .unwrap();
        lane.orders.insert(
            "known-client".into(),
            BrokerOrder {
                client_order_id: "known-client".into(),
                portfolio_order_id: "synthetic-reservation".into(),
                broker_order_id: Some("broker-order".into()),
                symbol: "AAA".into(),
                buy: true,
                quantity: 2,
                filled: 0,
                limit_micros: 10_000_000,
                decision_micros: 10_000_000,
                state: OrderState::Acknowledged,
                send_attempts: 1,
                cancel_attempts: 0,
            },
        );
        lane
    }
    fn plan(lane: &Lane) -> Plan {
        Plan {
            schema: "paper-stream-plan/1".into(),
            lane_id: lane.definition.id().unwrap(),
            account_id: lane.definition.account_id.clone(),
            bundle_id: lane.definition.bundle.id().unwrap(),
            build_hash: "3".repeat(64),
            not_before: 100,
            expires_at: 500,
            license: LicenseDeclaration {
                source: "owned synthetic account".into(),
                reference: "synthetic protocol only".into(),
                permitted_use: "local testing".into(),
                storage_permitted: true,
                research_permitted: true,
                ai_use_permitted: false,
                redistribution_permitted: false,
                expires_at: Some(1000),
            },
            max_connections: 2,
            max_wall_seconds: 3,
            max_frames: 10,
            max_frame_bytes: 4096,
            max_total_bytes: 16384,
            maximum_idle_seconds: 1,
            minimum_interval_seconds: 1,
            predecessor_plan_id: None,
        }
    }
    fn update() -> Value {
        json!({"stream":"trade_updates","data":{"event":"partial_fill","qty":"1","price":"10.000000","timestamp":"1970-01-01T00:03:20.000000001Z","order":{"id":"broker-order","client_order_id":"known-client","symbol":"AAA","asset_class":"us_equity","side":"buy"}}})
    }
    fn authorized(p: &mut Protocol, l: &Lane) {
        assert_eq!(p.point(br#"{"stream":"authorization","data":{"status":"authorized","action":"authenticate"}}"#,l).unwrap(),Some(Next::Listen));
        assert_eq!(
            p.point(
                br#"{"stream":"listening","data":{"streams":["trade_updates"]}}"#,
                l
            )
            .unwrap(),
            None
        );
    }
    #[test]
    fn strict_binary_json_handshake_and_fill_without_execution_id_is_evidence_only() {
        let l = lane();
        let mut p = Protocol::default();
        authorized(&mut p, &l);
        assert_eq!(
            p.point(&serde_json::to_vec(&update()).unwrap(), &l)
                .unwrap(),
            Some(Next::Update)
        );
        assert_eq!(l.orders["known-client"].filled, 0);
    }
    #[test]
    fn unauthorized_early_update_wrong_subscription_and_duplicate_keys_are_denied() {
        let l = lane();
        let mut p = Protocol::default();
        assert!(p
            .point(&serde_json::to_vec(&update()).unwrap(), &l)
            .is_err());
        assert!(p.point(br#"{"stream":"authorization","data":{"status":"unauthorized","action":"authenticate"}}"#,&l).is_err());
        assert!(p
            .point(
                br#"{"stream":"authorization","stream":"listening","data":{}}"#,
                &l
            )
            .is_err());
        p.point(
            br#"{"stream":"authorization","data":{"status":"authorized","action":"authenticate"}}"#,
            &l,
        )
        .unwrap();
        assert!(p
            .point(br#"{"stream":"listening","data":{"streams":[]}}"#, &l)
            .is_err());
    }
    #[test]
    fn foreign_replacement_fractional_and_invalid_price_updates_fail_closed() {
        let l = lane();
        for (path, value) in [
            ("event", json!("replaced")),
            ("qty", json!("0.5")),
            ("price", json!("0")),
        ] {
            let mut p = Protocol::default();
            authorized(&mut p, &l);
            let mut v = update();
            v["data"][path] = value;
            assert!(p.point(&serde_json::to_vec(&v).unwrap(), &l).is_err());
        }
        let mut p = Protocol::default();
        authorized(&mut p, &l);
        let mut v = update();
        v["data"]["order"]["client_order_id"] = json!("foreign");
        assert!(p.point(&serde_json::to_vec(&v).unwrap(), &l).is_err());
    }
    #[test]
    fn exact_private_plan_rejects_ai_live_stale_build_and_overflow() {
        let l = lane();
        let p = plan(&l);
        p.validate(&l, 100, false, &"3".repeat(64)).unwrap();
        let mut bad = p.clone();
        bad.license.ai_use_permitted = true;
        assert!(bad.validate(&l, 100, false, &"3".repeat(64)).is_err());
        let mut live = l.clone();
        live.definition.environment = Environment::Live;
        assert!(p.validate(&live, 100, false, &"3".repeat(64)).is_err());
        assert!(p.validate(&l, 100, false, &"4".repeat(64)).is_err());
        assert!(p.validate(&l, 500, true, &"3".repeat(64)).is_err());
        let mut bad = p;
        bad.expires_at = i64::MAX;
        assert!(bad.validate(&l, 100, false, &"3".repeat(64)).is_err());
    }
    #[test]
    fn unsuccessful_wrong_scope_or_nonterminal_recovery_cannot_enable_handoff() {
        let mut l = lane();
        let report = json!({"schema":"paper-recovery-result/1","lane_id":l.definition.id().unwrap(),"status":"reconciled_terminal","history_complete":true,"selected_terminal":true,"native_snapshot_reconciled":true,"orders_submitted":0,"activation_performed":false,"rearm_performed":false,"qualified":false,"live_eligible":false,"version":9});
        assert!(recovery_success(&report, &l, 9, 200 * NS).is_err());
        l.orders.get_mut("known-client").unwrap().state = OrderState::Canceled;
        recovery_success(&report, &l, 9, 200 * NS).unwrap();
        for key in [
            "history_complete",
            "native_snapshot_reconciled",
            "selected_terminal",
        ] {
            let mut changed = report.clone();
            changed[key] = json!(false);
            assert!(recovery_success(&changed, &l, 9, 200 * NS).is_err());
        }
        assert!(recovery_success(&report, &l, 10, 200 * NS).is_err());
    }

    #[tokio::test]
    #[ignore = "dedicated kerrco_quant_test + migration30; loopback synthetic only, no Alpaca calls"]
    async fn postgres_binary_capture_quotas_end_race_and_same_lane_handoff() {
        use quant_app::{
            portfolio::{PortfolioDefinition, PortfolioStore},
            registry::Registry,
        };
        use quant_core::{execution::Event, portfolio::PortfolioPolicy};
        use tokio_tungstenite::accept_async;
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
        let registry = Registry::connect(&url).await.unwrap();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(registry.pool())
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        let root = std::env::temp_dir().join(format!("kerrco-paper-stream-{}", store::unique()));
        let objects = store::Store::open(&root).unwrap();
        let portfolios = PortfolioStore::new(registry.pool().clone());
        let portfolio = portfolios
            .create(PortfolioDefinition {
                schema: "internal-paper-portfolio/1".into(),
                name: format!("synthetic-paper-stream-{}", store::unique()),
                initial_cash: 1_000_000_000,
                policy: PortfolioPolicy::default(),
            })
            .await
            .unwrap();
        let now = store::now();
        let mut definition = lane().definition;
        definition.portfolio_id = portfolio.id;
        definition.account_id = format!("synthetic-paper-{}", store::unique());
        definition.session.starts_at = now + 3600;
        definition.session.expires_at = now + 7200;
        definition.session.look_schedule = vec![now + 3700, now + 7200];
        let execution = ExecutionStore::new(registry.pool().clone());
        let view = execution.create(definition).await.unwrap();
        let service = Service {
            store: objects,
            registry,
            build_digest: "3".repeat(64),
        };
        let db = PaperStreamStore::new(service.registry.pool());
        let mut p = plan(&view.lane);
        p.not_before = now - 1;
        p.expires_at = now + 600;
        p.license.expires_at = Some(now + 1000);
        p.max_frames = 8;
        p.validate(&view.lane, now, true, &service.build_digest)
            .unwrap();
        let id = db
            .register(&serde_json::to_value(&p).unwrap())
            .await
            .unwrap();
        assert_eq!(id, p.id().unwrap());
        let attempt = db.reserve(&id, &service.build_digest).await.unwrap();
        assert!(db.reserve(&id, &service.build_digest).await.is_err()); // Unknown spend is not refunded.
        let raw = service
            .store
            .publish(b"synthetic not yet authenticated")
            .unwrap();
        assert!(db
            .append(&attempt, now_ns().unwrap(), &raw, 1, "control")
            .await
            .is_err());
        db.preflight(&attempt, &"a".repeat(64), true).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = accept_async(stream).await.unwrap();
            let auth: Value =
                serde_json::from_slice(&ws.next().await.unwrap().unwrap().into_data()).unwrap();
            assert_eq!(auth["action"], "auth");
            assert_eq!(auth["key"], "synthetic-key");
            ws.send(Message::Binary(br#"{"stream":"authorization","data":{"status":"authorized","action":"authenticate"}}"#.to_vec().into())).await.unwrap();
            let listen: Value =
                serde_json::from_slice(&ws.next().await.unwrap().unwrap().into_data()).unwrap();
            assert_eq!(
                listen,
                json!({"action":"listen","data":{"streams":["trade_updates"]}})
            );
            ws.send(Message::Binary(
                br#"{"stream":"listening","data":{"streams":["trade_updates"]}}"#
                    .to_vec()
                    .into(),
            ))
            .await
            .unwrap();
            ws.send(Message::Close(None)).await.unwrap();
        });
        let keys = Credentials::alpaca("synthetic-key".into(), "synthetic-secret".into()).unwrap();
        let outcome = run_connection(
            &service,
            &p,
            &id,
            &attempt,
            &keys,
            &view.lane,
            &format!("ws://{address}"),
        )
        .await
        .unwrap();
        assert_eq!(outcome, "provider_closed");
        server.await.unwrap();
        db.finish(&attempt, outcome).await.unwrap();
        let frames = db.frames(&id).await.unwrap();
        assert_eq!(frames.len(), 3);
        assert!(frames.iter().all(|f| f.disposition == "control"));
        assert!(db
            .append(&attempt, now_ns().unwrap(), &raw, 1, "control")
            .await
            .is_err());
        assert_eq!(db.usage(&id).await.unwrap().0, 3);
        let status = db.status(Some(&id)).await.unwrap().to_string();
        assert!(!status.contains(&p.account_id));
        assert!(!status.contains("synthetic-secret"));

        // Temporary synthetic debits prove that the actual reserve function's
        // UTC daily pool cannot be moved with the login's USERSET timezone.
        // Rollback removes these fixtures; no provider connection is opened.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let quota_portfolio = portfolios
            .create(PortfolioDefinition {
                schema: "internal-paper-portfolio/1".into(),
                name: format!("synthetic-quota-only-{}", store::unique()),
                initial_cash: 1_000_000_000,
                policy: PortfolioPolicy::default(),
            })
            .await
            .unwrap();
        let mut quota_definition = view.lane.definition.clone();
        quota_definition.account_id = format!("synthetic-quota-{}", store::unique());
        quota_definition.portfolio_id = quota_portfolio.id;
        let quota_lane = execution.create(quota_definition).await.unwrap();
        let mut timezone = service.registry.pool().begin().await.unwrap();
        for group in 0..13 {
            let mut fixture = p.clone();
            fixture.lane_id = quota_lane.id.clone();
            fixture.account_id = quota_lane.lane.definition.account_id.clone();
            fixture.license.reference = format!("temporary quota fixture {group}");
            fixture.max_connections = 8;
            let fixture_id = fixture.id().unwrap();
            sqlx::query(
                "INSERT INTO quant.paper_stream_plans(id,lane_id,definition)VALUES($1,$2,$3)",
            )
            .bind(&fixture_id)
            .bind(&fixture.lane_id)
            .bind(serde_json::to_value(&fixture).unwrap())
            .execute(&mut *timezone)
            .await
            .unwrap();
            for ordinal in 1..=8 {
                let attempt = identity(
                    "synthetic-temporary-paper-attempt/1",
                    &(&fixture_id, ordinal),
                )
                .unwrap();
                sqlx::query("INSERT INTO quant.paper_stream_attempts(id,plan_id,ordinal,build_hash,started_at)VALUES($1,$2,$3,$4,date_trunc('day',clock_timestamp()AT TIME ZONE 'UTC')AT TIME ZONE 'UTC')").bind(&attempt).bind(&fixture_id).bind(ordinal).bind(&service.build_digest).execute(&mut *timezone).await.unwrap();
                sqlx::query("INSERT INTO quant.paper_stream_endings(attempt_id,outcome)VALUES($1,'operator_closed_unresolved')").bind(attempt).execute(&mut *timezone).await.unwrap();
            }
        }
        for zone in ["Pacific/Kiritimati", "Etc/GMT+12"] {
            sqlx::query("SELECT set_config('TimeZone',$1,true)")
                .bind(zone)
                .execute(&mut *timezone)
                .await
                .unwrap();
            sqlx::query("SAVEPOINT quota_denial")
                .execute(&mut *timezone)
                .await
                .unwrap();
            let denied =
                sqlx::query_scalar::<_, String>("SELECT quant.reserve_paper_stream($1,$2)")
                    .bind(&id)
                    .bind(&service.build_digest)
                    .fetch_one(&mut *timezone)
                    .await
                    .unwrap_err();
            assert!(
                denied.to_string().contains("allowance exhausted"),
                "{denied}"
            );
            sqlx::query("ROLLBACK TO SAVEPOINT quota_denial")
                .execute(&mut *timezone)
                .await
                .unwrap();
        }
        timezone.rollback().await.unwrap();

        // Synthetic unqualified metadata exercises exact receipt linkage. This
        // does not assert native recovery/account quality or create any fill.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let recovery = json!({"schema":"paper-recovery-plan/1","after":"1970-01-01T00:00:00Z","until":"1970-01-01T00:00:01Z","max_pages":1,"max_records":1,"max_wall_seconds":1,"client_order_ids":["synthetic-only"],"fee_micros":"0","marks":{}});
        let recovery_plan_hash = service
            .store
            .publish(&canonical(&recovery).unwrap())
            .unwrap();
        let first = execution
            .apply(
                &view.id,
                0,
                "synthetic-link-plan",
                Event::Capture {
                    capture_id: "synthetic-link-plan".into(),
                    digest: recovery_plan_hash,
                    evidence_kind: "paper_recovery_plan".into(),
                    at: store::now(),
                },
            )
            .await
            .unwrap();
        let report = json!({"schema":"paper-recovery-result/1","lane_id":view.id,"plan_id":identity("paper-recovery-plan/1",&recovery).unwrap(),"status":"reconciled_terminal","history_complete":true,"selected_terminal":true,"native_snapshot_reconciled":true,"orders_submitted":0,"activation_performed":false,"rearm_performed":false,"qualified":false,"live_eligible":false,"version":first.version+1});
        let result = service.store.publish(&canonical(&report).unwrap()).unwrap();
        assert!(link_recovery(&service, &id, &result).await.is_err());
        execution
            .apply(
                &view.id,
                first.version,
                "synthetic-link-result",
                Event::Capture {
                    capture_id: "synthetic-link-result".into(),
                    digest: result.clone(),
                    evidence_kind: "paper_recovery_result".into(),
                    at: store::now(),
                },
            )
            .await
            .unwrap();
        let link = link_recovery(&service, &id, &result).await.unwrap();
        let link_id = link["link_id"].as_str().unwrap();
        assert_eq!(link_recovery(&service, &id, &result).await.unwrap(), link);
        assert!(db.reserve(&id, &service.build_digest).await.is_err());
        let mut successor = p.clone();
        successor.not_before = store::now();
        successor.predecessor_plan_id = Some(id.clone());
        let next = db
            .register(&serde_json::to_value(&successor).unwrap())
            .await
            .unwrap();
        assert!(db.reserve(&next, &service.build_digest).await.is_err());
        let handoff = db.handoff(&id, &next, link_id).await.unwrap();
        assert_eq!(handoff["trading_session_extended"], false);
        assert_eq!(db.handoff(&id, &next, link_id).await.unwrap(), handoff);
        let restarted = db.reserve(&next, &service.build_digest).await.unwrap();
        db.preflight(&restarted, &"b".repeat(64), true)
            .await
            .unwrap();
        // Ending and append serialize on the same actual PostgreSQL gate.
        let mut held = service.registry.pool().begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock(71715561298391)")
            .execute(&mut *held)
            .await
            .unwrap();
        sqlx::query("INSERT INTO quant.paper_stream_endings(attempt_id,outcome)VALUES($1,'operator_closed_unresolved')").bind(&restarted).execute(&mut *held).await.unwrap();
        let append = db.append(&restarted, now_ns().unwrap(), &raw, 1, "control");
        let release = async {
            tokio::task::yield_now().await;
            held.commit().await.unwrap();
        };
        let (result, ()) = tokio::join!(append, release);
        assert!(result.is_err());
        assert_eq!(db.usage(&next).await.unwrap().0, 0);
        assert_eq!(
            execution
                .load(&view.id)
                .await
                .unwrap()
                .lane
                .definition
                .session
                .expires_at,
            now + 7200
        );
        assert_eq!(
            portfolios
                .load(&view.lane.definition.portfolio_id)
                .await
                .unwrap()
                .portfolio
                .aggregate
                .cash,
            1_000_000_000
        );
        // Real independent PostgreSQL logins, never SET ROLE or a mocked grant.
        let tables = [
            ("plans", "id"),
            ("attempts", "id"),
            ("preflights", "receipt_hash"),
            ("frames", "raw_hash"),
            ("endings", "outcome"),
            ("recovery_links", "id"),
            ("handoffs", "predecessor_plan_id"),
        ];
        for role in [
            "kerrco_research",
            "kerrco_source",
            "kerrco_model",
            "kerrco_web",
            "kerrco_ingest",
            "kerrco_validation_operator",
            "kerrco_broker",
        ] {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_roles WHERE rolname=$1)")
                    .bind(role)
                    .fetch_one(service.registry.pool())
                    .await
                    .unwrap();
            if !exists {
                assert_eq!(role, "kerrco_validation_operator");
                eprintln!("operator login absent from dedicated test cluster; protected capability matrix must cover it");
                continue;
            }
            assert!(url.contains("kerrco_admin@"));
            let role_url = url.replacen("kerrco_admin@", &format!("{role}@"), 1);
            let actual = sqlx::PgPool::connect(&role_url).await.unwrap();
            let identity: String = sqlx::query_scalar("SELECT session_user::text")
                .fetch_one(&actual)
                .await
                .unwrap();
            assert_eq!(identity, role);
            for (table, column) in tables {
                let select =
                    sqlx::query(&format!("SELECT 1 FROM quant.paper_stream_{table} LIMIT 0"))
                        .execute(&actual)
                        .await;
                assert_eq!(
                    select.is_ok(),
                    role == "kerrco_broker",
                    "{role} SELECT {table}"
                );
                assert!(
                    sqlx::query(&format!(
                        "UPDATE quant.paper_stream_{table} SET {column}={column} WHERE false"
                    ))
                    .execute(&actual)
                    .await
                    .is_err(),
                    "{role} UPDATE {table}"
                );
                assert!(
                    sqlx::query(&format!(
                        "DELETE FROM quant.paper_stream_{table} WHERE false"
                    ))
                    .execute(&actual)
                    .await
                    .is_err(),
                    "{role} DELETE {table}"
                );
                if role != "kerrco_broker" || table == "attempts" {
                    assert!(sqlx::query(&format!("INSERT INTO quant.paper_stream_{table} SELECT * FROM quant.paper_stream_{table} WHERE false")).execute(&actual).await.is_err(),"{role} INSERT {table}");
                }
            }
            actual.close().await;
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
