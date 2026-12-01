# Local research operations

The supported runtime is one Debian workstation, one project-owned PostgreSQL cluster per profile, an immutable filesystem artifact store, a bounded research worker, and an Axum interface bound to loopback. Real-data HTTPS acquisition is explicit and separately permissioned; no model-provider or broker calls are active. The [protected profile](PROTECTED.md) has a separate authentication and namespace boundary.

## Lifecycle and target identity

`KERRCO_PROFILE` accepts only `dev` or `test`. Defaults are `.runtime/dev/{postgres,socket,state}` and database `kerrco_quant_dev`. The test profile has its own cluster, socket and `kerrco_quant_test` database. The application refuses a database whose actual name does not begin `kerrco_`. Backup tooling further restricts its target to the private project-local `kerrco_quant_` socket/namespace.

Run `scripts/bootstrap-local-deps` once to download/extract the Debian PostgreSQL 15 server package and fetch locked Rust dependencies. This does not install a package or change a system service. Debian client utilities remain required. Exact Rust dependency resolutions are retained in `Cargo.lock`.

Build explicitly with `cargo build --workspace --locked --offline`, then use `scripts/kerrco-local start`. Start/resume applies source-checked additive migrations and provisions the local research/web database permissions. It never resets existing state. The web server uses `kerrco_web`, ordinary CLI/worker commands use `kerrco_research`, and schema migration/backup/operator SQL use `kerrco_admin`. The latter is the administrator of this private cluster, not a production credential.

`worker-start` starts a watch worker with a default maximum of 100 processed jobs, 600 CPU seconds, 4 GiB address space and 256 open descriptors. `KERRCO_WORKER_JOB_LIMIT` can set an explicit CLI job cap within the supported bound. Worker logs and PID receipts live under the selected private profile. `worker-stop` sends an interrupt after checking the process argument identity. `stop` stops the worker and web process before PostgreSQL. Interrupted worker computations cannot commit after their fence expires; a subsequent claim retains the interrupted attempt as failed before retrying.

`status` reports the actual database/queue, not a seeded display. A stopped database causes a failed status query; it does not fabricate a healthy service. `reset --confirm-disposable-dev` (or the corresponding test confirmation) stops the selected profile and moves its complete directory into a timestamped retained directory. It preserves history on disk; it does not delete backups or reset consumed evidence in place.

The database listens on no TCP interface. Its socket directory and runtime files are owner-only. Local socket authentication is trusted within that private directory. The same OS account can still open the administrator connection; database-role denials do not establish independent people, protected holdouts, or hostile-host containment.

## Data intake

`import FILE` accepts a bounded UTF-8 JSON `dataset-input/1` document. Duplicate JSON object keys, unknown schema fields, non-finite/invalid numeric values, malformed symbols/dates, invalid OHLC relationships, overlapping intervals and conflicting duplicates are rejected. Equivalent decimal duplicates are normalized and counted. A content-addressed manifest pins exact raw bytes, normalized bars, Parquet bytes, source-use declarations, availability basis, calendar reference, action/adjustment declarations and quality warnings.

See `tests/fixtures/reference-dataset.json` for the complete contract. Frequencies are `daily`, `hourly`, and `five_minute`. Times are integer UTC epoch seconds. `start` and `end` describe the market interval; `available_at` is the asserted strategy-availability time and must not precede its end. `observed_delivery`, `historical_publication_evidence`, `provider_corrected_history`, and `synthetic_fixture` are distinct declarations. Corrected history does not become point-in-time history because it has a timestamp field. Source declarations are operator attestations; the software does not certify a license or an original publication vintage.

The explicit `ObservationTimes` core contract distinguishes event end, optional publication time, ingestion time and strategy availability. It is tested but is not yet integrated as additional per-bar Parquet provenance. Existing bars therefore retain their stated availability-basis limitation.

Replay requires `price_adjustment: "unadjusted"` and `corporate_action_basis` equal to `synthetic_no_actions` (only for synthetic data) or `operator_asserted_action_free`. Unknown actions, known actions, split-adjusted and total-return-adjusted histories are rejected by the application replay path. This is deliberately narrower than a general ETF total-return backtester. Integer splits and ex-date receivable/payment accounting primitives have tests, but an action stream, adjustment policy and exchange-local event-order contract are not integrated. Do not label a long real ETF history action-free without evidence.

`audit-data --dataset HASH --calendar FILE` pins an explicit `session-calendar/1` file and checks bars against its UTC session grid, including incomplete final hourly intervals. It reports missing expected intervals and rejects holiday/outside-session/misaligned bars. Calendar correctness, instrument lifetimes, halts and no-trade intervals require source evidence. DST/early-close tests use explicit synthetic UTC fixtures; Alpaca acquisition now supplies a source-referenced calendar with IANA DST/early-close conversion; this is not independent certification of calendar correctness.

Immutable content uses SHA-256 and create-without-overwrite publication with synchronization. Raw inputs are never silently corrected in place. A correction creates a new snapshot. `verify HASH` rechecks manifest/object identities and exact Parquet/normalized round-trip agreement.

Authenticated Alpaca and Massive acquisition adapters are implemented; explicit `feed-acquire` uses locally configured credentials only after a frozen rights/entitlement declaration and finite quotas. `feed-register` freezes a request without credentials or network activity. See [feed contracts](../implementation/FEEDS.md). Provider access, original vintages and data quality have not been qualified. FRED remains excluded under the unresolved AI-use terms documented in the plan. No secret is needed to run fixtures.

## Strategy and execution semantics

