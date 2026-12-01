# Market data architecture and provider evidence

Status: proposed design; public documentation checked 2026-12-01. Prices/entitlements can change and are not purchase quotes. No keys, market-data API requests, subscriptions or paid downloads were used. Publicly inaccessible details remain unresolved rather than inferred from third-party wrappers.

## Provider evaluation

| Provider | Observed official offer / limitation | Planning disposition |
|---|---|---|
| Alpaca Trading API data | Basic free: real-time equities IEX, 30 websocket symbols, history since 2016, latest-15-minute historical restriction, 200 historical calls/min. Algo Trader Plus shown at $99/month: all US stock exchanges, unlimited symbols, no latest-window restriction, 10,000 historical calls/min. | First equity-data candidate, subject to exact endpoint/action coverage and storage/non-display/AI/cloud rights. IEX is not consolidated market volume; do not interchange feeds. [Subscription table](https://docs.alpaca.markets/us/docs/about-market-data-api). |
| Massive | Official individual cards: Basic $0, EOD, 2-year history, 5 requests/min; Starter $29/month, 15-minute delayed, 5 years; Developer $79, delayed, 10 years; Advanced $199, real-time, 20+ years. Paid cards show unlimited calls. Business card shows $2,499/month with real-time FMV + EOD SIP; FMV is not a consolidated executable quote. | Paid history alternative with custom aggregate bars. Check endpoint/asset history and business/exchange entitlements separately; marketing-wide 2003 tick history does not apply to every tier. [Stocks pricing/cards](https://massive.com/stocks), [REST overview](https://massive.com/docs/rest/stocks/overview). |
| Databento | Historical API exposes request cost estimation; documented historical quotas include 100 concurrent connections, 100 time-series requests/sec and 20 metadata requests/sec. Live limits vary by plan/dataset. Dataset-specific coverage/history/prices apply. | Later event-level/futures candidate, not required MVP. Save exact dataset/schema/window estimate and exchange entitlement before acquisition. Public pricing rendered incompletely in this inspection; no universal dollar quote is asserted. [Historical API](https://databento.com/docs/api-historical?lang=http), [rate limits](https://databento.com/docs/api-historical/basics/rate-limits?lang=python), [pricing](https://databento.com/pricing). |
| Alpha Vantage | Support page shows 25 free requests/day; daily adjusted endpoint is premium, with documented 20+ year daily histories depending on product. Premium price selector was not readable. | Low-volume alternative; quota is restrictive for backfills. Written commercial classification/rights required where applicable. [Support](https://www.alphavantage.co/support/), [API](https://www.alphavantage.co/documentation/), [premium](https://www.alphavantage.co/premium/). |
| FRED/ALFRED | Observation API supports vintage/realtime-date parameters; a vintage date is not an intraday release timestamp. | Macro candidate is **blocked for the intended AI-related workflow pending rights clarification**; do not assume free public data means permitted ingestion/use. [Observations](https://fred.stlouisfed.org/docs/api/fred/series_observations.html), [terms](https://fred.stlouisfed.org/legal/). |
| Schwab | Indexed official product overview lists self-directed individual account, account/order/transaction and market-data capabilities; direct page retrieval yielded no readable detailed contract. | Execution feasibility only later; do not depend on it for historical datasets or assume archive rights. [Portal](https://developer.schwab.com/products/trader-api--individual). |

Massive's inspected data terms grant personal non-business use, restrict sharing/organizational use and distinguish subscriber classification. They require deletion of no-longer-licensed information within 30 days; inactive automatic backup retention is bounded to 90 days under the stated conditions. A one-month download is not a perpetual research archive. A “Kerrco” business use cannot simply use an individual plan. [Market-data terms](https://massive.com/legal/market-data-terms-of-service). Databento passes through dataset publisher licensing restrictions; check its catalog/license agreement for retention and redistribution, not a blanket vendor promise. [Pricing/license FAQ](https://databento.com/pricing). Alpha Vantage's default terms distinguish private individual research from business/organizational use. [Terms](https://www.alphavantage.co/terms_of_service/).

FRED's inspected API prohibitions include use connected with development/training of software or machine-learning/AI systems, alongside third-party series rights. The breadth of this text materially affects this project; obtain documented clarification/permission or qualify direct original-source alternatives. Merely withholding raw values from the LLM does not establish permission for the platform's broader use. Exclusion covers cached extracts, derived features, examples, tests and copied prior artifacts, not only fresh API requests. [FRED legal terms](https://fred.stlouisfed.org/legal/).

Alpaca archival/redistribution rights were not established by the subscription table, and the attempted public data-agreement URL was inaccessible. Gate that feed on the actual applicable agreement, including professional status, non-display use, cloud processing, raw/derived retention, cancellation/deletion and external-model disclosure. The plan does not certify legal suitability. No public redistribution is proposed.

## Storage and temporal contract

PostgreSQL holds providers/licenses, permanent instrument master, acquisition jobs, quality findings and dataset manifests. Preserve provider-native exact response bytes in immutable objects where permitted, with raw Parquet envelopes referencing their hashes; reserialized parsed JSON is not exact raw preservation. Normalize into typed immutable Parquet, partitioned initially by dataset/session-month rather than thousands of tiny per-symbol files. DuckDB/Polars read explicit manifests, never mutable `latest` paths or live APIs during a run.

```text
Observation {
  instrument_id, provider/product/feed, source_event_id?, revision_id,
  interval_start?, interval_end?, event_at, published_at?, ingested_at,
  system_available_at, historical_available_at?, availability_basis,
  availability_precision, session_id, currency, unit, value,
  source_object_hash, normalization_digest, quality_flags
}
Snapshot {
  schema, dataset_id, object_hashes[], instrument_master_digest,
  calendar_tz_digest, corporate_action_digest, normalization_digest,
  availability_policy_digest, quality_report_digest, license_digest
}
```

`event_at` is economic occurrence/interval end; `published_at` is release of that particular value/revision; `ingested_at` is actual receipt; `system_available_at` is receipt plus accepted processing. A backfill acquired today needs a separately evidenced historical availability reconstruction, not `max(today's ingestion, old publication)` and not event time alone. Store precision/uncertainty and whether delivery was measured, scheduled, vintage-date-only or unknown. Date-only evidence cannot justify an intraday release trade; delay conservatively to the next supported session or exclude it.

Store UTC instants and retain source timezone and exchange session dates. Pin timezone database/calendar versions; test DST ambiguities, US holidays, early closes, overnight sessions and bar boundaries. Five-minute/hourly aggregations anchor to regular-session open with explicit trailing partial bars and early-close rules. Daily close is not available before finalization. Preserve initial, late and corrected values with known revision availability. Most retrospective price products do not prove every vintage as originally delivered: label corrected-history replay accordingly, prohibit unjustified PIT claims, and begin own observation archives for forward evidence.

Instrument IDs are permanent internal keys with dated venue/provider/ticker mappings, listing/delisting, currency, tick/lot scale and future multiplier/expiry capability. Universe membership is versioned and based on information available then. This named survivor ETF basket supports claims about those instruments in their actual lifetimes, not unbiased selection across every historic ETF. Contextual breadth requires a historical constituent universe; present-day constituents cause leakage.

Keep raw executable prices, corporate actions and signal-adjustment factors separate. Splits, distributions, return of capital, reverse splits, symbol changes and corrections retain effective/publication/payment dates and provenance. A current adjustment factor can carry future knowledge; adjusted features require a stated as-of construction. Do not trade adjusted prices or double-count distributions. Leveraged/inverse funds use real product histories and daily-reset/path-dependent behavior; no synthetic fixed multiple of cumulative index returns.

## Ingestion and publication

Register a sanitized request fingerprint, provider entitlement, window/symbols, checkpoint, expected coverage, rate budget and possible charge before fetching. Never save headers/keys/signed URLs. Backfills advance in bounded resumable pages; overlapping incremental windows capture corrections. Dedup transport IDs separately from corrected records. Persist cursor/progress only with durable referenced objects; incomplete pagination stays incomplete.

Normalize deterministically and verify schema/units, interval bounds, nonnegative valid volume, OHLC relationships, identifiers, ordering, duplicates/conflicts, requested/received coverage and action consistency. Missing expected bars become classified findings: no qualifying trades, halt, holiday, source outage, pagination gap or unresolved. Never fill forward volume or fabricate an execution bar. Cross-provider disagreement is evidence to investigate, not a majority-vote truth oracle.

Quarantine invalid objects; no snapshot publishes until quality and license gates meet its declared use. Publication is durable object write/hash/atomic rename followed by transactional manifest registration. Corrections create new objects/manifests and impact notices to dependent experiments; they do not rewrite old inputs. Data-quality tolerances vary by hypothesis and must be frozen before results, not tuned to remove losing periods.

Research/validator use read-only granted manifests. Validator snapshots and metadata stay in separate paths/database roles; arbitrary DuckDB SQL, extension loading, remote reads and path traversal are denied. Execution obtains its own qualified live feed/instrument contract, not research-supplied prices or multipliers. Research-quality data is not automatically a live risk-mark source.

Retention is subordinate to licenses: preserve minimal reproducibility bundles as long as permitted, delete restricted data/backups when required, retain permitted tombstones and mark affected evidence unavailable for replay/promotion. Monitor coverage, freshness, late revisions, quarantine, provider quotas, entitlement expiry and storage. Phase 1 first qualifies one provider/daily SPY+IEF slice, then full configurable basket/hourly/five-minute contracts. Quotes/ticks, macro vintages, fundamentals/news, derivatives and additional assets are later separate capability gates.
