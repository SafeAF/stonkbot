# Implementation and qualification status

Current increment: [V7 integration status](V7_STATUS.md),
[V7 verification](V7_VERIFICATION.md), and the full
[roadmap capability inventory](ROADMAP_CAPABILITIES.md). It extends the
[V6 causal replay status](V6_STATUS.md) and earlier inventories below.

Current expanded implementation: [all-phase V4 status](V4_STATUS.md), [implementation plan](ALL_PHASES_PLAN.md), [final V4 verification](V4_VERIFICATION.md), and [operating guide](../operations/OPERATING.md). Finite orchestration, optional model adapters, instrument catalogs, synthetic calibration, prospective evidence, source revisions and guarded execution are now implemented. The historical V1–V3 status below is retained; it does not describe the current feature inventory.

Implementation authorized by the user's follow-up on 2026-12-01 after the architecture plan. The original planning-only assignment was completed first; the follow-up authorized local implementation. No remote deployment, provider spending, brokerage activation or capital action followed from it.

The follow-up implementation adds real-data acquisition adapters, protected confirmation, and durable internal-paper portfolio management. This is a substantial working local research platform. The architecture's G1–G8 production/scientific gates remain unaccepted. Synthetic fixture and structural checks are preserved separately from real-data, model-quality, scientific, paper-broker, host-isolation and live-capital qualification.

| Area | Implemented locally | Remaining boundary |
|---|---|---|
| Architecture | 27 source-backed planning documents, ADRs, requirements, roadmap and adversarial review | Operator acceptance of scientific/operational choices remains separate |
| Data | Strict bounded JSON intake; immutable raw/normalized/Parquet objects; expiring rights/entitlement declarations; bounded authenticated Alpaca/Massive adapters; exact raw-page receipts; fenced quotas/recovery; free IEX launcher and finite backfill plans | Actual free Alpaca acquisition succeeded. Corrected historical data, gaps and captured actions remain explicit; independent quality, complete effective-date action coverage, original vintages and instrument master remain unqualified |
| Strategy | Versioned typed AST, bounded expressions, warmup/missing semantics, no ambient capabilities | Narrow supported indicators/target sizing; not every proposed strategy family |
| Replay | Event clock, next eligible opening, adverse costs, simultaneous cash sizing, observed-volume proxy, delayed-data ordering, forced partial exits, dataset-bound reviewed action replay and frozen action-aware jobs | Whole-share, immediate-settlement historical model; captured-only coverage remains unknown; no stops/limits/shorts/margin/live parity qualification |
| Accounting | Checked exact double-entry/FIFO journals; integrated exact splits, ex-date claims, non-spendable receivables and conservative dated dividend payments; replay/tamper checks | Unsupported actions, fractional cash-in-lieu and brokerage settlement/reconciliation remain unavailable |
| Statistics | Descriptive/PSR/explicit-reference DSR/multiplicity/bootstrap/purge/PBO primitives; chronological and fixed-candidate walk-forward diagnostics | Separate protected fixed-runner source replay, frozen finite-family conditional bootstrap rule, irreversible family-lineage/cohort budgets, independent role approval and coarse reports are implemented. No genuine approved calibration, measured alpha or capital promotion is claimed |
| Research | Preregistered variants/attempts, retained failures, deterministic hypothesis templates, explicit bounded queue, source citations, genealogy references, full-text findings and operating reports; actual-data reference replay plus three finite action-aware jobs completed | No hosted/local model adapters, provider-quality evaluation, broad adaptive discovery or unattended adaptive research scheduler |
| Durability | PostgreSQL leases/fences/cancellation/recovery, final atomic result acceptance, append-only definitions/history, budget reservations/unknown spending | General production hardening and long endurance tests remain unqualified |
| Risk/protocol | Cash/exposure limits, leveraged defaults off, reservation/partial-fill/cancel/unknown protocol primitives | Durable internal-paper sleeve/house attribution, target netting, shared orders, partial fills/fees, reservations, cancellation, splits/dividends, dated factor/stress risk, equal/inverse-vol/minimum-variance/ERC allocation and versioned event receipts are implemented. Broker settlement/reconciliation and capital authority remain unavailable |
| Operator UI | Actual registry/catalog/research/results/knowledge/reports; read-only loopback Axum, escaping, Host/CSP controls; managed protected dashboard on port 8788 with verified process identity and bounded cleanup | Acquisition receipts and actual portfolio state are visible through restricted read models. No authenticated mutation, Internet hosting or production security claim |
| Operations | Private extracted PostgreSQL, explicit start/resume/stop/status/reset, bounded worker lifecycle, dump+artifact backup/restore proof | A separate SCRAM cluster and pinned-executable rootless mount/PID/network sandboxes implement a tested local research boundary. Host operator/root remain trusted; no cgroup availability qualification, system service, remote deployment or protected disaster-recovery acceptance |

