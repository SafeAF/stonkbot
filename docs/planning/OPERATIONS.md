# Operations and recovery

Status: proposed, 2026-12-01. No service has been started or provisioned. All commands described here are future interface requirements, not commands to run during planning.

## Small operating envelope

Begin local, loopback-only, private operator UI, one currency and a small ETF universe. Use systemd services/timers and PostgreSQL jobs; no mandatory Redis, Kubernetes, Kafka or distributed scheduler. Execution is absent in Phases 0–4. A VPS is optional after useful local results; expensive research remains on the workstation. Resource isolation must reflect current shared workstation load, not total installed RAM.

Provide explicit `start`, `stop`, `status`, and guarded `reset` lifecycle operations by profile. `stop` prevents new work and drains/checkpoints bounded jobs; it must show whether external orders remain live. `reset` is disposable research/paper only, requires exact target confirmation and preserves audit history/export; no command may reset a live account or overwrite persistent research by default. Resume is distinct from reset and validates prior instance/target/manifest identity.

Configuration is typed, versioned and schema checked. Secrets are supplied at runtime to the minimum service via protected credential files/systemd credentials where supported, never Git/command lines/log dumps. Keep paper/live credentials, endpoints, accounts, outboxes and files separate. Build/install with no financial secrets, verify deployed bytes and grants, then start the minimum profile.

## Health and observability

| Signal | Collection / meaning | Action |
|---|---|---|
| CPU, RSS, PID count, disk/I/O, DB connections and growth | Per job/service plus host headroom | Throttle research before critical capacity exhausted; refuse new artifacts on low space |
| Ingestion latency, quality findings and correction backlog | Event/publication/ingestion/availability watermarks by feed/instrument/session | Quarantine invalid snapshots; pause affected decisions on freshness breach |
| Queue depth/age, lease expiry, failure/cancel rate, throughput | Structured job state and runtime/rows processed | Retry only bounded eligible work; expose stalls and unproductive repeats |
| Provider errors, tokens, reserved/estimated/billed spend | Durable request/cost ledger | Budget circuit breaker; no-AI deterministic mode |
| Validation throughput/query use and blocked evidence | Private counts with approved disclosure scope | No leaked metrics; exhausted holdout remains exhausted |
| Signal latency, broker connectivity/auth expiry, order unknown age | Execution-owned observations and account sequence | Stop new risk, reconcile, notify human |
| Reconciliation difference, ledger invariant violation, kill epoch | Durable exceptions and independent broker evidence | Latch affected account; no automatic matching adjustment |

Use JSON structured logs to journald plus durable database audit for meaningful actions. Correlate job, trial, data, intent, broker request and event IDs. A log entry alone is not a committed result. Start with status pages and local counters; add a lightweight metrics exporter/alert channel only if it resolves an operational need. Never make control depend on monitoring uptime. A dead-man heartbeat independent of execution helps detect a dead execution host; its provisioning is future work.

Schedules derive from the pinned exchange calendar, including holidays and early closes. Market status is not “weekdays at fixed UTC.” Every rescheduled job is checked against deadline and session. Reconciliation runs at startup, after reconnect, throughout supported trading activity and after session close; daily-only reconciliation is insufficient for active execution. Research can run continuously without continuous model calls.

## Backups and restore

Back up PostgreSQL metadata, immutable object manifests and objects, protected policies/reports, audit checkpoints and signing-key recovery material under separate access rules. Choose encrypted local plus independently controlled offline/off-host copies, subject to licenses; a copy on the same disk is not disaster recovery. Verify object hashes and database/object consistency. Use a manifest snapshot or a publication barrier so a backup cannot omit referenced objects. Initial proposed research recovery objectives are one day of restartable work (RPO) and one working day to restore (RTO); these are operator-review targets, not measured guarantees. Live financial intent/ack/fill state needs durable commits and reconciliation beyond a research backup target.

A restore starts with all outbound order routes disabled. Identify exact account/environment, installed bytes, restored event prefix and independently retained revocation/holdout/spend checkpoints. Reconcile broker open orders, fills since an overlapping pre-backup watermark, positions, cash, settlements and corporate actions. Deduplicate imported evidence and preserve gaps. A restored pending outbox is historical uncertainty, never an instruction to resend. Do not roll back query consumption, billed spend or current revocations; if external checkpoints cannot establish them, disable affected promotions/calls/execution until reconstructed or conservatively exhausted. A crashed single broker gateway must be proved unable to send before a replacement starts.

Practice restore into a disposable isolated target at Phase 1 and periodically thereafter; verify reports, manifests, journal, permissions and integrity before rearm. Report measured RPO/RTO. Never test a restore by replacing a running live database. Migrations require a versioned backup, checked target identity, reversible projections where possible, compatibility review and a restart/reconciliation plan. New engine/policy semantics require new qualification; rollbacks cannot undo broker orders or disclosed holdout information.

## Incident and unattended policies

Automated behavior during unresolved critical uncertainty is bounded pause/cancel under [risk policy](RISK_MANAGEMENT.md); it does not assume the human will answer immediately. The operator chooses supported session hours, maximum unattended uncertainty and notification channel before paper/live qualification. Initial recommendation: no live operation when the operator cannot respond through an independently tested direct-broker path. If this envelope is too burdensome, retain research and paper only.

Runbooks must cover stale feed, expired auth, unavailable AI, queue runaway, disk-full, database outage/corruption, compromised worker, unexpected holding, unknown submit, duplicate fill, split/distribution mismatch, kill/rearm, key compromise and backup restore. Each lists scope, evidence to preserve, safe automatic actions, human action, reconciliation and resume gate. Endurance tests prove behavior across actual session boundaries and restarts; uptime alone is not research or trading qualification.
