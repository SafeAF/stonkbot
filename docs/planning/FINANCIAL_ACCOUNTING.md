# Financial accounting and invariants

Status: proposed management-accounting contract, 2026-12-01. These conventions are not tax reporting. Proposed initial numeric profile: checked signed 128-bit integer money at one-millionth USD, decimal prices with an explicit one-millionth USD scale, and instrument quantities at a declared one-millionth-unit scale while admission initially requires whole shares. Source precision beyond supported exact scale is rejected or explicitly transformed with a recorded rule, never silently rounded. Use round-half-to-even at declared monetary conversion boundaries, record residuals, and preserve actual broker amounts. Broker tick/quantity constraints are stricter adapter capabilities applied before final risk. Freeze/qualify this profile, bounds and reference fixtures at Phase 2; other currencies/assets need their own quantum contracts.

## Authority and representation

Use an immutable double-entry monetary journal, a typed quantity/lot subledger and rebuildable valuation projections. Financial events, order state, cash encumbrances, broker custody and performance measures remain distinct. Each posting has journal/event ID, source identity, account/currency, exact amount, effective/recorded time, stable sequence, instrument/lot reference and reversal linkage.

Debits equal credits exactly per currency. Do not balance USD against shares or net unlike currencies. Monetary values use checked scaled integers with sufficient sub-cent precision; prices/quantities have instrument-specific scale and explicit checked multiplication/division. Any rounding residue is assigned to a named account under a pinned policy, never discarded. Split ratios use exact rationals until a supported cash-in-lieu event. Indicators may use qualified floats; ledger balances cannot.

Proposed starting convention: historical cost, fees expensed, deterministic FIFO lot assignment, USD, long-only fully funded whole shares. Valuation remains a separate projection rather than re-posting mark gains as cash. A changed fee capitalization or lot rule creates a new accounting identity.

## Hand-checkable journals

All amounts below are USD. They are illustrative expected results for future independent fixtures.

| Event | Debit | Credit |
|---|---|---|
| Deposit 1,000 | Cash 1,000 | Contributed capital 1,000 |
| Buy 10 units at 10, trade date | Investment cost 100 | Settlement payable 100 |
| Buy fee 1 | Fee expense 1 | Settlement payable 1 |
| Buy settlement | Settlement payable 101 | Cash 101 |
| Sell 10 units at 12, trade date | Settlement receivable 120 | Investment cost 100; realized gain 20 |
| Sell fee 1 | Fee expense 1 | Settlement receivable 1 |
| Sale settlement | Cash 119 | Settlement receivable 119 |
| Separate dividend entitlement: 10 units × 0.50 | Dividend receivable 5 | Dividend income 5 |
| Dividend payment | Cash 5 | Dividend receivable 5 |

The dividend example assumes entitlement was earned while holding the units; event ordering must place entitlement before their disposal as applicable. Final cash is 1,023; holdings/unsettled balances zero; capital 1,000; net realized income 23. At trade date the economic quantity changes once; settlement must not add/remove shares a second time. Track settled custody separately where required. Buying power considers encumbrances/unsettled obligations and account rules, not the visible cash number alone.

Reservations are encumbrances or transfers between available/reserved cash accounts, not expenses or NAV changes. A sell reserves owned quantity against all pending dispositions. Unknown/cancel-pending orders retain commitments. Split example: 10 units with total basis 100 become 20 units with basis 100, per-unit basis 5; no income is created. Fractional claims remain explicit until supported disposition evidence supplies cash-in-lieu. Dividend ex/record/pay dates and exceptional due-bill rules cannot be collapsed; unsupported actions block the affected run/account.

Return of capital, mergers, spin-offs, withholding, fees, transfers and corrections need explicit classified events. Start by supporting only specified ordinary distributions and simple splits. Do not misclassify every ETF distribution as income or fabricate a price/basis for an unsupported action. Unexpected real actions pause execution until qualified treatment exists.

## Conservation and performance

```text
Assets_at_cost = cash + settlement_receivables + dividend_receivables
                 + investment_cost + supported_other_assets
Assets_at_cost - liabilities = contributed_capital + cumulative_net_realized_income
Unrealized_PnL = marked_position_value - remaining_investment_cost
NAV = cash + receivables + marked_position_value - payables - other_liabilities
```

Marks record source, observation/receipt time, age, currency and completeness. Missing/stale marks produce incomplete valuation, not zero value. Do not both post unrealized gains into the historical-cost ledger and add them again in the NAV projection. Separate realized gains, unrealized gains, distributions, fees, financing, external flows and valuation/reconciliation adjustments. Compute flow-adjusted time-weighted returns for strategy comparison; money-weighted returns can supplement operator experience with explicit flow timing. A deposit is never strategy profit. Zero/nonpositive equity creates an explicit undefined-return boundary.

Exact invariants for every committed/replayed prefix:

1. Each journal balances per currency and has a supported causal event.
2. Each source fill ID maps to exactly one immutable economic application; conflicting duplicate payloads quarantine the account.
3. Cumulative fills do not exceed order/authority quantity; cancellations alone never reverse a fill.
4. Open lot quantities equal economic holdings; remaining basis plus removed basis equals supported prior basis transformations.
5. Splits conserve aggregate basis; receivables/payables equal unsettled events; reservations equal unresolved commitments.
6. NAV changes reconcile to flows, prices, distributions and expenses with no unexplained residual.
7. Virtual sleeves plus the explicit house/residual account reconcile exactly to aggregate quantities, cash and costs.
8. Replay from events produces the same journal, holdings and projection prefix identity.

A balanced journal can still describe fabricated external wealth; broker statements, fill identities and custody reconciliation provide independent evidence. Never hide an unexplained difference in suspense as if it were resolved. A suspense/exception account may label a known pending difference, but blocks clean reconciliation and cannot count as return.

## Atomic application, correction and restore

Persist immutable broker/source events before applying them. In one account transaction validate the event identity, post journal and quantity changes, update reservations/order cumulative fills, advance account/projection watermark and record audit. On crash, replay unapplied events; duplicate import verifies the existing digest and does not repost. Checkpoints identify an exact event prefix and are rebuildable; an incomplete checkpoint cannot become authority.

Corrections use linked reversing/corrected journals and quantity events; never edit history. Broker trade busts may require reversing already settled/attributed activity under a qualified rule. An opening broker position is a sourced baseline, not an invented past strategy purchase. Reconciliation compares like balance concepts, full order/fill state, settlements, corporate actions and external/manual activity. Unknown differences pause new risk and require supported evidence and explicit correction.

A restore must reconcile current external state before any outbox can send, preserve current revocations and reconcile events since an overlapping pre-backup prefix. Phase 2 proves internal arithmetic; Phase 5 proves paper protocol/account recovery; Phase 7 separately qualifies custody and live operational behavior. None can be inferred from a profitable equity curve.
