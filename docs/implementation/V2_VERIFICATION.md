# Follow-up local verification — December 1, 2026

The complete canonical `scripts/test` run passed, exit 0, from 21:49:04 to 21:50:59 UTC
on December 1, 2026. This receipt is new evidence for the follow-up implementation;
it does not overwrite the earlier foundation's [verification](VERIFICATION.md).

- [Terminal receipt](evidence/v2-20261201/receipt.json)
- [Complete canonical output](evidence/v2-20261201/canonical.txt)
- [Exact source hashes](evidence/v2-20261201/source-hashes.json)

All 63 recorded source/config/test/fixture hashes matched after completion.
Executable SHA256:
`a9a7083aa6082295fe4a50f8ecba8848b088fb33c3ef7b517dec1fde172951d2`.
Source-manifest SHA256:
`490a9320acad4892008a394d825b5f89c233a623643fc797e6f77b5d919ac8d2`.
Canonical-log SHA256:
`c35e0cfc90f8b5dd064ccb5236dc86f0685a007d6b2163608245d108fb090070`.

| Stage | Fresh terminal result |
|---|---|
| Formatting / Clippy | PASS; all targets, warnings denied |
| Ordinary Rust tests | PASS; 45 core + 13 adapter tests |
| Real PostgreSQL tests | PASS; all 7 explicitly run: 2 foundation, 1 portfolio, 1 protected confirmation, 3 feed persistence/quota/fencing |
| Runtime database roles | PASS; actual nonsuperuser connections and denied mutations/impersonation |
| Statistical numerical oracle | PASS; 7 independent NumPy/SciPy cases and invalid-input checks |
| Portfolio numerical oracle | PASS; 12 comparisons for equal weight, inverse volatility, minimum variance and ERC, plus constraints/lagging/rejection |
| Workflow/accounting | PASS; independent multi-instrument reference, durable jobs and retained intentional failure |
| HTTP | PASS; actual catalog/research/results/reports/acquisition/portfolio routes under web role, Host/CSP policy and POST refusal |
| Database/artifact restore | PASS; 1 registered dataset and 4 accepted result objects restored and verified in a fresh disposable database |
| Namespace/SCRAM probe | PASS; all 15 real denial/connection checks |
| Protected source replay | PASS; sandboxed research/operator/validator journey, fixed private replay, wrong historical runner and global-flag bypass denied before debit, cached exact retry, family/cohort/lineage exhaustion, malformed-spec INVALID, cancellation, async daily refusal, late-lineage review context |

The 7 database tests are intentionally ignored in ordinary Cargo unit execution
and then **all explicitly executed** in the canonical script. None remains
unrun in this receipt. The protected software receipt has nonce
`282d5c53229c450887501458cd4ac434`; it records `actual_scram_and_bubblewrap=true`
and all calibration, market-claim and live flags false.

## Independent review and development failures

Separate agents reviewed implementation contracts and adversarial boundaries.
Their findings led to real fixes before the canonical run: a read-only socket
mount prevents fake-server replacement; synchronized full intraday intervals
prevent misleading sampling labels; database-wide provider reservations and
nondecreasing counters prevent per-request quota reset; family lineage and late
review holds preserve spent evidence; exact program/evidence matching prevents
cross-program calibration reuse; preflight and strict validator arguments
prevent an upgraded executable from wasting another runner's disclosure; and
anonymous descriptor options keep credentials out of process arguments.

Earlier focused failures remain part of development history: initial protected
initialization selected a database before creation; namespace-disable required
an explicit user-namespace flag; a privilege probe needed OID-based lookup;
in-progress Rust type/lint/port errors failed builds; an HTTP fixture attempted
a fee-bearing fill without an all-in reservation; and a repeat software policy
used a new review reference for an existing immutable identity. These were
corrected and rerun. They are not relabeled as earlier successful runs. Earlier
protected receipts and private diagnostic logs remain under the private runtime;
the canonical result above is fresh after the final fixes.

This was a local source/security review and synthetic qualification exercise,
not independent human methodological approval, a calibrated discovery campaign,
real-provider data-quality acceptance or a production penetration test. The UI
was verified through real HTTP; visual browser acceptance was not run.

## External inputs and retained limits

The user selected free data. Alpaca Basic/IEX is the first configured example;
Massive Basic is supported within its free historical/recency/rate limits.
No account was created, no credentialed provider request ran, no subscription
was purchased, no model request ran, and no broker order was submitted.

Acquired action snapshots still cannot certify action-free history; unknown or
action-dependent prices remain blocked from replay. Protected synthetic inputs
remain INCONCLUSIVE; no genuine complete-program calibration or independent
human scientific approval was supplied. Root, the host operator and database
owner remain trusted; malicious availability exhaustion, remote operations and
protected disaster recovery remain unqualified. There are no legacy qualified
records in this installation; importing arbitrary older scientifically qualified
clusters would require a separate evidence/upgrade review.

Portfolios are durable internal-paper accounts with exact event replay,
reservations, attribution, allocation and dated risk diagnostics. They do not
implement connected brokerage settlement, external statement reconciliation,
margin, short borrowing, FX or live authority. Web portfolio balances are labeled
as database head projections; `portfolio show/plan` checks full event replay.
No paper accounting or protected research claim confers capital permission.

## Post-canonical preservation checks

The preserved development profile resumed with additive migrations and the same
1 dataset, 5 strategies, 7 experiments and 3 completed jobs; live remained disabled.
Actual loopback GETs returned 200 for health, status, acquisitions and portfolios.
The backup taken before this follow-up restored successfully in a new disposable
database: 1 dataset and 5 accepted result objects verified. The protected profile
stopped, resumed and passed all 15 denial checks again without a reset. These are
separate post-canonical operating checks, not additions to the earlier canonical
terminal receipt. See [supplemental receipt](evidence/v2-20261201/preservation.json).
