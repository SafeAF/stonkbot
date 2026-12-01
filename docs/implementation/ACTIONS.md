# Explicit corporate actions in historical replay

`quant_core::simulation::run_with_actions` applies a frozen
`corporate-action-stream/1` to unadjusted OHLCV. The existing `run` entry point
and `backtest-result/2` action-free behavior remain unchanged. The new entry
point returns `action-backtest-result/1`, containing a `backtest-result/3`, the
dataset and action-stream identities, exact action receipts, coverage scope,
and `qualified=false` / `live_eligible=false`.

## Frozen inputs and coverage claims

The action stream contains the immutable dataset identity, symbols, event-time
coverage, exact archived source hashes, review reference, identity-continuity
reference, and a canonical event sequence. Each event has an archived source
hash, unique provider source ID, symbol, effective timestamp and typed payload.
Both event and stream identities are domain-separated content hashes. The
application must verify that the stream names the loaded dataset; the core
checks that every dataset symbol and bar interval lies within the stream and
that every strategy symbol has coverage.

Two review scopes are explicit:

* `captured_provider_records_only` requires acknowledgment of knowledge
  limitations and requires both completeness/unsupported-absence flags to be
  false. Only captured supported records are applied. Missing or delayed
  actions and instrument identity continuity remain unknown. Empty provider
  pages do not establish action-free history. The result carries a prominent
  warning and cannot serve as protected validation evidence.
* `operator_attested_complete` requires explicit supported-action coverage and
  absence-of-unsupported-action attestations. These remain operator claims,
  rather than independent provider completeness, licensing or economic review.

Both modes remain unqualified. `provider_corrected_history` describes a
current historical snapshot; it never establishes what was published or known
at the historical decision time. `synthetic_fixture` is supported for tests.
Other availability modes are rejected in this version.

## Event ordering and accounting

Only explicit whole-share splits and ordinary exact cash dividends are
supported. Effective split and dividend ex-entitlement timestamps must match
an observed opening boundary for that symbol. Events are strictly sorted by
effective time, symbol and source ID. Duplicate source IDs, unarchived sources,
out-of-coverage effective events, multiple simultaneous splits, and a split
and ex-dividend boundary for the same symbol are rejected. The latter requires
an explicit economic ordering policy before support can be added.

Before simulated orders at the effective opening:

1. A split transforms held shares and every FIFO lot by its explicit rational
   ratio, preserving each lot's exact total integer-micro-unit basis. Any
   fractional lot/share outcome fails the entire replay. No cash-in-lieu or
   rounding proceeds are invented. A zero-held split produces an action
   receipt without manufacturing a position.
2. A dividend freezes the quantity held immediately before the ex-date
   opening and records an exact dividend receivable and income. A buyer at
   that opening has no entitlement. Subsequent sales or splits do not change
   the frozen monetary claim.
3. Cash is credited only at the explicit payable timestamp. Accrual precedes
   payment when both share a timestamp. Payment at the final observed event
   boundary is included; later payment remains an unpaid receivable. No
   post-horizon returns are generated to imply cash receipt.

Receivables enter NAV on accrual but cannot fund purchases. Payment transfers
receivable to cash and does not recognize income a second time. The ledger's
balanced journals, FIFO basis, immutable entitlement and replay validation
remain authoritative. Each action receipt records before/after quantities,
cash and receivable movements, and before/after basis.

A split clears that symbol's indicator history, pending targets and consumed
volume allowance. Indicators need fresh post-split observations. This avoids
inventing adjusted historical prices or mixing unadjusted price units across
a split. Pre-action observations that would arrive at or after a split or
dividend boundary are rejected. This also rejects a continuous prior interval
closing exactly at the boundary, whose pre/post action NAV ordering is not
supported. An observed post-split opening replaces the
prior mark before sizing or valuation. Fill identities include the action
stream identity, so economically different action assumptions cannot share
fill identities.

## Explicit limits

There is no support for fractional cash-in-lieu, special/due-bill dividends,
return-of-capital tax reclassification, non-USD conversion, withholding,
mergers, spin-offs, symbol changes, instrument replacement or delistings.
The adapter must reject captured unsupported records; the core cannot infer
missing economic events from prices. Input prices marked split-adjusted or
total-return-adjusted are rejected to prevent double adjustment.

Research fills retain their existing adverse-cost, immediate-settlement and
prior-observed-volume assumptions. Successful action accounting does not
qualify those assumptions, market-data quality, strategy performance, live
execution or protected statistical confirmation.

Stream bounds are 64 instruments, 10,000 source hashes, 20,000 actions, two
million bars and ten years of event-time coverage. Split-boundary delayed-bar
checks use sorted prefix maxima rather than scanning every bar per action.

## Verification

Seven new core tests use deterministic synthetic temporal fixtures. They cover
split NAV/basis conservation and history reset, ex-date ownership surviving
sale, exclusion of an ex-date buyer, non-spendable receivables, exact pay-date
cash, payments at/after the horizon, replay determinism, fractional refusal,
adjusted-price refusal, unarchived sources, ambiguous ordering, delayed
pre-action arrivals, simultaneous prior-close/dividend NAV ambiguity, missing opening boundaries, unsupported event types,
inconsistent coverage attestations and explicit unknown-coverage warnings.
The ordinary action-free entry point retains schema version 2 and its prior
warnings. These tests are structural accounting evidence, not real-provider
completeness or real-market performance evidence.
