# Prospective internal paper sessions

The `prospective` command registers a strategy before its first scheduled look,
then processes finite actual-clock ticks over retained IEX minute observations.
It uses the existing strategy AST, session calendar and portfolio event ledger.
It models a single cash-funded, long-only sleeve with whole shares. Every output
remains unqualified, has no broker authority and is ineligible for live capital.

The request schema is `prospective-paper-request/1`. It contains an existing
`stream_plan_id`, an explicit licensed `calendar`, a five-minute `strategy`,
strictly increasing future `decisions`, `expires_at`,
`maximum_look_delay_seconds` (0–300), `maximum_bar_age_seconds` (1–86400),
`maximum_processing_seconds` (1–30), exact integer micro-dollar strings
`initial_cash_micros` and `sleeve_capital_micros`, a `portfolio_policy`, and a
`model`. The model fields are `latency_seconds` (0–300),
`order_lifetime_seconds` (1–86400), `spread_bps`, `slippage_bps`,
`price_bound_bps`, exact string `fee_micros`, and
`max_participation_bps` (1–10000). Price bounds cover spread plus slippage.
Source and calendar declarations must cover session expiry plus the processing
grace; AI use must be false. Maximum-holding-bar strategies are rejected until
their prospective semantics are implemented. Registration freezes the exact
binary, source plan, calendar, strategy, schedule and cost model. A different
binary requires a new session; it cannot rewrite an old session.

The [request template](../../config/examples/prospective-paper.json) is
deliberately incomplete and refuses use until its identities, dates, strategy,
calendar and actual rights declaration have been supplied.

```bash
scripts/kerrco-prospective register /path/to/reviewed-request.json
scripts/kerrco-prospective start PLAN_ID --max-ticks 100 --max-wall-seconds 600 --poll-seconds 5
scripts/kerrco-prospective status
scripts/kerrco-prospective stop
scripts/kerrco-prospective reset
# Explicitly freeze a stopped plan permanently:
scripts/kerrco-prospective terminate PLAN_ID
```

The launcher defaults to the protected research capability, has no brokerage
credentials and accepts `--profile test` or `--profile dev` for local profiles.
`stop` stops the managed process, preserving a resumable plan and its ledger.
`reset` archives only its stopped process receipt. Neither resets the permanent
100-tick allowance, deletes evidence or changes holdings or reservations.
`terminate` freezes the plan permanently with its last holdings and reservations
intact. It does not claim cancellation or liquidation. Normal expiry processing
cancels remaining modeled orders using the existing portfolio transitions;
current rights are required to read source objects for that processing. Metadata
status and permanent termination remain available after rights expire.

The native commands are `prospective register FILE`, `step PLAN`,
`run PLAN --max-ticks N --max-wall-seconds S --poll-seconds P`, `status PLAN`
and `stop PLAN`. A run is bounded to 100 ticks and one hour; no timer is installed.
The launcher verifies process owner, PID namespace, process start identity and
arguments before signaling a child and waits for child cleanup.

Each tick freezes the receipt-ordered frame prefix, exact observation count and
actual database processing clock. Later data cannot alter an earlier look.
Decisions use only data captured strictly before the decision boundary and known
to that tick. Late looks are recorded as missed; incomplete or stale input makes
no target change. Orders begin at the actual processing time. Inferred fills use
later original minute bars only, conservative receive-time eligibility, adverse
open prices, explicit fees, price bounds and shared volume participation limits.
Revisions cannot retroactively fill orders. These are interval-based inferred
fills, without native execution or queue-position parity.

The complete journal suffix and tick receipt commit in one transaction. Failure
or deadline expiry rolls back both. The existing ledger is rebuilt and checked
on every advance; external edits cause a prefix mismatch. Immutable ticks retain
their predecessor and portfolio hashes, and SQL independently checks actual
clock freshness, decision deadlines, source receipt prefixes and ledger heads.
Plans and ticks are private to research. These hypothetical portfolios cannot
be attached to execution lanes or read through broker financial RLS.

Bounds are 100 looks, 100 processing ticks, 10,000 observations, 1,000 modeled
fills and 5,000 journal events. Minute feed gaps, incomplete market coverage,
corporate actions, settlement, multiple assets, shorting and native fill parity
remain outside this session model. A synthetic prospective test proves clocks,
transactions and controls; it is not an elapsed real-market operating record.
