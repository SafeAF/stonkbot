# Deterministic risk and failure policy

Status: proposed, 2026-12-01. Numeric capital/loss/exposure settings require human choice and paper qualification; all live limits default to zero. AI can submit analyses and proposed policy versions but has no permission to publish or enforce them.

## Policy and measures

An immutable signed policy defines account/environment, allowed instruments/classes, long/short permissions, currencies, session/order capabilities, capital ceiling, position/aggregate gross/net/leverage limits, cluster/factor concentration limits, liquidity/spread/volatility constraints, drawdown/daily-loss triggers, order size/frequency, stale-data thresholds, price collars, reserve haircuts, and failure actions. Missing mandatory fields or unknown values deny new risk. Hierarchy is operator hard ceiling → account policy → portfolio allocation → strategy ceiling; lower levels can tighten, never loosen.

For each instrument, consider current holdings and every feasible fill of outstanding orders, accepted intents, replacements and unknown submissions. Do not assume opposite pending orders cancel economically. Gross exposure is the sum of absolute marked signed notionals; net is their signed sum; leverage uses gross relative to conservative positive equity. Check worst-case stress marks and pending-buy costs/fees, plus sell quantity reservations preventing overselling. Cluster/underlier exposure supplements observed return correlation: SMH/SOXX/SOXL and similar technology exposures cannot be counted as independent merely because the signals differ.

Daily loss is change in marked equity plus distributions/expenses minus external net flows from the chosen session boundary; compare to a pinned start-of-session baseline. Drawdown uses a flow-adjusted high-water mark. Stale/incomplete marks make loss metrics unknown and halt new exposure. Define whether each breach cancels orders, suspends a strategy/account, or queues reviewed reduction. A mark alone never proves a broker holding or creates cash.

Volatility targeting is capped by gross and leverage ceilings and uses only lagged observed inputs. Low measured volatility never grants unlimited size. Liquidity checks use a qualified venue/consolidation contract, spread and trailing participation constraints; bar volume alone cannot justify live capacity. Initial live policy admits only fully funded whole-share ETF orders, no shorting, borrowing, leveraged/inverse funds or derivatives.

## Atomic reservation protocol

1. Ingest broker events and validated observations into a monotonic account revision. Acquire the account row lock; validate freshness of balances, positions, open orders, marks, halt/session status and clock. Refuse if reconciliation is unresolved or account identity changed.
2. Verify signed authority, expiry, revocation epoch, exact deployed semantic bundle, portfolio and risk versions. Allocate/net competing strategy proposals deterministically before risk; rejected orders cannot be retried with a new identity to evade limits.
3. Recompute worst-case post-fill exposures from the current revision, all holds, broker-native contingent orders and the proposed intent. Two concurrent strategies cannot both spend the same cash. Reserve cash/quantity/risk capacity and a nonrefundable frequency slot; create one-use dispatch grant plus durable outbox in the same transaction.
4. Immediately before submission, reenter the account lane, recheck authority, deadline, price collar, account epoch and data readiness, and mark the attempt dispatching. A changed state requires re-evaluation; an unused expired grant is unusable. Broker I/O occurs outside the database transaction.
5. Accepted, partially filled, cancel-pending, replace-pending, unknown and delayed responses keep appropriate worst-case reserves. Transfer reserves to actual fills atomically with journaling. Release only after definitive terminal evidence and final fill reconciliation. A cancel request or local timeout is not terminal evidence.

A crash between authorization and send can make send status unknowable. Preserve the stable broker request identity and reconcile; do not generate a fresh order to bypass ambiguity. A replacement is a linked new request whose reserve covers old and new simultaneously unless the broker contract establishes an atomic alternative. “Reduce-only” is locally enforced where the broker lacks it; two concurrent sells cannot both claim the same position reduction.

The risk grant binds intent payload hash, account revision, authority/risk versions, reserve ID, notional/quantity ceilings, expiry, epoch and a unique nonce. It grants one dispatch attempt, not a reusable permission. Cryptographic signing is unnecessary within one trusted execution process/transaction; authenticate and verify it if crossing a process boundary.

