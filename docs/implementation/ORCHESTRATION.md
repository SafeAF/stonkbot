# Bounded research orchestration

The [finite research cycle](RESEARCH_CYCLE.md) connects one fixed opportunity
template, hypothesis registration, complete DSL preregistration, scoped campaign
execution, a frozen submission packet and durable weekly metadata synthesis.

An AI-use declaration written by research is insufficient for model disclosure.
Migration 0023 requires an independent operator approval of the exact immutable
source record, with a retained rights-evidence object and review reference.
`orchestration approve-ai-source SOURCE --evidence HASH --expires-at UNIX
--review-reference TEXT` verifies that evidence exists in the read-only
`/research-state` store (override with `--research-state` only for an explicit
local fixture). Approval lasts at most 31 days and cannot outlive the source
license. `orchestration revoke-ai-source APPROVAL --evidence HASH --reason TEXT`
irreversibly withdraws one approval; renewal creates a new retained identity.
Research and model principals cannot issue approvals or revoke them.

The model resolves sources only through the approved-source gateway; even the
dedicated test fixture has an explicit synthetic approval. A session lock spans
source resolution, the one finite call and outcome persistence, so acknowledged
revocation cannot race a previously prepared prompt. All final permission checks
and transport share one monotonic timeout; approvals and licenses must cover its
ceil-UTC horizon. Revocation waits for an admitted call's outcome boundary. An
expired pre-transport permission records a known zero/no-call rejection; an
ambiguous transport retains the full reservation. These controls restrict source
disclosure and do not establish the truth of an operator's licensing evidence.

Migration 0025 also requires independent approval of the **entire exact model
request**, including its question, model identifier and all other metadata,
bound to the currently loaded executable digest. This closes the separate path
of pasting AI-forbidden text into a freeform question while citing an approved
source. Use `orchestration approve-model-request REQUEST.json --evidence HASH
--expires-at UNIX --review-reference TEXT`; the operator command verifies retained
evidence bytes, and the approval expires within 31 days and the request's frozen
price-schedule lifetime. `orchestration revoke-model-request APPROVAL --evidence
HASH --reason TEXT` is irreversible per approval. Changing any request field or
the binary requires a new approval. The model process checks this envelope before
source resolution and inside the same final bounded disclosure segment. Request
and source withdrawals share the admission lock. Approval of a request does not
approve its cited sources; both independent authorities must remain current.

The implemented Phase 4 path registers a complete finite deterministic campaign,
persists one UTC due window, queues the existing immutable experiments, executes
only campaign-owned jobs through the existing interpreter and financial ledger,
and retains an exploratory report with failures and missing evidence. A source
outage or absent model does not prevent deterministic research.

The implementation is in [core contracts](../../crates/quant-core/src/orchestration.rs),
[persistent state](../../crates/quant-app/src/orchestration.rs),
[CLI](../../crates/quant-adapters/src/orchestration_cli.rs), and
[migration 13](../../migrations/research/0013_orchestration.sql).

## Campaigns and schedules

`kerrco orchestration mandates` displays the six server-owned seat mandates.
They are logical capabilities, not six independent people or six running models.
No mandate grants a shell, raw holdout, arbitrary SQL/URL, broker credentials,
policy override, scientific qualification, or capital approval. The separate
protected validator and execution boundaries remain authoritative.

The strict `research-campaign-plan/1` record contains:

- `question`, `mechanism`, `discriminating_result`, and `failure_conditions`;
- exact `dataset` and optional reviewed `action_evidence` identities;
- the complete `strategies` array and an `execution` configuration;
- grounded `citations` and existing campaign `parents`;
- `budget` with `max_trials` (1–32), `max_job_attempts` (at least three per
  strategy, at most 96), `max_wall_seconds` (1–3600), and
  `max_artifact_bytes` (up to 256 MiB);
- `mode: "deterministic_only"` and
  `stop_rule: "all_registered_trials_terminal_or_budget_or_deadline"`.