## Recorded verification

`./scripts/test` is the canonical local verification entry point. It runs formatting; Clippy with warnings denied; unit/document tests; real PostgreSQL transactional and deterministic lease-expiry tests; actual nonsuperuser role-denial checks; independent NumPy/SciPy numerical cases; an independently calculated exact multi-instrument reference; workflow HTTP checks; and a real database/artifact restore proof. Unit-only Cargo runs intentionally ignore the database tests; the canonical script subsequently executes all eight explicitly. They are not skipped in the full suite.

The first complete full-suite pass was followed by calendar/knowledge/walk-forward expansion and additional accounting tests. Final terminal receipts and exact source hashes are recorded in [verification evidence](VERIFICATION.md). Earlier failures, including tagged i128 result deserialization and the initial failed result-page smoke, are resolved by exact string wire amounts and the end-to-end regression. Those failures are not erased or relabeled as successful earlier runs.

## Decisions and deliberate limits

The code uses a narrow custom pure Rust research kernel to exercise the planned temporal and financial contracts. The later [engine-fit receipt and ADR](ENGINE_FIT.md) execute six bounded custom fixtures and inspect installed tools against primary API documentation. LEAN/Nautilus comparative execution remains unrun; full production adoption remains unresolved. This prototype is not evidence that a custom engine is the best full production choice. Extending its scope needs that decision and independent review.

Financial wire values are integer micro-unit strings (`backtest-result/2`, and version 3 inside action-aware reports) to preserve i128 exactly across JSON consumers and tagged event decoding. Financial arithmetic is checked integer arithmetic; indicators/statistical diagnostics are f64 and are not promised bit-identical across all CPU/compiler/platform combinations. Run receipts pin executable and lockfile identities for the local environment.

The ordinary development profile retains a shared-host trust boundary. The separate protected profile has authenticated research/operator/validator identities, private seal storage, fixed source replay and real namespace isolation. Research cannot read private data, approve its own request, modify the installed runner, replace the database socket or reuse a spent family/cohort. The host operator, database owner, root and kernel remain trusted; separate human scientific review and real calibration cannot be manufactured by the implementation. No confirmation report grants live capital.

No financial profitability, investment recommendation, independent market-data quality qualification, real-model quality, forward-paper performance, live trading or deployment acceptance is claimed. Zero eligible strategies and zero authorized live capital are the current enforced outcome.

## Follow-up implementation evidence

The new contracts are documented in [feeds](FEEDS.md), [protected confirmation](VALIDATION.md), [portfolio management](PORTFOLIO.md), and [protected operations](../operations/PROTECTED.md). The canonical script explicitly executes every ignored PostgreSQL test, independent portfolio numerical checks, new HTTP routes, actual SCRAM/namespace denial checks and sandboxed private synthetic replay. Its new terminal receipt is recorded separately from the earlier foundation verification in `V2_VERIFICATION.md`; a focused test pass is not substituted for that complete receipt.

The V2 canonical run passed on December 1, 2026: 58 ordinary Rust tests and all 7 real PostgreSQL tests, independent statistical/portfolio oracles, expanded HTTP/restore proof, 15 actual isolation checks and the sandboxed private replay journey. See [the preserved V2 receipt](V2_VERIFICATION.md). That campaign made no provider calls.

The later [V3 canonical run](V3_VERIFICATION.md) passed 82 ordinary Rust tests,
all 8 real PostgreSQL tests, 24 launcher tests, 12 protected-web tests and the
complete numerical, HTTP, restore and actual isolation stages. Separately, two
authorized real free-IEX acquisitions consumed 11 requests; the six-month SPY
dataset contains 127 complete daily bars and two captured actions. A reference
replay and three preregistered research jobs completed under captured-only
coverage, all unqualified. Both local profiles were preserved and the protected
dashboard completed actual start/stop/restart and HTTP checks. No brokerage
actions, scientific calibration or live eligibility followed.