The initial live envelope requires a dedicated account with exclusive platform order entry and one active gateway, with no automatic overlapping failover. Database locks do not fence a partitioned old process at the broker. Prove the prior sender unable to transmit before replacement; otherwise remain paused. A manual broker intervention or other credential's activity pauses automated routing until resynchronized. Execution reads its own qualified instrument/price metadata and verified fill/action watermarks; locking a stale projection does not make it current. Market orders have no finite price ceiling, so initial live risk uses broker-enforced price bounds or rejects the action. Price moves can exceed valuation limits without new orders: these controls bound authorized actions, not all future losses.

## Failure matrix and existing exposure

| Condition | New risk | Existing orders/holdings and recovery |
|---|---|---|
| Risk code/DB fails or is unreachable | Deny; no scheduler bypass | Preserve only still-applicable broker-native protection under its qualified ownership/quantity semantics; alert operator; do not assume local stop logic continues |
| Stale/missing feed, clock skew, partial session data | Deny affected account/instruments | Do not blindly flatten at stale prices; cancel risk-increasing orders only if authenticated broker state and cancellation path work; reconcile before resuming |
| Broker connection/auth expires | Deny | Treat outstanding orders as live/unknown; retain reserves; reconnect/reauthorize through human path if required; query complete state |
| Unexpected cash, positions, corporate action or fill | Deny affected account, normally account-wide | Durable discrepancy; isolate manual/external positions in house book; obtain independent broker evidence; explicit corrective event, never fabricate a matching trade |
| Daily-loss/drawdown/concentration breach | Latch suspension | Cancel new-risk orders if possible; policy-specific supervised reduction with fresh data; hold until explicit reset after review |
| Halt/closed market | Deny unsupported action | Broker-native orders may rest; no assumed fill; reevaluate on qualified reopen and gap |
| Process restart or lease failover | Deny until synchronization completes | Single dispatcher fence, verify old process cannot send; reconcile orders/fills/positions/cash before replaying unprocessed intents |
| Strategy degradation or authority revoked | No new intent for version | Cancel pending exposure-increasing orders; adopt explicit holdings ownership/reduction policy; observe late fills |
| Disk full or audit append failure | Deny | Durable side effects require recorded intent; preserve external order state and alert through independent channel |

Kill states are `normal`, `pause_new`, `cancel_working`, `reduce_supervised`, and `halted`. They are distinct actions, not an ambiguous “off” switch. `pause_new` and cancellation can be triggered automatically or by an authenticated emergency stop. Clearing a latch always requires human rearm and successful reconciliation. “Flatten” requires separate explicit operator intent or preauthorized bounded emergency policy; it is not guaranteed during outages.

Preauthorized automated emergency reduction is permitted only with fresh reconciled position/price/order state, a supported instrument/order path, quantity reserved against all pending reductions, no crossing through zero, bounded slippage and a strict time/capital budget. A locally fresh position alone cannot prevent a protective sell racing with a new exit. Require verified broker-enforced reduce-only/OCO semantics, or cancel competing orders, confirm terminal states, recover all fills and reconcile again before reserving/sending the reduction. If any proof is unavailable, stop automated reduction and request human intervention. Broker-native stops can gap, fail, expire, or be cancelled; document their limits rather than promise protected capital. A human must have a separately tested direct-broker access and cancellation procedure.

## Revocation and race limits

Revocation increments a monotonic account epoch and is checked at admission and dispatch; cancellation requests are queued for existing orders. Already in-flight messages and fills cannot be retroactively prevented by a database update. Report the interval between revocation request, execution acknowledgment, broker cancellation acknowledgment and final reconciliation. A risk service cannot promise instantaneous capital protection across a network.

Resume requires verified process/host/account identity, qualified feed, current authority and policy hashes, no unresolved submission or reconciliation exceptions, invariant checks, and explicit rearm where latched. Tests must force concurrent reserve attempts, revoke during dispatch, fill during cancellation, late partial fills, price gaps, stale marks, failed DB commits and risk-service crashes. See [testing](TESTING_STRATEGY.md) and [broker recovery](BROKER_INTEGRATION.md).
