# Acceptance and strategy lifecycle gates

Status: proposed, 2026-12-01. Every phase and transition needs an immutable receipt. This planning package completes design/review work, not operator acceptance of decisions or qualification of unimplemented behavior.

## Phase gates

| Gate | Objective evidence required | Blocking condition / authority |
|---|---|---|
| G0 | Requirement coverage, documented contracts/alternatives, dated external evidence and unknowns, adversarial findings revised, roadmap/index checks | Operator acceptance record pending; unresolved foundational choices scoped explicitly before coding |
| G1 | Licensed source-use receipt; restored exact manifest/object hashes; bounded schema/time/action/quality cases including hourly/five-minute contracts; complete real-data acquisition lineage | Fixture-only evidence cannot satisfy real-data gate; unknown rights or unavailable PIT evidence restrict use/claims |
| G2 | Hand-calculated exact ledger/lot results, independent reference agreement, no-future/no-same-close/ambiguity tests, bounded DSL and supported runtime replay identity | Financial/causal mismatch or unsupported capability prevents qualified replay |
| G3 | Registry completeness in controlled environment; reviewed policy with all required parameters; independent method/reference checks; real role/file denials; atomic disclosure history; whole-program null/power upper/lower bounds meeting approved targets | No implicit thresholds; invalid/inconclusive evidence blocks qualification; query exhaustion cannot be reset |
| G4 | Bounded autonomous lifecycle/leases/budgets/cancel/outage, source/tool attacks denied, traceable useful findings, current adaptive program calibration/quality receipts | Mock-only proof is structural; hosted-model quality unmeasured without separately authorized evaluation |
| G5 | Same-bundle recorded-input decision replay, internal/external paper protocol/reconcile evidence, fault/kill/restore receipts; prospective evidence plan followed | Operational qualification and sufficient forward statistical evidence separately reported; neither proves live fills |
| G6 | Exact virtual/aggregate/house conservation, actual fee/fill attribution, aggregate race stress, reviewed allocator and joint net-cost/uncertainty evidence | Estimated diversification alone insufficient; allocation may remain zero |
| G7 | Current broker/account/rights/auth contract; exact loaded approved bytes; one exclusive gateway; coherent account state and conservative reserves; signer/stop/restore/operator path; adequate prospective claim; explicit bounded real-action authority | No real order without human grant; software qualification, account activation and capital authorization separate |
| G8 | Per-expansion schema/temporal/financial/security/reference evidence, cost case, new calibrated program where changed, compatibility/approval impact | No inherited qualification for new instruments/methods/feeds |

A receipt records exact code/data/policy/runtime hashes, target/environment, command or procedure, terminal outputs, time, actor, scope, assumptions and every failed/skipped/unrun/reused/fresh item. Gate status is scoped; partial or stopped suites are not a complete pass. An independent reviewer cannot approve their authored result merely under a new display name. Material unresolved findings block their affected gate; irrelevant optional work remains explicitly excluded.

## Strategy state machine

State belongs to an immutable strategy version. Lifecycle is a projection of append-only compare-and-swap events with actor/evidence/predecessor checks, not an editable status column.

```mermaid
stateDiagram-v2
  [*] --> Proposed
  Proposed --> Registered
  Registered --> UnderInvestigation
  UnderInvestigation --> ExploratoryComplete
  ExploratoryComplete --> ValidationPending
  ValidationPending --> Validated
  Validated --> PaperTrading
  PaperTrading --> EligibleForLiveReview
  EligibleForLiveReview --> HumanApproved
  HumanApproved --> Active
  Active --> Suspended
  Suspended --> Active: same authority plus rearm gate
  Proposed --> Rejected
  UnderInvestigation --> Rejected
  ValidationPending --> Rejected
  PaperTrading --> Suspended
  Suspended --> Retired
  Active --> Retired
```

| Transition | Actor and evidence |
|---|---|
| Proposed → Registered | Research command service: complete hypothesis, duplicate search, source/evidence/speculation and falsifiable design |
| Registered → Under investigation | Scheduler/developer: frozen registered plan, complete variants and reserved budget/data capability |
| Under investigation → Exploratory complete | Verified result importer: immutable manifest and completed exploratory receipt, including failures/limitations; no performance eligibility implied |
| Exploratory complete → Validation pending | Submission gate: exact candidate/selection/policy/search history frozen; independent principal and available authorized confirmation budget |
| Validation pending → Validated | Validator-owned transition: independent reproducibility/statistical checks and qualified bounded report; invalid/fail rejects, inconclusive remains blocked pending genuinely adequate new evidence |
| Validated → Paper trading | Independent paper activation gate: qualified exact bundle/data/adapter, paper risk limits and frozen prospective plan; paper authorization record has no live capital |
| Paper trading → Eligible for live review | Independent reviewer: adequate declared forward evidence, no forbidden adaptation, capacity/cost/risk and operating qualifications; can decline despite past qualification |
| Eligible → Human approved | Trusted human signer only: decoded exact evidence/build/strategy/broker/account/environment, allocator/risk/feed/instrument dependencies, capital/order scope, expiry/epoch and revocation path |
| Human approved → Active | Deterministic execution controller: actual loaded bytes equal approved digests, current G7/account/feed/reconcile/risk/reserves, explicit activation instruction; no automatic trade inferred solely from status |
| Active/paper/human-approved → Suspended | Risk/execution or human can tighten/stop; stale/unknown state, authority expiry/revocation, drift, integrity or policy breach latched with evidence |
| Suspended → Active | Only same still-valid bundle/authority with resolved incident, independent requalification of affected checks, fresh reconciliation and explicit human rearm; semantic change requires a new version through gates |
| Any nonretired → Rejected or Retired | Rejection for failed/invalid evidence or human/reviewer scientific disposition; retirement for no new deployment. Current financial obligations cannot be deleted by either label |

Missing/incomplete evidence never jumps a state. Rejected versions remain in the registry; reopening creates a child proposal with inherited trial/disclosure history and documented new evidence. A new strategy/parameter/semantic identity cannot inherit old approval. Corrections to data/engine/methodology flag dependent reports and suspend affected authorization pending impact review. Routine new observations under an already qualified live data contract are logged inputs, not semantic changes.

Retirement/suspension/revocation stop new risk but do not eliminate broker orders, holdings, distributions or settlement. Execution keeps reconciling and attributes remaining positions to the original sleeve until an explicitly authorized resolution. Revocation is monotonic and checked at admission/dispatch; already in-flight requests/fills require cancellation/reconciliation and cannot be retroactively prevented. Signatures prove origin/identity under key assumptions, not scientific truth or instant broker action.

Human approval fields include authority ID/nonce, signer/key ID, canonical payload digest, account/environment, approved semantic/transitive dependencies and validation reports, policy/allocator/feed/instrument/adapter/reconcile identities, permitted instruments/order/session scope, maximum capital/gross/leverage, submission validity interval, accepted-order lifetime/time-in-force, revocation epoch and reason. Accepted orders can fill after approval expiry until terminal broker evidence; reserve/reconcile obligations persist. Research can transport a proposal but cannot write the execution authority store or the signer's trusted display.

Prospective safety stops, operator aborts, missing data, rejected orders, abandoned runs and restarts remain evidence attached to the frozen procedure. Restarting cannot erase an unfavorable/incomplete forward attempt or reset its history. Semantic/operational changes require an explicit contamination assessment and normally a new version/prospective sequence.
