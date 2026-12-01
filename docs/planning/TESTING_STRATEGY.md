# Testing and qualification

Status: future test design, 2026-12-01. No application tests have run: this assignment produced planning documents only. A passing focused fixture is evidence for that fixture, not a substitute for terminal receipts from every required phase check.

## Evidence ownership

Each phase freezes expected contracts, fixtures, permitted environment, canonical commands and required outcomes before implementation is accepted. Developer checks, independent reference checks, adversarial review, human acceptance, prospective paper observation and live qualification have separate receipts. Preserve PASS/FAIL/INVALID/INCONCLUSIVE/SKIPPED/UNRUN/REUSED and fresh versus reused evidence. A rerun appends to, rather than erases, failed evidence.

| Layer | Meaningful cases | Objective expected outcome |
|---|---|---|
| Unit/type | AST types, units, missing truth tables, indicator warmup, checked overflow, fee/scale/rounding | Hand-enumerated expected values/errors; no nonfinite or unknown input becomes approval |
| Accounting golden | Deposit/buy/fee/settle/sell/dividend and split example in [accounting](FINANCIAL_ACCOUNTING.md) | Exact journal balance, 1,023 final fixture cash, zero holdings/unsettled, conserved split basis |
| Properties | Generated supported trade/action streams, event duplication/reordering, reservations, replay | Exact conservation, unique economic applications, no overfills/oversells, stable canonical outputs within pinned runtime |
| Temporal data | Future poison, late revisions, date-only release, DST, holidays, early close, gaps, delisting, symbol reuse | Earlier decisions invariant to inaccessible future changes; explicit unsupported/incomplete verdicts |
| Fill model | No same-close fills, touched limit, gap stop, stop+target bar, partials, cancel/replace and halt | Match declared conservative rules, expose ambiguity, reject unsupported precision claims |
| Integration | Real target PostgreSQL roles/transactions, Parquet reader and publication crash, SQLx paths | Atomic publication, no dangling accepted manifests, privileges denied under actual hostile principal |
| Differential | Independent small Python calculation and compatible second engine | Explain every discrepancy in assumptions/numerics; expected ledger values independently derived |
| Security | Source prompt injection/XSS, malicious Python/code/artifacts, traversal, symlink/descriptor leaks, forged authority | No denied data/secret/capital access; validator resolves protected runner itself |
| Job/budget | Concurrent reservations, lease expiry, cancellation race, restart, provider timeout/billing unknown | No quota reset or stale completion; bounded retries/cost, durable failed/cancelled attempts |
| Statistical | Original-paper PSR/DSR examples, exhaustive PBO ranks/ties, Holm/BH/BY hand cases, bootstrap dependence | Qualified numerical agreement, correct domains/assumptions; insufficient sample is inconclusive |
| Execution faults | Lost submit ack, delayed/replayed fill, crash before/after send/commit, revoke during send, auth expiry | Preserve unknown reserve, no blind resubmit, current account fence and full reconcile before resume |
| Risk races | Two buys sharing cash, two sells sharing shares, protector+emergency exit, replace overlap | Conservative feasible-fill reserve; broker-verified reduce-only/OCO or confirmed cancel/reconcile before reduction |
| Recovery/endurance | Disk full, DB outage, worker exhaustion, offline providers, restore before late fill, many session boundaries | Fail-closed new risk, recover event prefix and current authority; restore does not resend historical outbox |
| Browser | Failed experiment/contradiction/report, denied promotion, uncertain P&L labels, cancel/restart, kill acknowledgment | Accessible accurate states; trusted signer independently displays canonical account/environment/capital |

## Reproducibility and leakage qualification

Pin code/build/dependencies/target, input hashes, policies, calendar/timezone, initial state, PRNG algorithm/seed, order/reduction rules and artifact canonicalization. Authoritative financial outputs must be exact; floats/statistical calculations use reviewed tolerances within supported runtimes. No universal cross-platform determinism claim without conformance evidence. Test randomized delivery normalizes into the same pinned event order, including ties and correction availability.

Leakage traps include future-return features, global normalization, future universe membership, labels spanning split boundaries, model warm-state across folds, date-only publication treated as intraday, and sealed metrics through errors/caches/logs/search counts. Expected outcome is deterministic exclusion/invalid evidence. A model noticing leakage is supplementary, not the control. Under actual `q-research`, attempt raw-file reads and alternate SQL/DuckDB/subprocess paths; an administrator's hypothetical assertion is insufficient.

## Null worlds and false promotion

Before autonomous discovery, qualify the full research/promotion program on independently controlled null worlds using the exact policy in [statistics](STATISTICAL_VALIDATION.md). Run the complete adaptive candidate generator, search budgets, cost/portfolio alternatives, all viewed feedback, validation and promotion. Do not test only the final winner or just a p-value function.

Include zero conditional-alpha processes with volatility clustering/tails, correlated assets and beta benchmarks, overlapping labels, missing/late data, realistic costs/calendars and leakage traps. Define “no signal” relative to information/benchmark: autocorrelated returns may contain actual predictability. Preserve every complete program attempt. Calibration seeds used in development cannot serve as unseen final acceptance evidence after tuning.

Preregister program-level false-promotion target, confidence, scenario scope, number of independent runs and stopping rule. Accept on the upper confidence bound, not an attractive observed rate; zero promotions gives `1-delta^(1/K)` under independent binomial assumptions. Multiple scenarios need simultaneous confidence allocation or a stated mixture claim. Register all final calibration versions/attempts and precommit a single attempt or allocate calibration uncertainty across redesigns, so fresh seeds cannot support qualification-until-success. State all-null evidence as a global-null simulator claim; mixed-null/alternative ground-truth cases are required before stronger false-discovery claims. No invented universal threshold or ordinary favorable early stopping. Positive-control injected signals need a separate preregistered power bound so rejecting everything is not mistaken for informative science. Success remains limited to the declared simulator classes.

Initially deterministic fixture/mock providers qualify structural behavior only. Enabling real models requires separate authorized spend and program-quality evaluation; model outputs are recorded artifacts rather than supposedly reproducible generations. Compare useful hypothesis quality, citation integrity, duplicate avoidance, informative disconfirmation and costs, never just selected backtest return.

## Broker and operational qualification boundaries

Use protocol fault fixtures where paper cannot reproduce live edge cases; report which cases are synthetic and which actually observed. Paper evidence does not establish impact/queue position/native live order guarantees. Initial live scope requires a dedicated account and one active gateway, verified price bounds/semantics, protected artifact identity, coherent state and a direct human broker procedure. Any real test order requires explicit scoped human authorization at that time; this plan authorizes none.

Endurance duration and workload derive from operational cadence and state transitions, with minimum coverage including full open/close/session-change, auth renewal simulation, crash/reconnect, budget rollover and backup/restore. Record test duration, events, resource bounds and uncovered cases. A calendar week of uptime alone is not sufficient. Before rearm after failure, repeat only affected checks plus required integrated gates; never broaden “pass” beyond the evidence actually collected.
