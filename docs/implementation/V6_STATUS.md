# Causal observation replay status

This increment follows `e6167d7e2393e95bd52f1a3b407b909202b14285` under the
December 2 continued-development authorization. See the [plan](V6_PLAN.md),
[contract and commands](OBSERVED_REPLAY.md), and [verification](V6_VERIFICATION.md).
The [V5 inventory](V5_STATUS.md) and its source/recovery boundaries still apply.

The implemented path now connects retained native minute receipts to exact
session-aligned five-minute version timelines and the existing strategy AST.
Each retrospective decision uses its own strict receive-time view. Missing,
stale, partial-session or numerically invalid input produces a blocked result
without target allocations. Registration binds the exact source frame prefix,
calendar, strategy, schedule and binary; repeated runs retain the same hashes
as capture continues. Raw source values remain in private artifacts and stdout
contains only identifiers/counts/status. Current rights gate repeated use.

Migration 28 adds immutable metadata only. Broker, model, source, ingestion and
web roles cannot consume or author these plans/results. Financial behavior and
all earlier migration sources remain unchanged. No provider/model call, order,
account activation, rights renewal, service/timer installation or deployment is
part of this increment.

The remaining path includes prospective observation-driven schedules, genuine
feed-to-paper/holdings parity, broker session handoff, continuously connected
trade updates, broader assets/orders/statistics and production endurance.
Independent scientific acceptance, real-model quality and capital approval
remain unmeasured or unapproved. A deterministic retrospective replay is no
substitute for those outcomes.
