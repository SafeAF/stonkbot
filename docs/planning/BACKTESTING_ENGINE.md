# Authoritative backtesting and replay

Status: proposed, 2026-12-01. Build/adopt choice is provisional pending the Phase 2 fit gate. Reference strategies test machinery and do not establish profitability.

## Build versus adopt

Official upstream repositories were inspected during planning. Pin an exact commit and inspect transitive/build/data licenses before adopting; a core license does not cover hosted feeds or commercial add-ons.

| Candidate | Verified upstream description/license | Fit judgment |
|---|---|---|
| [LEAN](https://github.com/QuantConnect/Lean) | Event-driven C#/Python engine; Apache-2.0 | Mature alternative and independent comparator. Full adoption could save substantial accounting/adapter work but changes the Rust-centered implementation and still needs our evidence/authority contracts. |
| [NautilusTrader](https://github.com/nautechsystems/nautilus_trader) | Rust-native event-driven core; LGPL-3.0, with additional license considerations for optional features | Strongest adoption candidate. Current upstream toolchain table is newer than the observed workstation. Fit-test precise equity actions, interpreter, deterministic replay and broker support before choosing; do not assume its architecture proves our invariants. |
| [backtrader](https://github.com/mementum/backtrader) | Python backtesting; GPL-3.0 | Accessible secondary comparator for small fixtures. Production semantics and distribution/license implications require review. |
| [vectorbt](https://github.com/polakowo/vectorbt) | Python/array research, optional Rust engine; current README says Apache 2.0 with Commons Clause | Useful exploratory screening candidate, not an assumed permissive Apache-only dependency. High parameter throughput increases search-accounting obligations and does not resolve order causality. |

The proposed small Rust kernel is justified only if its narrow supported semantics are cheaper to validate and maintain than adopting a qualified engine. Before Phase 2 expansion, compare LEAN and NautilusTrader against identical hand-calculated chronology/accounting/ambiguity fixtures, artifact identity needs, license constraints and maintenance cost. An adapter around a large engine may be less code than reimplementing it; conversely adapting two financial runtimes can create two authorities. Record the fit decision. This assignment did not install or benchmark frameworks.

## Deterministic event model

Inputs are immutable events, initial book, strategy bundle, simulation clock, calendars, execution/cost model and seed. The kernel produces decisions, order/fill events, journals, diagnostics and metrics; I/O happens outside. Each event has schema, immutable source ID, instrument, effective/event time, availability time, optional exchange/source sequence and revision identity. Stable ordering uses availability/eligibility plus source causality, pinned event phases and stable IDs. Timestamps alone do not establish exchange order.

At a decision cutoff: apply all eligible source events and effective corporate actions under their rules; advance marks/order eligibility; deliver eligible fills for previously resting orders; journal them; finalize completed observations; evaluate signals; emit new intents eligible only at a subsequent independent event after declared latency. Equal-time phases cannot let a newly calculated close signal fill at that same observed close. Actual broker fills override the simulator in live mode; shared semantics concern decisions and order contracts, not identical fills.

Historical replay, internal paper and live all call the same interpreter/state transition. Mode-specific input/fill adapters are explicit. Persist the exact event prefix and state hash for replay/checkpoints. Metrics are derived from the reconciled book; reports cannot independently recalculate a more attractive P&L.

## Execution capability and bar limitations

Phase 2 starts daily regular-session, long-only cash, whole shares, market and limit simulation. Market orders use next eligible opening observation plus adverse spread/slippage and fees; live Phase 7 may restrict this to broker-enforced price-bounded orders. Stop simulation is a later explicit capability; do not qualify a stop-dependent strategy until its ambiguity rules are tested. Intraday hourly/five-minute bars arrive through Phase 1 contracts but need separate model qualification before intraday strategy claims.

| Situation | Conservative declared rule |
|---|---|
| Close-derived signal | Earliest execution next independently available eligible session/event, never the same finalized close |
| Market fill on bar data | Price proxy plus adverse costs, latency and participation bound; flag as inferred interval, no invented tick timestamp |
| Limit touched | Touch alone does not guarantee queue execution; require declared penetration/volume assumptions; no unsupported favorable open-price improvement |
| Stop gaps through trigger | Next available worse executable proxy plus costs, not guaranteed trigger price |
| Existing stop and target both reachable in a bar | Adverse admissible sequence, count ambiguities, compare adverse sensitivity; never choose favorable path |
| New entry and exit in one ambiguous bar | Disallow the round trip by default; require finer data/qualified event model if necessary |
| Partial fills | Deterministic declared participation/remaining-quantity rule; bar volume cap is an assumption, not evidence of queue realism |
| Missing bar, halt, invalid action or expired order | No invented execution; explicit blocked/expired state, retained position and reserve |
| Unsupported auction/session/order type | Reject experiment capability, rather than silently approximate |

Model spread, slippage, commission/regulatory fees, order validity, tick/lot constraints, buying power, cash/quantity reservation, cancel/replace delay, and supported partial-fill sequences. Costs are versioned scenario inputs, with stress ranges grounded in available data. OHLC cannot reveal bid/ask, price path, queue priority or the sequence of two touched levels. Even quote data does not establish actual queue fills or impact. A strategy whose apparent benefit depends on these unobserved details is unsupported/inconclusive.

## Corporate actions and accounting

Use raw executable prices plus a separately versioned corporate-action stream. Signal adjustment views are explicit and as-of; present-day fully adjusted history is not automatically point-in-time. Do not add dividend cash on top of a total-return series without correcting the convention. Record receivable at supported entitlement time and cash on payment. Splits transform quantities/order prices/lots under supported rules while preserving basis; unsupported complex actions stop qualification rather than disappear.

Benchmarks use matching dates, investability, distributions, costs and external-flow conventions. Cash/SGOV comparisons must not assign SGOV history before inception or treat its yield as risk-free without qualification. All candidate funds use actual histories; do not synthesize leveraged ETF cumulative returns by multiplying an underlying return. Delisted-universe limitations and missing action histories remain explicit. [Accounting](FINANCIAL_ACCOUNTING.md) owns journals and [data](DATA_ARCHITECTURE.md) owns temporal provenance.

Future financing, borrow, margin calls, futures multipliers/rolls/expiry/variation margin and options assignment require new instrument/ledger/execution models before use. Architectural fields allow these extensions, but initial tests cannot qualify them.

## Output and qualification

Each run stores normalized input/semantic manifests, attempted trial identity, decisions and order/fill streams, exact journal/lot results, inferred-versus-observed timestamps, ambiguity counts, cost/liquidity assumptions, invalid/missing observations, equity/drawdown/turnover/exposure, benchmark-relative measures and statistical uncertainty. Include rejected and incomplete runs, not only winners.

Qualification uses hand-calculated trades; synthetic flat/trending/gapping prices; adversarial bar paths; split/distribution/settlement fixtures; future-data poison; randomized event delivery normalized into stable order; missing/warmup/DST/early-close cases; independent Python arithmetic; and a second engine where definitions truly match. Explain mismatches rather than tune toward agreement. A recorded paper session replay must reproduce decisions from the observed input prefix; simulated fills remain a separately compared model. No check described here has run yet.
