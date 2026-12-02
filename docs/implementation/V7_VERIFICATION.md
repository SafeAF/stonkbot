# Remaining-program integration verification

This December 2 increment follows local `main` predecessor
`be54bedd7c096276f12f4a9b060753556fb7f46e`. The [plan](V7_PLAN.md),
[status](V7_STATUS.md), [prospective contract](PROSPECTIVE_PAPER.md),
[paper observations](../operations/PAPER_STREAM.md), [source contract](RESEARCH_SOURCES.md)
and [complete capability inventory](ROADMAP_CAPABILITIES.md) retain the supported
scope and unfinished roadmap work. No actual provider/model request, order,
account activation, paid operation, rights renewal, service installation or
remote deployment occurred.

## Complete canonical result

`bash scripts/test` passed in **390.691 seconds**,
12:57:59–13:04:30 America/Denver on December 2, 2026. The fresh
[terminal receipt](evidence/v7-20261202T195759Z/RECEIPT.json),
[complete log](evidence/v7-20261202T195759Z/canonical.txt), and
[source manifest](evidence/v7-20261202T195759Z/SOURCE-MANIFEST.json)
are retained. All 170 implementation files remained unchanged during the run;
documentation is excluded from that manifest. Provider keys were not forwarded.
All 28 predecessor migration sources retain their exact content; migrations
29–31 are additive, and the test/protected migration checker verified stored SQL.

| Identity | SHA-256 |
|---|---|
| Implementation manifest | `eb492ebf60b5d3e5f9de31c98e11786434bd6c136cbe66cba5faff13b7ec75dd` |
| Actual executable | `cfd47373547054da987bc699242a9caf5cac7881eb2e476168830cf0f02ec20b` |
| Terminal log | `5263b4ac5d3d3453f8df70c11ee4672a44bc63f5314fa662dd029f0ae8c48eb0` |

| Stage | Fresh terminal evidence |
|---|---|
| Formatting, lint and Rust | Formatting and workspace/all-target Clippy with warnings denied; 186 ordinary Rust tests and all 20 actual PostgreSQL tests passed. Ordinary execution ignores database tests; the canonical command then executes every one serially. None remained unrun. |
| Prospective core | Seven tests cover shared-ledger replay, all-in reservations, partial fills, explicit zero-target exits, blocked/missed looks, expiry, delayed-prefix ordering, revisions, price/participation bounds and atomic risk denial. |
| Independent modeled fills | Separate Python Decimal recurrence matched 42 synthetic cases and 482 numerical/control checks. It does not invoke the Rust fill implementation to calculate expected results. |
| Prospective CLI/SQL | 82 actual SQL checks plus native CLI calls passed: predecision registration, concurrent gate, same-ledger reservations, exact restart, corrupt-source refusal, bad-clock/head rollback, exact integer/null-free schedules, role/immutability checks, broker isolation and expiry. A deliberately forged on-time unchanged-head receipt cannot cause later retroactive journal completion. The actual-clock journey models no fills; modeled fill arithmetic belongs to the separate core/oracle fixtures. |
| Private paper observations | Five pure tests and one actual PostgreSQL/loopback test passed, including text/binary protocol, account-preflight gate, permanent unknown attempts, append/end serialization, explicit UTC quotas, recovery linkage, same-lane handoff and actual role denials across all seven tables. The validation operator was present and tested. No native broker request or fill parity is inferred from loopback. |
| Exact sources | Four core and five adapter tests cover exact decimals, strict capture/revision selection, archive assertions, fixed-route transport and current rights. The independent Decimal oracle matched 25 cases and 43 features plus three negatives. The source CLI journey passed eight SQL checks and native import/merge/as-of/feature/expiry cases, with unchanged source-request history and zero transport/debits in that journey. A separate actual-PG mock transport test spends one explicitly synthetic shared SEC debit before its mock call and refuses duplicate reuse; it performs zero HTTP. |
| Prior safeguards | Existing protected scientific-bridge, permission, bounded-knowledge, evidence/calibration, source-recovery and observed-replay workflows passed. Their synthetic calibration remains INCONCLUSIVE; no genuine scientific acceptance was created. Existing five-case/64-decision/170-version observed oracle, exact portfolio/statistics references and six custom-engine fixtures passed. External-engine comparative execution remains UNRUN. |
| Launchers and runtime | All 83 Python launcher tests passed: 24 data, 12 protected web, six capability, 13 broker, nine market stream, four prospective, ten paper stream and five backup. Smoke/restore, 28 protected HTTP requests, actual SCRAM/bubblewrap denial probes, four capability profiles, historical-runner/once-only checks and full isolated protected backup restoration passed. |