Strict JSON `strategy/1` permits declared symbols, close/SMA/return/volatility expressions, typed arithmetic/comparisons, three-valued Boolean conditions, true/false target exposure and an optional holding limit. It has no file, network, credential, executable-code or runtime-evaluation capability. Depth/node/lookback limits and an aggregate estimated-operation cap bound evaluation. Missing warmup produces no new intent; arithmetic failures fail the run.

A decision can use only bars whose event end and availability are at or before its decision cutoff. Delayed observations enter history in event-time order. An old close cannot overwrite a newer valuation mark. At equal timestamps, openings execute before newly delivered closes; that delivery cannot create or cancel an order at the simultaneous opening.

Targets split declared gross weight equally across the ordered universe. Simultaneous sells run before buys; buying is cash-constrained including costs. Prices use the next eligible open with adverse half-spread/slippage rounding and fixed fees. Capacity is a conservative proxy from the latest completed observed volume, consumed once, and unavailable when older than two nominal intervals. It is not evidence of actual future opening liquidity. Maximum holding age uses subsequent instrument openings and remains active through partial exits.

The double-entry ledger uses checked i128 integer micro-USD, FIFO lots, expensed fees and whole-share quantities. Journals replay independently to validate every posting and projection. Dividend entitlement primitives freeze holdings at the caller's explicit economic boundary, debit receivables and credit income; later payment transfers the frozen claim to cash. Receivables contribute to NAV and never to buying cash. The caller's corporate-action ordering is not supplied by the current simulator.

Unsupported: brokerage settlement, limit/stop/short/margin orders, financing, fractional shares/cash-in-lieu, live ticks, real queue/impact modeling, external brokerage settlement and reconciliation. Durable internal-paper multi-strategy sleeve attribution, netting, reservations, fee allocation and aggregate risk are available through `portfolio`; see [portfolio contracts](../implementation/PORTFOLIO.md). This does not constitute a connected broker or a live execution gateway.

## Registry, diagnostics and research

Dataset/strategy definitions, hypotheses, source records, findings and audit events are append-only. Experiments freeze strategy/data/config/build/lock identities before computing returns. Attempts retain failures and immutable terminal outcomes. Job claims use row locks, real-time leases and monotonic fences. Each job-backed attempt binds to its exact job/fence. Generic completion cannot bypass that ownership. Result, experiment, attempt and job completion commit in one transaction with a final lease check. Expiry/cancellation preserves interrupted attempts; unknown/expired workers cannot import results.

`replay` is exploratory. `diagnose` preregisters an exact baseline/candidate/chronological comparison and requires aligned evaluation timestamps. `walk-forward` freezes an anchored or rolling schedule with nonoverlapping test windows. It uses a fixed candidate, cold starts each fold, performs no fitting/selection, retains failed folds, reports omitted tail sessions, and does not pool reset folds into a fictitious continuous equity curve. Both commands are unsealed diagnostics and cannot qualify a strategy.

The statistics core includes descriptive moments/drawdown, IID-asymptotic PSR, explicit-reference DSR diagnostics, Holm/BH/BY procedures, stationary bootstrap, purge/embargo indices, fixed-matrix CSCV/PBO diagnostics and a conditional zero-event binomial bound. These implementations do not supply valid p-values or an effective trial count automatically. The separate protected profile implements a frozen confirmation policy and once-only private source replay; there is no supplied genuinely reviewed/calibrated policy, null/power campaign or capital promotion API. A numerical test pass does not change that.

`research --dataset HASH --windows 5,10,20 --max-trials 3` registers a falsifiable speculative reference hypothesis and freezes every listed variant before enqueueing any. It uses deterministic templates and deduplicated immutable identities. `worker --max-jobs N` processes bounded registered jobs; it exits unsuccessfully if jobs fail while retaining their attempts. There are no autonomous provider calls or unbounded strategy generation.

`source FILE` stores an immutable `research-source/1` record with use declarations. `hypothesis FILE` validates required mechanism/speculation/falsification fields and exact cited excerpts against registered sources. It checks existing parent IDs and reports exact normalized-mechanism matches; it makes no semantic deduplication claim. `search QUERY` uses PostgreSQL full-text search across sources, hypotheses and findings. Completed replays add evidence-linked observations with no alpha assertion. `report` writes an immutable operating report from the real registry.

Budget primitives atomically reserve a worst-case amount, retain uncertain charges, and settle once without exceeding the reservation. They are tested without making provider requests. Research-role SQL cannot increase the configured budget ceiling. No LLM provider adapter is active.

## Backup, restore and incidents

Use `scripts/kerrco-local backup NEW-PATH`, then `scripts/kerrco-local restore-check PATH`. The backup first captures a transactional PostgreSQL dump, then copies immutable artifacts. Because an object is published before its referencing database transaction and objects are never removed, the later object copy is a safe superset for the registry snapshot. Extra orphan artifacts have no accepted-result authority.

The package includes a SHA-256 manifest, custom-format database dump and artifact checksums. Restore verification creates a new disposable database on the same private cluster, restores the dump, copies artifacts to a fresh state directory, verifies every registered dataset and accepted result object, writes a restore-proof receipt, and drops only that newly created proof database. Restored files/proof are retained. It never overwrites the operating database.

If checksum, schema, target or PID identity differs, stop and investigate. Preserve failed artifacts/logs. Do not “repair” an immutable definition. Manual CLI attempts interrupted outside the job system may be closed with `recover-attempt ATTEMPT --reason ...`; job-backed attempts require lease/cancellation recovery and cannot use that bypass. New builds have different executable identities; old queued jobs fail on a build mismatch rather than silently using changed semantics. Re-register a reviewed campaign under the new build.

The UI supports read-only GET pages and JSON status, checks local Host headers, escapes untrusted text and sets restrictive CSP/no-store headers. There is no authenticated mutation surface or LAN/public deployment. Loopback access is not a substitute for authentication on a shared/public machine.
