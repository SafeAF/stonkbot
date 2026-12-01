# Verification record — 2026-12-01

The implemented scope is the local research foundation in [STATUS](STATUS.md). Scientific, real-market, broker, host-isolation and live-capital gates remain unqualified.

Environment: Debian 12; Rust/Cargo 1.89.0; locally extracted PostgreSQL 15.20; Python 3.11, NumPy 1.24.2 and SciPy 1.10.1. No system PostgreSQL service or remote database was used.

## Completed checks

| Check | Result and scope |
|---|---|
| `cargo fmt --all -- --check` | PASS |
| `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | PASS |
| Workspace unit/document tests | PASS: 31 core + 3 adapter tests; no failing tests |
| Real PostgreSQL integration tests | PASS: 2 tests explicitly run after the ordinary Cargo invocation's 2 intentional ignores; no database test left skipped in the canonical suite |
| Runtime-role denials | PASS using actual nonsuperuser connections; web cannot mutate/read base tables, research cannot qualify or raise budget ceilings, neither can assume the administrator role |
| Independent numerical reference | PASS: seven NumPy/SciPy cases, exact seed replay, stationary-chain expectation/variance checks and invalid-input rejection; no calibration claim |
| Independent financial/replay reference | PASS: independently calculated multi-instrument integer cash/position/equity path agrees exactly with Rust |
| Full workflow | PASS: immutable import/Parquet verification, deterministic repeat, preregistered split/walk-forward, calendar audit, source excerpt checks including forged-excerpt rejection, bounded jobs, retained failed attempt, read-only HTTP pages and hostile-Host denial |
| Restore | PASS: actual custom-format database dump restored into a new disposable database; all registered datasets and accepted result references verified; original database untouched |
| Managed lifecycle | PASS: worker startup/stop, process-session persistence, repeated stop/resume, repeated resume of the existing exact process/port, unchanged registry and loopback health |
| Local documentation links | Checked separately with `scripts/check-docs` |
| Visual browser review | **UNRUN**: browser access host unavailable; no visual acceptance or screenshot claim |

The final canonical command is `scripts/test`. Its retained terminal output is [verification-2026-12-01.txt](evidence/verification-2026-12-01.txt). The [source manifest](evidence/source-sha256.json) records SHA-256 for every implementation/configuration/test file and the actual executable. The source-set digest is `f4f4f0a235137f6f0e7b9bc778282bddbd14c459ab7fb8fd3db5c52a3d669f1b`; executable digest is `e073e302adf7a78a98500e3f904062bf117500372fcfb410c2124437aba6d1ff`.

The final process-session/idempotence changes were exercised by separate focused lifecycle checks after the canonical pass. A final post-commit canonical rerun is retained locally at `.runtime/post-commit-verification.log`; inspect its terminal exit receipt rather than inferring a pass from this sentence.

Receipts: [synthetic workflow](evidence/smoke-receipt.json), [test restore](evidence/test-restore-proof.json), [development restore](evidence/development-restore-proof.json), and [development lifecycle](evidence/lifecycle-receipt.json). The operating synthetic profile has 1 dataset, 5 strategy versions, 7 registered experiments and 3 completed research jobs, with hosted AI and live execution disabled. These counts describe exercised software, not research significance or market profitability.

## Earlier failures and limits

The first end-to-end result page failed because tagged JSON events could not decode i128 money values. Exact integer string serialization and a full-range ledger round-trip test fixed the defect; subsequent full HTTP workflows pass. Earlier unused imports failed warnings-as-errors and were removed before the final passing suite. Delayed-arrival ordering, repeated volume-capacity use, stale job recovery, cancellation ownership and lease expiry during result publication were challenged and now have regression tests.

The command runner initially reaped background UI/worker processes after their shell exited. Separate sessions (`setsid`) now preserve those project-owned processes; stop/resume was tested across separate tool invocations. This is a local lifecycle fix, not a long-running endurance qualification.

No release/performance benchmark, framework executable fit comparison, long-duration unattended campaign, real provider/model evaluation, sealed holdout/null-power qualification, broker-paper run, production security review or human acceptance was performed. No such outcome is inferred from the passing local suite.
