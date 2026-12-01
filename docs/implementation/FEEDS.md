# Historical market-data acquisition

This implementation has authenticated Alpaca and Massive REST adapters. Source files contain no provider credentials. On December 1, 2026, the user authorized locally held Alpaca keys for free data and two finite IEX acquisitions succeeded. The six-month SPY history yielded 127 of 127 expected daily bars and two captured actions; a short SPY/IEF request retained three missing IEF intervals. These are real transport and ingestion observations, not independent market-data qualification. See [V3 verification](V3_VERIFICATION.md).

## Free-tier selection

The user's selected constraint is free data. Use **Alpaca Basic with explicit
`feed: "iex"`** first. Its official plan documentation lists Basic as free,
history since 2016, a 15-minute historical recency restriction, and 200 historical
requests/minute. This is one exchange's data, not the consolidated all-exchange
tape. The example uses IEX, a 900-second delay and conservative finite limits;
it never selects SIP or upgrades a subscription automatically.

Massive Stocks Basic is a free alternative for completed end-of-day history,
with two years of history and five requests/minute. Its custom-bar endpoint is
included in Basic; use an explicit licensed calendar and at least 12-second
spacing. An account/API key is still required for either provider. No account,
subscription, license acceptance or key was created by this work. Authenticated
free IEX calls were made only after the user identified locally configured keys.
Rights declarations must reflect the actual permitted personal/business use;
a free access tier does not imply redistribution or unrestricted AI-use rights.

