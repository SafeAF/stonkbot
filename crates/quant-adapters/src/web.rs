use crate::service::Service;
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{Html, IntoResponse},
    routing::get,
    Json, Router,
};
use serde_json::json;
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
</style><header><strong>KERRCO / QUANT</strong><span class="pill">LOCAL RESEARCH · LIVE ROUTING DISABLED</span></header><nav><a href="/">Command center</a><a href="/datasets">Data catalog</a><a href="/research">Research laboratory</a><a href="/knowledge">Knowledge base</a><a href="/reports">Reports</a><a href="/api/status">Status JSON</a></nav><main><h1>{}</h1>{}<footer>Historical simulations are hypothetical. Fixture runs are synthetic. Statistical qualification and live capital authorization are separate gates.</footer></main></html>"#,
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
            b+="<div class=\"card\"><div class=\"muted\">Authorized live capital</div><div class=\"number\">$0</div></div></div><div class=\"banner\">Research outputs are exploratory. Sealed validation, real provider quality, live execution and independent operating-system isolation are not qualified.</div>";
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
    let allowed = host == "localhost"
        || host == "127.0.0.1"
        || host.starts_with("localhost:")
        || host.starts_with("127.0.0.1:")
        || host.starts_with("[::1]");
    if !allowed {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(request).await;
    for(k,v)in[("content-security-policy","default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"),("x-content-type-options","nosniff"),("cache-control","no-store"),("referrer-policy","no-referrer")]{response.headers_mut().insert(k,HeaderValue::from_static(v));}
    response
}
pub fn router(service: Service) -> Router {
    Router::new()
        .route("/", get(center))
        .route("/datasets", get(datasets))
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
}
