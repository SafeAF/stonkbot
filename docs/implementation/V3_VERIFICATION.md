# Free Alpaca integration verification

This follow-up extends the preserved [V2 implementation](V2_VERIFICATION.md)
under the [V3 work plan](V3_PLAN.md). Its evidence separates authenticated free
data transport, synthetic software tests, source review and operating checks.
The complete final canonical `scripts/test` run passed, exit 0, from 22:57:45 to
22:58:37 UTC on December 1, 2026. All 71 recorded source/config/test hashes
matched after completion. This receipt does not overwrite the earlier V2 run.

- [Terminal receipt](evidence/v3-20261201/receipt.json)
- [Complete canonical output](evidence/v3-20261201/canonical.txt)
- [Exact source hashes](evidence/v3-20261201/source-hashes.json)
- [Actual free-data workflow](evidence/v3-20261201/real-data.json)
- [Exact archived-source audit](evidence/v3-20261201/normalization.json)
- [Preservation and dashboard checks](evidence/v3-20261201/operating.json)

Executable SHA256:
`8278bf1ea138277284d7521b42ef26aa4fd8fd5df32cc65b7ab8d998f32ed230`.
Source-manifest SHA256:
`cf5f2882eadea8b2bfba7c4908a5076b034455c8e160f2ccebbbc7d27e75b002`.

| Stage | Fresh result |
|---|---|
| Formatting / Clippy | PASS; workspace/all targets, warnings denied |
| Ordinary Rust tests | PASS; 52 core + 30 adapter tests |
| Real PostgreSQL tests | PASS; all 8 explicitly run, including operator-only immutable action review, evidence-bound replay and fenced jobs |
| Credential/backfill launcher | PASS; 24 offline tests, no real credentials or provider calls in tests |
| Protected web lifecycle | PASS; 12 offline identity, permission, health and cleanup tests |
| Database roles | PASS; actual nonsuperuser denials |
| Independent numerical checks | PASS; 7 statistical cases, 12 portfolio method/matrix comparisons, constraints and rejection cases |
| Workflow / HTTP / restore | PASS; independent multi-instrument reference, durable jobs, retained failure, web-role routes, Host/POST policy and fresh database/artifact restore |
| Actual isolation probe | PASS; all 15 SCRAM/filesystem/network/runner checks |
| Protected synthetic replay | PASS; historical-runner and argument bypass denials before disclosure, exact retry, family/cohort/lineage exhaustion, cancellation, INVALID cases and late-lineage hold |

The eight database tests are intentionally ignored in ordinary Cargo execution
and all explicitly executed later in the canonical script. None remains unrun
in this receipt. The sandboxed protected journey used nonce
`22246711bbd745debdf068a82d758092`; calibration, market-claim and live flags
remain false.

The first V3 canonical run also exited 0, but final source review then found
that raw provider numbers could be rounded by JSON floating-point decoding
before the exact fixed-point checks. Its original
[terminal receipt](evidence/v3-20261201/initial/receipt.json),
[log](evidence/v3-20261201/initial/canonical.txt),
[source hashes](evidence/v3-20261201/initial/source-hashes.json) and operating
receipts remain under `initial/`. That green suite did not establish the missing
precision property. Original-number regressions and a complete archived-source
normalization audit were added, and the entire canonical suite was rerun on the
final source. Earlier experimental receipts remain retained rather than being
rewritten as results from the final executable.

## Actual free-data operating proof

The user identified locally held `ALPACA_API_KEY` / `ALPACA_SECRET_KEY` values in
their startup file and authorized free data. The launcher parses only literal
allowlisted assignments without executing that file. Its mode was changed from
0644 to 0600; no credential contents were changed or copied into the repository.
Both canonical Alpaca environment names and these aliases are accepted, with
conflicting aliases refused without values. No account or subscription was
created or upgraded.

Two bounded authenticated IEX requests completed using 11 network reservations
in total:

| Request | Expected / observed daily bars | Missing | Captured actions |
|---|---|---|---|
| SPY + IEF, November 23–27, 2026 | 8 / 5 | 3 IEF intervals | 0; absence remains unknown |
| SPY, May 1–October 30, 2026 | 127 / 127 | 0 | 2 |

These bars use complete regular-session five-minute grids. Sparse IEX coverage
is retained as missing intervals. Complete rows do not independently establish
price accuracy, consolidated-market coverage, historical publication times,
security identity continuity or complete effective-date corporate actions.

