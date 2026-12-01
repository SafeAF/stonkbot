# Versioned strategy language

Status: proposed contract, 2026-12-01. Examples are illustrative documentation, not implemented code or a qualified strategy.

## Bounded typed model

Use strict JSON as the canonical machine representation; an optional TOML authoring view compiles to the same typed AST and shows the canonical diff before freezing. Reject duplicate/unknown keys, implicit type conversions, unbounded strings/arrays, dynamic symbol lookup, arbitrary code, imports, callbacks, SQL, network/filesystem access, hidden randomness and wall-clock reads. Production strategies are data, not AI-written programs.

Types distinguish `Money<Currency>`, `Price<Instrument>`, `Quantity<Instrument>`, `Return`, `Ratio`, `Duration`, `Timestamp`, `Bool` and `Maybe<T>`. Finite constants have units; monetary/quantity values use canonical decimal strings and checked scaled-integer conversion. No implicit conversion between instruments, currencies or bar frequencies. Indicators declare input type/frequency, adjustment view, lag, warmup length, maximum lookback and missing-value policy.

The first AST contains constants, bounded `lag`/rolling windows, named indicators (SMA, return and volatility initially), arithmetic with checked finite results, comparisons, three-valued Boolean conditions, session/regime filters, position targets, holding-period limits and supported entry/exit intents. No recursion or user-defined loops. Compile-time cost estimation bounds nodes, depth, symbols, lookback, parameter assignments and evaluation steps; runtime limits bound fuel, memory and wall time as defense in depth. Exhaustion fails explicitly and does not emit a partial trading decision.

```json
{
  "schema": "strategy/1",
  "name": "reference-trend",
  "universe": ["instrument:SPY"],
  "frequency": "1d",
  "input_view": "split_adjusted_signal_raw_execution",
  "parameters": {"window": {"type": "integer", "values": [20, 60]}},
  "signal": {
    "op": "gt",
    "left": {"field": "close", "lag": 0},
    "right": {"indicator": "sma/1", "field": "close", "window": "$window"}
  },
  "on_true": {"target_equity_weight": "0.50"},
  "on_false": {"target_equity_weight": "0.00"},
  "missing_signal": "no_new_intent",
  "decision": "after_finalized_regular_session_close",
  "execution_policy": "daily-next-session/1"
}
```

The example's values are fixtures, not recommended strategy parameters or approval thresholds. Each parameter assignment becomes a distinct registered trial before calculation. Its order representation, benchmark, initial capital, cost model and risk limits belong to the experiment/semantic bundle. `lag: 0` means the most recent eligible completed bar, never the currently forming bar.

Missing propagates through arithmetic and comparison; Boolean truth tables must be explicit (`false AND missing = false`, `true AND missing = missing`). A missing condition cannot authorize new exposure. Warmup requires the declared number of valid, session-correct observations, with elapsed-time gaps handled under the indicator policy. Missing signals do not automatically close holdings; holdings safety is governed by a separate explicit failure policy. An allowed `coalesce` operation must be visible and scientifically justified. Divide-by-zero, overflow, invalid parameters, nonfinite outputs or inconsistent instrument units are errors, not zeros.

## Causal observation capability

The evaluator receives only an `AsOfDataView` and a simulation/decision clock, not a raw table handle. The outer trusted reader admits records whose availability and completed-interval conditions meet the decision cutoff. Historical reconstructed availability and observed live receipt are distinguished in [data](DATA_ARCHITECTURE.md). Later corrections do not replace earlier vintages in an as-of view. Training/feature fitting state is folded into explicit past-only state; reset it at forbidden cross-validation boundaries.

```text
evaluate(bundle, cutoff, as_of_observations, prior_strategy_state,
         portfolio_snapshot, pinned_calendar) -> {next_state, intents, diagnostics}
```

Indicator state serialization and checkpoint prefix identity are versioned. The kernel has no mechanism to retrieve an earlier ungranted holdout file or future observation. This prevents runtime lookahead under the reader's contract; it cannot prevent a human or pretrained model designing a historically informed strategy. Reports retain that contamination limitation and require frozen prospective evidence before live review.

## Identity and evolution

Separate four hashes: strategy definition, semantic executable bundle, run manifest, and authorization manifest. Canonical AST bytes use a declared profile based on [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785), strengthened by decimal-string financial constants, identifier normalization and rejection of ambiguous inputs. Hashes use a named algorithm and domain separator; manifests bind transitive content digests rather than mutable version labels.

The semantic bundle binds AST/schema, interpreter and indicator implementation, dependency lock/toolchain/target, event ordering and numeric profile, instrument/calendar/timezone contracts, accounting/rounding rules and execution assumptions. A run adds exact dataset object hashes and corporate-action revisions, initial state, benchmarks/costs, split/selection policy, PRNG algorithm/seed and runtime profile. A validation report binds its own protected runner/statistical-policy and reference calculation artifacts.

A deployment authorization binds those validated identities plus qualified live data/instrument contracts, broker adapter and reconciliation build, allocator, risk policy, account/environment, instruments, capital/order capabilities, expiry and revocation epoch. Execution verifies actual loaded bytes; no mutable `latest` symlink or hash of only the visible strategy text suffices. New live observations are logged per decision under the approved feed contract rather than requiring the future dataset bytes to exist at signing time.

Old schema/interpreter versions never change in place. Adding an indicator, changing default warmup, fixing semantics or upgrading numerical dependencies creates a new bundle. Migration emits an explicit AST/bundle diff, new trial and revalidation where behavior/evidence changes. Store old replay artifacts for permitted reproducibility; do not automatically run obsolete unsafe binaries in a privileged environment.

## Numerical reproducibility and expansion

Money/quantities use checked exact arithmetic and explicit rounding. Analytical indicators may use finite `f64` with fixed input/reduction order, pinned implementations/toolchain/target, no fast-math or uncontrolled parallel reductions, and declared threshold quantization where required. Rust documents unspecified precision for some transcendental methods; cross-platform bit equality is not assumed. [Rust f64](https://doc.rust-lang.org/std/primitive.f64.html). Qualification initially covers one runtime target; other targets require conformance evidence. Statistical reports use predeclared tolerances separately from exact financial invariants.

Composable signals/filters can later express momentum, trend, reversion, relative strength/sector rotation, breadth/intermarket divergence, calendar and volume effects, volatility sizing/compression/expansion and correlated relationships. Opening ranges/gaps require qualified intraday/session semantics. Regime-dependent allocation is an explicit lagged component; complex labels/transforms require leakage contracts. Futures/options need new typed instrument, multiplier, expiry, margin and settlement capabilities; the equity DSL cannot silently reinterpret them. Arbitrary executable plugins/WASM remain deferred alternatives requiring a separately reviewed sandbox and semantics.
