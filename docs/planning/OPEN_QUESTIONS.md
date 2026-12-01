# Open questions and operator decisions

Status: unresolved, 2026-12-01. None prevents delivery of this planning package. They gate the specific future work indicated below. No answer, silence or elapsed time is approval.

| ID / owner | Decision needed | Proposed default / blocking phase |
|---|---|---|
| O1 / operator | Personal individual activity or Kerrco business/organizational use? Any other people's capital/report distribution? | Private own-capital research only; establish actual legal/license classification before acquiring data. This plan does not authorize regulated business expansion. G1/G7 |
| O2 / operator + provider | First data provider/product, exact history/action/PIT/retention/non-display/cloud/model rights and spending envelope? | One daily SPY/IEF slice; evaluate Alpaca first and Massive alternative; no purchase selected. G1B |
| O3 / operator + rights holder | FRED/ALFRED permission for this AI-related platform, or qualified direct-source alternatives? | FRED workflow disabled pending documented permission/clarification; macro unnecessary initially. G8 |
| O4 / independent scientific reviewer + operator | Estimand/benchmark, economic minimum effect, valid null/dependence model, error/confidence/power targets, evidence horizon, family/look/calibration policy? | Zero protected access/promotion until approved. Finite frozen confirmation, no generic Sharpe/trade-count threshold. G3 |
| O5 / engineering reviewer | Adopt NautilusTrader/LEAN versus maintain narrow custom Rust kernel after fit spike? | Small Rust authority proposed; freeze fit ADR before broad custom implementation. G2A |
| O6 / operator | Accept initial USD/whole-share/long-only cash/regular-session/daily cadence and research-only leveraged/inverse funds? | Yes as proposal, no live authority. Other capabilities separately gated. G0/G2 |
| O7 / operator | Actual capital ceiling, loss/drawdown/frequency/liquidity/freshness/price bounds, emergency actions and attention hours? | Live capital zero; do not invent risk numbers. Paper values need explicit policy. G5/G7 |
| O8 / operator + broker | Live broker, dedicated account exclusivity, current official access/auth renewal/rates/sandbox/order/reconcile/data terms? | Internal then Alpaca paper; Schwab unresolved, not mandatory. G5/G7 |
| O9 / operator | Hosted/local models and licensed data disclosure, token/money budgets, approval to run quality/calibration calls? | Mock/template/no-provider operation; no paid inference authorized. G4 |
| O10 / operator | Resource reservations, backup location/encryption/license rights, RPO/RTO, alert channel, independent review availability? | Existing host bounded workers, local private UI; no VPS/infrastructure provisioned. G1 onward |
| O11 / operator | Signing-key custody/recovery, trusted display method, separated execution host administration? | Separate trusted control and independently verified artifact bytes; no signing credentials created now. G7 |
| O12 / operator | Is useful research-only operation sufficient if evidence/maintenance never warrants live? | Yes; zero allocation and informative rejection count as successful outcomes. Every phase |

## Highest-risk assumptions and resolution experiments

Data rights and original availability may be the limiting resource, not CPU. Resolve through one exact feed/entitlement contract and bounded real-data audit; never hide corrected-history limitations. Custom accounting/execution maintenance may exceed a one-person budget; resolve with the Phase 2 adoption fit cases before expanding code. LLMs may add little beyond templated variants; compare informative findings/citation quality/cost against deterministic research before scaling models.

Historical data and model pretraining may defeat the notion of a fresh lockbox; prospectively freeze and observe, allowing time to remain the limiting factor. Null-program calibration covers simulator classes only; independent scientific review must challenge those classes and avoid pretending it certifies all financial markets. Single-operator live incident support may be impractical; paper-only remains the default exit path.

All defaults selected without new operator guidance are proposals enumerated in [vision](VISION.md) and [decisions](ARCHITECTURE_DECISIONS.md): initial SPY/IEF daily fixtures, narrow instruments/order semantics, no paid models, no live account/ceiling, Rust monolith/typed AST/PostgreSQL manifests, finite confirmation and delayed execution boundary. No plan decision substitutes for future human capital authorization.
