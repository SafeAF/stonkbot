# Exact macro and fundamental research sources

This V7 expansion adds a separate `research-series-dataset/1` contract. Existing
strategy, temporal-dataset, financial and source-recovery identities retain their
meaning. No new SQL migration is needed: source capture and extraction proofs,
datasets, views and features use the existing immutable evidence registry and
content-addressed private store. Source/model/provider operation was not run to
implement this path; qualification fixtures contain invented values only.

The [SEC API contract](https://www.sec.gov/search-filings/edgar-application-programming-interfaces)
documents key-free companyfacts JSON, separate unit arrays, standard-taxonomy
entity-wide facts and continuously updated responses. The extractor requires an
exact ten-digit CIK, 1–16 sorted taxonomy/tag/unit choices and explicit admitted
forms. It preserves period start/end, accession, form and filed date plus the
exact raw JSON pointer. Fiscal labels and frames remain source metadata; they do
not select a comparable quarter or reconstruct a historical release. Source text
and labels remain quarantined in the raw object.

Current SEC companyfacts facts use **capture-only availability**. Old period or
filed dates never backdate knowledge. At a decision, only strictly earlier
captures are eligible; the latest known filed edition wins, then the latest
capture of that edition. Conflicting equal-ranked facts produce `ambiguous`
without a numeric value. Equal-ranked equivalent numeric facts retain all their
provenance identities. An older filing imported later cannot erase a newer known
edition. Different forms, periods and units are not silently interchangeable.

The [BLS release archive](https://www.bls.gov/bls/news-release/) preserves dated
release pages and cautions that later releases can revise earlier data. This
software supports the fixed Employment Situation and CPI archive URL families.
The source bytes are extracted through explicit UTF-8 byte ranges, exact expected
numeric tokens and adjacent prefix/suffix anchors. Overlapping ranges, changed
tokens/anchors, invalid comma grouping and unsupported decimals fail. A dash is
an explicit missing value and never zero. This is an auditable selected-span
extractor; automatic interpretation of every historical BLS table is unfinished.

Archive imports default to capture-only availability. An explicit
`attested_archive_day` selection additionally binds publication date, reviewer,
review reference, retained review-evidence hash and an explicit
`no_later_reissue_identified:true` attestation. Known later reissues cannot be
admitted under this historical-day mode; capture-only import remains available. It delays availability until **36 hours after the UTC start of the
publication date**. This deliberately conservative whole-day policy cannot
justify an intraday release trade. The fixed requested archive date must match
the attestation, and capture must be at or after the conservative boundary.
Operator assertions and a dated URL do not authenticate unchanged original
publication. Every output therefore retains `original_publication_proven:false`.

## Explicit commands

The [SEC](../../config/examples/sec-companyfacts.json) and
[BLS](../../config/examples/bls-archive.json) request templates deliberately
contain false permissions and zero dates. Supply the actual source selection,
current reviewed rights, UTC-day capture window and contact before capture.

`research-sources capture REQUEST.json` constructs only fixed HTTPS SEC
companyfacts or BLS dated archive URLs. It requires current explicit rights with
`ai_use:false`, a current UTC-day request window, a bounded nonsecret User-Agent
and at most 4 MiB. SEC requires an operator-supplied contact. The
[SEC access policy](https://www.sec.gov/about/developer-resources) still applies;
the local limits do not measure traffic from other applications on the same IP.

The actual isolated `kerrco_source` login is required in the protected database.
The existing SEC/BLS daily budget **pools** are reused: companyfacts shares
`sec_submissions`, archives share `bls_timeseries`. The full new request is part
of its immutable identity. The existing 25/day pool, one-second spacing and
once-only identity debit commit before transport. Rights and the frozen UTC-day
window must cover the 30-second request. There is no proxy, redirect, arbitrary
URL, link traversal, key, automatic retry or fresh endpoint-specific allowance.
Transport failure retains its consumed request and fixed failure proof.
The full horizon is checked again after the budget transaction, immediately
before transport. Current rights and the original day are checked before
retention too; expiry discards response values and retains the consumed request
and a metadata failure proof.

A completed capture retains raw bytes and a metadata receipt before extraction.
It labels origin `application_transport_claim_unverified`: the existing evidence
registry has no authenticated source-creator field, so an application transport
claim is not promoted into independently authenticated native provenance.

```sh
kerrco research-sources capture request.json
kerrco research-sources extract extraction.json --review-evidence review.txt
kerrco research-sources import import.json --raw owned-source.json --captured-at 1704067300
kerrco research-sources merge DATASET_ARTIFACT_1 DATASET_ARTIFACT_2
kerrco research-sources as-of as-of.json
kerrco research-sources features feature.json
kerrco research-sources show DATASET_ARTIFACT
```

Extraction is separate from capture so an operator can review exact archive
bytes before choosing spans. `research-source-extract/1` binds a retained capture
artifact and an extractor specification; it cannot replace the original request,
raw hash, capture time or debit. The original request row must still match,
capture cannot precede its debit, and both times must fit the original UTC day.
The protected source login is required. Extraction performs no HTTP or new debit.
It records immutable success/failure proofs binding the exact request/selection,
raw hash/time, loaded executable, normalizer source/dependency identity and result.
Exact repeats recompute and retain the same successful proof; failed extraction
remains retained. Missing or corrupt retained bytes fail without a network retry.

`research-source-import/1` contains `request` and `extraction`. Local import takes
an explicit raw path/time and always reports `operator_declared_local_import`.
It has no native transport provenance and consumes no source request. An optional
`--review-evidence` file is bounded to 256 KiB and must hash to the attestation.
Raw reads require bounded regular files, reject symlinks and cannot block on a
FIFO. Source rights are checked before opening raw bytes. No startup, listing,
show, merge, extraction, view or feature command sends a provider request.

## Exact data and features

Numeric values use canonical signed integer `coefficient` strings and decimal
`scale` with at most 38 digits and 18 decimal places. Extraction reads original
JSON numeric lexemes; no binary float or intermediate rounding enters a fact.
Missing, ambiguous and stale values stay explicit. As-of selection never falls
back to an older value because the latest value is missing. Knowledge age and
economic-period age have separate frozen limits.

An as-of input has schema `research-series-as-of-input/1`, `dataset_artifact`,
and a `request` containing schema `research-series-as-of-request/1`, exact
`dataset_id`, `decision_at`, `maximum_knowledge_age_seconds` and
`maximum_period_age_days`. Availability equality is excluded. Current rights for
every capture are checked from metadata before values/raw objects are loaded,
including repeats and previously computed results. Expiry blocks use; merge
does not renew any capture declaration.

A feature input uses `research-series-feature-input/1` and a
`research-series-feature-request/1` request with the same as-of request and one
typed operation: `level`, `difference`, `ratio`, or `percent_change`. Operands
name exact series and periods. Ratios require equal units and identical periods.
Changes require the same series/period class and an explicitly earlier baseline;
no fiscal-quarter, duration, seasonal or economic comparability is inferred.
Levels/differences are exact checked decimals; ratios truncate toward zero at
12 decimal places through bounded integer long division. Zero denominators and
overflow produce an explicit unavailable calculation, never a fabricated value.

All source values remain in private immutable objects. CLI receipts expose
identities, counts and status, and all records reject AI-use permission. There is
no model prompt/tool integration, strategy DSL extension, order or capital path.
FRED/ALFRED remain excluded pending the existing rights decision. News/sentiment,
original filing vintages, broad table mapping, independent data quality,
scientific usefulness and actual provider operation remain separate work and
acceptance. See the [full capability inventory](ROADMAP_CAPABILITIES.md).

Synthetic examples are generated by
[the CLI workflow](../../tests/test_research_sources.py); the independent
[Decimal reference](../../tests/reference/check_research_series.py) checks the
pure contract through a bounded native example without any source calls.
