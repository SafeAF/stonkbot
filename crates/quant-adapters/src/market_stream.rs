//! Native IEX observation capture, deliberately separate from historical bars
//! and all order/strategy authority. Only metadata is printed by this command.
pub mod minute;
use crate::{credentials, feeds::Credentials, service::Service, store};
use anyhow::{bail, Context, Result};
use clap::Subcommand;
use futures_util::{SinkExt, StreamExt};
use quant_app::market_stream::{acquire_gate, StreamStore};
use quant_core::{
    data::LicenseDeclaration,
    identity::{canonical, valid_symbol},
    market_stream::{snapshot_as_of, MinuteObservation},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue, Value};
use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::{timeout_at, Instant};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Message},
};

const ENDPOINT: &str = "wss://stream.data.alpaca.markets/v2/iex";
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub feed: String,
    pub symbols: Vec<String>,
    pub source_reference: String,
    pub attested_at: i64,
    pub license: LicenseDeclaration,
    pub not_before: i64,
    pub expires_at: i64,
    pub max_connections: u32,
    pub max_wall_seconds: u64,
    pub max_frames: u32,
    pub max_frame_bytes: usize,
    pub max_total_bytes: u64,
    pub max_observations: u32,
    pub maximum_idle_seconds: u64,
    pub minimum_interval_seconds: u64,
}
impl Plan {
    pub(crate) fn validate(&self, at: i64, capture: bool) -> Result<()> {
        if self.schema != "market-stream-plan/1"
            || self.feed != "iex"
            || self.symbols.is_empty()
            || self.symbols.len() > 16
            || self.symbols.iter().any(|s| !valid_symbol(s))
            || self.symbols.windows(2).any(|w| w[0] >= w[1])
            || self.source_reference.trim().is_empty()
            || self.source_reference.len() > 2048
            || self.attested_at < 0
            || self.attested_at > at
            || self.not_before < self.attested_at
            || self.expires_at <= self.not_before
            || self
                .expires_at
                .checked_sub(self.not_before)
                .is_none_or(|n| n > 86400)
            || !(1..=8).contains(&self.max_connections)
            || !(1..=3600).contains(&self.max_wall_seconds)
            || !(1..=10000).contains(&self.max_frames)
            || !(1024..=262144).contains(&self.max_frame_bytes)
            || !(1024..=67108864).contains(&self.max_total_bytes)
            || self.max_total_bytes < self.max_frame_bytes as u64
            || !(1..=100000).contains(&self.max_observations)
            || !(1..=120).contains(&self.maximum_idle_seconds)
            || !(1..=300).contains(&self.minimum_interval_seconds)
        {
            bail!("invalid bounded IEX minute stream plan");
        }
        self.license.validate(at).map_err(anyhow::Error::msg)?;
        if self
            .license
            .expires_at
            .is_none_or(|expiry| expiry < self.expires_at)
        {
            bail!("source rights must cover the entire frozen stream window");
        }
        if capture && (at < self.not_before || at >= self.expires_at) {
            bail!("stream capture outside frozen window");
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
        input: PathBuf,
    },
    Status {
        plan: Option<String>,
    },
    Close {
        attempt: String,
    },
    AsOf {
        plan: String,
        #[arg(long)]
        decision_at_ns: i64,
        #[arg(long, default_value_t = false)]
        for_ai: bool,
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
enum Next {
    Auth,
    Subscribe,
}
impl Protocol {
    fn point(
        &mut self,
        raw: &RawValue,
        plan: &Plan,
        hash: &str,
        received: i64,
    ) -> Result<(Option<Next>, Option<MinuteObservation>)> {
        let value: Value = store::json(raw.get().as_bytes())?;
        match value["T"].as_str() {
            Some("success") if self.phase==0 && value["msg"]=="connected" => {self.phase=1;Ok((Some(Next::Auth),None))},
            Some("success") if self.phase==1 && value["msg"]=="authenticated" => {self.phase=2;Ok((Some(Next::Subscribe),None))},
            Some("subscription") if self.phase>=2 => {
                for channel in ["bars","updatedBars"] { if value[channel]!=json!(plan.symbols) {bail!("subscription does not exactly match frozen minute channels");} }
                for (key,field) in value.as_object().context("invalid subscription object")? {if !["T","bars","updatedBars"].contains(&key.as_str()) && !field.as_array().is_some_and(|values|values.is_empty()) {bail!("unexpected subscription channel or wildcard");}}
                self.phase=3;Ok((None,None))
            },
            Some("b"|"u") if self.phase==3 => Ok((None,Some(minute::normalize(raw,&plan.symbols,hash,received)?))),
            Some("error") => bail!("provider rejected stream authentication/subscription; response retained without automatic retry"),
            _ => bail!("unexpected stream protocol state or unsupported channel"),
        }
    }
}

async fn run_connection(
    s: &Service,
    plan: &Plan,
    id: &str,
    attempt: &str,
    keys: &Credentials,
) -> Result<&'static str> {
    run_connection_at(s, plan, id, attempt, keys, ENDPOINT).await
}
// Only production caller supplies ENDPOINT. Loopback fault tests use a local
// synthetic server; no command or request can choose a destination.
async fn run_connection_at(
    s: &Service,
    plan: &Plan,
    id: &str,
    attempt: &str,
    keys: &Credentials,
    endpoint: &str,
) -> Result<&'static str> {
    let registry = StreamStore::new(s.registry.pool());
    let expiry_ns = plan
        .expires_at
        .checked_mul(1_000_000_000)
        .context("stream expiry overflow")?;
    let remaining_ns = u64::try_from(
        expiry_ns
            .checked_sub(now_ns()?)
            .context("stream expiry overflow")?,
    )?;
    let end = Instant::now()
        + Duration::from_nanos(remaining_ns).min(Duration::from_secs(plan.max_wall_seconds));
    let initial_deadline = end.min(Instant::now() + Duration::from_secs(10));
    let mut config = WebSocketConfig::default();
    config.max_message_size = Some(plan.max_frame_bytes);
    config.max_frame_size = Some(plan.max_frame_bytes);
    let (mut socket, _) = timeout_at(
        initial_deadline,
        connect_async_with_config(endpoint, Some(config), true),
    )
    .await
    .map_err(|_| anyhow::anyhow!("stream connection timed out"))?
    .map_err(|_| anyhow::anyhow!("fixed IEX websocket connection failed"))?;
    let descriptor = json!({"schema":"market-stream-connection-request/1","endpoint":endpoint,"plan":id,"attempt":attempt,"authentication":"credential values omitted","channels":["bars","updatedBars"],"symbols":plan.symbols});
    s.store
        .publish(&canonical(&descriptor).map_err(anyhow::Error::msg)?)?;
    let mut protocol = Protocol::default();
    loop {
        plan.validate(store::now(), true)?;
        if Instant::now() >= end {
            return Ok("bounded_window_complete");
        }
        let (frames, bytes, observations) = registry.usage(id).await?;
        if frames >= i64::from(plan.max_frames)
            || bytes >= i64::try_from(plan.max_total_bytes)?
            || observations >= i64::from(plan.max_observations)
        {
            return Ok("capture_allowance_exhausted");
        }
        let idle = end.min(Instant::now() + Duration::from_secs(plan.maximum_idle_seconds));
        let deadline = if protocol.phase < 3 {
            idle.min(initial_deadline)
        } else {
            idle
        };
        let incoming = tokio::select! {
            result=timeout_at(deadline,socket.next())=>match result {Ok(item)=>item,Err(_)=>return Ok(if Instant::now()>=end {"bounded_window_complete"}else{"idle_or_handshake_timeout"})},
            signal=tokio::signal::ctrl_c()=>{signal?;return Ok("operator_interrupted");}
        };
        let message = incoming
            .context("stream disconnected without a close frame")?
            .map_err(|_| anyhow::anyhow!("stream websocket framing or transport failed"))?;
        let received = now_ns()?;
        plan.validate(received.div_euclid(1_000_000_000), true)?;
        let payload = message.clone().into_data();
        keys.reject_reflected_credentials(&payload)?;
        if payload.len() > plan.max_frame_bytes
            || bytes
                .checked_add(i64::try_from(payload.len())?)
                .is_none_or(|n| n > plan.max_total_bytes as i64)
        {
            bail!("incoming stream payload exceeds remaining frozen allowance");
        }
        let raw = s.store.publish(&payload)?;
        match message {
            Message::Ping(data) => {
                registry
                    .append(attempt, received, &raw, payload.len(), None, 0, "control")
                    .await?;
                timeout_at(end, socket.send(Message::Pong(data)))
                    .await
                    .map_err(|_| anyhow::anyhow!("stream pong deadline expired"))?
                    .map_err(|_| anyhow::anyhow!("stream pong failed"))?;
            }
            Message::Pong(_) => {
                registry
                    .append(attempt, received, &raw, payload.len(), None, 0, "control")
                    .await?
            }
            Message::Close(_) => {
                registry
                    .append(attempt, received, &raw, payload.len(), None, 0, "control")
                    .await?;
                return Ok("provider_closed");
            }
            Message::Text(_) => {
                // Publish exact complete-message bytes before parsing. Invalid
                // provider input still gets an immutable rejected receipt.
                let parsed:Result<Vec<MinuteObservation>>=async {
                    let strict:Value=store::json(&payload)?;
                    let items=strict.as_array().context("stream message must be a JSON array")?;
                    if items.is_empty() || items.len()>1024 {bail!("stream message item allowance exceeded");}
                    let points:Vec<Box<RawValue>>=serde_json::from_slice(&payload)?;
                    let mut normalized=Vec::new();
                    for point in points {
                        let (next,observation)=protocol.point(&point,plan,&raw,received)?;
                        if let Some(next)=next {
                            let response=match next {
                                Next::Auth=>{let(key,secret)=keys.alpaca_pair()?;json!({"action":"auth","key":key,"secret":secret})},
                                Next::Subscribe=>json!({"action":"subscribe","bars":plan.symbols,"updatedBars":plan.symbols}),
                            };
                            timeout_at(initial_deadline,socket.send(Message::Text(serde_json::to_string(&response)?.into()))).await.map_err(|_|anyhow::anyhow!("stream authentication/subscription deadline expired"))?.map_err(|_|anyhow::anyhow!("stream authentication/subscription send failed"))?;
                        }
                        if let Some(observation)=observation {normalized.push(observation);}
                    }
                    if observations+normalized.len() as i64>i64::from(plan.max_observations) {bail!("stream observation allowance exhausted");}
                    Ok(normalized)
                }.await;
                match parsed {
                    Ok(values) => {
                        let count = values.len();
                        let hash = if count > 0 {
                            Some(
                                s.store
                                    .publish(&canonical(&values).map_err(anyhow::Error::msg)?)?,
                            )
                        } else {
                            None
                        };
                        registry
                            .append(
                                attempt,
                                received,
                                &raw,
                                payload.len(),
                                hash.as_deref(),
                                count,
                                if count > 0 { "observations" } else { "control" },
                            )
                            .await?;
                    }
                    Err(_) => {
                        registry
                            .append(attempt, received, &raw, payload.len(), None, 0, "rejected")
                            .await?;
                        bail!("stream protocol or minute observation rejected; immutable raw receipt retained");
                    }
                }
            }
            _ => {
                registry
                    .append(attempt, received, &raw, payload.len(), None, 0, "rejected")
                    .await?;
                bail!("unsupported binary/internal websocket message");
            }
        }
    }
}

pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    let registry = StreamStore::new(s.registry.pool());
    match command {
        Command::Register { input } => {
            let plan: Plan = store::json(&store::read_bounded(&input)?)?;
            plan.validate(store::now(), false)?;
            let id = registry.register(&serde_json::to_value(plan)?).await?;
            Ok(json!({"plan_id":id,"provider_requests":0,"qualified":false,"live_eligible":false}))
        }
        Command::Status { plan } => registry.status(plan.as_deref()).await,
        Command::Close { attempt } => {
            let mut gate = s.registry.pool().acquire().await?;
            acquire_gate(&mut gate).await?;
            let result = registry.close_unresolved(&attempt).await;
            // Never return an advisory-locked connection to a shared pool.
            gate.close().await?;
            result
        }
        Command::Capture { input } => {
            let plan: Plan = store::json(&store::read_bounded(&input)?)?;
            plan.validate(store::now(), true)?;
            let (db, actor): (String, String) =
                sqlx::query_as("SELECT current_database()::text,session_user::text")
                    .fetch_one(s.registry.pool())
                    .await?;
            if db == "kerrco_quant_protected" && actor != "kerrco_ingest" {
                bail!("native market capture requires actual isolated ingestion login");
            }
            let keys = credentials::alpaca()?;
            let request = canonical(&plan).map_err(anyhow::Error::msg)?;
            keys.reject_reflected_credentials(&request)?;
            let id = registry.register(&serde_json::to_value(&plan)?).await?;
            let mut gate = s.registry.pool().acquire().await?;
            acquire_gate(&mut gate).await?;
            let result=async {
                let attempt=registry.reserve(&id,&s.build_digest).await?;
                let captured=tokio::time::timeout(Duration::from_secs(plan.max_wall_seconds+2),run_connection(s,&plan,&id,&attempt,&keys)).await.unwrap_or_else(|_|Err(anyhow::anyhow!("overall stream processing deadline expired")));
                let (outcome,failed)=match captured {Ok(outcome)=>(outcome,false),Err(_)=>("capture_failed",true)};
                let receipt=json!({"schema":"market-stream-ending/1","plan_id":id,"attempt":attempt,"outcome":outcome,"capture_failed":failed,"unresolved_gap":true,"automatic_reconnect":false,"allowance_refunded":false,"qualified":false,"live_eligible":false});
                registry.finish(&attempt,&receipt).await?;
                Ok(json!({"schema":"market-stream-capture/1","plan_id":id,"attempt":attempt,"receipt":receipt,"status":registry.status(Some(&id)).await?,"actual_transport_attempted":true,"continuous_coverage_established":false,"qualified":false,"live_eligible":false}))
            }.await;
            gate.close().await?;
            result
        }
        Command::AsOf {
            plan,
            decision_at_ns,
            for_ai,
        } => {
            if decision_at_ns < 0 || decision_at_ns > now_ns()? {
                bail!("as-of cutoff must not be in the future");
            }
            let definition: Plan = serde_json::from_value(registry.plan(&plan).await?)?;
            definition.validate(store::now(), false)?;
            if for_ai && !definition.license.ai_use_permitted {
                bail!("source rights forbid AI use");
            }
            let usage = registry.usage(&plan).await?;
            if usage.0 > 10000 || usage.2 > 100000 {
                bail!("stored stream exceeds snapshot resource bounds");
            }
            let mut all = Vec::new();
            for (normalized, raw, captured, count, bytes) in registry.normalized(&plan).await? {
                all.extend(verified_frame(
                    s,
                    &definition,
                    &normalized,
                    &raw,
                    captured,
                    count,
                    bytes,
                )?);
            }
            let observations = snapshot_as_of(&all, decision_at_ns).map_err(anyhow::Error::msg)?;
            let count = observations.len();
            definition.validate(store::now(), false)?;
            let snapshot = json!({"schema":"observed-minute-snapshot/1","plan_id":plan,"decision_at_ns":decision_at_ns,"observations":observations,"known_coverage_gaps":true,"price_adjustment":"unadjusted","historical_dataset_frequency":null,"license":definition.license,"qualified":false,"live_eligible":false});
            let hash = s
                .store
                .publish(&canonical(&snapshot).map_err(anyhow::Error::msg)?)?;
            Ok(
                json!({"snapshot_hash":hash,"minute_observations":count,"for_ai":for_ai,"raw_values_printed":false,"known_coverage_gaps":true,"qualified":false,"live_eligible":false}),
            )
        }
    }
}

