# Protected-profile read-only web lifecycle

The protected profile has a managed read-only operator UI. It uses the installed
SHA-256-addressed executable, the `kerrco_web` database login, the public artifact
store mounted read-only, and an explicit loopback listener. It does not grant
access to sealed inputs, ingestion credentials, validation approval, or live
orders.

After building and explicitly installing the current executable with
`scripts/kerrco-protected init`, use:

```bash
scripts/kerrco-protected web-start --port 8788
scripts/kerrco-protected status
scripts/kerrco-protected web-stop
scripts/kerrco-protected stop
scripts/kerrco-protected resume
scripts/kerrco-protected web-start --port 8788
```

To upgrade an already running dashboard, use `web-stop`, build, `init`, then
`web-start`. Installing another pinned executable does not replace a process
that is already serving the previous executable.

`web-start` defaults to port 8788. It accepts only `--port`, with a finite integer
from 1024 through 65535. The managed command is fixed to `web serve --port PORT`;
the executable binds `127.0.0.1` by default and rejects broad bind addresses.
No shell, arbitrary executable, host argument or environment override is exposed
by this lifecycle command. A stopped recognized PostgreSQL installation is
started first. No database, public artifact, sealed partition, disclosure receipt
or prior executable snapshot is reset.

Startup launches a stable Python parent in a new session. Its environment is
limited to fixed path, locale, home and temporary-directory values; provider keys,
`BASH_ENV` and caller database credentials are not inherited. The existing web
sandbox reads its own generated database credential and passes it through the
anonymous Bubblewrap argument descriptor. Credentials remain absent from host
process arguments and ordinary logs. Standard output/error go to owner-only
`.runtime/protected/web.log`; the UI should not be run with secrets in its
command arguments.

An owner-only atomic `web-process.json` receipt records the parent PID, Linux
process start tick, exact port and start time. Before reuse or signaling, the
launcher checks the process owner, `/proc` start tick and exact Python/script/
`web serve --port` argument sequence. An unrelated or reused PID is never adopted
or signaled. An identity mismatch retains the receipt and prevents replacement
or database shutdown. A dead/zombie process receipt can be removed without
signaling. Starting an already healthy managed UI on the same port is idempotent;
changing ports requires `web-stop` first.

The startup health check performs only `GET http://127.0.0.1:PORT/health`. It
requires HTTP 200, JSON content type, a bounded body, and exactly
`{"ok":true,"live_enabled":false}`. It does not read market bars, change state,
submit jobs, approve validation, or place orders. Startup has a finite health
deadline. An existing responding health endpoint is never adopted as this
managed process.

`status` reports the actual verified web PID, port, loopback URL, process state
and health result, together with the PostgreSQL state. A matching PID with a
failed health response remains distinguishable from a stopped process.

`web-stop` preserves PostgreSQL and all history. It sends SIGINT to the verified
parent and allows bounded grace, then uses bounded SIGTERM if needed. The parent
forwards those signals to its known Bubblewrap child. Bubblewrap's
`--die-with-parent` provides namespace cleanup; a retained exact-identity snapshot
of descendants supports a final bounded TERM cleanup. The launcher never sends
an unverified process-group signal. If verified processes remain, it reports a
failure and leaves PostgreSQL running. `stop` performs that web shutdown before
stopping PostgreSQL under the same lifecycle lock, preventing a concurrent web
start from racing between those operations. `start` and `resume` restart only
the recognized database; `web-start` explicitly starts the UI again.

The operator sandbox additionally mounts public artifacts read-only at
`/research-state`, while retaining its private inbox at `/inbox` and private state
at `/work/state`. This permits exact public-artifact verification for action
review without moving sealed files into research storage. Research, ingestion
and web sandboxes do not gain access to the private inbox.

The host operator and kernel remain trusted. This is rootless local namespace
isolation, not independent Unix identities or independent scientific acceptance.
The underlying protected sandbox still has finite per-process resource bounds
and no aggregate process-count cgroup or persistent disk quota.

`python3 tests/test_protected_web.py` runs synthetic lifecycle, PID reuse,
credential-argument, read-only mount, health-envelope, shutdown-order and
owner-only file checks. These tests do not contact Alpaca, read real bars or
start the protected UI. Real startup, HTTP availability and complete process
cleanup require a separate runtime check on the actual installed executable.