The campaign binds its complete plan to the running executable digest. Every
variant is registered before results are computed. Exact registration repeats
are idempotent. Structural fingerprints omit display names and retain the
dataset, reviewed actions, complete rules, parameters, and execution model.
Renaming a strategy or question does not buy another search budget. Duplicate
rejections are durable events. A changed dataset or execution specification is
a distinct information/implementation scope, with retained parent references.

Trial and attempt slots are permanently reserved during campaign registration;
failure, cancellation, duplicate retries, and restart do not refund them.
Completed receipts are explicitly labeled reused. New results are labeled fresh.
The scheduler does not rank by selected returns or claim that more trials imply
more useful research. Reports preserve infrastructure failures, unexecuted
trials, zero-fill findings and the unresolved economic mechanism.

```sh
kerrco orchestration register campaign.json
kerrco orchestration schedule CAMPAIGN_ID schedule.json
kerrco orchestration step --worker research-1
kerrco orchestration status CAMPAIGN_ID
kerrco orchestration cancel CAMPAIGN_ID 'operator stopped this campaign'
```

`orchestration run campaign.json` registers and schedules a single immediate
campaign, then makes one normal scheduler step. Older due work can take priority.
Repeating `run` on an existing campaign never repeats its trials.

The strict `research-schedule/1` record has `not_before` and `deadline` Unix UTC
seconds (a maximum 31-day window), `max_attempts` (1–3), `max_pending_jobs`
(0–1000), and `max_store_bytes` (up to 1 TiB). There is one finite schedule per
campaign. `step` claims at most one due campaign and exits when idle or under
backpressure; it does not create an endless daemon or moving-window search.
Only one campaign can hold an active scheduling lease at a time.

Leases, attempt counts, cancellation revision and fencing counters persist in
PostgreSQL. Expired workers lose acceptance authority. Cancellation fences
running trial attempts atomically; terminal campaigns also cancel outstanding
work. An old worker can leave an unaccepted content-addressed object, but cannot
replace accepted evidence. Exact trial claims leave unrelated jobs untouched.

Input size, AST, trial count, source text, output bytes and invocation time are
bounded. The current conservative campaign admission bound accepts at most 4096
bars and reserves 64 KiB per bar plus 1 MiB per trial. The wall-time bound stops
new trials and fences result acceptance. The synchronous interpreter is finite;
this command alone does not provide an OS hard CPU deadline. Protected process
profiles supply the additional filesystem, network and resource boundary.

## Optional model proposals

[Model adapters](../../crates/quant-adapters/src/model_adapters.rs) support explicit
OpenAI Responses, xAI Responses, local Ollama, and a deterministic fixture. They
only produce `research-model-proposal/1`: a strict unapproved hypothesis with
captured-source citations and limitations. No tool grammar, executable callback,
strategy auto-execution or promotion path is exposed.

The model process persists the strict proposal record and content hash with its
request receipt. It cannot read the general hypothesis catalog or import its own
proposal. A separate research invocation can run
`orchestration import-proposal REQUEST_ID`; this rechecks current source rights,
exact spans and the strict schema, then invokes ordinary hypothesis registration
and duplicate discovery. It grants no experiment execution or approval.

The default is no external inference. An actual call requires the separate
`kerrco_model` database principal outside the dedicated test database, an exact
`KERRCO_ENABLE_MODEL_PROVIDER=openai|xai|ollama` capability, and
`--enable-provider-call`. Hosted keys come only from `OPENAI_API_KEY` or
`XAI_API_KEY` in that process. They are never read from shell files, embedded in
arguments, written to artifacts, or made available to research workers.

```sh
kerrco orchestration model-propose model-request.json --enable-provider-call
```