/// Verify retained raw bytes against their exact receive-time normalization.
/// Callers must validate current source rights before invoking this reader.
pub(crate) fn verified_frame(
    s: &Service,
    definition: &Plan,
    normalized: &str,
    raw: &str,
    captured: i64,
    count: i64,
    bytes: i64,
) -> Result<Vec<MinuteObservation>> {
    definition.validate(store::now(), false)?;
    if !(1..=1024).contains(&count) || bytes < 0 || bytes > definition.max_frame_bytes as i64 {
        bail!("stream receipt exceeds frozen replay bounds");
    }
    let source = s.store.object_with_limit(raw, definition.max_frame_bytes)?;
    if source.len() as i64 != bytes {
        bail!("stream receipt byte count differs");
    }
    let observations: Vec<MinuteObservation> = store::json(
        &s.store.object_with_limit(
            normalized,
            usize::try_from(count)?
                .checked_mul(2048)
                .context("stream replay bound overflow")?,
        )?,
    )?;
    if observations.len() as i64 != count {
        bail!("stream receipt observation count differs");
    }
    for observation in &observations {
        if observation.raw_hash != raw
            || observation.captured_at_ns != captured
            || !definition.symbols.contains(&observation.symbol)
        {
            bail!("stream observation receipt binding differs");
        }
    }
    let _: Value = store::json(&source)?;
    let points: Vec<Box<RawValue>> = serde_json::from_slice(&source)?;
    let mut replayed = Vec::new();
    for point in points {
        let value: Value = store::json(point.get().as_bytes())?;
        if matches!(value["T"].as_str(), Some("b" | "u")) {
            replayed.push(minute::normalize(
                &point,
                &definition.symbols,
                raw,
                captured,
            )?);
        }
    }
    if replayed != observations {
        bail!("stream raw-to-normalized replay differs");
    }
    definition.validate(store::now(), false)?;
    Ok(observations)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quant_core::identity::{digest, valid_digest};
    fn plan() -> Plan {
        Plan {
            schema: "market-stream-plan/1".into(),
            feed: "iex".into(),
            symbols: vec!["SPY".into()],
            source_reference: "explicit synthetic protocol fixture".into(),
            attested_at: 0,
            license: LicenseDeclaration {
                source: "fixture".into(),
                reference: "owned generated observations".into(),
                permitted_use: "synthetic software testing".into(),
                storage_permitted: true,
                research_permitted: true,
                ai_use_permitted: false,
                redistribution_permitted: false,
                expires_at: Some(86401),
            },
            not_before: 0,
            expires_at: 86400,
            max_connections: 2,
            max_wall_seconds: 10,
            max_frames: 20,
            max_frame_bytes: 4096,
            max_total_bytes: 16384,
            max_observations: 10,
            maximum_idle_seconds: 2,
            minimum_interval_seconds: 1,
        }
    }
    #[test]
    fn protocol_requires_exact_authentication_and_subscription() {
        let plan = plan();
        let mut p = Protocol::default();
        let hash = "a".repeat(64);
        let step = |p: &mut Protocol, text: &str| {
            p.point(
                serde_json::from_str::<Box<RawValue>>(text)
                    .unwrap()
                    .as_ref(),
                &plan,
                &hash,
                120_000_000_001,
            )
        };
        assert!(step(
            &mut p,
            r#"{"T":"subscription","bars":["SPY"],"updatedBars":["SPY"]}"#
        )
        .is_err());
        assert!(step(&mut p, r#"{"T":"success","msg":"connected"}"#).is_ok());
        assert!(step(&mut p, r#"{"T":"success","msg":"authenticated"}"#).is_ok());
        assert!(step(
            &mut p,
            r#"{"T":"subscription","bars":["*"],"updatedBars":["SPY"]}"#
        )
        .is_err());
        assert!(step(
            &mut p,
            r#"{"T":"subscription","bars":["SPY"],"updatedBars":["SPY"],"trades":[]}"#
        )
        .is_ok());
        assert!(step(&mut p, r#"{"T":"error","code":407,"msg":"slow client"}"#).is_err());
    }
    #[test]
    fn finite_plan_rejects_paid_feed_bad_bounds_and_expired_rights() {
        let mut p = plan();
        assert!(p.validate(1, true).is_ok());
        p.feed = "sip".into();
        assert!(p.validate(1, true).is_err());
        p.feed = "iex".into();
        p.symbols = vec!["SPY".into(), "SPY".into()];
        assert!(p.validate(1, true).is_err());
        p.symbols.truncate(1);
        p.max_connections = 9;
        assert!(p.validate(1, true).is_err());
        p.max_connections = 2;
        assert!(p.validate(86400, true).is_err());
        p.license.expires_at = Some(10);
        assert!(p.validate(1, true).is_err());
        assert!(valid_digest(&digest(b"synthetic")));
    }
    #[tokio::test]
    #[ignore = "requires dedicated local PostgreSQL and loopback sockets"]
    async fn postgres_stream_websocket_capture_replay_bounds_and_crash_close() {
        use tokio::net::TcpListener;
        use tokio_tungstenite::accept_async;
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").expect("test database");
        let root = std::env::temp_dir().join(format!("kerrco-stream-{}", store::unique()));
        let service = Service::new(store::Store::open(&root).unwrap(), &url)
            .await
            .unwrap();
        let registry = StreamStore::new(service.registry.pool());
        let now = store::now();
        let mut plan = plan();
        plan.attested_at = now - 2;
        plan.not_before = now - 1;
        plan.expires_at = now + 60;
        plan.license.expires_at = Some(now + 120);
        plan.source_reference.push_str(&store::unique());
        plan.max_connections = 1;
        plan.max_frames = 7;
        plan.maximum_idle_seconds = 5;
        let id = registry
            .register(&serde_json::to_value(&plan).unwrap())
            .await
            .unwrap();
        let mut gate = service.registry.pool().acquire().await.unwrap();
        acquire_gate(&mut gate).await.unwrap();
        let attempt = registry.reserve(&id, &service.build_digest).await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let time = chrono::DateTime::from_timestamp((now.div_euclid(60) - 2) * 60, 0)
            .unwrap()
            .to_rfc3339();
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = accept_async(tcp).await.unwrap();
            ws.send(Message::Text(
                r#"[{"T":"success","msg":"connected"}]"#.into(),
            ))
            .await
            .unwrap();
            let auth: Value =
                serde_json::from_slice(&ws.next().await.unwrap().unwrap().into_data()).unwrap();
            assert_eq!(auth["action"], "auth");
            assert_eq!(auth["key"], "SYNTHETIC_STREAM_KEY");
            ws.send(Message::Text(
                r#"[{"T":"success","msg":"authenticated"}]"#.into(),
            ))
            .await
            .unwrap();
            let subscription: Value =
                serde_json::from_slice(&ws.next().await.unwrap().unwrap().into_data()).unwrap();
            assert_eq!(
                subscription,
                json!({"action":"subscribe","bars":["SPY"],"updatedBars":["SPY"]})
            );
            ws.send(Message::Text(
                r#"[{"T":"subscription","bars":["SPY"],"updatedBars":["SPY"],"trades":[]}]"#.into(),
            ))
            .await
            .unwrap();
            ws.send(Message::Ping(vec![1, 2, 3].into())).await.unwrap();
            for (kind, close) in [("b", 11), ("u", 12)] {
                let point =
                    json!([{"T":kind,"S":"SPY","t":time,"o":10,"h":12,"l":9,"c":close,"v":7}]);
                ws.send(Message::Text(point.to_string().into()))
                    .await
                    .unwrap();
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            ws.send(Message::Close(None)).await.unwrap();
        });
        let keys = Credentials::alpaca(
            "SYNTHETIC_STREAM_KEY".into(),
            "SYNTHETIC_STREAM_SECRET".into(),
        )
        .unwrap();
        let outcome = run_connection_at(
            &service,
            &plan,
            &id,
            &attempt,
            &keys,
            &format!("ws://{address}"),
        )
        .await
        .unwrap();
        server.await.unwrap();
        assert_eq!(outcome, "provider_closed");
        let usage = registry.usage(&id).await.unwrap();
        assert_eq!(usage.0, 7);
        assert_eq!(usage.2, 2);
        let normalized = registry.normalized(&id).await.unwrap();
        assert_eq!(normalized.len(), 2);
        let before_revision = execute(
            Command::AsOf {
                plan: id.clone(),
                decision_at_ns: normalized[1].2,
                for_ai: false,
            },
            &service,
        )
        .await
        .unwrap();
        assert_eq!(before_revision["minute_observations"], 1);
        let bytes = service
            .store
            .object(before_revision["snapshot_hash"].as_str().unwrap())
            .unwrap();
        let snapshot: Value = store::json(&bytes).unwrap();
        assert_eq!(snapshot["observations"][0]["close_micros"], "11000000");
        assert!(execute(
            Command::AsOf {
                plan: id.clone(),
                decision_at_ns: now_ns().unwrap(),
                for_ai: true
            },
            &service
        )
        .await
        .is_err());
        // Direct SQL cannot exceed a frozen limit even with ingestion access.
        let raw = digest(b"synthetic extra frame");
        assert!(sqlx::query("INSERT INTO quant.market_stream_frames(attempt_id,sequence,received_at_ns,raw_hash,bytes,observations,disposition)VALUES($1,8,$2,$3,1,0,'control')").bind(&attempt).bind(now_ns().unwrap()).bind(raw).execute(service.registry.pool()).await.is_err());
        // Status quarantines caller-controlled terminal fields rather than
        // echoing arbitrary source text through a metadata read model.
        registry
            .finish(
                &attempt,
                &json!({"outcome":"capture_failed","untrusted_text":"SYNTHETIC_PRIVATE_TEXT"}),
            )
            .await
            .unwrap();
        let status = registry.status(Some(&id)).await.unwrap();
        assert!(!status.to_string().contains("SYNTHETIC_PRIVATE_TEXT"));
        assert!(registry.reserve(&id, &service.build_digest).await.is_err());
        let safe = registry.close_unresolved(&attempt).await.unwrap();
        assert!(!safe.to_string().contains("SYNTHETIC_PRIVATE_TEXT"));
        gate.close().await.unwrap();
        // Existing unresolved attempts require an explicit, fenced close and
        // their permanent connection debit is never refunded.
        tokio::time::sleep(Duration::from_millis(1010)).await;
        plan.max_connections = 2;
        plan.source_reference.push_str("-restart");
        let next = registry
            .register(&serde_json::to_value(&plan).unwrap())
            .await
            .unwrap();
        let lost = registry
            .reserve(&next, &service.build_digest)
            .await
            .unwrap();
        assert!(registry
            .reserve(&next, &service.build_digest)
            .await
            .is_err());
        let closed = execute(
            Command::Close {
                attempt: lost.clone(),
            },
            &service,
        )
        .await
        .unwrap();
        assert_eq!(closed["allowance_refunded"], false);
        let count: i64 =
            sqlx::query_scalar("SELECT count(*)FROM quant.market_stream_attempts WHERE id=$1")
                .bind(&lost)
                .fetch_one(service.registry.pool())
                .await
                .unwrap();
        assert_eq!(count, 1);
        // A direct terminal INSERT and a competing frame use the same database
        // fence: once terminal commits, the blocked frame must be rejected.
        tokio::time::sleep(Duration::from_millis(1010)).await;
        let racing = registry
            .reserve(&next, &service.build_digest)
            .await
            .unwrap();
        let mut terminal = service.registry.pool().begin().await.unwrap();
        sqlx::query("INSERT INTO quant.market_stream_endings(attempt_id,receipt)VALUES($1,$2)")
            .bind(&racing)
            .bind(json!({"outcome":"operator_closed_unresolved"}))
            .execute(&mut *terminal)
            .await
            .unwrap();
        let pool = service.registry.pool().clone();
        let racing_copy = racing.clone();
        let frame = tokio::spawn(async move {
            sqlx::query("INSERT INTO quant.market_stream_frames(attempt_id,sequence,received_at_ns,raw_hash,bytes,observations,disposition)VALUES($1,1,$2,$3,1,0,'control')").bind(racing_copy).bind(now_ns().unwrap()).bind("f".repeat(64)).execute(&pool).await
        });
        tokio::time::sleep(Duration::from_millis(25)).await;
        assert!(!frame.is_finished());
        terminal.commit().await.unwrap();
        assert!(frame.await.unwrap().is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