Sources checked December 1, 2026:
[Alpaca plan comparison](https://docs.alpaca.markets/us/v1.1/docs/about-market-data-api),
[Alpaca historical feed definitions](https://docs.alpaca.markets/us/docs/historical-stock-data-1),
[Alpaca free corporate actions](https://alpaca.markets/data), and
[Massive custom-bar plan access/recency/history](https://massive.com/docs/rest/stocks/aggregates/custom-bars) and
[Massive Basic limits](https://massive.com/knowledge-base/article/how-quickly-can-i-access-massives-market-date).

## Contracts and destinations

`FeedRequest` is strict JSON with schema `feed-request/1`. It fixes provider, explicit symbols, inclusive start/end dates, output frequency, an expiring entitlement and license attestation, finite acquisition limits, and an optional explicit session calendar. No arbitrary destination URL is accepted.

Allowed destinations are:

| Provider | Purpose | Fixed HTTPS endpoint |
| --- | --- | --- |
| Alpaca | US stock bars | `https://data.alpaca.markets/v2/stocks/bars` |
| Alpaca | US regular-session calendar | `https://paper-api.alpaca.markets/v2/calendar` |
| Alpaca | Corporate-action snapshot | `https://data.alpaca.markets/v1/corporate-actions` |
| Massive | Five-minute stock aggregates | `https://api.massive.com/v2/aggs/ticker/{symbol}/range/5/minute/{from}/{to}` |
| Massive | Split snapshot | `https://api.massive.com/stocks/v1/splits` |
| Massive | Dividend snapshot | `https://api.massive.com/stocks/v1/dividends` |

The HTTP client disables redirects and proxies, requires HTTPS, has 10-second connection and 45-second total request timeouts, and streams responses under a byte bound. Credentials travel only in Alpaca authentication headers or Massive's bearer authorization header. They have no serialization or debug representation. Caller-supplied credentials are not part of acquisition identity, database records, query parameters, errors, or command output.

Massive `next_url` is never followed directly: its host, scheme, port, credentials, path, and token-related query parameters are validated; only the opaque `cursor` is reused with the original fixed endpoint. Alpaca tokens are bounded query values. Responses with repeated immediate cursors are rejected; finite cumulative quotas also bound longer cursor cycles.

## Explicit operator attestations

An acquisition requires an entitlement reference, attestation time, expiry, licensed historical date range, feed, minimum recency delay, and the existing `LicenseDeclaration`. Both the entitlement and license must have a future expiry. Storage and research permission must be explicitly declared. AI use and redistribution are independent permissions and are not inferred from data access. These declarations are operator claims, not legal review or proof of a provider subscription.

Alpaca feed must be explicitly `iex` or `sip`; no default selects a more expensive feed. Massive uses feed `stocks`. Every requested day must be complete under the attested recency delay. Massive also requires an explicit licensed historical `Calendar`, since this adapter has no historical Massive exchange-calendar source.

Maximum bounds are 16 symbols, 367 calendar days per request, 1,000 network requests, 1,000 archived pages, 16 MiB per page, 256 MiB total response-body allowance, and two million unique source bars/action records. Defaults are smaller. The effective request cap is also limited to `floor(max_total_bytes / min(max_page_bytes, max_total_bytes))`: every sent request consumes a worst-case page allowance, including a failed or incomplete transfer. Unused allowance is not reclaimed. For example, the default 128 MiB total and 8 MiB page bounds permit at most 16 requests. Smaller page limits can permit more requests within the same total allowance.

Migration 10 adds a database-wide provider bucket, independent of acquisition identity and credentials. An atomic database function reserves both the local request allowance and provider bucket before each HTTP request, under the authoritative lease/fence. Each provider has a default ceiling of 1,000 requests per UTC day; an administrator can lower its `daily_limit`. All acquisitions for a provider in that database share its next-allowed deadline, at least 300 ms for Alpaca or 12 seconds for Massive, and at least the request's larger declared interval. Creating new request IDs cannot reset that deadline or daily allowance. Ingestion roles can execute the reservation function and read the bucket, and cannot update or reset it directly. Acquisition counters and fences cannot decrease, including through direct ingestion-role SQL.

This bucket does not coordinate separate databases, installations, other applications, or all uses of a provider account. It is a conservative installation guard; actual account entitlement and provider rate limits remain externally attested. A future global deadline or exhausted daily allowance produces a retained retryable failure without issuing HTTP. Automatic local spacing waits are at most 45 seconds; longer intervals require a later explicit resume. HTTP 429, authorization failures, parser errors, and provider errors stop acquisition with retained receipts. There is no automatic retry loop. An explicit resume consumes the same cumulative quotas.

## Correct session and price semantics

Both providers are queried for **raw, unadjusted five-minute bars**, including when the requested output is hourly or daily. This avoids treating clock-aligned hourly bars or daily aggregates that include extended-hours trades as regular-session observations.

The adapter converts Alpaca calendar local open/close times with the IANA `America/New_York` timezone, including DST and early closures. It selects only complete five-minute source intervals on that declared regular-session grid. Hourly output starts at the session open, and the last interval can be shorter at session close. Daily output spans that day's declared regular open/close. An output interval is emitted only if every constituent five-minute bar exists. Missing bars are not filled, and extended-hours bars are not folded into regular-session prices. A requested symbol with no complete output interval fails acquisition.

Providers may omit bars when no qualifying trades occurred. Missing expected intervals therefore remain explicit coverage gaps, not automatically provider defects. The calendar is source-supplied and cannot establish instrument lifetime, exchange membership, halts, ticker identity continuity, or survivorship completeness by itself. Alpaca `asof=-` disables retrospective ticker alias mapping rather than silently applying today's identity mapping.

Prices must be exactly representable as positive six-decimal fixed-point amounts; the parser preserves the original numeric JSON lexemes before numeric decoding, accepts decimal exponent notation and rejects precision loss. Volumes and millisecond timestamps are parsed as exact bounded integers without a floating point conversion. OHLC relationships, timestamp alignment, duplicate conflicts, resource bounds, and calendar intervals are validated.

## Historical availability and corporate actions

Output is always `availability_basis=provider_corrected_history`. `available_at=end` is a hypothetical event-time convention used by exploratory replay; it does **not** assert that the present corrected bar was published at that historical time. Each exact response page separately records when this system received it. Historical bars are never labeled historical publication evidence or contemporaneous observed delivery.

The acquisition snapshots all available Alpaca corporate-action types for the requested process-date interval, or Massive split/dividend records for the requested effective-date interval. Any returned action produces `corporate_action_basis=actions_present`. Empty results produce `unknown`, never `operator_asserted_action_free`.

Alpaca corporate actions are filtered and ordered by process date, can arrive late, and have no guaranteed creation time. A process-date query therefore cannot prove the absence of an action effective within a price interval. Massive split/dividend snapshots also do not establish complete coverage of mergers, spin-offs, identity changes, delistings, or total returns. Ordinary replay rejects action-dependent or unknown-action intervals. The explicit [reviewed action path](ACTION_EVIDENCE.md) can apply supported captured records to unadjusted data without asserting complete coverage. No point-in-time action knowledge is manufactured by an acquisition.

## Durable acquisition and recovery

Migration 5 adds `quant.acquisitions` and append-only `quant.acquisition_pages`; migration 10 adds monotonic counter protection and the shared provider quota reservation.

1. Canonical sanitized request identity and its initial cursor are registered before any network request.
2. A renewable, expiring database lease and monotonic fence allow one worker to advance an acquisition.
3. A request reservation increments persistent acquisition and provider request counters in one transaction before the network call. A crash after sending can consume quota without a completed response receipt; the system does not claim that no request occurred. A not-yet-available provider slot does not issue HTTP or increment either request counter.
4. Every bounded complete response, including an HTTP error response, is published as an immutable exact-byte content-addressed object before its receipt is committed.
5. Response acceptance, cumulative byte count, page receipt, and next cursor commit together under the unexpired lease/fence. A stale worker can leave an unreferenced immutable object but cannot advance the accepted cursor or publish accepted completion.
6. Failed acquisitions release their lease and preserve their cursor, receipts, and consumed quotas. Resuming the same request identity continues from the last accepted cursor. A successful completed identity returns its stored output without another network request.
7. Final output references normalized import-contract bytes, calendar bytes, and complete source provenance by digest. The existing dataset import path produces verified immutable Parquet and registers the dataset.

A response that exceeds a byte bound, disconnects partway through, or becomes ineligible under an expired rights declaration is rejected without being treated as a complete raw response. The consumed request reservation remains. These cases do not fabricate a complete-response checksum or count incomplete bytes as an exact source archive.

## Verification and qualification

Offline unit tests cover DST boundaries, early close conversion, exact decimal conversion, nonintegral volume refusal, unrequested symbols, duplicate JSON keys, malicious pagination destinations, and complete-only resampling with explicit missing intervals. Three ignored PostgreSQL tests use injected mock transports to cover failed HTTP receipt retention, successful resume, cumulative quota refusal, immutable receipts, completed idempotence, stale-worker checkpoint/completion refusal followed by recovery, database-wide spacing across new request identities, and actual ingestion-role counter-reset/bucket-update denials. They require the dedicated `kerrco_quant_test` database, repository role grants, and migration 10. All three PostgreSQL tests and six offline unit tests passed during implementation.

The later precision regressions pass original raw JSON through the real page
decoder. Overprecise prices, fractional volumes that round to integers in f64,
large integer boundaries and fractional millisecond timestamps fail closed.
An already parsed floating-point `Value::Number` is refused by the authoritative
numeric parser because its original precision has been lost.

```bash
scripts/kerrco-protected research feed-audit --acquisition ACQUISITION_ID
```

This read-only command reassembles an entire completed acquisition from exact
archived response bytes under the current parser. It checks the request identity,
accepted cursor chain, receipts, normalized input, calendar, coverage and
provenance against their retained hashes. It issues zero network requests and
does not replace identities or repair old results. A stricter parser that finds
an earlier unsupported normalization blocks reuse rather than silently changing
the dataset. Completed acquisition retries and action-evidence loading also
perform this audit. Historical access entitlement is checked at archived receipt
times; current storage/research rights must still permit the retained use.
Latest full-suite results are recorded in [V3 verification](V3_VERIFICATION.md).

`feed-register REQUEST.json` registers a bounded, reviewable request without credentials or network I/O. `feed-acquire REQUEST.json` acquires or resumes that exact request, using credentials configured explicitly in the caller's environment. `APCA_API_KEY_ID` / `APCA_API_SECRET_KEY` and the user's aliases `ALPACA_API_KEY` / `ALPACA_SECRET_KEY` are accepted for Alpaca; conflicting aliases fail without their values. `MASSIVE_API_KEY` is used for Massive. The [safe launcher](../operations/ALPACA.md) reads only the explicitly selected literal credential file. Do not put credentials in request JSON or command-line arguments. A caller uses the dedicated ingestion database role. The read-only UI lists actual preregistrations and receipts and cannot supply credentials or advance a request.

All acquisition outputs and coverage reports have `qualified=false`. Successful parsing, raw archive verification, complete interval coverage, and an authenticated transport do not independently establish a data source's licensing, adjustment history, historical publication times, correctness, or suitability for protected validation.

## Primary source references

Checked on December 1, 2026:

- [Alpaca historical stock bars](https://docs.alpaca.markets/us/reference/stockbars): endpoint, inclusive bounds, pagination, explicit feed, raw adjustment, symbol-as-of behavior.
- [Alpaca market-data FAQ](https://docs.alpaca.markets/us/docs/market-data-faq): bar timestamps mark interval starts and aggregation uses qualifying trades.
- [Alpaca market calendar](https://docs.alpaca.markets/us/v1.1/reference/getcalendar-1): inclusive calendar range and local open/close times including early closures.
- [Alpaca corporate actions](https://docs.alpaca.markets/us/reference/corporateactions-1): process-date semantics, pagination, and delayed creation/availability limitations.
- [Massive custom aggregate bars](https://massive.com/docs/rest/stocks/aggregates/custom-bars): inclusive dates, qualifying trades, omitted empty intervals, default split adjustment, and base-aggregate limits.
- [Massive splits](https://massive.com/docs/rest/stocks/corporate-actions/splits) and [dividends](https://massive.com/docs/rest/stocks/corporate-actions/dividends): current `/stocks/v1` endpoints, date filters, and pagination.