The strict `research-model-request/1` record includes `task_id`, `campaign_id`,
`seat: "alpha_researcher"`, `provider`, explicit `model`, `question`,
`source_ids`, six `budget_accounts`, `max_input_tokens`, `max_output_tokens`,
`timeout_seconds`, `max_response_bytes`, and an operator-maintained `price`.
Ollama also requires `local_only_attested: true` and rejects cloud model names.
The operator must disable cloud features on the separately managed Ollama server
(for example, server-side `OLLAMA_NO_CLOUD=1` and restart). A loopback URL by
itself does not prove local inference. This is an explicit operator attestation;
the adapter does not launch, reconfigure, or independently audit that server.
See the [official local-only configuration](https://docs.ollama.com/faq#how-do-i-disable-ollamas-cloud-features).
The price record uses `model-price-schedule/1`, exact provider/model, a reference,
`valid_until` no more than 31 days away, and integer input/output
`nanousd_per_token` rates. Hosted rates must be positive; unknown pricing denies
a call. Local and fixture monetary rates must be zero. No prices or model aliases
are silently selected or refreshed.

The six server-checked accounts are `model:task:TASK_ID`,
`model:seat:alpha_researcher`, `model:campaign:CAMPAIGN_ID`,
`model:provider:PROVIDER`, `model:day:YYYY-MM-DD`, and `model:month:YYYY-MM`, using
the database UTC date. They must already be configured by the budget authority;
the model principal cannot raise a ceiling. The actual independent operator can
run `orchestration configure-model-budget ID --limit-microusd N` once. Repeats
must match the exact original limit; this command never updates a ceiling or
refunds consumption. All six reservations commit before
network access. Permanent transport quotas also cap each task at 16 calls,
the UTC day at 64, and the UTC month at 1000. A logical request has one transport
attempt, so a timeout or crash cannot become a silent paid retry.

Reported usage within the reservation produces an estimated cost and releases
only the unused reservation. Provider billing remains unreconciled. Timeout,
missing usage, incomplete/refused output or out-of-bound usage retains unknown
spend conservatively. Unknown calls cannot be automatically settled or refunded.
Budget consumption is repeated across the six ceilings as overlapping controls;
it is not six separate provider bills. Local inference has the same finite call,
token, response and timeout controls, even when its monetary charge is zero.

The model principal cannot select raw `quant.sources` rows. Source IDs resolve
through the restricted `quant.model_source` gateway only with a current
storage/research declaration, `ai_use_permitted=true` and an independent operator
source approval. The entire exact typed request also needs current operator
approval through `quant.approved_model_request`, bound to the loaded executable,
evidence, price and expiry. Exact excerpt membership is checked again on every
proposal; invented source IDs, fabricated spans, unknown fields, tools, refusals
and incomplete output are rejected.
AI-disabled real Alpaca data cannot be supplied as model source content through
the dataset API. A permissive operator source declaration is still a trust
assertion; software cannot prove legal rights or prevent a malicious root owner
from relabeling data.

Destinations are fixed to `https://api.openai.com/v1/responses`,
`https://api.x.ai/v1/responses`, or `http://127.0.0.1:11434/api/chat`. Redirects,
environment proxies, automatic failover and automatic retries are disabled.
Only a bounded response is retained; requested and returned model identities,
raw response hash, usage and disposition remain linked. Mutable aliases are not
represented as independently verified snapshots.

The transport and strict schema follow the official
[OpenAI structured-output guide](https://developers.openai.com/api/docs/guides/structured-outputs?api-mode=responses),
[xAI structured-output guide](https://docs.x.ai/developers/model-capabilities/text/structured-outputs),
and [local Ollama structured-output guide](https://docs.ollama.com/capabilities/structured-outputs),
checked during implementation. Provider capabilities can still differ by installed
model or account; unsupported behavior is rejected without a weaker fallback.

No real model request, paid inference, local model download, model-quality
evaluation, adaptive scientific calibration, human independent acceptance,
broker paper order or live order is established by these structural tests.
All campaign and model reports remain `qualified=false` and
`live_eligible=false`.
