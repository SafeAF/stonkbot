# Resources, costs and capacity

Status: planning estimates, 2026-12-01; no spend authorized. Prices are observed public list prices only where cited in [data](DATA_ARCHITECTURE.md); other dollar values below are scenario inputs, not provider quotes. Capital and potential trading losses are excluded from operating expense and require independent human judgment.

## Measured environment and sizing assumptions

Observed workstation: Ryzen 7 5700G 8 cores/16 threads, about 58 GiB RAM, about 14 GiB available and 174 GiB disk free at inspection. Existing workloads consume much of the machine; do not allocate total installed capacity. Start one or two bounded workers, proposed 2 GiB each, plus measured catalog/DB/query headroom. No GPU is required. Local inference has no performance guarantee on this host and must not starve data/reconciliation work.

Dataset arithmetic assumes 252 regular sessions/year, 78 five-minute bars/session, 7 hourly/partial bars/session, 15 ETFs and 10 years where actually available. Daily rows = 37,800; five-minute rows = 2,948,400; hourly rows = 264,600. At an illustrative 64 compressed bytes/row the combined 3,250,800 rows occupy 208 MB decimal for one normalized copy. Raw payloads, corrections, more columns, manifests and scratch may multiply that substantially; a 5–20 GB bounded initial dataset allowance is prudent to measure, not a benchmark.

For scale, 1,000 instruments × 390 minutes × 252 sessions × 5 years = 491.4 million rows, about 31.45 GB at the same assumed encoding; three copies already approach 94.35 GB before raw/revisions/scratch. Tick data needs a representative pilot. Repeated experiment fill/trade/equity artifacts, not just input bars, can dominate storage; compact summaries plus retained minimal reproducibility bundles require a license-aware policy.

## Throughput model

Count an experiment precisely: one parameter assignment × one data/split execution, with validation folds/bootstrap/search separately charged. One five-minute 15-ETF 10-year replay processes about 2.95 million instrument-bars. Suppose a measured implementation eventually takes 30 seconds and writes 5 MB per simple run. These are illustrative assumptions to replace with Phase 2 benchmarks.

| Runs/day | Serial run time at 30s | Two-worker ideal time | New output at 5 MB/run | 30-day output |
|---:|---:|---:|---:|---:|
| 20 | 10 min | 5 min | 100 MB | 3 GB |
| 100 | 50 min | 25 min | 500 MB | 15 GB |
| 1,000 | 8.33 h | 4.17 h | 5 GB | 150 GB |
| 5,000 | 41.67 h | 20.83 h | 25 GB | 750 GB |

At five minutes/run rather than 30 seconds, multiply times by ten. A 10-fold evaluation plus 1,000 bootstraps is not “one free experiment.” Budget CPU seconds, rows, memory, artifact bytes and statistical trials separately. Thousands/day would exhaust current free disk rapidly and may be scientifically counterproductive; require measured value, retention and capacity before scaling. Ideal parallel time ignores I/O contention and shared-machine load.

## Operating scenarios

Assume optional backup cost B = $10/month and optional small private VPS V = $15/month as placeholders, to quote before buying. For incremental workstation energy, assume an extra 100 W at $0.15/kWh: 2 h/day ≈ $0.90/month, 8 h/day ≈ $3.60, continuous ≈ $10.80. These are incremental power/rate assumptions, not measured host consumption; cooling, wear, hardware purchase and labor are excluded.

| Scenario | Resource envelope proposal | Monthly arithmetic / limitation |
|---|---|---|
| Initial development/offline fixtures | Existing host, 1–2 workers, 5–20 GB working allowance plus backup | $0 hosted AI/data required for fixtures; licensed real data adds selected plan. Energy + B if bought. Labor dominates. |
| Small continuous daily research | 20 simple runs/day, 2–4 GiB bounded workers, limited histories | Free qualified source if rights/coverage suffice, otherwise e.g. $29–$99 observed data tier + B + energy + optional LLM. Not all tiers satisfy the desired history. |
| Hundreds/day | 100–500 measured simple runs, 4–8 GiB research allowance subject to available RAM | Data cost does not necessarily scale per local replay; output/validation compute does. $99 + B + $3.60 + optional LLM is an illustrative consolidated-data scenario. |
| Thousands/day | 1,000/day reference workload, more disk/retention and benchmark proof | Same subscription assumption may apply, but 150 GB/month output and validation multipliers dominate; hardware expansion cost unquoted. No reason to scale absent informative findings. |
| Internal/external paper | Modest CPU, persistent state, qualified live feed, optional private VPS | Internal paper adds no brokerage requirement. External paper documented free at Alpaca, market-data entitlements separate. Example $99 data + B + V = $124/month before AI/energy; not a required plan. |
| Restricted live, later | Separate execution host/VM, reserved RAM/storage, reliable feed, independent monitoring and backup | Example $99 data + $30 execution-host placeholder + B + V = $154/month before AI, energy, broker/exchange fees, capital or loss. Business/pro status may materially increase data cost. |

Individual tiers are not transferable business quotes; see [data rights](DATA_ARCHITECTURE.md). A Business alternative is $2,499 + B + V = $2,524/month before AI/energy/fees, with a different feed contract. Resolve operator classification before budget acceptance. [Official cards](https://massive.com/stocks). License-end deletion rules also preclude assuming a brief subscription buys a permanent archive. Databento history/exchange entitlements are request/dataset-specific and excluded until quoted. FRED is not admitted for the intended AI-related use without rights resolution. Schwab fees/API permissions are unverified here.

## LLM and human cost

Use no paid inference by default. Provider abstraction must continue useful deterministic work without a subscription. Let I and O be total daily input/output tokens and rI/rO be independently maintained USD/million-token rates; monthly model cost is `30 × (I*rI + O*rO)/1,000,000` plus tool/cached/other fees. Rates below are illustrative, not a current model price.

At 20 calls/day, 8,000 input and 2,000 output tokens/call, I=160,000 and O=40,000. With hypothetical rI=$1 and rO=$5, cost=$0.36/day or $10.80/month. At 200 such calls/day, $108/month; at hypothetical $5/$25 rates, multiply by five. One LLM call per backtest is unnecessary. Reserve worst-case charges and cap call count/outputs; tokens for long source documents and retries can dominate. No model has been selected and no price-based provider recommendation is made.

Planning effort ranges, not promises: Phase 0 operator/reviewer acceptance 1–2 weeks; P1 2–4; P2 4–8 plus adoption spike; P3 4–8; P4 3–6; P5 3–6 engineering weeks plus prospective evidence time; P6 3–6; P7 4–8 plus broker/legal/operational gates; P8 unbounded and optional. These assume focused experienced development with review and tests; part-time one-person work can take much longer. Statistical sample adequacy and future regimes cannot be accelerated by coding agents. Budget explicit operator review/incident/restore time, not just API charges.

Reestimate at every phase using measured ingest size, replay time, artifact growth, validation cost, model quality per dollar, licensing classification and operator burden. No profitability assumption offsets these costs.
