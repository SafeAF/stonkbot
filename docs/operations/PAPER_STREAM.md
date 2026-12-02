# Bounded private paper observations

The private `paper-stream` path records Alpaca paper account trade updates at
the fixed `wss://paper-api.alpaca.markets/stream` endpoint. It has no order-send,
activation, live, configurable-endpoint or financial-fill capability. An existing
frozen paper lane and exact account confirmation are prerequisites. Observation
does not extend that lane's trading session or change authority.

```bash
scripts/kerrco-paper-stream check
scripts/kerrco-paper-stream register /path/to/reviewed-paper-stream-plan.json
scripts/kerrco-paper-stream --timeout-seconds 3620 capture PLAN_ID --account ACCOUNT
scripts/kerrco-paper-stream status PLAN_ID
# A crashed attempt remains spent and unresolved until explicitly closed:
scripts/kerrco-paper-stream close ATTEMPT_ID
# Existing exact native recovery must complete separately before linking:
scripts/kerrco-paper-stream link-recovery PLAN_ID RECOVERY_RESULT_HASH
scripts/kerrco-paper-stream handoff /path/to/successor-plan.json --recovery-link LINK_ID
```

Only `check` and `capture` read literal keys from the selected private credential
file (default `~/.bashrc`). No shell startup file is sourced. Metadata commands
pass no keys. Plans are staged immutably into the private execution inbox, never
the research inbox. The wrapper disables core dumps, bounds/redacts output and
cleans up its child process group on interruption or timeout. No service or timer
is installed. Capture is foreground, finite and interruptible; interruption may
leave an unresolved, permanently debited attempt requiring explicit close.

The strict `paper-stream-plan/1` fields are `lane_id`, `account_id`, `bundle_id`,
`build_hash`, `not_before`, `expires_at`, `license`, `max_connections` (1–8),
`max_wall_seconds` (1–3600), `max_frames` (1–10000), `max_frame_bytes`
(1024–262144), `max_total_bytes` (at most 64 MiB),
`maximum_idle_seconds` (1–120), `minimum_interval_seconds` (1–300), and
`predecessor_plan_id` (null for the first plan). Current storage/research rights
must cover the plan; account evidence forbids AI use and redistribution.

The [plan template](../../config/examples/paper-stream.json) deliberately has
unusable identities, zero dates and false permissions. It does not create or
activate a financial lane.

The broker capability verifies the exact registered build/lane/session/account
before account preflight and websocket authentication. It requires exact server
authorization and a `trade_updates` listen acknowledgment, supporting server
text and binary JSON frames. Immutable receipts retain raw hash, byte count,
actual receive clock and disposition. Credentials/auth request bytes are not
archived. Connection allowances commit before I/O, use explicit UTC daily
windows and cannot be refunded by closing or resetting an attempt. SQL enforces
frame/byte/time/sequence bounds and serializes append against terminal close.

Unknown order identities, absent exact execution identifiers, unsupported trade
corrections/busts/replacements and other ambiguous lifecycle records require
recovery. Stream updates never book cash, shares or average-price fills. The
existing [exact REST recovery](../implementation/EXECUTION.md) is the sole
financial bridge. A link verifies current rights, the full closed capture prefix,
its raw bytes, exact successful recovery result, lane version and portfolio head.

A successor observation plan requires the explicit audited handoff from that
link. It remains on the same financial lane, preserves the trading-session expiry
and cannot clear kills, restrictions or revocations. A second unaudited plan
cannot bypass that dependency. Actual financial trading-session rollover,
unattended reconciliation, continuously maintained transport, native fault
qualification and elapsed paper performance remain unfinished or unqualified.

Tables and raw account objects are private to the broker capability. Research,
source, ingestion, model, web and validation-operator roles cannot read or append
these tables. Status contains hashes/counts only. No actual provider request,
account activation or order was made to implement or qualify this increment;
loopback fixtures use invented account and execution data.
