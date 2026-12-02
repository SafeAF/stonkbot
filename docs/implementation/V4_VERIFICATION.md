# All-phase V4 verification

This release adds bounded executable paths across phases 0–8 to predecessor
`77d7d4c809833669e17c96572fa6c5e440b43f51`. The
[implementation inventory](V4_STATUS.md) distinguishes implemented behavior,
remaining software capabilities and external acceptance gates. No test result
establishes profitable strategies, genuine independent scientific approval,
adequate prospective broker operation or capital authority.

## Final canonical receipt

`bash scripts/test` passed on December 2, 2026 UTC (December 1 locally), in
191.324 seconds with exit status zero. The
[terminal receipt](evidence/v4-20261202T034248Z/RECEIPT.json),
[full log](evidence/v4-20261202T034248Z/canonical.txt) and
[source manifest](evidence/v4-20261202T034248Z/SOURCE-MANIFEST.json) are retained.

| Identity | SHA-256 |
|---|---|
| Final source manifest | `987516f4e12b03bf398601468e44356fb653cc210c7f7129b0eb442d5020feab` |
| Loaded executable | `6cd2f5c2261a99d2e31ea717da870db42498d7f4cb76385883df4c83d21a04e2` |
| Terminal log | `3d0d8418e498199ca56732393cc8ee2288e98b3b1469341dc754574193592f39` |

The manifest covers tracked and new nonignored implementation/configuration/test
files; documentation and Markdown are excluded. The before/after manifests
matched. Subsequent changes are documentation and operating evidence only.
The command received a clean environment without provider credentials.

| Verification stage | Terminal evidence |
|---|---|
| Formatting and lint | Workspace formatting and all-target Clippy with warnings denied passed. |
| Rust | 131 ordinary tests passed. All 16 database tests omitted by the ordinary run subsequently executed and passed serially against the dedicated local PostgreSQL test database. |
| Permissions and bounded search | Existing role denials; 68 actual program-permission connections; nine SQL and one native knowledge-query probes passed, including the original long-token input, all four bounded indexes, retained-content hashes and new-record byte limits. |
| Scientific bridge | 225 actual connections covered 49 negative/pending requests and 12 held requests. Inspection preserved protected history. No positive qualification was created. |
| Evidence workflow | A fresh 200-world preregistered CLI calibration spent one execution debit; eight binomial interval endpoints matched an independent Python Decimal oracle. Temporal, rights, revision, JSONB round-trip, prospective-monitor and feature checks passed. Calibration remained INCONCLUSIVE. |
| Numerical references | Independent statistical, exact multi-instrument accounting and portfolio-allocation references passed. |
| Launcher controls | 59 Python tests passed: 24 data-launcher, 12 protected-web, six capability-profile, 12 broker-launcher and five backup controls. |
| End-to-end runtime | Full smoke journey, development restore, 28 actual protected HTTP requests and all eleven program views passed. Mutation, hostile Host and unknown route checks returned their expected denials. |
| Isolation | Actual SCRAM/bubblewrap research checks and four broker/live-broker/model/source capability-profile invocations passed. The two broker invocations used distinct credential allowlists and synthetic keys only. |
| Protected confirmation | Once-only synthetic replay, historical executable identity, denied duplicate/cancel/bypass paths and late-lineage holds passed. Reports stayed INCONCLUSIVE or INVALID and live-ineligible. |
| Recovery and health | A new protected package restored twice in a separate stopped SCRAM/no-TCP cluster; all table, sequence, artifact and runner fingerprints matched. Doctor reported schema 26, healthy web, no running campaigns, no queued jobs and zero execution lanes. |
| Engine fit | Six bounded custom-kernel fixtures passed. Comparative LEAN/Nautilus execution remains explicitly UNRUN; production engine adoption remains unresolved. |

The canonical protected package is `canonical-20261202034445-673669`, with dump
SHA-256 `8adf7f0f7c4c4399fea12b1911f456f13074c81eb8f04c210b089448a7275a66`.
Its dual restore matched 62 user tables, three sequences, 655 rows, 260 selected
artifact files and eight historical installed runners. The table/sequence
fingerprint document hash is
`0cb13ea55c1730e681690403ae7de714445bd689ac1e2206bbb0bcdf00869ede`.
The isolated cluster stopped; original runtime roles and credentials were not
imported and the original authority was not replaced.

## Separate operating evidence

The [operating receipt](evidence/v4-operations-20261202T033501Z/RECEIPT.json)
records these actual protected-profile commands under the earlier successfully
verified executable
`9a39606cdb200239b65207ba58597ca698017b7c5eba9db885f9c56e7fba115d`:

- A complete generated-data research cycle registered the hypothesis, packet,
  campaign and all three trials before running them. Its exact repeat returned
  the original report with no new attempt. Synthetic instrument evidence made
  no real-asset exposure or capital claim.