These are bounded software and synthetic structural/numerical results. Same-team
source review is not independent human scientific acceptance. The new fill model
has no native execution parity, economic-quality or elapsed market performance
qualification. Actual source correctness and original publication remain unproven.

## Preserved state and restores

Before protected migration, `pre-v7-20261202` passed an isolated dual restore of
68 tables, three sequences, 772 rows, 330 artifact files and 11 installed runners.
The [pre-upgrade receipt](evidence/v7-pre-migration-restore.json) retains dump
SHA-256 `88317119dffa11d68de2b9ea909acd4bbc6aec60646dea679f65c057ffe8df28`.
A separate development backup actually restored its one dataset and five
accepted results before that profile was upgraded.

The fresh canonical backup `canonical-20261202200337-2767091` independently passed
dual restoration: **78 tables, three sequences, 813 rows, 352 artifact files and
12 installed runners**. Its dump SHA-256 is
`d1e709d27d5dc2fca5d60e1c2beaae877bf4bf5a4bfa0636ff606943e5f9c59b`;
table/sequence fingerprint document:
`f0372fe9da7fa4bc0cf2f737d18bc66eb35cb990b24227e7a7dbfa42fa18fb63`.
Isolated SCRAM/no-TCP clusters stopped. Original runtime roles were not imported,
existing authority was not replaced and no budget was reset.

The [final preservation receipt](evidence/v7-preservation-20261202T200520Z/RECEIPT.json)
verifies all **49 selected V7 predecessor rows** without changes: 20 disclosure
reservations, three datasets, one source, 19 findings, two hypotheses, two
campaigns, one source request and one calibration debit. The older 45 selected
pre-V6 records also retain their hashes. Two new explicitly synthetic disclosure
reservations from the fresh canonical check increase the current total to 22.

Both dashboards passed `/health` and `/program` HTTP checks. The development
loaded `/proc/PID/exe` and protected installed identity match the canonical
executable. Protected schema is 31, with zero queued jobs, running campaigns,
execution lanes, market/paper-stream connections, observed replay plans/results
or prospective model sessions. Native status commands loaded no provider keys.
Live transport remains disabled.

## Review corrections and remaining work

Bounded review found and corrected session-timezone quota resets, concurrent
model-versus-broker portfolio admission, SQL-null clock/schedule bypass,
cancellation lock cleanup, delayed-receipt fill ordering, source horizon checks
around budget/network waits and historical tick financial replay consistency.
Migration 31 tightens clock shapes without rewriting applied 29 or 30. Focused
71- and 82-SQL prospective receipts and earlier source checks remain separate
from this fresh complete canonical result.

The [capability inventory](ROADMAP_CAPABILITIES.md) records remaining software
in every phase: broader assets/orders/DSL, dated loss/drawdown and rolling
rate/liquidity controls, settlement and trading-session rollover, maintained
licensed source histories, adaptive calibration, analytics and production
endurance/incident infrastructure. Genuine forward evidence, real-model quality,
independent acceptance, key custody and human capital approval remain external.
No passing test authorizes capital or demonstrates profitability.
