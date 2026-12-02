# Causal observation replay

`observed register REQUEST.json` freezes a retrospective computation over an
exact retained stream frame prefix. `observed run PLAN_ID` verifies that prefix
and publishes immutable timeline/result objects. `observed show PLAN_ID`
returns only bounded metadata. None of these commands contacts a provider.
Use the research profile and the same exact executable for registration and
execution; a different build requires a new registration.

The request schema is `observed-replay-request/1`, with these fields:

| Field | Required value |
|---|---|
| `stream_plan_id` | Existing native stream plan digest |
| `calendar` | Explicit `session-calendar/1`, at most 32 licensed sessions |
| `strategy` | Existing `strategy/1` AST with `frequency: five_minute`; every universe symbol belongs to the source plan |
| `decisions` | 1–1000 strictly increasing UTC seconds, no later than registration |
| `maximum_bar_age_seconds` | 1–86400; age measured from latest completed session grid end |

```bash
scripts/kerrco-protected research observed register /inbox/replay-request.json
scripts/kerrco-protected research observed run PLAN_ID
scripts/kerrco-protected research observed show PLAN_ID
```

Place the protected request in `.runtime/protected/public/inbox/` on the host;
that directory appears as `/inbox` in the research process. Request files are
bounded to 256 KiB before allocation. Invalid session alignment/time bounds
are refused before a replay plan is stored. Frames are read only
from their stored immutable receipt bindings; normalized observations are
recomputed from the exact raw protocol bytes. Current storage/research rights
are checked before and after every frame read and again before publication and
result acceptance. Calendar rights are also current. Expired rights block
repeated runs, even when a result already exists. `show` exposes metadata only.
Registration freezes all control/rejected/observation frame receipts in one
PostgreSQL statement snapshot. Later frames do not enter an existing plan.
Actual transport authenticity and continuous coverage are not established by
retrospective replay or a software-generated database row.

`market_bars` creates complete five-minute versions only from five distinct,
contiguous minute starts on the supplied session-opening grid. OHLC and volume
use checked exact micro-unit/integer arithmetic. Every constituent identity and
previous transition is retained. Missing constituents, unsupported partial
session tails and later volume overflow remain explicit blockers. Equal-time
conflicting observations fail; exact duplicates are reused. Out-of-session
observations are retained as diagnostic identities. No missing price is filled.

Eligibility is strictly `captured_at_ns < decision_at_ns`. The second-resolution
strategy interpreter receives availability `floor(captured_at_ns / 1e9) + 1`,
including an observation received at an exact integer second. A late revision
creates a later version and cannot rewrite earlier decisions. A later invalid
version blocks use until a valid revision arrives; it cannot silently resurrect
an older complete version.

`observed_strategy` calls the same strategy expression evaluator as historical
replay. It requires the latest expected completed bucket and every contiguous
warmup bucket for every universe symbol. Warmup resets at the session opening;
decisions outside supplied sessions are blocked. Adjacent sessions use the
newest opening at a shared boundary. Missing/stale/failed input yields
`target_bps: null` and no allocation intents. A ready decision may explicitly
choose zero allocation; that is distinct from a blocked decision. Equal-weight
integer allocation metadata rounds down, retaining any remainder unallocated.

Results are retrospective signal metadata with a deterministic decision hash
chain. They simulate no holdings, holding-period exits, fills, fees, P&L,
corporate actions or broker operation. They grant no execution or scientific
acceptance. Prices remain unadjusted; reconnect gaps remain explicit even when
all five local constituent minutes exist. A genuine feed-to-paper execution
comparison, forward schedule, endurance and scientific acceptance remain open.
The adapter caps 10000 frames/100000 observations; the core bounds sessions,
symbols, decisions, selected references and repeated timeline-validation work.
Migration 28 adds only append-only replay plan/result metadata, accessible to
research and denied to ingestion, broker, model, source and web capabilities.
