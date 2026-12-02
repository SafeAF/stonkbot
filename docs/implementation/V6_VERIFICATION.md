# Causal observation replay verification

This December 2 increment extends predecessor
`e6167d7e2393e95bd52f1a3b407b909202b14285` on local `main`. The
[plan](V6_PLAN.md), [contract](OBSERVED_REPLAY.md) and [status](V6_STATUS.md)
distinguish implemented software from prospective operation and acceptance.
No external provider/model request, order, activation, rights renewal,
service/timer installation or deployment was performed.

## Complete canonical result

`bash scripts/test` passed in 280.362 seconds,
11:45:44–11:50:24 America/Denver on December 2, 2026
(18:45:44–18:50:24 UTC). Retained evidence includes the
[terminal receipt](evidence/v6-20261202T184544Z/RECEIPT.json),
[full log](evidence/v6-20261202T184544Z/canonical.txt) and
[source manifest](evidence/v6-20261202T184544Z/SOURCE-MANIFEST.json).
All 145 implementation files remained unchanged; the manifest excludes
documentation. Provider credentials were not forwarded. All 27 earlier
migration sources remained byte-identical.

| Identity | SHA-256 |
|---|---|
| Implementation manifest | `954aab789b9f4cbebfc32d2aeaab082bc3e819942e28255c8da10795e80b52b8` |
| Actual executable | `a6747486bd0721cfaf2905dacd6135108b680f82e264d167110e2e7af313c433` |
| Terminal log | `902e9ff5d9e17bed49b4be521d092bd9c6870a1fbeefc11422cea7ab6968c3bf` |
| Additive migration 28 | `6842813ae626e7b7ceb8cc8853b0f88c367f953e8c3009b79fb6c5c87e486d5c` |

| Stage | Terminal evidence |
|---|---|
| Formatting/lint/Rust | Formatting and all-target Clippy with warnings denied; 165 ordinary Rust tests and all 18 actual PostgreSQL tests passed. Database tests were ignored by ordinary execution and explicitly executed serially afterward; none remained unrun. |
| Causal versions and decisions | Seven reducer and nine replay tests cover exact OHLC/volume, strict equality and conservative seconds, late completion/revisions, conflicts/duplicates, non-epoch session anchors, partial tails, adjacent session warmup reset, gaps, numerical blockers/recovery, unavailable allocation symbols, stale/error signals, prefix stability and sparse-calendar resource refusal. |
| Independent oracle | A separate Python integer/Decimal prefix-scan reference matched five cases, 64 decisions and 170 versions. It compares complete timelines, snapshots, signal truth, allocations and identities, including sample volatility on a ready history, revision/overflow chronology, equality conflicts, adjacent sessions and the diagnostic work bound. It does not call the Rust normalizer. |
| Actual replay CLI/SQL | 51 actual SQL checks and native CLI calls passed: frozen ignored/observation receipt prefix, independent raw normalization, revision signal flip, exact repeated results, later-frame exclusion, cached-source corruption refusal, cached-rights expiry refusal, invalid calendar rejection before persistence, owned-attempt cleanup, principal stamping, immutable rows and broker/model/source/ingest/web read/write/role-switch denials. All fixture values are explicitly synthetic. |
| Existing safeguards | 80 program-permission connections, nine SQL plus one native bounded-knowledge probes, and 297 scientific-bridge connections passed. The latter retain 73 negative/pending requests and 20 holds; no positive qualification was created. The fresh 200-world workflow remains INCONCLUSIVE, with one irreversible execution debit and separate cached reuse. |
| References and launchers | Existing exact financial/statistical/portfolio references and six custom-engine fixtures passed. All 69 Python launcher tests passed: 24 data, 12 protected web, six capability, 13 broker, nine stream and five backup. Comparative external-engine execution remains UNRUN. |
| Integrated runtime | Smoke and disposable development restore, 28 protected HTTP requests, actual SCRAM/bubblewrap isolation, four capability-profile invocations, historical-runner/once-only/late-lineage checks and isolated protected backup restoration passed. |

Software tests and the separate source review establish bounded structural
behavior. They do not establish genuine methodological independence, real
source correctness, external provider quality, scientific acceptance or
prospective strategy performance.

## Preserved state and restoration

Before migration 28, `pre-v6-20261202` passed an actual isolated dual restore:
66 tables, three sequences, 695 rows, 286 artifacts and nine installed runners.
The [pre-migration receipt](evidence/v6-pre-migration-restore.json) retains dump
SHA-256 `09b154c691e3598f83a9791bc4c7a3e78b215273fff182662980565380219767`.

Canonical backup `canonical-20261202184833-2231957` separately passed dual
restoration: 68 tables, three sequences, 772 rows, 330 artifacts and 11 runners.
Its dump SHA-256 is
`78440a76234e6765ca9ff6b1eea83c052f1d45496fb84c4da12ec97b22a92732`;
table/sequence fingerprint document:
`08908c4ea79d82f40b495a0a3d4940fe0bbc69a3583872b1ca2b6e653bfb9b87`.
Both isolated SCRAM/no-TCP clusters stopped. Original runtime roles were not
imported, the authority was not replaced and no budget was reset.

A fresh development backup independently restored one dataset and five accepted
results before migration/restart. The
[final preservation receipt](evidence/v6-preservation-20261202T185034Z/RECEIPT.json)
verifies all 45 selected original protected rows: 16 disclosure reservations,
three datasets, one source, 19 findings, two hypotheses, two campaigns, one
source request and one calibration debit. Those rows retain identical hashes;
four new explicitly synthetic disclosure reservations across the initial and
final passing runs increase the total to 20. The 47 selected records present
after the initial pass, including its two new reservations, also retain their
original hashes.
Both dashboards passed HTTP checks. The development loaded `/proc/PID/exe`
hash and protected installed identity match the canonical executable.
Protected schema version is 28, with zero stream connections/frames, observation
replay plans/results, execution lanes, queued jobs or running campaigns. Live
transport remains disabled. Actual protected stream status was read without
loading provider credentials or starting a connection.

## Review findings and remaining work

Source review found and fixed a UTC-grid assumption, adjacent-session boundary
selection, mid-computation rights checks, and calendar reconstruction missing
from the repeated-work bound. Final review also moved full reducer calendar
validation to registration, rejecting invalid alignment and nanosecond overflow
before persistence. A bounded harness type-inference compile error
was fixed before the frozen canonical run. The [initial full-suite pass](evidence/v6-20261202T183043Z/RECEIPT.json)
remains earlier evidence for its original source. After the registration fix,
the [intermediate canonical run](evidence/v6-20261202T183935Z/RECEIPT.json)
failed because its eight-second synthetic rights window expired before the
first replay completed; the [failed log](evidence/v6-20261202T183935Z/canonical.txt)
is retained. Permission enforcement correctly refused that replay. The fixture
now uses 45 seconds and closes only its own synthetic attempts in `finally`,
without refunds; its two earlier failed attempts were explicitly closed with
terminal records. The final fresh canonical workflow passed all 51 checks.
Focused 46-, 48- and 51-check receipts remain separate from canonical evidence.

This increment supplies retrospective signal replay only. Prospective schedules,
feed-to-paper/holdings parity, continuous broker trade updates, account/session
handoff, advanced assets/orders and endurance remain development/evidence work.
Independent human science and capital decisions remain external. No passing
software check is treated as financial profitability or live authorization.
