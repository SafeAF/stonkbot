# Stream and recovery verification

This December 2 increment extends predecessor
`a56b96aee0ed84f4dce4c8b842b4d77c341d6133` on local `main`. The
[plan](V5_PLAN.md) and [status](V5_STATUS.md) distinguish implementation,
qualification and remaining work. No external provider/model request, order,
activation, human key installation or service installation was performed.

## Complete canonical result

`bash scripts/test` passed in 259.817 seconds, 08:18:08–08:22:27 America/Denver
on December 2, 2026 (15:18:08–15:22:27 UTC). Retained evidence includes the
[terminal receipt](evidence/v5-20261202T151808Z/RECEIPT.json),
[full log](evidence/v5-20261202T151808Z/canonical.txt) and
[source manifest](evidence/v5-20261202T151808Z/SOURCE-MANIFEST.json).
Source remained unchanged; provider credentials were not forwarded. The source
manifest excludes documentation.

| Identity | SHA-256 |
|---|---|
| Implementation manifest | `cfaebb60815fb165fe637e76e1e4759005d8385875c315c072282249eca57c7a` |
| Actual executable | `c3dbb0841a6d5d47fb3b21e9378a60dfff3e8138e71657250cde9ba1a37d71a5` |
| Terminal log | `91bd86368df7d7fbe6a222877eedfc415881ac42c2ce3b2c8fb9f27ff4218af8` |
| Additive migration 27 | `420668278cb68712f1c3cd4be122cd23d072b4f4f8a3735877ac6e3bb4e417eb` |

| Stage | Terminal evidence |
|---|---|
| Formatting/lint/Rust | Formatting and all-target Clippy with warnings denied; 148 ordinary Rust tests and all 18 actual PostgreSQL tests passed. The latter were ignored by ordinary unit execution, then explicitly executed serially; none remained unrun. |
| Stream capture | Actual loopback WebSocket plus dedicated PostgreSQL: authentication/subscription, ping, original/revised bars, strict receive-time as-of replay, AI-right denial, direct SQL quota enforcement, metadata quarantine, crash debits and two-connection terminal/frame race passed. Six pure minute tests cover exact lexical prices, time boundaries, revision order and conflicts. |
| Paper recovery | Eight pure protocol/CLI tests plus actual PostgreSQL crash-after-fill/restart passed. Checkpoints bind account/client/range, native descriptor/body/status and committed execution/portfolio receipt chains. Unknown, partial cancel, page-budget resume, foreign/duplicate/regressing fills, forged cursor/scope and terminal reconciliation are covered. |
| Retained source recovery | Actual synthetic CLI journey: next-day capture time, exact proof reuse, current rights after cached success, six stable failure proofs, absent-object restoration retaining failure, FIFO/symlink/byte-limit denial. Complete original acquisition/request history fingerprints stayed identical; recovery added no debit. Legacy origin stays unverified. |
| Permissions | 80 actual program-permission connections; nine SQL plus one native bounded knowledge probes; 243 scientific-bridge connections covering 55 negative/pending requests and 14 holds. Inspection preserved protected history and created no positive qualification. |
| Inference/references | Fresh 200-world preregistered workflow, one execution debit, cached reuse and eight independent Decimal binomial endpoints; INCONCLUSIVE with scientific/live flags false. Existing statistical, exact accounting and portfolio references and six custom-engine fixtures passed. Comparative LEAN/Nautilus execution remains separately UNRUN. |
| Launcher controls | 69 Python tests: 24 data, 12 protected web, six capability, 13 broker, nine stream lifecycle, five backup. Real local synthetic children cover start synchronization, stop/reset, PID identity/namespace refusal and credential redaction. |
| Integrated runtime | Smoke and disposable development restore; 28 actual protected HTTP requests; research SCRAM/bubblewrap isolation; four capability-profile invocations; historical-runner/once-only/late-lineage workflow; isolated protected backup restore passed. |

Loopback market messages, offline lanes and fake paper reads are synthetic
software evidence. They do not qualify actual Alpaca WebSocket entitlement,
uninterrupted market coverage, real paper operation or scientific acceptance.

## Preserved state and recovery

Before migration 27, `pre-v5-20261202` passed an actual isolated dual restore:
62 tables, three sequences, 656 rows, 264 artifacts and eight installed runners.
The [metadata receipt](evidence/v5-pre-migration-restore.json) records dump hash
`435840f155a4db8a016e01ea76bec7a83fa7180a2c46d904ee50828387aae72f`.

Canonical package `canonical-20261202152145-701763` passed its separate dual
restore: 66 tables, three sequences, 695 rows, 286 artifacts and nine runners.
Dump SHA-256:
`59a711ddae37373ae38670aaa83642f371784899c222134d6ff0f9e925b8e5b0`.
Table/sequence fingerprint document:
`963b8f710c2f503a9ad09d05d5a9d59ac35ee3f500dd4625dce3a3aad7eccaf5`.
Both isolated SCRAM/no-TCP clusters stopped; original runtime roles were not
imported, the original authority was not replaced and no budget was reset.

A fresh development backup separately restored one dataset and five accepted
results before its migration/restart. The
[final preservation receipt](evidence/v5-preservation-20261202T152333Z/RECEIPT.json)
verifies all 43 original protected rows: 14 disclosure reservations, three
datasets, one source, 19 findings, two hypotheses, two campaigns, one source
request and one calibration debit. Only new synthetic disclosure reservations
increased that selected inventory; the original rows stayed byte-identical by
row hash. Both dashboards passed HTTP checks, and the development loaded
`/proc/PID/exe` hash and protected install identity match the canonical binary.
No stream was
started in the preserved runtime: stream connection/frame and execution-lane
counts remain zero. Protected schema version is 27, with no queued jobs or
running campaigns. The actual protected recorder status command also passed
without loading provider credentials or starting a connection.

## Retained failures and remaining gates

An early stream-wrapper fixture used nonprivate runtime directories and was
correctly rejected; fixture permissions were corrected before its pass. The
first stream PostgreSQL invocation omitted the required test URL and failed
before DB access; its explicit-target rerun and canonical test passed. The first
source-recovery fixture populated an uninitialized store; that retained failed
fixture and the corrected ordinary initialization are recorded in
[evidence verification](EVIDENCE_VERIFICATION.md). Focused lint/review findings
were fixed before the frozen canonical run. Failed, partial and reused evidence
have not been relabeled fresh or successful.

External stream authentication, prolonged ingestion, real paper recovery,
feed-to-strategy/paper parity, account/session handoff and independent human
scientific/capital decisions remain separate. No live or profitability claim
is inferred from this passing local software suite.
