//! Fixed, key-free SEC/BLS endpoints. No arbitrary URL, redirect, credential,
//! recursive link traversal, executable source content, or implied vintage history.
use anyhow::{bail, Context, Result};
use quant_core::{
    identity::digest,
    temporal::{SourceRights, TemporalDataset, TemporalRecord},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceRequest {
    SecSubmissions {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_window_start: Option<i64>,
        cik: String,
        user_agent: String,
        rights: SourceRights,
        maximum_bytes: usize,
    },
    BlsTimeseries {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture_window_start: Option<i64>,
        series: Vec<String>,
        start_year: u32,
        end_year: u32,
        units: String,
        user_agent: String,
        rights: SourceRights,
        maximum_bytes: usize,
    },
}
impl SourceRequest {
    pub fn provider(&self) -> &'static str {
        match self {
            Self::SecSubmissions { .. } => "sec_submissions",
            Self::BlsTimeseries { .. } => "bls_timeseries",
        }
    }
    fn rights(&self) -> &SourceRights {
        match self {
            Self::SecSubmissions { rights, .. } | Self::BlsTimeseries { rights, .. } => rights,
        }
    }
    pub(crate) fn limit(&self) -> usize {
        match self {
            Self::SecSubmissions { maximum_bytes, .. }
            | Self::BlsTimeseries { maximum_bytes, .. } => *maximum_bytes,
        }
    }
    fn agent(&self) -> &str {
        match self {
            Self::SecSubmissions { user_agent, .. } | Self::BlsTimeseries { user_agent, .. } => {
                user_agent
            }
        }
    }
    pub fn validate(&self, now: i64) -> Result<()> {
        let window = match self {
            Self::SecSubmissions {
                capture_window_start,
                ..
            }
            | Self::BlsTimeseries {
                capture_window_start,
                ..
            } => capture_window_start,
        };
        if window.is_some_and(|start| {
            start < 0 || start % 86400 != 0 || start != now.div_euclid(86400) * 86400
        }) {
            bail!("explicit source capture window must be the current UTC day; no automatic rolling request");
        }
        self.rights().validate(now).map_err(anyhow::Error::msg)?;
        if !(1024..=4 * 1024 * 1024).contains(&self.limit())
            || self.agent().len() > 256
            || self.agent().trim().is_empty()
            || self.agent().chars().any(|c| c.is_control())
        {
            bail!("bounded byte limit and nonempty declared User-Agent required");
        }
        match self {
            Self::SecSubmissions { cik, .. } => {
                if cik.len() != 10
                    || !cik.bytes().all(|b| b.is_ascii_digit())
                    || !self.agent().contains('@')
                {
                    bail!("SEC requires exactly ten CIK digits and an operator-supplied contact User-Agent");
                }
            }
            Self::BlsTimeseries {
                series,
                start_year,
                end_year,
                units,
                ..
            } => {
                if series.is_empty()
                    || series.len() > 10
                    || series.windows(2).any(|w| w[0] >= w[1])
                    || series.iter().any(|s| {
                        s.is_empty()
                            || s.len() > 64
                            || !s.bytes().all(|b| {
                                b.is_ascii_uppercase() || b.is_ascii_digit() || b"_-#".contains(&b)
                            })
                    })
                    || *start_year < 1900
                    || *end_year > 2100
                    || end_year < start_year
                    || end_year - start_year >= 3
                    || units.trim().is_empty()
                    || units.len() > 128
                {
                    bail!("invalid finite BLS series/year range or explicit units");
                }
            }
        }
        Ok(())
    }
    /// An old capture keeps its original UTC request window. Rights must still
    /// permit storage/research today; recovery never renews that declaration.
    pub fn validate_retained(&self, captured_at: i64, now: i64) -> Result<()> {
        if captured_at < 0 || captured_at > now {
            bail!("source capture must be a nonfuture Unix timestamp");
        }
        self.validate(captured_at)?;
        self.rights().validate(now).map_err(anyhow::Error::msg)?;
        Ok(())
    }
}
pub fn normalizer_id() -> Result<String> {
    quant_core::identity::identity(
        "fixed-source-normalizer/1",
        &(
            digest(include_bytes!("external_sources.rs")),
            digest(include_bytes!("../../quant-core/src/temporal.rs")),
            digest(include_bytes!("../../../Cargo.lock")),
        ),
    )
    .map_err(anyhow::Error::msg)
}
pub async fn fetch(request: &SourceRequest) -> Result<Vec<u8>> {
    request.validate(crate::store::now())?;
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .user_agent(request.agent())
        .build()?;
    let builder=match request{SourceRequest::SecSubmissions{cik,..}=>client.get(format!("https://data.sec.gov/submissions/CIK{cik}.json")),SourceRequest::BlsTimeseries{series,start_year,end_year,..}=>client.post("https://api.bls.gov/publicAPI/v1/timeseries/data/").json(&json!({"seriesid":series,"startyear":start_year.to_string(),"endyear":end_year.to_string()}))};
    let mut response = builder
        .header("Accept", "application/json")
        .send()
        .await
        .context("fixed public data request failed")?;
    if !response.status().is_success() {
        bail!(
            "fixed public data HTTP status {}; no automatic retry",
            response.status()
        );
    }
    if response
        .content_length()
        .is_some_and(|n| n > request.limit() as u64)
    {
        bail!("source response exceeds frozen byte budget");
    }
    let mut bytes = vec![];
    while let Some(chunk) = response.chunk().await? {
        if bytes.len().saturating_add(chunk.len()) > request.limit() {
            bail!("source response exceeded frozen byte budget");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
/// Current endpoints yield current/corrected captures. Availability is the local
/// capture time for every row; observation/filing dates never become availability.
pub fn normalize(
    request: &SourceRequest,
    bytes: &[u8],
    captured_at: i64,
) -> Result<TemporalDataset> {
    request.validate(captured_at)?;
    if bytes.len() > request.limit() {
        bail!("source bytes exceed frozen budget");
    }
    let value: Value = crate::store::json(bytes)?;
    let hash = digest(bytes);
    let mut records = vec![];
    match request {
        SourceRequest::SecSubmissions { cik, .. } => {
            let actual = value["cik"]
                .as_u64()
                .context("SEC response lacks numeric CIK")?;
            if format!("{actual:010}") != *cik {
                bail!("SEC response CIK differs from request");
            }
            let recent = &value["filings"]["recent"];
            let accessions = recent["accessionNumber"]
                .as_array()
                .context("SEC recent accessions absent")?;
            let dates = recent["filingDate"]
                .as_array()
                .context("SEC recent dates absent")?;
            let forms = recent["form"]
                .as_array()
                .context("SEC recent forms absent")?;
            if accessions.len() != dates.len()
                || dates.len() != forms.len()
                || accessions.len() > 10000
            {
                bail!("SEC recent column alignment or row budget invalid");
            }
            for i in 0..accessions.len() {
                let accession = accessions[i].as_str().context("invalid SEC accession")?;
                let date = dates[i].as_str().context("invalid SEC filing date")?;
                let form = forms[i].as_str().context("invalid SEC form")?;
                records.push(TemporalRecord{record_id:format!("{cik}:{accession}"),series:format!("SEC:{cik}:{form}"),period:accession.into(),kind:"filing".into(),released_at:captured_at,available_at:captured_at,captured_at,knowledge_basis:"capture_only".into(),vintage_reference:format!("current submissions capture {hash}; reported filing date {date} does not establish point-in-time access"),revision_of:None,numeric_value:None,units:"filing_metadata".into(),source_hash:hash.clone(),quarantined_text:Some(serde_json::to_string(&json!({"accession":accession,"filing_date":date,"form":form}))?)});
            }
        }
        SourceRequest::BlsTimeseries {
            series,
            start_year,
            end_year,
            units,
            ..
        } => {
            if value["status"] != "REQUEST_SUCCEEDED" {
                bail!("BLS did not report successful request");
            }
            // The API can report successful status alongside invalid-series messages.
            if value["message"].as_array().is_some_and(|m| !m.is_empty()) {
                bail!("BLS returned messages; explicit operator inspection required");
            }
            let rows = value["Results"]["series"]
                .as_array()
                .or_else(|| {
                    value["Results"]
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|v| v["series"].as_array())
                })
                .context("BLS series absent")?;
            let mut actual = vec![];
            for row in rows {
                let id = row["seriesID"].as_str().context("BLS series ID absent")?;
                if !series.iter().any(|s| s == id) {
                    bail!("unrequested BLS series");
                }
                actual.push(id.to_string());
                for point in row["data"].as_array().context("BLS observations absent")? {
                    let year = point["year"].as_str().context("BLS year absent")?;
                    let parsed = year.parse::<u32>()?;
                    if parsed < *start_year || parsed > *end_year {
                        bail!("BLS returned year outside request");
                    }
                    let period = point["period"].as_str().context("BLS period absent")?;
                    let raw_value = point["value"].as_str().context("BLS value absent")?;
                    // BLS explicitly uses a dash for unavailable observations.
                    // Keep the row and its source footnote; never invent zero
                    // or silently discard a missing period.
                    let number = if raw_value == "-" {
                        None
                    } else {
                        Some(raw_value.parse::<f64>()?)
                    };
                    if number.is_some_and(|value| !value.is_finite()) {
                        bail!("nonfinite BLS observation");
                    }
                    let quarantine = if number.is_none() {
                        json!({"footnotes":point["footnotes"],"missing_value_marker":"-","missing_value_reference":"https://www.bls.gov/bls/bls-handling-of-missing-data.htm"})
                    } else {
                        point["footnotes"].clone()
                    };
                    records.push(TemporalRecord{record_id:format!("{id}:{year}:{period}"),series:id.into(),period:format!("{year}:{period}"),kind:"macro".into(),released_at:captured_at,available_at:captured_at,captured_at,knowledge_basis:"capture_only".into(),vintage_reference:format!("current/corrected BLS capture {hash}; historical release time/vintage unavailable"),revision_of:None,numeric_value:number,units:units.clone(),source_hash:hash.clone(),quarantined_text:Some(serde_json::to_string(&quarantine)?)});
                }
            }
            actual.sort();
            if actual != *series {
                bail!("BLS response omitted or duplicated a requested series");
            }
        }
    }
    let dataset=TemporalDataset{schema:"point-in-time-external-dataset/1".into(),source:request.provider().into(),source_contract_reference:match request{SourceRequest::SecSubmissions{..}=>"https://www.sec.gov/search-filings/edgar-application-programming-interfaces",SourceRequest::BlsTimeseries{..}=>"https://www.bls.gov/developers/api_signature.htm"}.into(),rights:request.rights().clone(),raw_source_hashes:vec![hash],records,trust:"untrusted_source_data_quarantined".into(),availability_limitations:"Current endpoint capture only; historical observation/filing dates cannot establish past availability. No source text is interpreted as instructions. SEC recent submissions is not complete filing history; BLS units are an operator declaration and releases may be revised.".into()};
    dataset.validate(captured_at).map_err(anyhow::Error::msg)?;
    Ok(dataset)
}
/// Offline normalization validates capture metadata at the original time and
/// independently checks current rights, without changing any availability time.
pub fn normalize_retained(
    request: &SourceRequest,
    bytes: &[u8],
    captured_at: i64,
    now: i64,
) -> Result<TemporalDataset> {
    request.validate_retained(captured_at, now)?;
    let dataset = normalize(request, bytes, captured_at)?;
    dataset.validate(now).map_err(anyhow::Error::msg)?;
    Ok(dataset)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> SourceRequest {
        SourceRequest::BlsTimeseries {
            capture_window_start: None,
            series: vec!["CPI".into()],
            start_year: 2025,
            end_year: 2025,
            units: "operator-attested index".into(),
            user_agent: "test test@example.invalid".into(),
            rights: SourceRights {
                schema: "external-source-rights/1".into(),
                reference: "synthetic".into(),
                asserted_by: "test".into(),
                expires_at: 1000,
                storage: true,
                research: true,
                ai_use: false,
                redistribution: false,
            },
            maximum_bytes: 4096,
        }
    }
    #[test]
    fn corrected_source_is_capture_only() {
        let request = request();
        let bytes=br#"{"status":"REQUEST_SUCCEEDED","message":[],"Results":{"series":[{"seriesID":"CPI","data":[{"year":"2025","period":"M01","value":"2.5","footnotes":[]}]}]}}"#;
        let d = normalize(&request, bytes, 500).unwrap();
        assert!(d.as_of(500, 100, 600, false).unwrap().is_empty());
        assert_eq!(d.as_of(501, 100, 600, false).unwrap().len(), 1);
        assert_eq!(d.records[0].knowledge_basis, "capture_only");
    }
    #[test]
    fn bls_documented_missing_marker_preserves_the_period_without_imputation() {
        let mut response = json!({"status":"REQUEST_SUCCEEDED","message":[],"Results":{"series":[{"seriesID":"CPI","data":[{"year":"2025","period":"M10","value":"-","footnotes":[{"text":"Synthetic unavailable-observation fixture"}]},{"year":"2025","period":"M11","value":"0","footnotes":[]}]}]}});
        let d = normalize(&request(), &serde_json::to_vec(&response).unwrap(), 500).unwrap();
        assert_eq!(d.records.len(), 2);
        assert_eq!(d.records[0].numeric_value, None);
        assert_eq!(d.records[1].numeric_value, Some(0.));
        let quarantine: Value =
            serde_json::from_str(d.records[0].quarantined_text.as_ref().unwrap()).unwrap();
        assert_eq!(quarantine["missing_value_marker"], "-");
        let values = d.as_of(501, 100, 600, false).unwrap();
        assert_eq!(values.len(), 2);
        assert_eq!(values[0].numeric_value, None);
        assert!(d.as_of(501, 100, 600, true).is_err());
        for invalid in ["NaN", "inf", "not_a_number", ""] {
            response["Results"]["series"][0]["data"][0]["value"] = json!(invalid);
            assert!(normalize(&request(), &serde_json::to_vec(&response).unwrap(), 500).is_err());
        }
    }
    #[test]
    fn source_identity_and_budget_fail_closed() {
        let mut r = request();
        if let SourceRequest::BlsTimeseries { series, .. } = &mut r {
            series[0] = "http://localhost".into();
        }
        assert!(r.validate(500).is_err());
        assert!(normalize(
            &request(),
            br#"{"status":"REQUEST_SUCCEEDED","message":["invalid series"]}"#,
            500
        )
        .is_err());
    }
    #[test]
    fn deliberate_capture_windows_and_bls_agent_do_not_invent_contacts() {
        let mut r = request();
        if let SourceRequest::BlsTimeseries {
            capture_window_start,
            user_agent,
            ..
        } = &mut r
        {
            *capture_window_start = Some(0);
            *user_agent = "Kerrco private research".into();
        }
        assert!(r.validate(500).is_ok());
        assert!(r.validate(86400 + 1).is_err());
        let serialized = serde_json::to_value(request()).unwrap();
        assert!(serialized.get("capture_window_start").is_none());
    }
    #[test]
    fn retained_window_uses_capture_time_but_rights_use_current_time() {
        let mut r = request();
        if let SourceRequest::BlsTimeseries {
            capture_window_start,
            rights,
            ..
        } = &mut r
        {
            *capture_window_start = Some(0);
            rights.expires_at = 200000;
        }
        let bytes=br#"{"status":"REQUEST_SUCCEEDED","message":[],"Results":{"series":[{"seriesID":"CPI","data":[{"year":"2025","period":"M01","value":"2.5","footnotes":[]}]}]}}"#;
        assert!(r.validate(90000).is_err());
        let d = normalize_retained(&r, bytes, 500, 90000).unwrap();
        assert_eq!(d.records[0].captured_at, 500);
        assert_eq!(d.records[0].available_at, 500);
        assert!(d.as_of(500, 100, 90000, false).unwrap().is_empty());
        assert_eq!(d.as_of(501, 100, 90000, false).unwrap().len(), 1);
        assert!(normalize_retained(&r, bytes, 500, 200000).is_err());
        assert!(normalize_retained(&r, bytes, 500, 499).is_err());
        assert!(normalize_retained(&r, bytes, 86401, 90000).is_err());
    }
}
