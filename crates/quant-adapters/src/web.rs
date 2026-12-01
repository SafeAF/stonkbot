use crate::service::Service;
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{Html, IntoResponse},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use sqlx::Row;
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn shell(title: &str, content: &str) -> Html<String> {
    Html(format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{} · Kerrco Quant</title><style>
:root{{color-scheme:dark;font:15px/1.5 system-ui,sans-serif;background:#10151d;color:#dce3eb}}*{{box-sizing:border-box}}body{{margin:0}}a{{color:#78c1c3;text-decoration:none}}a:hover{{text-decoration:underline}}header{{border-bottom:1px solid #2c3541;padding:22px 4vw;display:flex;justify-content:space-between;gap:20px}}header strong{{letter-spacing:.09em}}nav{{padding:14px 4vw;background:#151c26;display:flex;gap:24px;flex-wrap:wrap}}main{{padding:32px 4vw;max-width:1500px;margin:auto}}h1{{font-size:30px;letter-spacing:-.03em;margin:0 0 8px}}h2{{font-size:18px;margin-top:32px}}.muted{{color:#9daaba}}.pill{{font:12px ui-monospace,monospace;border:1px solid #61714c;color:#d2db98;border-radius:4px;padding:5px 9px;white-space:nowrap}}.banner{{padding:14px 18px;background:#2b241a;border-left:3px solid #c4a06a;margin:20px 0;color:#dfc99c}}.cards{{display:grid;grid-template-columns:repeat(auto-fit,minmax(190px,1fr));gap:16px;margin:24px 0}}.card{{background:#19222d;border:1px solid #2b3746;padding:18px;border-radius:7px}}.number{{font-size:30px;font-variant-numeric:tabular-nums}}table{{width:100%;border-collapse:collapse;background:#151d27;font-size:13px}}th,td{{text-align:left;padding:12px 14px;border-bottom:1px solid #2b3543;vertical-align:top}}th{{color:#9baec4;font-weight:500}}.scroll{{overflow:auto}}code,pre{{font:12px/1.55 ui-monospace,monospace}}pre{{white-space:pre-wrap;overflow-wrap:anywhere;background:#18212b;padding:18px;border-radius:6px}}.hash{{font-family:ui-monospace,monospace;font-size:12px;overflow-wrap:anywhere}}svg{{width:100%;max-height:260px;background:#17212b;border:1px solid #2b3543}}footer{{margin-top:32px;font-size:12px;color:#8e9eb1}}.status{{color:#dfc99c}}@media(max-width:600px){{header{{display:block}}header .pill{{display:inline-block;margin-top:10px}}td,th{{padding:8px}}}}
</style><header><strong>KERRCO / QUANT</strong><span class="pill">LOCAL RESEARCH · LIVE ROUTING DISABLED</span></header><nav><a href="/">Command center</a><a href="/datasets">Data catalog</a><a href="/acquisitions">Data acquisitions</a><a href="/research">Research laboratory</a><a href="/portfolios">Portfolios</a><a href="/knowledge">Knowledge base</a><a href="/reports">Reports</a><a href="/api/status">Status JSON</a></nav><main><h1>{}</h1>{}<footer>Historical simulations are hypothetical. Fixture runs are synthetic. Statistical qualification and live capital authorization are separate gates.</footer></main></html>"#,
        escape(title),
        escape(title),
        content
    ))
}
fn err(error: impl std::fmt::Display) -> axum::response::Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":error.to_string()})),
    )
        .into_response()
}
async fn center(State(s): State<Service>) -> axum::response::Response {
    match s.registry.dashboard().await {
        Ok(v) => {
            let mut b=String::from("<p class=\"muted\">Reproducible research, retained failures, explicit uncertainty.</p><div class=\"cards\">");
            for (k, label) in [
                ("datasets", "Dataset snapshots"),
                ("strategies", "Strategy versions"),
                ("experiments", "Registered experiments"),
            ] {
                b+=&format!("<div class=\"card\"><div class=\"muted\">{label}</div><div class=\"number\">{}</div></div>",v[k]);
            }
            b+="<div class=\"card\"><div class=\"muted\">Authorized live capital</div><div class=\"number\">$0</div></div></div><div class=\"banner\">Historical feed adapters, protected validation records, and shared-account paper portfolios are implemented. Source entitlement, provider quality, independent methodological qualification, and live capital authorization remain separate gates. Live routing is disabled.</div>";
            b+="<h2>Durable work queue</h2><div class=\"scroll\"><table><tr><th>Job</th><th>Kind</th><th>Status</th><th>Attempts / fence</th></tr>";
            if let Some(jobs) = v["jobs"].as_array() {
                for j in jobs {
                    b+=&format!("<tr><td class=\"hash\">{}</td><td>{}</td><td class=\"status\">{}</td><td>{} / {}</td></tr>",escape(j["id"].as_str().unwrap_or("")),escape(j["kind"].as_str().unwrap_or("")),escape(j["state"].as_str().unwrap_or("")),j["attempts"],j["fence"]);
                }
            }
            b+="</table></div><h2>Provider budget</h2><p>No paid provider calls are enabled. Deterministic research continues without an LLM.</p>";
            shell("Command center", &b).into_response()
        }
        Err(e) => err(e),
    }
}
async fn datasets(State(s): State<Service>) -> axum::response::Response {
    match s.store.list("datasets") {
        Ok(items) => {
            let mut b=String::from("<p class=\"muted\">Each run pins exact raw, normalized and Parquet hashes.</p><div class=\"scroll\"><table><tr><th>Snapshot</th><th>Instruments</th><th>Rows</th><th>Availability</th><th>Source declaration</th></tr>");
            for d in items {
                b+=&format!("<tr><td class=\"hash\">{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",escape(d["artifact_id"].as_str().unwrap_or("")),escape(&d["symbols"].to_string()),d["rows"],escape(d["availability_basis"].as_str().unwrap_or("")),escape(d["license"]["source"].as_str().unwrap_or("")));
            }
            b += "</table></div>";
            shell("Data catalog", &b).into_response()
        }
        Err(e) => err(e),
    }
}
fn segment(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}
fn money(value: &Value) -> String {
    value
        .as_str()
        .and_then(|s| s.parse::<i128>().ok())
        .map(quant_core::ledger::format_micros)
        .unwrap_or_else(|| "unavailable".into())
}
async fn acquisitions(State(s): State<Service>) -> axum::response::Response {
    let result:Result<Vec<Value>,sqlx::Error>=sqlx::query_scalar("SELECT record-'pages' FROM quant_public.acquisitions ORDER BY created_at DESC,id LIMIT 250")
        .fetch_all(s.registry.pool()).await;
    match result {
        Ok(records) => {
            let mut body=String::from("<p class=\"muted\">Preregistered historical acquisition requests, cumulative limits, raw response receipts, and resumable checkpoints. An entry can be an offline test; its rights declaration and source evidence remain explicit.</p><div class=\"banner\">Provider acquisition is separate from data qualification. No page here establishes historical publication times or grants live authority.</div><div class=\"scroll\"><table><tr><th>Acquisition / provider</th><th>Symbols / interval</th><th>Status / phase</th><th>Requests / bytes</th><th>Source rights expire</th></tr>");
            if records.is_empty() {
                body += "<tr><td colspan=\"5\">No acquisitions have been recorded.</td></tr>";
            }
            for r in records {
                let id = r["id"].as_str().unwrap_or("");
                body+=&format!("<tr><td><a class=\"hash\" href=\"/acquisitions/{}\">{}</a><br>{}</td><td>{}<br>{} through {}</td><td class=\"status\">{}<br>{}</td><td>{} / {}</td><td>{}</td></tr>",segment(id),escape(id),escape(r["provider"].as_str().unwrap_or("")),escape(&r["symbols"].to_string()),escape(r["start_date"].as_str().unwrap_or("")),escape(r["end_date"].as_str().unwrap_or("")),escape(r["state"].as_str().unwrap_or("")),escape(r["phase"].as_str().unwrap_or("")),r["requests_used"],r["bytes_received"],r["entitlement"]["expires_at"]);
            }
            body+="</table></div><p class=\"muted\">Showing the latest 250 acquisition definitions. Credentials and opaque page tokens are excluded from this read model.</p>";
            shell("Data acquisitions", &body).into_response()
        }
        Err(e) => err(e),
    }
}
async fn acquisition(State(s): State<Service>, Path(id): Path<String>) -> axum::response::Response {
    if !quant_core::identity::valid_digest(&id) {
        return err("invalid acquisition identity");
    }
    let result: Result<Option<Value>, sqlx::Error> =
        sqlx::query_scalar("SELECT record FROM quant_public.acquisitions WHERE id=$1")
            .bind(&id)
            .fetch_optional(s.registry.pool())
            .await;
    match result {
        Ok(Some(r)) => {
            let mut body=format!("<p class=\"hash\">{}</p><div class=\"banner\">{} acquisition · {} · data quality unqualified</div><p>Requested {} through {} for {}. Last accepted phase: {}.</p><h2>Cumulative acquisition budget</h2><pre>{}</pre><h2>Entitlement and source declaration</h2><pre>{}</pre>",escape(&id),escape(r["provider"].as_str().unwrap_or("")),escape(r["state"].as_str().unwrap_or("")),escape(r["start_date"].as_str().unwrap_or("")),escape(r["end_date"].as_str().unwrap_or("")),escape(&r["symbols"].to_string()),escape(r["phase"].as_str().unwrap_or("")),escape(&serde_json::to_string_pretty(&json!({"requests_used":r["requests_used"],"bytes_received":r["bytes_received"],"limits":r["limits"]})).unwrap_or_default()),escape(&serde_json::to_string_pretty(&r["entitlement"]).unwrap_or_default()));
            if let Some(failure) = r["failure"].as_str() {
                body += &format!("<p class=\"status\">{}</p>", escape(failure));
            }
            if r["state"] == "completed" {
                if let Some(hash) = r["output_hash"].as_str() {
                    match s.store.object(hash).and_then(|bytes|crate::store::json::<crate::feeds::AcquisitionOutput>(&bytes)) {
                        Ok(output)=>body+=&format!("<h2>Completed acquisition output</h2><pre>{}</pre>",escape(&serde_json::to_string_pretty(&output).unwrap_or_default())),
                        Err(_)=>body+="<p class=\"status\">Completed output is unavailable or failed artifact verification.</p>"
                    }
                }
            }
            body+="<h2>Exact source response receipts</h2><div class=\"scroll\"><table><tr><th>Request / phase</th><th>HTTP status</th><th>Bytes / receipt time</th><th>Accepted checkpoint</th><th>Raw SHA-256</th></tr>";
            if let Some(pages) = r["pages"].as_array() {
                for page in pages {
                    body+=&format!("<tr><td>{} / {}</td><td>{}</td><td>{} / {}</td><td>{}</td><td class=\"hash\">{}</td></tr>",page["request_ordinal"],escape(page["phase"].as_str().unwrap_or("")),page["status"],page["bytes"],page["received_at"],page["accepted"],escape(page["raw_hash"].as_str().unwrap_or("")));
                }
            }
            body+="</table></div><p class=\"muted\">Receipt times are Unix UTC seconds. Failed and refused responses remain distinct from accepted checkpoints. This interface cannot acquire data, supply credentials, or change a cursor.</p>";
            shell("Acquisition evidence", &body).into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => err(e),
    }
}
async fn portfolios(State(s): State<Service>) -> axum::response::Response {
    let result:Result<Vec<Value>,sqlx::Error>=sqlx::query_scalar("SELECT record-'sleeves'-'orders'-'targets'-'latest_fills' FROM quant_public.portfolios ORDER BY updated_at DESC,id LIMIT 250")
        .fetch_all(s.registry.pool()).await;
    match result {
        Ok(records) => {
            let mut body=String::from("<p class=\"muted\">Event-sourced internal paper accounts with shared cash, attributed sleeves, retained reservations, and immutable version receipts.</p><div class=\"banner\">Internal paper state is a model. These portfolios do not represent broker balances, settled buying power, qualified strategies, or live capital.</div><div class=\"scroll\"><table><tr><th>Portfolio</th><th>Version / snapshot</th><th>Paper cash USD</th><th>Operating state</th><th>Attributed fills / events</th></tr>");
            if records.is_empty() {
                body += "<tr><td colspan=\"5\">No paper portfolios have been created.</td></tr>";
            }
            for r in records {
                let id = r["id"].as_str().unwrap_or("");
                body+=&format!("<tr><td><a href=\"/portfolios/{}\">{}</a><br><span class=\"hash\">{}</span></td><td>{}<br><span class=\"hash\">{}</span></td><td>${}</td><td class=\"status\">{}<br>Halted: {}</td><td>{} / {}</td></tr>",segment(id),escape(r["name"].as_str().unwrap_or("Paper portfolio")),escape(id),r["version"],escape(r["snapshot_hash"].as_str().unwrap_or("")),money(&r["aggregate"]["cash"]),escape(r["environment"].as_str().unwrap_or("")),r["halted"],r["fill_count"],r["journal_count"]);
            }
            body+="</table></div><p class=\"muted\">Showing the latest 250 paper portfolio heads. No mark-to-market value is shown without an explicit fresh mark set.</p>";
            shell("Paper portfolios", &body).into_response()
        }
        Err(e) => err(e),
    }
}
async fn portfolio(State(s): State<Service>, Path(id): Path<String>) -> axum::response::Response {
    if id.is_empty() || id.len() > 256 {
        return err("invalid portfolio identity");
    }
    let result = sqlx::query("SELECT record FROM quant_public.portfolios WHERE id=$1")
        .bind(&id)
        .fetch_optional(s.registry.pool())
        .await;
    match result {
        Ok(Some(row)) => {
            let r: Value = row.get("record");
            let mut body=format!("<div class=\"banner\">INTERNAL PAPER · UNQUALIFIED · LIVE ROUTING DISABLED · Halted: {}</div><p class=\"hash\">{}<br>Version {} · snapshot {}</p><div class=\"cards\"><div class=\"card\"><div class=\"muted\">Paper cash USD</div><div class=\"number\">${}</div></div><div class=\"card\"><div class=\"muted\">Expensed fees USD</div><div class=\"number\">${}</div></div><div class=\"card\"><div class=\"muted\">Earned dividend income USD</div><div class=\"number\">${}</div></div></div>",r["halted"],escape(&id),r["version"],escape(r["snapshot_hash"].as_str().unwrap_or("")),money(&r["aggregate"]["cash"]),money(&r["aggregate"]["fees"]),money(&r["aggregate"]["dividend_income"]));
            body+="<h2>Strategy sleeves</h2><div class=\"scroll\"><table><tr><th>Sleeve</th><th>Paper cash / net capital USD</th><th>Capital ceiling USD</th><th>Suspended</th><th>Owned whole-share quantities</th></tr>";
            if let Some(sleeves) = r["sleeves"].as_object() {
                for (name, v) in sleeves {
                    body+=&format!("<tr><td>{}</td><td>${} / ${}</td><td>${}</td><td>{}</td><td><code>{}</code></td></tr>",escape(name),money(&v["cash"]),money(&v["net_capital"]),money(&v["capital_ceiling"]),v["suspended"],escape(&v["quantities"].to_string()));
                }
            }
            body+="</table></div><h2>Shared order reservations</h2><p class=\"muted\">Unknown and potentially sent states retain reservations. Cancel requests do not release cash until confirmed.</p><div class=\"scroll\"><table><tr><th>Order / symbol</th><th>Side / state</th><th>Bound price USD</th><th>Sleeve allocations</th></tr>";
            if let Some(orders) = r["orders"].as_object() {
                for (name, v) in orders.iter().take(500) {
                    body+=&format!("<tr><td>{}<br>{}</td><td>{}<br>{}</td><td>${}</td><td><code>{}</code></td></tr>",escape(name),escape(v["symbol"].as_str().unwrap_or("")),if v["buy"]==true{"Buy"}else{"Sell"},escape(v["state"].as_str().unwrap_or("")),money(&v["bound_micros"]),escape(&v["allocations"].to_string()));
                }
            }
            body+="</table></div><h2>Latest 100 attributed fills</h2><div class=\"scroll\"><table><tr><th>Event / symbol</th><th>Side / quantity</th><th>Price / fee USD</th><th>Attribution</th></tr>";
            if let Some(fills) = r["latest_fills"].as_array() {
                for v in fills {
                    body+=&format!("<tr><td>{}<br>{}</td><td>{} / {}</td><td>${} / ${}</td><td><code>{}</code></td></tr>",escape(v["event_id"].as_str().unwrap_or("")),escape(v["symbol"].as_str().unwrap_or("")),if v["buy"]==true{"Buy"}else{"Sell"},v["quantity"],money(&v["price"]),money(&v["fee"]),escape(&v["allocations"].to_string()));
                }
            }
            body+=&format!("</table></div><h2>Targets and risk policy</h2><pre>{}</pre><p class=\"muted\">Database head projection; verify the full event replay with <code>portfolio show</code> or <code>portfolio plan</code>. {} events remain in the immutable journal. Mark-to-market NAV, P&amp;L, stress results, and look-through exposure require explicit fresh observations through the paper portfolio CLI.</p>",escape(&serde_json::to_string_pretty(&json!({"targets":r["targets"],"policy":r["policy"]})).unwrap_or_default()),r["journal_count"]);
            shell(r["name"].as_str().unwrap_or("Paper portfolio"), &body).into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => err(e),
    }
}
async fn research(State(s): State<Service>) -> axum::response::Response {
    match s.registry.list_experiments().await {
        Ok(items) => {
            let mut b=String::from("<p class=\"muted\">Every variant is registered before execution. Failed attempts remain attached.</p><div class=\"scroll\"><table><tr><th>Experiment / strategy</th><th>Status</th><th>Attempts</th><th>Evidence</th></tr>");
            for e in items {
                let mut links = String::new();
                if let Some(attempts) = e["attempts"].as_array() {
                    for a in attempts {
                        if let Some(hash) = a["result"]["result_hash"].as_str() {
                            links += &format!(
                                "<a href=\"/results/{}\">Inspect hypothetical replay</a><br>",
                                escape(hash)
                            );
                        }
                        if let Some(error) = a["error"].as_str() {
                            links +=
                                &format!("<span class=\"status\">{}</span><br>", escape(error));
                        }
                    }
                }
                b+=&format!("<tr><td><span class=\"hash\">{}</span><br>{}</td><td class=\"status\">{}</td><td>{}</td><td>{links}</td></tr>",escape(e["id"].as_str().unwrap_or("")),escape(e["config"]["strategy"]["name"].as_str().unwrap_or("unnamed")),escape(e["status"].as_str().unwrap_or("")),e["attempts"].as_array().map_or(0,Vec::len));
            }
            b += "</table></div>";
            shell("Research laboratory", &b).into_response()
        }
        Err(e) => err(e),
    }
}
async fn result(State(s): State<Service>, Path(id): Path<String>) -> axum::response::Response {
    match s.result(&id).await {
        Ok(r) => {
            let mut b=format!("<div class=\"banner\">HISTORICAL HYPOTHETICAL · EXPLORATORY ONLY · NOT ELIGIBLE FOR LIVE CAPITAL</div><p class=\"hash\">Result {}</p>",escape(&id));
            if !r.equity.is_empty() {
                let min = r.equity.iter().map(|x| x.equity_micros).min().unwrap() as f64;
                let max = r.equity.iter().map(|x| x.equity_micros).max().unwrap() as f64;
                let range = (max - min).max(1.);
                let step = (r.equity.len() / 2000).max(1);
                let points = r
                    .equity
                    .iter()
                    .enumerate()
                    .step_by(step)
                    .map(|(i, e)| {
                        format!(
                            "{:.2},{:.2}",
                            20. + 960. * i as f64 / r.equity.len().max(2) as f64,
                            230. - 200. * (e.equity_micros as f64 - min) / range
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                b+=&format!("<h2>Simulated equity</h2><svg viewBox=\"0 0 1000 250\" role=\"img\" aria-label=\"Hypothetical equity curve\"><polyline fill=\"none\" stroke=\"#78c1c3\" stroke-width=\"2\" points=\"{points}\"/></svg><p class=\"muted\">Final equity ${}; fills {}; decisions {}. Instant-settlement simulation only.</p>",quant_core::ledger::format_micros(r.equity.last().unwrap().equity_micros),r.fills.len(),r.decisions.len());
            }
            b += "<h2>Assumptions and limitations</h2><ul>";
            for w in &r.warnings {
                b += &format!("<li>{}</li>", escape(w));
            }
            b+="</ul><h2>Inferred simulated fills</h2><div class=\"scroll\"><table><tr><th>Instrument</th><th>Side</th><th>Quantity</th><th>Price USD</th><th>Signal time</th><th>Fill interval start</th></tr>";
            for f in r.fills.iter().take(2000) {
                b += &format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    escape(&f.symbol),
                    escape(&f.side),
                    f.quantity,
                    quant_core::ledger::format_micros(f.price_micros),
                    f.decision_at,
                    f.interval_start
                )
            }
            b += "</table></div><h2>Risk rejections</h2><pre>";
            b += &escape(&serde_json::to_string_pretty(&r.rejections).unwrap_or_default());
            b += "</pre>";
            shell("Strategy evidence", &b).into_response()
        }
        Err(e) => err(e),
    }
}
async fn knowledge(
    State(s): State<Service>,
    Query(query): Query<std::collections::BTreeMap<String, String>>,
) -> axum::response::Response {
    let term = query.get("q").map_or("", String::as_str);
    match s.registry.knowledge(term).await {
        Ok(records) => {
            let mut body=format!("<p class=\"muted\">Durable hypotheses, exact source excerpts, contradictions, and replay observations. Text is evidence; it cannot authorize execution.</p><form action=\"/knowledge\" method=\"get\"><label>Search records <input name=\"q\" value=\"{}\" maxlength=\"1024\"></label> <button>Search</button></form>",escape(term));
            for record in records {
                body += &format!(
                    "<h2>{}</h2><p class=\"hash\">{}</p><pre>{}</pre>",
                    escape(record["kind"].as_str().unwrap_or("record")),
                    escape(record["id"].as_str().unwrap_or("")),
                    escape(&serde_json::to_string_pretty(&record["record"]).unwrap_or_default())
                );
            }
            shell("Research knowledge base", &body).into_response()
        }
        Err(e) => err(e),
    }
}
async fn reports(State(s): State<Service>) -> axum::response::Response {
    match s.store.list("reports") {
        Ok(records) => {
            let mut body=String::from("<p class=\"muted\">Diagnostics and operating reports preserve their limitations. No report grants capital.</p><div class=\"scroll\"><table><tr><th>Report</th><th>Kind</th><th>Conclusion</th></tr>");
            for r in records {
                let id = r["artifact_id"].as_str().unwrap_or("");
                body+=&format!("<tr><td class=\"hash\"><a href=\"/reports/{}\">{}</a></td><td>{}</td><td>{}</td></tr>",escape(id),escape(id),escape(r["schema"].as_str().unwrap_or("")),escape(r["conclusion"].as_str().unwrap_or("Unqualified diagnostic")));
            }
            body += "</table></div>";
            shell("Reports", &body).into_response()
        }
        Err(e) => err(e),
    }
}
async fn report(State(s): State<Service>, Path(id): Path<String>) -> axum::response::Response {
    match s.report_artifact(&id) {
        Ok(r)=>shell("Report evidence",&format!("<div class=\"banner\">UNQUALIFIED RESEARCH / OPERATING DIAGNOSTIC</div><pre>{}</pre>",escape(&serde_json::to_string_pretty(&r).unwrap_or_default()))).into_response(),
        Err(e)=>err(e)
    }
}
async fn api(State(s): State<Service>) -> axum::response::Response {
    match s.registry.dashboard().await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(e),
    }
}
async fn secure(
    headers: HeaderMap,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let host = headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if !allowed_host(host) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(request).await;
    for(k,v)in[("content-security-policy","default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"),("x-content-type-options","nosniff"),("cache-control","no-store"),("referrer-policy","no-referrer")]{response.headers_mut().insert(k,HeaderValue::from_static(v));}
    response
}
fn allowed_host(raw: &str) -> bool {
    let Ok(authority) = raw.parse::<axum::http::uri::Authority>() else {
        return false;
    };
    if !["localhost", "127.0.0.1", "[::1]"].contains(&authority.host()) {
        return false;
    }
    match authority.port() {
        Some(_) => true,
        None => authority.as_str() == authority.host(),
    }
}
pub fn router(service: Service) -> Router {
    Router::new()
        .route("/", get(center))
        .route("/datasets", get(datasets))
        .route("/acquisitions", get(acquisitions))
        .route("/acquisitions/{id}", get(acquisition))
        .route("/portfolios", get(portfolios))
        .route("/portfolios/{id}", get(portfolio))
        .route("/research", get(research))
        .route("/results/{id}", get(result))
        .route("/api/status", get(api))
        .route("/knowledge", get(knowledge))
        .route("/reports", get(reports))
        .route("/reports/{id}", get(report))
        .route(
            "/health",
            get(|| async { Json(json!({"ok":true,"live_enabled":false})) }),
        )
        .layer(axum::middleware::from_fn(secure))
        .with_state(service)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hostile_text_is_escaped() {
        assert_eq!(escape("<script>\"&"), "&lt;script&gt;&quot;&amp;");
    }
    #[test]
    fn portfolio_identity_is_a_single_safe_path_segment_and_money_is_exact() {
        assert_eq!(segment("a/b\"?c"), "a%2Fb%22%3Fc");
        assert_eq!(money(&json!("1000001")), "1.000001");
        assert_eq!(money(&json!("<script>")), "unavailable");
    }
    #[test]
    fn host_policy_requires_exact_loopback_authority_and_valid_port() {
        for host in [
            "localhost",
            "localhost:8787",
            "127.0.0.1:1234",
            "[::1]:8787",
            "[::1]",
        ] {
            assert!(allowed_host(host), "{host}");
        }
        for host in [
            "localhost:evil",
            "localhost:",
            "localhost:65536",
            "localhost.attacker.test",
            "[::1]evil",
            "user@localhost",
            "attacker.invalid",
        ] {
            assert!(!allowed_host(host), "{host}");
        }
    }
}
