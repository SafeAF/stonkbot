# Local operation and bounded scheduling

The [protected launcher](PROTECTED.md) owns the authenticated database and isolated
process capabilities. `scripts/kerrco-doctor` returns aggregate JSON health;
`--prometheus` emits local gauge text. It uses a fixed read-only transaction and
never loads provider credentials, source values, account balances or signing keys.
Disk reserve and expired job/schedule leases are explicit checks. An expired lease
is recoverable work, not permission to erase an attempt or reset its budget.

```bash
scripts/kerrco-protected status
scripts/kerrco-doctor
scripts/kerrco-doctor --prometheus
scripts/kerrco-protected research orchestration mandates
scripts/kerrco-protected research orchestration status
scripts/kerrco-protected research orchestration step --worker manual-research
```

Run lifecycle commands from the host runtime with visibility of its PostgreSQL
processes. Both launchers refuse to start another server when `postmaster.pid`
exists but its process is invisible. A container or PID namespace can hide a
healthy server; never delete its lock or socket to bypass this refusal. Verify
the exact profile and process from the host before recovery. Ordinary restarts
retain the database, attempts and all consumed budgets.

Each scheduler invocation claims at most one already registered finite campaign.
Deadlines, permanent trial/attempt reservations, disk/queue backpressure, fencing
and cancellation apply across restarts. It makes no model or provider request.
[Campaigns](../implementation/ORCHESTRATION.md) describe input contracts and
operator-configured model ceilings. Separate `model`, `source` and `broker`
profiles receive only their respective explicit credential allowlists and private
stores. Protected commands cannot override their database URL or state directory.
Research has no external network and cannot inspect those stores or a
broker-linked portfolio ledger. Model calls can only read the rights-filtered
AI-source view; they cannot create or enlarge their monetary ceilings.

Optional user-systemd templates are provided in
[`config/systemd`](../../config/systemd). Their example checkout path is
`%h/source/stonkbot`; review paths and local systemd/user-namespace compatibility
before installing them. No unit or timer is installed or enabled by this build.
The timer polls registered work once per minute, one process at a time, and the
service has CPU/memory/time/file limits. It contains no provider key, model call,
order action or capital activation. Enabling a timer is an operating decision;
it does not authorize an infinite search or replenish a consumed campaign.

For an execution incident, use the read-only `/program/incidents` view and the
broker CLI's retained lane report. Stop new risk first. Preserve raw captures,
unknown-order reservations, fills, fences and authority epochs. Query the exact
existing client order ID and reconcile actual account state. A cancel request
acknowledgment does not establish a completed cancellation. Unsupported events or
unexplained balances require operator investigation. Explicit rearm must satisfy
the existing reconciliation and no-unresolved-send controls; a process restart
cannot rearm a lane. The [execution guide](BROKER_EXECUTION.md) documents supported
paper operations and the separately configured dormant live transport.

Use [protected backups](PROTECTED_BACKUPS.md) before an additive runtime upgrade.
A same-host isolated restore proves readability and preserved recorded rows;
it does not prove off-host disaster recovery, independent spent-budget retention
or scientific acceptance. Recovery must never turn an exposed holdout, unknown
bill, used trial or revoked grant into fresh authority.
