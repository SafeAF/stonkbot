# Native observation capture and recovery

This increment follows `a56b96aee0ed84f4dce4c8b842b4d77c341d6133` under the
December 2 continued-development authorization. The [plan](V5_PLAN.md) scopes
the changes; [V4 status](V4_STATUS.md) remains the underlying feature inventory.
[V5 verification](V5_VERIFICATION.md) separates software qualification from
unrun external operation.

| Path | Implemented behavior | Remaining boundary |
|---|---|---|
| Market observations | Native fixed IEX WebSocket recorder; exact minute OHLC; original/revised raw messages; receive-time as-of snapshots; immutable connection/frame/end receipts; database aggregate limits, clock/expiry checks and serialized closure; explicit start/status/stop/reset lifecycle | Capture is finite, with explicit gaps and no automatic reconnect/backfill. Minute bars are not five-minute datasets. A causal reducer, feed-to-strategy/paper parity, continuous strategy execution and prospective operating evidence remain separate. |
| Paper recovery | Frozen fill interval/client list; bounded pagination; journal-bound checkpoints; exact committed-effect verification on resume; terminal order re-lookup; final native account observation; explicit partial/failure outcomes | Read-only external requests only. No send/cancel/activation/rearm. Actual paper recovery operation was not exercised by synthetic tests. One-session account handoff and a continuously connected broker trade-update reader remain unfinished. |
| Retained source recovery | Historical request windows checked against original immutable times; current rights rechecked; fixed bounded raw reader; deterministic success/failure proofs; exact reused proof; no new HTTP or source debit | Legacy capture transport claims have no authenticated creator and remain explicitly unverified. Recovery does not renew expired rights or establish original historical publication availability. |

Migration 27 adds only stream metadata and capability/limit guards. Earlier
migrations and financial interpretation remain unchanged. Backups preserve
predecessor records and consumed budgets. Credentials stay in the explicit
ingestion/broker profiles, never request files, artifact bodies or arguments.
No real provider/model request, order, activation, signing-key installation or
service/timer installation is performed for this increment.

The broader V4 backlog still includes audited account/session handoff, advanced
orders and assets, historical vintages, richer source/strategy/statistical
families and production endurance. Independent scientific acceptance,
prospective performance and human capital approval remain external gates.
