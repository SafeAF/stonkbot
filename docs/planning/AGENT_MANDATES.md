# Six seats and enforceable authority

Status: proposed mandates, 2026-12-01. Each invocation has a principal, mandate digest, allowed tools, input manifest, deadline and budget reservation. A different prompt or model is not a different trusted principal. Authentication maps to server-owned capability grants; request bodies cannot choose actor identity.

| Seat | Deterministic authority | Useful AI assistance | Allowed mutations | Explicit denial |
|---|---|---|---|---|
| Chief of Staff | Schedule, priority quotas, leases, routing, retry/cancel, spending reservation, stalled-work detection, report assembly | Suggest informative directions; synthesize referenced findings; explain blocked decisions | Create bounded jobs and priority proposals within policy | No validator-policy/holdout-budget edits, result override, risk change, capital grant or broker access |
| Alpha Researcher | Schema validation, exact/structural duplicate detection, source capture | Mechanism, competing explanations, falsifiable tests, literature search, novel combinations | Proposed hypotheses/evidence/contradictions, with cited inputs | No sealed data, result rewriting, experiments outside assigned budgets, live-account information |
| Quant Developer | DSL type checking, canonicalization, registered plan expansion, controlled replay | Formalize rules; propose bounded parameter spaces; explain assumptions | New immutable strategy/experiment versions; authorized exploration jobs | No arbitrary production-code installation, validator acceptance, signing key, execution credentials |
| Independent Validator | Reproduce kernel runs, compare independent reference calculations, apply reviewed statistical policy, issue signed result | Seek alternative explanations; challenge provenance, mechanism and cost assumptions | Validation attempts/results in private store; limited disclosures through gateway | No edit of submitted bundle, post-result policy changes, capital approval, agent-defined raw holdout queries |
| Risk Manager | Authoritative immutable policy interpreter; aggregate checks/reservations; suspend | Analyze concentration/degradation; propose policy changes | Risk decisions/reservations from execution principal; human reviewed policy versions | Models never enforce or loosen policy; scheduler cannot bypass failure |
| Execution Trader | Verify exact human authority; dispatch, reconcile, deduplicate and journal | Offline explanatory reports only | Broker orders and ledger events within deterministic authorization | No strategy invention, parameter change, self-granted authority or LLM code path |

## Required hypothesis contract

A hypothesis records inefficiency and mechanism separately; evidence and speculation separately; cited supporting and contradictory sources; data and availability assumptions; horizon, regime, frequency and economic exposure; costs/capacity assumptions; failure conditions; prior related work; and a falsifiable experiment with primary endpoint. “Price tends to go up” is insufficient without a specified population, comparison and disconfirming result. Unsupported mechanism is allowed only if explicitly labeled speculative.

The developer registers a complete variant list or deterministic generator/search budget before viewing performance. Any change after feedback creates a new trial/lineage edge. An LLM discovering a supposedly identical idea still uses structural and exposure-based deduplication. A rejected parent is not a ban on future work: reopening requires documented new evidence, data or changed conditions.

## Independence and review

Author and approving principal IDs must differ; role grants and transition procedures enforce that rule. The validator launches only allowlisted pinned code, never a researcher-supplied executable. Research-visible reports are restricted; the validator's private working artifacts remain inaccessible. Statistical acceptance is deterministic and can be inconclusive. Model prose cannot change a failed result into a pass.

Model diversity can help find different objections; it is not independence of training data, reasoning errors or financial evidence. The same person remains the root trust administrator. High-consequence methodology and live readiness warrant a qualified external human reviewer if practical; absent that, report the residual assurance limit honestly. Independent software checks and a separate model review are not human acceptance.

Any policy or financial-code change goes through ordinary Git review and qualification; agents running research cannot modify installed binaries, unit files, role grants or policy files. Human privileges are absent from automated job environments. Personnel-like roles are job profiles, activated only when useful, not six idle LLM sessions.
