# Native IEX minute observation capture

The recorder connects only to
`wss://stream.data.alpaca.markets/v2/iex`, authenticates with explicitly supplied
Alpaca credentials and subscribes to `bars` and `updatedBars` for at most 16
sorted unique symbols. It has no subscription wildcard, paid-feed selector,
arbitrary URL, strategy decision, broker key profile or order command.

Start with [the deliberately unlicensed example](../../config/examples/alpaca-stream.json).
Set the intended UTC Unix-second window, a source reference, reviewed storage
and research rights, an expiry covering the whole window and finite limits.
The maximum window is one day; each invocation is at most one hour. Actual
entitlement and rights remain the operator's assertion. The example's false
permissions and old dates deliberately fail native validation.

```sh
scripts/kerrco-stream --credentials-file /home/sam/.bashrc start /private/path/stream.json
scripts/kerrco-stream status
scripts/kerrco-stream stop
scripts/kerrco-stream reset
```

The wrapper uses the existing literal-only credential parser; it never sources
the file. Core dumps are disabled. It stages immutable canonical inputs, starts
one managed finite supervisor and records exact PID/start/argument identity.
The supervisor waits until its receipt is durable before starting the isolated
ingestion child. Output is bounded, credential-redacted and owner-private.
Stop verifies the managed process identity and owning PID namespace before
signaling; an invisible process from another namespace is not treated as stopped.
Reset archives
only a stopped process receipt: it deletes no captured evidence and resets no
database budget. No service or timer is installed.

The protected ingestion profile is the default. Explicit `--profile dev` or
`--profile test` uses that separate database and its ordinary host trust boundary.
Other databases and external applications sharing the provider account remain
outside the local single-recorder lock and quota. The provider may reject
another connection; the recorder never silently changes feed or credentials.

The native command interface, for staged protected inputs, is:

```sh
scripts/kerrco-protected ingest feed-stream register /inbox/PLAN.json
scripts/kerrco-protected ingest feed-stream capture /inbox/PLAN.json
scripts/kerrco-protected ingest feed-stream status PLAN_ID
scripts/kerrco-protected ingest feed-stream as-of PLAN_ID --decision-at-ns NANOSECOND_CUTOFF
scripts/kerrco-stream close EXACT_UNRESOLVED_ATTEMPT_ID
```

Direct native capture needs configured environment credentials; the lifecycle
wrapper supplies them from the authorized private file. Register, status, as-of
and close issue no provider request. `as-of --for-ai` additionally requires
current AI-use rights. Its receipt exposes an artifact hash and count, not source
values. It replays original raw messages, verifies normalized bytes, enforces
frozen file-size bounds before parsing and rejects receipt mismatches.

Connection allowance is committed before I/O and never refunded, including
timeouts and crashes. The database caps a plan at eight connections and the
local UTC day at 100 across plans, with frozen minimum spacing. A separate
session lock admits one recorder in that database. Every frame INSERT checks
aggregate plan frame/byte/observation limits, exact sequence, current rights,
the frozen time window, freshness, receive-clock ordering across reconnects
and terminal state. Frame and terminal INSERTs serialize on the same fence.
Research/model/broker/source roles cannot create stream captures or reserve
connections. Current host UTC time and the ingestion capability remain trusted.

Each invocation attempts one connection. Authentication, subscription mismatch,
invalid data, idle/handshake timeout, close, expiry and interruption retain
explicit outcomes; there is no automatic reconnect or hidden historical
backfill. A process crash can leave an unresolved attempt or an unreferenced
already-published raw object. That is an unknown gap, not complete coverage.
After verifying the old process stopped, `close` records an irreversible gap
without refunding its debit; a later explicit start can use only the remaining
frozen allowance. Closing is refused while a native recorder owns the lock.

Minute OHLC prices use original JSON numeric lexemes and checked exact integer
micro-USD arithmetic. Nonrepresentable precision, invalid OHLC bounds,
incomplete/future minute intervals and unexpected symbols/channels fail closed.
VWAP is retained in raw evidence but is not substituted for OHLC or accounting.
Original and revised bars retain their actual complete-message capture times.
An as-of snapshot uses only captures strictly before the decision and selects
the latest eligible version per symbol/minute; equality is excluded.

This is an observation archive, not a complete continuous strategy service.
One-minute observations are never mislabeled as existing five-minute bars.
No reducer fabricates missing minutes, historical availability, corporate
actions or uninterrupted coverage. A regular-hours causal reducer, feed-to-
strategy/paper parity, durable replay-gap recovery and long-running operation
remain separate work.

Protocol sources checked for this increment:

- [Alpaca streaming authentication and subscriptions](https://docs.alpaca.markets/us/docs/streaming-market-data).
- [Alpaca stock minute bars and late updated bars](https://docs.alpaca.markets/us/docs/real-time-stock-pricing-data).
- [Pinned Tokio Tungstenite 0.30.0](https://docs.rs/crate/tokio-tungstenite/0.30.0), using Rustls certificate validation and bounded message/frame sizes.
