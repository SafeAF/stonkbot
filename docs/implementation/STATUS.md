# Implementation and qualification status

Implementation authorized by the user's follow-up on 2026-12-01 after the architecture plan. The original planning-only assignment was completed first; the follow-up authorized local implementation. No remote deployment, provider spending, brokerage activation or capital action followed from it.

This is a substantial working local research foundation. The architecture's G1–G8 production/scientific gates remain unaccepted. Synthetic fixture and structural checks are preserved separately from real-data, model-quality, scientific, paper-broker, host-isolation and live-capital qualification.

| Area | Implemented locally | Remaining boundary |
|---|---|---|
| Architecture | 27 source-backed planning documents, ADRs, requirements, roadmap and adversarial review | Operator acceptance of scientific/operational choices remains separate |
| Data | Strict bounded JSON intake; immutable raw/normalized/Parquet objects; manifests, source-use/availability/action declarations; checksums, duplicates/overlap checks; explicit UTC calendar coverage | No licensed real provider acquisition, original vintages, instrument master, certified timezone/calendar service or integrated action stream |
| Strategy | Versioned typed AST, bounded expressions, warmup/missing semantics, no ambient capabilities | Narrow supported indicators/target sizing; not every proposed strategy family |
| Replay | Event clock, next eligible opening, adverse costs, simultaneous cash sizing, observed-volume proxy, delayed-data ordering, forced partial exits | Whole-share, immediate-settlement, action-free historical model; no stops/limits/shorts/margin/live parity qualification |
| Accounting | Checked exact double-entry/FIFO journals, split basis, dividend receivable/payment primitives, replay/tamper checks | Corporate-action market ordering and brokerage settlement/reconciliation not integrated |
| Statistics | Descriptive/PSR/explicit-reference DSR/multiplicity/bootstrap/purge/PBO primitives; chronological and fixed-candidate walk-forward diagnostics | No reviewed promotion policy, independent-trial estimate, sealed confirmation, adaptive null/power calibration or claimed alpha |
| Research | Preregistered variants/attempts, retained failures, deterministic hypothesis templates, explicit bounded queue, source citations, genealogy references, full-text findings and operating reports | No hosted/local model adapters, provider-quality evaluation, broad adaptive discovery or recurring research scheduler |
| Durability | PostgreSQL leases/fences/cancellation/recovery, final atomic result acceptance, append-only definitions/history, budget reservations/unknown spending | General production hardening and long endurance tests remain unqualified |
| Risk/protocol | Cash/exposure limits, leveraged defaults off, reservation/partial-fill/cancel/unknown protocol primitives | No durable real order gateway, broker reconcile, complete portfolio risk or capital authority |
| Operator UI | Actual registry/catalog/research/results/knowledge/reports; read-only loopback Axum, escaping, Host/CSP controls | No authenticated mutation, Internet hosting or production security claim |
| Operations | Private extracted PostgreSQL, explicit start/resume/stop/status/reset, bounded worker lifecycle, dump+artifact backup/restore proof | No system service installation, remote host or disaster-recovery deployment |

## Recorded verification

`./scripts/test` is the canonical local verification entry point. It runs formatting; Clippy with warnings denied; unit/document tests; real PostgreSQL transactional and deterministic lease-expiry tests; actual nonsuperuser role-denial checks; independent NumPy/SciPy numerical cases; an independently calculated exact multi-instrument reference; workflow HTTP checks; and a real database/artifact restore proof. Unit-only Cargo runs intentionally mark the two database tests ignored; the canonical script subsequently executes them explicitly. They are not skipped in the full suite.

The first complete full-suite pass was followed by calendar/knowledge/walk-forward expansion and additional accounting tests. Final terminal receipts and exact source hashes are recorded in [verification evidence](VERIFICATION.md). Earlier failures, including tagged i128 result deserialization and the initial failed result-page smoke, are resolved by exact string wire amounts and the end-to-end regression. Those failures are not erased or relabeled as successful earlier runs.

## Decisions and deliberate limits

The code uses a narrow custom pure Rust research kernel to exercise the planned temporal and financial contracts. The proposed LEAN/Nautilus executable fit benchmark and final adopt/build review have not been performed. This prototype is not evidence that a custom engine is the best full production choice. Extending its scope needs that decision and independent review.

Financial wire values are integer micro-unit strings (`backtest-result/2`) to preserve i128 exactly across JSON consumers and tagged event decoding. Financial arithmetic is checked integer arithmetic; indicators/statistical diagnostics are f64 and are not promised bit-identical across all CPU/compiler/platform combinations. Run receipts pin executable and lockfile identities for the local environment.

Database roles enforce connection privileges: the web connection cannot mutate research records; research cannot write qualification records or raise budget ceilings. All roles share a single host account/private local trust boundary. There is no OS-separated validator, private seal storage, trusted independent reviewer identity or signing key. A researcher cannot promote anything through this application because no qualification/promotion/execution path exists.

No financial profitability, investment recommendation, observed market-data quality, real-model quality, forward-paper performance, live trading or deployment acceptance is claimed. Zero eligible strategies and zero authorized live capital are the current enforced outcome.
