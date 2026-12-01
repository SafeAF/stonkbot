# Persistent research and provider orchestration

Status: proposed, 2026-12-01. No hosted inference or provider account was used for this planning work. Research quality remains unmeasured.

## Durable pipeline

```mermaid
flowchart TD
  O[Scheduled or event opportunity] --> D[Exact structural and evidence duplicate search]
  D --> H[Registered falsifiable hypothesis]
  H --> P[Frozen experiment family and variant budget]
  P --> E[Registered exploratory runs]
  E --> F[Findings failures contradictions]
  F -->|reject| KB[Durable knowledge]
  F -->|revise new trial| D
  F -->|submit| V[Independent validator gate]
  V -->|invalid fail inconclusive| KB
  V -->|bounded qualification| PP[Paper nomination and permission]
  PP --> FW[Frozen forward observations]
  FW --> HR[Human review recommendation]
```

Deterministic scheduling, permissions, budget accounting, duplicate keys, job leases, retry policy and terminal states belong to software. AI proposes mechanisms, informative experiments and referenced interpretations. It cannot decide that a failed gate should be ignored. With all LLM providers absent, scheduled ingestion, queued registered experiments, validation, template-based hypothesis queues, paper/live authorized logic, accounting and reports continue. New AI-generated proposals pause visibly.

The durable job contract includes kind/schema, principal, canonical input hash, idempotency key, priority, not-before time, deadline, attempt cap, parent/campaign/cohort, budget reservation, cancellation revision, lease owner, fencing counter and heartbeat. Scheduler claims a bounded batch transactionally; workers heartbeat and publish staged artifacts. Only the current lease/cancellation fence can import completion. An expired worker's output is quarantined rather than overwriting a successor. Retain every attempt. At-least-once job execution is acceptable with idempotent imports; it is not permission to repeat a broker order or paid request blindly.

Cancellation is cooperative between kernel batches with a hard process deadline. Before accepting output the importer checks the cancellation revision again. GPU/CPU jobs, provider calls and validation jobs use separate concurrency lanes and quotas. Priority aging avoids starvation; market/session work and critical reconciliation always precede discretionary exploration. Apply backpressure when queue age, disk, data readiness or budget violates policy. An idle scheduler does not manufacture an experiment.

## Useful research instead of maximum throughput

Each campaign has a question, information set, economic mechanism, expected discriminating result, trial/search/compute/LLM budgets and a stop rule. The trusted planner enumerates a frozen bounded generator into registered assignments before releasing result-bearing capabilities; it does not accept one opaque Python optimizer as one trial. Arbitrary notebook exploration remains unqualified with declared uncontrolled search/data exposure. Rank proposed work by expected information, new evidence, disconfirmation value, data readiness, domain diversity and cost; this is an auditable heuristic, not a claim to calculate scientific value exactly. Reserve explicit exploration capacity but start with simple, interpretable references.

Deduplication combines normalized exact AST/parameter identities, structural rule fingerprints, instrument/horizon/feature/exposure tags, common sources and ancestry. Optional embeddings suggest near duplicates; structured review decides whether new evidence warrants reopening. Record rejected duplicates and the parent they refer to. Repeated model variants share the original information/search family even when names or campaigns change.

Stop a branch at budget exhaustion, duplicate saturation, absent usable data, repeated infrastructure failure, or its predeclared diminishing-return rule. After successive uninformed variants, request a new discriminating observation rather than grant a larger search. No policy claims that many backtests are productive. Parallel domains can share development findings; private validation input/output and forward-period state cannot be exchanged as exploration data. An informative negative report counts as completed research.

## Provider abstraction

Illustrative envelope:

```text
ResearchRequest {
  request_id, task_id, principal, mandate_digest, provider, model_revision,
  prompt_digest, input_artifact_digests[], permitted_tools[], output_schema,
  max_input_tokens, max_output_tokens, timeout, reservation_id
}
ResearchResponse {
  request_id, provider_request_id?, actual_model_revision?, disposition,
  response_artifact_digest, tool_proposals[], usage, cost_estimate,
  price_schedule_digest, billed_cost?, refusal_or_error?, received_at
}
```

Adapters support OpenAI, xAI, local Ollama/equivalent and a deterministic fixture provider. Capability discovery is explicit: structured schema subset, tool calls, context/response limits, usage fields and cancellation behavior. Do not assume OpenAI-compatible transport means identical semantics. Model aliases are mutable; record requested/resolved identity and raw response. Pin a snapshot when available, and mark unresolved identity honestly.

Official OpenAI documentation describes schema-constrained outputs while requiring handling for refusals, incomplete output and API failures. The application must validate both schema and business authority. [OpenAI structured outputs](https://developers.openai.com/api/docs/guides/structured-outputs). xAI and Ollama document their own schema-output mechanisms; an adapter must qualify supported options per installed model/server rather than silently fall back. [xAI structured outputs](https://docs.x.ai/developers/model-capabilities/text/structured-outputs), [Ollama structured outputs](https://docs.ollama.com/capabilities/structured-outputs).

Use small model/tool surfaces for extraction, tagging and duplicate suggestions; use more capable models for adversarial mechanism review only if a controlled evaluation improves evidence quality per cost. Evaluate models on fixed tasks: valid hypotheses, citation faithfulness, duplicate detection, leaked-future traps, informative rejection, and cost. No model wins by generating more attractive backtests. Different providers may diversify objections but do not make judgments statistically independent.

## Cost and retry authority

Before a hosted call, atomically reserve worst-case input/output/tool charges against task, agent, campaign, provider, daily and monthly ceilings. Include provider-side tool charges and token-accounting differences; if a hard maximum cannot be bounded, disable that capability under strict budgets. Price schedule is an explicitly maintained artifact; unknown price denies paid calls. Local inference still consumes CPU/memory/energy reservations.

After response, settle reported usage and retain billed reconciliation separately from estimated cost. If a timeout might have been billed, retain the full reservation until reconciled; never refund solely because the client lacks a response. Retry uses the same logical request key and a new attempt, bounded exponential backoff with jitter and provider retry-after instructions. Deduplicate stored responses. If the provider does not offer guaranteed request idempotency/status lookup, a retry can incur a second charge; reserve it explicitly and cap attempts. No automatic provider failover for confidential inputs unless its license/privacy capability is separately approved.

Structured output is still untrusted content. Unknown fields, oversized text, invented citations, unauthorized tool requests and malformed ASTs are recorded rejected, not executed. The capability gateway resolves entity IDs itself and rechecks permissions, budgets and allowed data. Tool definitions contain no arbitrary shell, SQL, URL fetch or file write. Source collection goes through a bounded allowlisted fetcher with SSRF/private-address protection and content-type/size/time limits.

## Schedule proposal

Use versioned exchange calendars and UTC persistence, with market-session scheduling for ingestion/reconciliation and explicit America/New_York session interpretation. Operator reports may render America/Denver. Proposed cadence: ingestion during supported sessions; post-session finalization and daily quality check; bounded overnight exploration; validator windows after reviewer submission; daily strategy health/reconciliation; weekly research and cost synthesis. Missed schedules enqueue a deduplicated catch-up job only if it still has a useful valid time window. Never execute an old trading intent merely because an overnight queue finally resumed.

Daily/weekly reports enumerate new findings, failed/inconclusive work, reused evidence, costs, data gaps, unresolved reviewer findings and concrete human decisions. Every summary paragraph links to evidence IDs. Provider outage, budget exhaustion and “nothing eligible” are ordinary visible states.