- Three preregistered exploratory trials completed on the retained 127-bar free
  Alpaca IEX SPY dataset with explicit captured-only action evidence. No model
  received the data, and no scientific or capital status changed.
- A distinct fresh 200-world synthetic calibration produced
  `INCONCLUSIVE_DECLARED_RATES_NOT_ESTABLISHED`; its independent eight-endpoint
  Decimal oracle passed. Its one-time debit and result remain retained.
- One read-only Alpaca paper `GET /v2/account` returned HTTP 200. The response
  indicated ACTIVE and no account/trading suspension flags. Sensitive account
  identifiers, balances and source values stayed in owner-private artifacts.
  No account lane, activation, order or human signing authority was created.
- A bounded weekly metadata synthesis recorded 18 findings without provider
  calls, omitted findings or profit-ranked adaptation.

One key-free BLS request also succeeded and preserved its raw response before
normalization failed on the API's documented missing-value marker. The final
normalizer preserves exact `"-"` as missing, retains the period and quarantined
footnotes/marker, leaves zero intact and rejects malformed/nonfinite values.
This follows [BLS's missing-data documentation](https://www.bls.gov/bls/bls-handling-of-missing-data.htm).
The fix has a synthetic regression and a separate read-only review.

The [offline recovery receipt](evidence/v4-bls-recovery-20261202T034621Z/RECEIPT.json)
binds the original capture artifact, debited request, raw hash and capture time
to the final executable and imported temporal dataset. Twelve periods were
retained, including one explicit missing observation. Additional HTTP requests
were zero; the complete source-request history fingerprint stayed identical.
The original failed normalization remains failed. The recovery is explicitly
`actual_transport:false`, with operator-declared import time linked to the
retained native capture, and is not relabeled as a new successful fetch.
All observations remain capture-only, AI-use denied and live-ineligible.
An immutable recovery proof was also published to the protected research store.

## Preservation, failures and limits

The pre-upgrade protected and development backups were actually restored and
checked separately; see [evidence verification](EVIDENCE_VERIFICATION.md).
The [final preservation receipt](evidence/v4-preservation-20261202T034710Z/RECEIPT.json)
verifies every original protected reservation (10 of 10) and pre-upgrade
knowledge record (nine of nine) by its original row hash. New evidence increased
those totals to 14 and 24 respectively; no old row was replaced. The
[development process proof](evidence/v4-preservation-20261202T034710Z/DEVELOPMENT-IDENTITY.json)
checks the exact managed arguments, owner and loaded `/proc/PID/exe` bytes.
Both development and protected dashboards serve the final executable, on ports
8787 and 8788.

After the offline BLS recovery, package `post-all-phases-20261202034712` captured
the final state. Its dump hash is
`1d64812a4fb3d0902616d9c082d46413c4a8da9dfbce33557569931e76572895`.
Its separate dual restore passed for 62 tables, three sequences, 656 rows,
264 artifact files and eight installed runners. The table/sequence fingerprint
document hash is
`37217e3f52fbb7996f68088d057b23a89451de9d73382357484385c6fa925b15`.
The isolated cluster stopped, original runtime roles were not imported and the
original authority was unchanged.

Additive migrations 13–26 preserve prior identities and histories. Migration 23
retains its originally applied bytes; the later model-request authority uses
additive migration 25. Migration 26 rebuilds bounded search indexes without
rewriting historical knowledge content and uses NOT VALID byte-limit constraints
to preserve historical rows while enforcing new writes.

An [earlier full pass](evidence/v4-20261202T033109Z/RECEIPT.json) covered the
pre-BLS-fix source. A separate [initial canonical failure](evidence/v4-20261202T033037Z/RECEIPT.json)
stopped at Clippy's needless-borrow error; later stages did not run in that
receipt. The one-line fix preceded both complete passes. These records remain
separate and have not been relabeled.

Earlier focused failures are also retained: the first calibration's JSONB
identity error consumed its debit; a fresh corrected plan used disjoint seeds.
An invisible host PostgreSQL PID inside a restricted namespace caused a failed
test-cluster startup; WAL recovery preserved the cluster, and launchers now
refuse that ambiguous state. Protected operator-store initialization needed a
separate namespace from legacy diagnostic files. Research-cycle fixture
contract mistakes, the pathological unbounded knowledge index and test denial
wording were corrected before the canonical runs. The real BLS parser failure
and its offline recovery are recorded separately above.

No production deployment, external model inference, human key installation,
capital grant or order was performed. No genuine independent review or future
forward-performance period can be supplied by synthetic software checks.
Continuous streaming strategy operation, audited account/session handoff,
advanced orders/shorts/margin/derivatives, original macro vintages, richer source
pipelines and additional strategy/statistical families remain the explicit
software inventory in [V4 status](V4_STATUS.md).
