# Free Alpaca acquisition

`scripts/kerrco-alpaca` provides a finite, IEX-only launcher around the native
historical acquisition adapter. It defaults to the [protected ingestion
profile](PROTECTED.md), with its own database login and restricted mounts. It
accepts no trading commands, arbitrary program, provider URL, SIP selection,
subscription change, or account/terms acceptance.

## Configure credentials privately

The user identified `~/.bashrc` as the credential source, using
`ALPACA_API_KEY` and `ALPACA_SECRET_KEY`. The launcher reads only literal
assignments to those names and their canonical aliases, `APCA_API_KEY_ID` and
`APCA_API_SECRET_KEY`. It does **not** source or execute `.bashrc`. Supported
forms are:

```bash
export ALPACA_API_KEY="YOUR_KEY"
export ALPACA_SECRET_KEY='YOUR_SECRET'
```

Safe unquoted tokens and lines such as `"ALPACA_API_KEY": "YOUR_KEY",` are also
accepted. Command substitutions, variable expansion, backticks, appended shell
commands and conflicting duplicates/aliases are refused. Existing environment
aliases must agree with the file. Files must be regular, owned by the current
user, owner-private, without a symlink or additional hard link. A common mode0644
`.bashrc` must be made private explicitly before use. Never paste keys into chat,
requests, source files or command arguments.

```bash
chmod 600 ~/.bashrc
scripts/kerrco-alpaca check
# Or select another explicitly authorized owner-private literal-only file:
scripts/kerrco-alpaca --credentials-file /private/path/alpaca.env check
```

`check` prints only that both credentials are configured; it does not authenticate
with Alpaca or disclose their contents or lengths. Credentials go to the child
through its environment, never its argument list or a generated credential file.
The launcher disables memory core dumps before reading credentials and refuses
unknown nested request fields or credential-named fields before staging inputs.
The protected wrapper further passes sandbox options through an anonymous
descriptor. Provider and database credentials remain available to the trusted
host operator; this is not protection from the host owner or root. Standard
shell tracing must remain disabled while handling secrets.

## Acquire an explicitly reviewed request

Build and initialize the protected installation first, following
[PROTECTED.md](PROTECTED.md). Copy [the example request](../../config/examples/alpaca-feed.json)
to a private working location. Its placeholders deliberately do not assert
entitlement or permitted use. Set the actual licensed date range, independent
storage/research/AI/redistribution permissions, expiring entitlement, and finite
byte, row and page limits before running it. Keys alone do not establish those
permissions. The launcher requires `provider: "alpaca"` and `feed: "iex"` and
refuses SIP. The native adapter checks the full request contract, historical
recency, source rights and persistent provider quotas.

```bash
scripts/kerrco-alpaca register /private/path/request.json
scripts/kerrco-alpaca acquire /private/path/request.json
```

`register` needs no credential and issues no provider request. Both commands stage
canonical request bytes in the selected profile's inbox under a content digest;
the caller cannot substitute arbitrary command-line flags through the request
path. `acquire` invokes the fixed `feed-acquire` command with a default 900-second
wall-clock bound. Use `--timeout-seconds N` before the subcommand to choose a
bound from 1 to 3600 seconds. Interruption does not refund durable provider or
acquisition allowances. Resume the exact same request to retain its cursor and
consumed quota; a completed acquisition returns its retained result.

The explicit `--profile dev` or `--profile test` options use the ordinary local
launcher and its corresponding database. Those trust-authenticated profiles do
not provide the protected validation boundary. Global options precede the
subcommand. Child output is bounded and credential values are redacted before
forwarding. Source requests containing configured credential material are
refused before staging.

## Finite recurring backfill

`run-plan` supports recurring *invocation* of a preregistered, finite historical
queue. It starts no daemon and installs no cron or system service. Each call
dispatches at most one due request and returns. A trusted scheduler may invoke
the same command later; completed, expired, not-yet-due and exhausted plans issue
no provider requests. There is no automatic moving date window or unbounded
acquisition loop.

For example, `backfill-plan.json` beside two reviewed request files:

```json
{
  "schema": "alpaca-acquisition-plan/1",
  "requests": ["january.json", "february.json"],
  "max_attempts": 4,
  "not_before": 1796108400,
  "expires_at": 1796713200,
  "minimum_interval_seconds": 60
}
```

Replace timestamps with the intended finite operating window; they are Unix
seconds and must span at most 31 days. Plans have 1–32 explicit requests, at most
64 total attempts, and spacing from 60 seconds to one day.

```bash
scripts/kerrco-alpaca run-plan /private/path/backfill-plan.json
```

The launcher freezes the exact request bytes, profile and plan identity, takes
an exclusive nonblocking lock, then commits a started attempt and next-allowed
time **before** spawning acquisition. Failure or a launcher crash retains that
debit; the next due attempt resumes the same acquisition identity. A successful
request advances the finite queue. Changes to a request or plan at the retained
plan path are refused; a deliberately new plan path is required for a new queue.
The database-wide provider bucket still coordinates all acquisition identities
in that database. Other databases and other applications using the account are
outside this bucket.

Plan manifests, bindings and checkpoints live outside Git in the profile's
`acquisition-plans` directory, separate from the sandbox's artifact-store mount.
The combined frozen plan has a 4MiB bound. Canonical source-path bindings prevent
path aliases from silently replacing a retained queue. Plans contain no keys.
Preserve them with the corresponding database and source
artifacts; manual editing or rollback is not a supported way to reset allowances.
An interrupted `.next` checkpoint fails closed for operator inspection.

## Evidence and limitations

Run `python3 tests/test_alpaca_launcher.py` for synthetic credential, command
injection, file-permission, fixed forwarding, output redaction, finite timeout,
checkpoint/crash, expiry, pacing and input-replacement tests. These tests never
read real credentials or contact a provider.

An authenticated acquisition establishes transport, retained raw receipts and
import behavior. It does not independently validate corrected historical prices,
prove the absence of corporate actions, establish publication-time history,
approve a strategy, or activate live capital. See the [feed contract and primary
provider references](../implementation/FEEDS.md) for those boundaries.
