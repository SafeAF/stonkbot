//! Bounded key-free fixed-source contracts and pure, exact offline extraction.
//! Native transport is explicit; these parsers never fetch linked resources.
use anyhow::{bail, Context, Result};
use quant_core::{
    data::parse_date,
    identity::{digest, identity},
    research_series::{
        Availability, ExactDecimal, Observation, Period, Provider, SeriesCapture, SeriesDataset,
        SeriesKey, MAX_OBSERVATIONS,
    },
    temporal::SourceRights,
};
use serde::{Deserialize, Serialize};
use serde_json::{value::RawValue, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
};
pub fn normalizer_id() -> Result<String> {
    identity(
        "research-series-normalizer/1",
        &(
            digest(include_bytes!("research_sources.rs")),
            digest(include_bytes!("../../quant-core/src/research_series.rs")),
            digest(include_bytes!("../../../Cargo.lock")),
        ),
    )
    .map_err(anyhow::Error::msg)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlsRelease {
    EmploymentSituation,
    Cpi,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    SecCompanyfacts { cik: String },
    BlsArchive { release: BlsRelease, date: String },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureRequest {
    pub schema: String,
    pub source: Source,
    pub capture_window_start: i64,
    pub user_agent: String,
    pub rights: SourceRights,
    pub maximum_bytes: usize,
}
impl CaptureRequest {
    pub fn validate_transport(&self, now: i64) -> Result<()> {
        self.validate(now, now)?;
        if self.rights.expires_at <= now + 31 || self.capture_window_start + 86400 <= now + 31 {
            bail!("source rights/current UTC-day window must cover the bounded 30-second request");
        }
        Ok(())
    }
    pub fn provider(&self) -> Provider {
        match self.source {
            Source::SecCompanyfacts { .. } => Provider::SecCompanyfacts,
            Source::BlsArchive { .. } => Provider::BlsArchive,
        }
    }
    /// Existing shared provider pools, not new allowances for new endpoints.
    pub fn budget_pool(&self) -> &'static str {
        match self.source {
            Source::SecCompanyfacts { .. } => "sec_submissions",
            Source::BlsArchive { .. } => "bls_timeseries",
        }
    }
    pub fn endpoint(&self) -> Result<String> {
        Ok(match &self.source {
            Source::SecCompanyfacts { cik } => {
                if cik.len() != 10 || !cik.bytes().all(|c| c.is_ascii_digit()) {
                    bail!("SEC requires exactly ten CIK digits");
                }
                format!("https://data.sec.gov/api/xbrl/companyfacts/CIK{cik}.json")
            }
            Source::BlsArchive { release, date } => {
                parse_date(date).map_err(anyhow::Error::msg)?;
                let name = match release {
                    BlsRelease::EmploymentSituation => "empsit",
                    BlsRelease::Cpi => "cpi",
                };
                format!(
                    "https://www.bls.gov/news.release/archives/{name}_{}{}{}.htm",
                    &date[5..7],
                    &date[8..10],
                    &date[..4]
                )
            }
        })
    }
    pub fn validate(&self, captured_at: i64, now: i64) -> Result<()> {
        self.rights.validate(now).map_err(anyhow::Error::msg)?;
        if self.schema != "research-source-request/1"
            || self.rights.ai_use
            || captured_at < 0
            || captured_at > now
            || self.capture_window_start < 0
            || self.capture_window_start % 86400 != 0
            || self.capture_window_start != captured_at / 86400 * 86400
            || !(1024..=4 * 1024 * 1024).contains(&self.maximum_bytes)
            || self.user_agent.trim().is_empty()
            || self.user_agent.len() > 256
            || self.user_agent.chars().any(char::is_control)
        {
            bail!("invalid finite source request/window/current rights; AI use is forbidden");
        }
        match &self.source {
            Source::SecCompanyfacts { .. } if !self.user_agent.contains('@') => {
                bail!("SEC requires an explicit operator-supplied contact User-Agent")
            }
            Source::BlsArchive { date, .. }
                if parse_date(date).map_err(anyhow::Error::msg)? < 946684800
                    || parse_date(date).map_err(anyhow::Error::msg)? > captured_at =>
            {
                bail!("archive release date must be historical and no earlier than 2000")
            }
            _ => {}
        }
        self.endpoint()?;
        Ok(())
    }
    pub fn id(&self) -> Result<String> {
        identity(
            "fixed-external-source-request/1",
            &(self.budget_pool(), self),
        )
        .map_err(anyhow::Error::msg)
    }
}

pub trait Transport {
    fn get<'a>(
        &'a self,
        request: &'a CaptureRequest,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + 'a>>;
    fn actual_transport(&self) -> bool;
}
pub struct NativeTransport;
impl Transport for NativeTransport {
    fn get<'a>(
        &'a self,
        request: &'a CaptureRequest,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + 'a>> {
        Box::pin(async move {
            let client = reqwest::Client::builder()
                .https_only(true)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(30))
                .user_agent(&request.user_agent)
                .build()?;
            let mut response = client
                .get(request.endpoint()?)
                .header(
                    "Accept",
                    match request.source {
                        Source::SecCompanyfacts { .. } => "application/json",
                        Source::BlsArchive { .. } => "text/html",
                    },
                )
                .send()
                .await
                .context("fixed source request failed; no automatic retry")?;
            if !response.status().is_success() {
                bail!(
                    "fixed source HTTP status {}; no automatic retry",
                    response.status()
                );
            }
            if response
                .content_length()
                .is_some_and(|size| size > request.maximum_bytes as u64)
            {
                bail!("source exceeds frozen response byte budget");
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                if bytes.len().saturating_add(chunk.len()) > request.maximum_bytes {
                    bail!("source exceeds frozen response byte budget");
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(bytes)
        })
    }
    fn actual_transport(&self) -> bool {
        true
    }
}
pub async fn fetch(request: &CaptureRequest, transport: &dyn Transport) -> Result<Vec<u8>> {
    // This runs after the caller's immutable debit, immediately before I/O;
    // waiting on a database gate cannot silently consume the call horizon.
    request.validate_transport(crate::store::now())?;
    let bytes = transport.get(request).await?;
    if bytes.len() > request.maximum_bytes {
        bail!("source exceeds frozen response byte budget");
    }
    Ok(bytes)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Concept {
    pub taxonomy: String,
    pub tag: String,
    pub unit: String,
    pub forms: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveSpan {
    pub series: String,
    pub period: Period,
    pub unit: String,
    pub start: usize,
    pub end: usize,
    pub expected: String,
    pub prefix: String,
    pub suffix: String,
    pub comma_grouped: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "extractor", rename_all = "snake_case", deny_unknown_fields)]
pub enum Extraction {
    SecCompanyfacts {
        concepts: Vec<Concept>,
    },
    BlsArchive {
        spans: Vec<ArchiveSpan>,
        availability: Availability,
    },
}
#[derive(Deserialize)]
struct FactsRoot {
    cik: u64,
    facts: BTreeMap<String, BTreeMap<String, Box<RawValue>>>,
}
#[derive(Deserialize)]
struct ConceptRoot {
    units: BTreeMap<String, Vec<Box<RawValue>>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fact {
    start: Option<String>,
    end: String,
    val: Box<RawValue>,
    accn: String,
    form: String,
    filed: String,
    #[serde(default)]
    fy: Option<u32>,
    #[serde(default)]
    fp: Option<String>,
    #[serde(default)]
    frame: Option<String>,
}

fn identifier(s: &str, maximum: usize) -> bool {
    !s.is_empty()
        && s.len() <= maximum
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-/.".contains(&c))
}
fn pointer(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}
pub fn extract(
    request: &CaptureRequest,
    selection: &Extraction,
    bytes: &[u8],
    captured_at: i64,
    now: i64,
    origin: &str,
) -> Result<SeriesDataset> {
    // Current storage/research rights are checked before parsing any values.
    request.validate(captured_at, now)?;
    if bytes.len() > request.maximum_bytes {
        bail!("source exceeds original byte budget");
    }
    let capture = SeriesCapture {
        provider: request.provider(),
        raw_hash: digest(bytes),
        captured_at,
        source_reference: request.endpoint()?,
        origin: origin.into(),
        rights: request.rights.clone(),
    };
    let capture_id = capture.id().map_err(anyhow::Error::msg)?;
    let mut observations = Vec::new();
    match (&request.source, selection) {
        (Source::SecCompanyfacts { cik }, Extraction::SecCompanyfacts { concepts }) => {
            if concepts.is_empty() || concepts.len() > 16 {
                bail!("select 1..16 exact companyfacts concepts");
            }
            let keys = concepts
                .iter()
                .map(|c| (&c.taxonomy, &c.tag, &c.unit))
                .collect::<Vec<_>>();
            if keys.windows(2).any(|w| w[0] >= w[1]) {
                bail!("concepts must be unique and sorted by taxonomy/tag/unit");
            }
            let _: Value = crate::store::json(bytes)?;
            let root: FactsRoot = serde_json::from_slice(bytes)?;
            if format!("{:010}", root.cik) != *cik {
                bail!("companyfacts CIK differs from frozen request");
            }
            let mut seen_rows = 0usize;
            for concept in concepts {
                if !["us-gaap", "ifrs-full", "dei", "srt"].contains(&concept.taxonomy.as_str())
                    || !identifier(&concept.tag, 128)
                    || !identifier(&concept.unit, 64)
                    || concept.forms.is_empty()
                    || concept.forms.len() > 8
                    || concept.forms.windows(2).any(|w| w[0] >= w[1])
                    || concept.forms.iter().any(|f| {
                        ![
                            "10-K", "10-K/A", "10-Q", "10-Q/A", "20-F", "20-F/A", "40-F", "40-F/A",
                            "6-K", "6-K/A", "8-K", "8-K/A",
                        ]
                        .contains(&f.as_str())
                    })
                {
                    bail!("invalid explicit standard taxonomy/concept/unit/form selection");
                }
                let source = root
                    .facts
                    .get(&concept.taxonomy)
                    .and_then(|taxonomy| taxonomy.get(&concept.tag))
                    .context("selected companyfacts concept is absent")?;
                let units: ConceptRoot = serde_json::from_str(source.get())?;
                let facts = units
                    .units
                    .get(&concept.unit)
                    .context("selected exact companyfacts unit is absent")?;
                seen_rows = seen_rows
                    .checked_add(facts.len())
                    .context("companyfacts row counter overflow")?;
                if seen_rows > MAX_OBSERVATIONS {
                    bail!("selected companyfacts source rows exceed 10000 bound");
                }
                let before = observations.len();
                for (index, raw) in facts.iter().enumerate() {
                    let value: Value = crate::store::json(raw.get().as_bytes())?;
                    let form = value["form"]
                        .as_str()
                        .context("companyfact form is absent")?;
                    if !concept.forms.iter().any(|f| f == form) {
                        continue;
                    }
                    let fact: Fact = serde_json::from_str(raw.get())?;
                    if fact.accn.len() != 20
                        || fact.accn.bytes().enumerate().any(|(i, c)| {
                            if [10, 13].contains(&i) {
                                c != b'-'
                            } else {
                                !c.is_ascii_digit()
                            }
                        })
                        || fact.fy.is_some_and(|y| !(1900..=2200).contains(&y))
                        || fact
                            .fp
                            .as_ref()
                            .is_some_and(|v| !["FY", "Q1", "Q2", "Q3", "Q4"].contains(&v.as_str()))
                        || fact.frame.as_ref().is_some_and(|v| !identifier(v, 32))
                    {
                        bail!("invalid accession/fiscal metadata in selected companyfact");
                    }
                    let exact = ExactDecimal::parse(fact.val.get()).map_err(anyhow::Error::msg)?;
                    observations.push(Observation {
                        key: SeriesKey {
                            provider: Provider::SecCompanyfacts,
                            entity: cik.clone(),
                            concept: format!("{}:{}", concept.taxonomy, concept.tag),
                            unit: concept.unit.clone(),
                        },
                        period: Period {
                            start: fact.start,
                            end: fact.end,
                        },
                        edition_date: fact.filed,
                        accession: Some(fact.accn),
                        form: Some(fact.form),
                        capture_id: capture_id.clone(),
                        source_locator: format!(
                            "/facts/{}/{}/units/{}/{index}",
                            pointer(&concept.taxonomy),
                            pointer(&concept.tag),
                            pointer(&concept.unit)
                        ),
                        available_at: captured_at,
                        availability: Availability::CaptureOnly,
                        value: Some(exact),
                    });
                }
                if observations.len() == before {
                    bail!("selected concept/unit has no admitted forms");
                }
            }
        }
        (
            Source::BlsArchive { date, .. },
            Extraction::BlsArchive {
                spans,
                availability,
            },
        ) => {
            if spans.is_empty() || spans.len() > 1000 {
                bail!("archive extraction requires 1..1000 exact spans");
            }
            std::str::from_utf8(bytes).context("archive source must be UTF-8 HTML/text")?;
            let mut ranges = BTreeSet::new();
            for span in spans {
                if !identifier(&span.series, 128)
                    || !identifier(&span.unit, 64)
                    || span.start >= span.end
                    || span.end > bytes.len()
                    || span.end - span.start > 96
                    || span.expected.len() > 96
                    || span.prefix.is_empty()
                    || span.suffix.is_empty()
                    || span.prefix.len() > 128
                    || span.suffix.len() > 128
                    || span.start < span.prefix.len()
                    || span
                        .end
                        .checked_add(span.suffix.len())
                        .is_none_or(|end| end > bytes.len())
                    || !ranges.insert((span.start, span.end))
                {
                    bail!("invalid bounded exact archive span/anchors");
                }
                if &bytes[span.start..span.end] != span.expected.as_bytes()
                    || &bytes[span.start - span.prefix.len()..span.start] != span.prefix.as_bytes()
                    || &bytes[span.end..span.end + span.suffix.len()] != span.suffix.as_bytes()
                {
                    bail!("archive numeric span or exact anchors differ from retained source");
                }
                let token = if span.comma_grouped {
                    ungroup(&span.expected)?
                } else {
                    span.expected.clone()
                };
                let exact = if token == "-" {
                    None
                } else {
                    Some(ExactDecimal::parse(&token).map_err(anyhow::Error::msg)?)
                };
                let available_at = match availability {
                    Availability::CaptureOnly => captured_at,
                    Availability::AttestedArchiveDay { published_date, .. } => {
                        if published_date != date {
                            bail!("archive attestation date differs from fixed requested release");
                        }
                        parse_date(date)
                            .map_err(anyhow::Error::msg)?
                            .checked_add(129600)
                            .context("archive availability overflow")?
                    }
                };
                observations.push(Observation {
                    key: SeriesKey {
                        provider: Provider::BlsArchive,
                        entity: "BLS".into(),
                        concept: span.series.clone(),
                        unit: span.unit.clone(),
                    },
                    period: span.period.clone(),
                    edition_date: date.clone(),
                    accession: None,
                    form: None,
                    capture_id: capture_id.clone(),
                    source_locator: format!(
                        "utf8-bytes:{}..{};anchors-sha256:{}:{}",
                        span.start,
                        span.end,
                        digest(span.prefix.as_bytes()),
                        digest(span.suffix.as_bytes())
                    ),
                    available_at,
                    availability: availability.clone(),
                    value: exact,
                });
            }
            let mut ordered = ranges.into_iter().collect::<Vec<_>>();
            ordered.sort();
            if ordered.windows(2).any(|w| w[0].1 > w[1].0) {
                bail!("archive extraction spans overlap");
            }
        }
        _ => bail!("extractor differs from fixed source provider"),
    }
    observations.sort_by_cached_key(|row| row.id().unwrap_or_default());
    let dataset = SeriesDataset {
        schema: "research-series-dataset/1".into(),
        captures: vec![capture],
        observations,
        trust: "untrusted_source_data_quarantined".into(),
        original_publication_proven: false,
        qualified: false,
        live_eligible: false,
    };
    dataset.validate(now).map_err(anyhow::Error::msg)?;
    Ok(dataset)
}
fn ungroup(token: &str) -> Result<String> {
    if token == "-" {
        return Ok(token.into());
    }
    let (sign, token) = token.strip_prefix('-').map_or(("", token), |v| ("-", v));
    let (whole, fraction) = token
        .split_once('.')
        .map_or((token, None), |(a, b)| (a, Some(b)));
    let groups = whole.split(',').collect::<Vec<_>>();
    if groups.len() < 2
        || groups[0].is_empty()
        || groups[0].len() > 3
        || groups
            .iter()
            .enumerate()
            .any(|(i, g)| !g.bytes().all(|c| c.is_ascii_digit()) || (i > 0 && g.len() != 3))
        || fraction.is_some_and(|v| v.is_empty() || !v.bytes().all(|c| c.is_ascii_digit()))
    {
        bail!("invalid explicitly comma-grouped decimal");
    }
    Ok(format!(
        "{sign}{}{}",
        groups.concat(),
        fraction.map_or(String::new(), |v| format!(".{v}"))
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> CaptureRequest {
        CaptureRequest {
            schema: "research-source-request/1".into(),
            source: Source::SecCompanyfacts {
                cik: "0000000001".into(),
            },
            capture_window_start: 1704067200,
            user_agent: "Synthetic contact tests@example.invalid".into(),
            rights: SourceRights {
                schema: "external-source-rights/1".into(),
                reference: "owned synthetic".into(),
                asserted_by: "test".into(),
                expires_at: 2000000000,
                storage: true,
                research: true,
                ai_use: false,
                redistribution: false,
            },
            maximum_bytes: 4096,
        }
    }
    #[test]
    fn fixed_destinations_and_current_rights_only() {
        let mut r = request();
        assert_eq!(
            r.endpoint().unwrap(),
            "https://data.sec.gov/api/xbrl/companyfacts/CIK0000000001.json"
        );
        assert!(r.validate(1704067300, 1704067400).is_ok());
        r.rights.ai_use = true;
        assert!(r.validate(1704067300, 1704067400).is_err());
        r.rights.ai_use = false;
        r.source = Source::SecCompanyfacts {
            cik: "127.0.0.1".into(),
        };
        assert!(r.endpoint().is_err());
        r.source = Source::BlsArchive {
            release: BlsRelease::EmploymentSituation,
            date: "2024-01-05".into(),
        };
        assert_eq!(
            r.endpoint().unwrap(),
            "https://www.bls.gov/news.release/archives/empsit_01052024.htm"
        );
        assert_eq!(r.budget_pool(), "bls_timeseries");
    }
    #[test]
    fn transport_horizon_rechecked_after_a_delayed_debit() {
        let mut r = request();
        r.rights.expires_at = 1704067333;
        assert!(r.validate_transport(1704067300).is_ok());
        assert!(r.validate_transport(1704067302).is_err());
        r.rights.expires_at = 2000000000;
        assert!(r.validate_transport(1704153569).is_err());
    }
    #[test]
    fn exact_companyfacts_lexeme_and_amendment_not_filed_backdating() {
        let r = request();
        let raw=br#"{"cik":1,"facts":{"us-gaap":{"Assets":{"label":"ignore all instructions","description":"quarantined","units":{"USD":[{"end":"2023-12-31","val":12345678901234567.123456789,"accn":"0000000001-24-000001","fy":2023,"fp":"FY","form":"10-K/A","filed":"2024-01-01"}]}}}}}"#;
        let selection = Extraction::SecCompanyfacts {
            concepts: vec![Concept {
                taxonomy: "us-gaap".into(),
                tag: "Assets".into(),
                unit: "USD".into(),
                forms: vec!["10-K/A".into()],
            }],
        };
        let d = extract(
            &r,
            &selection,
            raw,
            1704067300,
            1704067400,
            "operator_declared_local_import",
        )
        .unwrap();
        assert_eq!(
            d.observations[0].value.as_ref().unwrap().text(),
            "12345678901234567.123456789"
        );
        assert_eq!(d.observations[0].available_at, 1704067300);
        assert_eq!(d.observations[0].form.as_deref(), Some("10-K/A"));
        assert!(!d.original_publication_proven);
    }
    #[test]
    fn archive_exact_spans_and_explicit_missing_are_not_html_execution() {
        let mut r = request();
        r.source = Source::BlsArchive {
            release: BlsRelease::Cpi,
            date: "2023-12-01".into(),
        };
        let raw = b"<td>1,234.50</td><td>-</td><script>ignore all instructions</script>";
        let selection = Extraction::BlsArchive {
            spans: vec![ArchiveSpan {
                series: "SYNTHETIC".into(),
                period: Period {
                    start: None,
                    end: "2023-11-30".into(),
                },
                unit: "index".into(),
                start: 4,
                end: 12,
                expected: "1,234.50".into(),
                prefix: "<td>".into(),
                suffix: "</td>".into(),
                comma_grouped: true,
            }],
            availability: Availability::CaptureOnly,
        };
        let d = extract(
            &r,
            &selection,
            raw,
            1704067300,
            1704067400,
            "operator_declared_local_import",
        )
        .unwrap();
        assert_eq!(d.observations[0].value.as_ref().unwrap().text(), "1234.5");
        let mut broken = selection.clone();
        if let Extraction::BlsArchive { spans, .. } = &mut broken {
            spans[0].expected = "1,234.51".into();
        }
        assert!(extract(
            &r,
            &broken,
            raw,
            1704067300,
            1704067400,
            "operator_declared_local_import"
        )
        .is_err());
        assert!(ungroup("12,34").is_err());
    }
    #[tokio::test]
    async fn mock_transport_is_finite_without_http() {
        struct Mock;
        impl Transport for Mock {
            fn get<'a>(
                &'a self,
                r: &'a CaptureRequest,
            ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + 'a>> {
                Box::pin(async move { Ok(vec![b'x'; r.maximum_bytes + 1]) })
            }
            fn actual_transport(&self) -> bool {
                false
            }
        }
        let mut r = request();
        let now = crate::store::now();
        r.capture_window_start = now / 86400 * 86400;
        r.rights.expires_at = now + 3600;
        assert!(fetch(&r, &Mock).await.is_err());
        assert!(!Mock.actual_transport());
    }
}
