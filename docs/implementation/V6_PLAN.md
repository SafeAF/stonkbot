# Causal observation replay increment

Continued local development starts from clean `main` at
`e6167d7e2393e95bd52f1a3b407b909202b14285` under the December 2 authorization.
The next finite path connects retained IEX minute observations to the existing
strategy interpreter, without granting execution authority.

1. Reduce exactly five session-aligned minute observations into immutable
   five-minute versions. Preserve original arrival times and later revisions;
   retain missing minutes, partial session tails and arithmetic failures as
   explicit blockers. Never fill missing prices or rewrite earlier knowledge.
2. Freeze an exact captured-frame prefix, calendar, strategy, decision schedule,
   resource bounds and binary identity in an append-only replay plan. Verify
   raw-to-normalized source bindings and current source/calendar rights before
   reading source objects, including repeated runs. Later capture cannot change
   an existing plan. Registration is retrospective, not prospective evidence.
3. Replay the existing strategy expression interpreter at each frozen decision.
   Require session-aligned, contiguous, sufficiently recent warmup for every
   symbol. Strict receive-time eligibility and conservative conversion to
   seconds prevent same-second lookahead. Blocked decisions produce no target
   allocation. Results are immutable signal metadata, with no holdings, fills,
   P&L, paper execution, account authority or live qualification.
4. Independently compare chronology and aggregation using a Python oracle,
   exercise actual PostgreSQL/CLI persistence and role boundaries, run canonical
   qualification, preserve predecessor records and verify isolated restore.

Migration 28 adds only immutable observation-replay metadata. Migrations 1–27
remain byte-identical. No actual provider/model request, account activation,
order, source-rights renewal, service installation or deployment is needed.