The SPY acquisition produced a proposal with two supported captured events and
zero normalization blockers. An authenticated operator command recorded a
**mechanical captured-record review**, explicitly naming software review and
unknown completeness/identity continuity. Both completeness flags are false;
this is not independent human or statistical approval. Research cannot issue
that database review itself.

One frozen reference replay and three preregistered trend variants (windows
5, 10, 20) completed through the action-aware durable job path. All receipts
carry `qualified=false` and `live_eligible=false`. The reference ledger has two
ex-entitlements and one cash payment; one positive unpaid claim has a payable
timestamp beyond the last equity observation. No post-horizon cash was created.
No performance statistic is promoted as alpha or a recommendation.

The same completed acquisition was invoked through a finite one-request plan
twice. The retained database request count remained 11, proving that these
retries issued zero additional provider requests. This is bounded backfill
invocation support; no daemon, cron, moving date window or endless search was
installed.

The final exact-number parser also reassembled both acquisitions from all 11
archived accepted pages with zero network requests and no artifact changes.
The original normalized input, calendar, coverage and provenance hashes all
matched. An actual native completed-acquisition retry then returned successfully
with the request count still 11. A private value scan found no Alpaca credential
material in the public artifact store. These are exact normalization and secret
handling checks, rather than independent market-data quality qualification.

The actual dataset is
`dc2fca3740b485b654ffe96a4da2601ee554a3a4be45eeb425f29fcce345cfb7`.
Its captured-only action evidence is
`5e8e2a1cd82d355f891c852fb193d71e292c2b6086de11ee435545a5bf8012f0`.
The protected dashboard at **http://127.0.0.1:8788** shows the two datasets,
eight registered experiments and six completed jobs, retaining both the initial
and final-runner campaigns. The final campaign contains one reference replay and
three preregistered jobs. Its 11 actual routes,
including the full accepted action report, returned HTTP 200; foreign Host and
POST requests were denied. Idempotent start, complete descendant/listener
shutdown, database preservation and restart were checked on the real runner.
HTTP acceptance was exercised; visual browser acceptance was not performed.

## Preservation, review and remaining limits

The pre-change development backup restored successfully in a fresh disposable
database, verifying one dataset and five accepted results. The development
profile stopped and resumed with additive migration 0012 and exactly the same
one dataset, five strategies, seven experiments and three completed jobs.

The separate protected backup retains the database and both artifact trees.
All six saved file checksums match and its custom dump is readable. All six
pre-existing private disclosure rows still have exactly the same identities,
family/cohort bindings, states and fences. The protected backup was **not
restored**; protected disaster recovery remains unqualified. No reset or budget
refund was performed.

Separate agents reviewed source and boundaries. Findings corrected before the
canonical run include nested credential-field staging, non-Unicode credential
errors, reflected response credentials, core dumps, path-alias plan replacement,
oversized frozen plans, redundant queued stream identity checks, changed split
identifiers, cross-type provider ID collisions, conservative date-only payment
timing, and ambiguous pre-action observation arrivals. The actual PostgreSQL
test also caught a fixture role left NOLOGIN and a raw-versus-normalized decimal
comparison; both were fixed before the full run. The stricter audit required
the synthetic page exporter to decode canonical price strings exactly rather
than assuming integer-only fixture strings; its focused failure and fix preceded
the final full run. Two supplemental operating
harness invocations initially failed on a Python module-name collision and a
missing `pg_restore --file` option. Those harness errors were corrected; they are
not earlier successful operating evidence or failures of the canonical run.

Source review and synthetic tests are software evidence. They do not manufacture
independent human scientific review, a calibrated discovery campaign, genuine
unseen historical publication data or a qualified strategy. Date-only payment
availability is an explicit conservative research convention, not an observed
broker credit. Fractional cash-in-lieu, unsupported actions, external statement
reconciliation, broker settlement, shorts, margin and FX remain unavailable.
The existing prior-volume staleness rule can reject trades after long market
closures and remains a replay-model limitation. Portfolios remain durable
internal-paper accounts. Host operator, database owner, root and kernel remain
trusted. Zero eligible strategies and zero authorized live capital remain the
enforced outcome.

The actual source declaration permits private local storage and research and
sets AI use and redistribution to false. Raw market pages, action rates, keys,
private review files and runtime state stay outside Git. Public evidence retains
identities, counts, source hashes and software outcomes only.

No paid subscriptions, paid model calls, broker orders or live capital were
activated. Captured corporate actions do not establish complete action coverage,
original publication times, independent human validation or strategy quality.
