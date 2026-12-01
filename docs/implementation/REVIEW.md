# Implementation challenge record

These are engineering findings and bounded conceptual reviews, including parallel agent review of financial, statistical and registry contracts. They do not constitute independent human acceptance, a full independent source audit, or scientific qualification.

| Finding | Disposition / evidence |
|---|---|
| Arrival order could become indicator event order | Resolved: sorted event-time history; older observations cannot replace newer valuation marks; delayed-bar regression |
| One observed volume could repeatedly fund partial fills | Resolved: consumed capacity keyed to the source observation; exhaustion/replenishment regression |
| Simultaneous delivery could contaminate the current opening | Resolved: opening-before-delivery ordering; bullish/bearish same-timestamp regression |
| Forced liquidation could be displaced by later bullish signals | Tested: holding age forces repeated partial exits until flat |
| Expired workers could strand a running experiment | Resolved: explicit attempt job/fence ownership and transactional interruption during reclaim |
| Generic attempt completion could bypass a worker fence | Resolved: job-backed attempts require fenced methods; generic API rejects them |
| Lease could expire after the initial publication check | Resolved: final conditional lease update inside the result transaction; deterministic PostgreSQL trigger test proves complete rollback |
| Baseline/candidate comparison could zip mismatched timestamps | Resolved: exact timestamp alignment and identical ordered universe/frequency required |
| Diagnostic comparison was computed before registration | Resolved: full candidate/baseline/config/split/build frozen first, retained attempt/failure afterwards |
| Cold-start folds could be misrepresented as continuous OOS wealth | Resolved: no pooling; fixed candidate, no refitting/selection, reset state and omitted tail disclosed |
| Diagnostic PSR/DSR/multiplicity could imply valid automatic promotion | No promotion path exists; reference provenance remains unverified; reports remain unqualified/inconclusive |
| Numerical checks could be mistaken for null-program calibration | Explicitly separated; no calibration or false-promotion claim |
| Dividend cash payment could pay the wrong holders | Ledger-only frozen entitlement/receivable/payment primitives tested; simulator rejects action-dependent histories until full market-time/action contract exists |
| Adjusted ETF history could silently enter replay | Resolved in the application path: explicit unadjusted/action-free capability required |
| JSON financial amounts could lose exactness or fail tagged decoding | Resolved with exact integer strings and i128-range round-trip regression |
| Read-only UI could use administrator mutation privileges | Resolved for database connections: projected read models and actual nonsuperuser denial tests |
| Separate database roles could be overstated as hostile-host isolation | Not claimed; shared host account/admin access and missing sealed validator are documented |
| Citation text could be fabricated | Exact excerpt/source check exercised, including rejection of an invented excerpt; source truth itself remains unverified |
| Background shell cleanup could stop local services | Resolved with separate sessions and cross-invocation lifecycle checks |

The remaining major boundaries are listed in [STATUS](STATUS.md). No reviewer or model has authorized strategy capital, a broker action, paid calls, remote publication or deployment.
