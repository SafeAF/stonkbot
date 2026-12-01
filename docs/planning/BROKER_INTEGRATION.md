# Broker contracts and execution recovery

Status: proposed, with public documentation checks on 2026-12-01. No brokerage login, credentials, account query, order or funded account was used. Initial development needs none.

## Feasibility and integration order

| Adapter | Verified or unresolved | Role |
|---|---|---|
| Historical/internal paper | Local proposed interfaces, no broker dependency | First qualification: controlled latency/fills/accounting and recorded live-input replay |
| Alpaca paper | Official documentation offers a paper-only account and distinct paper endpoint/credentials; paper is simulated and omits several live effects, including impact, latency slippage, queue position, regulatory fees and dividends | First external paper candidate. Reconcile internal dividend/fee treatment separately; do not force equality to an incomplete paper simulation. [Paper documentation](https://docs.alpaca.markets/us/docs/paper-trading). |
| Alpaca Trading API | Orders documentation provides client order IDs/lookup and order updates, not a blanket exactly-once guarantee | Qualify actual endpoint/status/history/auth/rate capabilities under the applicable account before use. [Orders](https://docs.alpaca.markets/us/docs/working-with-orders). |
| Schwab individual Trader API | Indexed official overview describes own self-directed account, authentication, market data, balances/positions, orders/transactions and order entry; direct detailed specification/auth/terms were unavailable | Later live candidate. Exact OAuth flow/scopes, renewal/manual reauth interval, rates, account eligibility, history, data rights, order semantics and any sandbox remain blocking unknowns. Access requires product approval. Do not assume thinkorswim paperMoney is an API sandbox. [Product](https://developer.schwab.com/products/trader-api--individual), [official onboarding](https://developer.schwab.com/user-guides). |

No broker is selected for live operation. Brokerage API access, market-data entitlement and archival rights are separate. Verify current account agreements, fees and authentication contract before Phase 5/7 adapter authorization; unofficial SDK values do not establish provider guarantees. [Open questions](OPEN_QUESTIONS.md).

## Typed interface and capability negotiation

```text
BrokerCapabilities {environment, instruments, order_types, sessions,
  quantity_price_scales, client_id_lookup, mutation_idempotency?,
  replacement_model, event_ids_sequences?, history_windows,
  snapshot_consistency, rate_limits, auth_renewal_contract}
BrokerPort {discover_accounts, get_restrictions_balances_positions,
  list_open_recent_orders, list_activities_fills, submit, cancel, replace?,
  lookup_request, subscribe_updates, renew_auth}
```

Unknown/unsupported capabilities deny the operation. Binding includes provider, exact endpoint allowlist, paper/live environment, expected stable account ID, credential reference, semantic/adapter digests and outbox/ledger namespace. Strategy code cannot choose account, endpoint, secret or mode. Verify returned account identity before enabling routing. Adapter formatting/rounding occurs before the final risk check; changes to economic payload require new authorization/risk evaluation.

Use one active deterministic gateway per physical broker account, initially no automatic failover. All order/cancel/replace commands and revocations flow through its ordered account state machine. A database lease is not broker-side fencing: before replacement prove the old process cannot send (process/host/network/credential isolation as applicable). If exclusivity cannot be proven, remain paused. Use a dedicated account with exclusive platform order entry as the initial live prerequisite; manual intervention/external automation invalidates the synchronized state and pauses routing until reconciled.

## Durable submission protocol

An intent binds decision ID, exact strategy/authority, account/environment, permanent instrument and dated broker mapping, normalized economic payload, validity deadline, data prefix, allocation/policy versions and account revision. A command is a distinct immutable submit/cancel/replace action with stable client identity where supported and append-only attempts.

1. Synchronize broker events/restrictions, positions, balances, open/recent orders and activity. Establish a documented coherent watermark/consistency procedure; similar REST polls alone do not prove a coherent snapshot.
2. Under the account transaction lane verify loaded artifacts, authority/epoch, freshness, final rounded payload and worst-case risk. Atomically reserve capacity and record outbox plus one-use dispatch grant.
3. Gateway rechecks authority/deadline and synchronized state, durably marks `Dispatching` as **potentially sent before transmission**, then sends outside the DB transaction. Append raw-redacted response and broker identity, or explicit `submission_unknown` if any ambiguity. A crash in `Dispatching` is unknown even if no bytes may actually have left the process.
4. Reconcile acknowledgment/events/history; deduplicate fills; atomically journal economic effects and transfer reserves. Release residual reservation only on definitive terminal evidence with all fills accounted for.

Local event import has exactly-once economic effects through unique IDs and atomic commits. Network execution is not exactly once. A lost HTTP response may hide an accepted order; absence in a single lookup or eventually consistent “not found” response does not prove rejection. Retain worst-case reserve, query stable client ID/broker activity and do not submit a replacement economic order while ambiguous. Proving an old gateway cannot send again does not eliminate its already in-flight requests; broker capability qualification must establish durable identity and authoritative recovery evidence. Unresolved uncertainty can require an indefinite pause. Mutating retries require a documented provider guarantee or a reviewed resolution procedure; do not use fuzzy symbol/quantity/time matching as proof. Read retries are bounded and honor quotas/retry-after.

Submission authorization expiry and accepted order lifetime are distinct. Bind both the allowed submission interval and maximum accepted order lifetime/time-in-force to the human manifest. At the gateway's ordered revocation point stop new submissions and request supported cancellations; already transmitted or accepted orders may still execute after authority expiry/revocation until terminal broker evidence and all fills are recovered. Reservation and reconciliation obligations outlive the authorization. Never interpret an expired key/grant as proof an external order vanished.

```mermaid
stateDiagram-v2
  [*] --> Recorded
  Recorded --> Reserved
  Recorded --> RiskRejected
  Reserved --> Dispatching
  Dispatching --> SubmissionUnknown
  Dispatching --> Acknowledged
  Dispatching --> Rejected
  SubmissionUnknown --> Acknowledged: reconcile identity
  SubmissionUnknown --> Rejected: definitive evidence
  Acknowledged --> PartFilled
  Acknowledged --> CancelPending
  Acknowledged --> ReplacePending
  PartFilled --> PartFilled
  PartFilled --> Filled
  PartFilled --> CancelPending
  CancelPending --> Filled: racing fills
  CancelPending --> Canceled: final evidence
  ReplacePending --> Acknowledged: linked replacement
  Acknowledged --> Filled
  Acknowledged --> Expired
```

Provider-specific states remain visible until explicitly mapped. Terminal cancellation can still arrive before previously delayed fill events; final accounting requires overlapping-history reconciliation. Replacement covers old/new worst-case overlap unless a qualified atomic broker model establishes otherwise. A process restart does not cancel resting broker orders.

## Protection and reduction semantics

The initial live order vocabulary should favor price-bounded, regular-session, whole-share long-only actions. Market orders have no finite price cap; local estimated slippage alone cannot bound cash exposure. Admission must use a broker-enforced bound or a separately explicit supported reserve model whose residual risk the operator accepts. Valuation limits can be breached by price movement without new orders; risk authorization bounds actions, not future market losses.

Native stop/OCO/bracket behavior requires exact ownership, quantity adjustment, partial-fill, corporate-action, cancel/replace and race contracts. A protective sell and an emergency/normal exit may both fill. If the broker does not enforce qualified reduce-only/OCO semantics, cancel competing sell orders, confirm terminal states and recover fills, reconcile again, then reserve and send a bounded reduction. If that proof cannot be obtained, pause and involve the human. Exclude unsupported protection patterns instead of emulating an atomic broker guarantee locally.

## Reconciliation and recovery

Streams provide prompt updates, REST/activity/statement evidence provides completeness checks. Persist source event/fill ID, sequence where supplied, event/receive time and redacted raw evidence. Duplicate conflicting payloads, gaps, trade busts, unknown orders or unclassified actions create durable exceptions. Broker custody/activity governs actual holdings; internal journals explain expectations. Neither side's balance number may silently overwrite the other.

At startup/reconnect/restore keep routing disabled; verify account/environment/build, prove gateway exclusivity, recover unresolved commands and overlapping orders/fills from before the last durable watermark, retrieve restrictions/cash/settlements/positions/actions, reconstruct reservations and compare projections. Use provider documented sequence/watermarks or a conservative synchronization barrier. Without a sufficiently coherent state, do not trade. Classify opening/manual/external positions in a sourced house baseline, never fabricated historical strategy fills.

Reconcile throughout activity and after session close. Include all open/closed orders and replacements, partial fills, fees, deposits/withdrawals, unsettled/settled balances, distributions, corporate actions, account restrictions and tradability. Compare like balance concepts; paper dividends/fees may differ by documented simulator omissions and require explicit separate reporting. Unresolved discrepancies remain failures, not balancing-profit entries.

Authentication is owned by one restricted refresh actor; rotated material persists atomically and concurrent refresh is serialized. Detect approaching expiry/revocation and expose a human renewal path. Exact lifetimes/rates come from verified provider contracts at implementation, never guessed universal constants. Failure pauses new orders and retains external obligations; no claim of indefinitely unattended Schwab access is made.

Kill/rearm and recovery policies are in [risk](RISK_MANAGEMENT.md) and [operations](OPERATIONS.md). External paper protocol evidence, synthetic fault injection and actual live behavior are separate receipts. Phase 7 requires explicit human authorization for any bounded real qualification order; a plan or passing paper result is not that authorization.
