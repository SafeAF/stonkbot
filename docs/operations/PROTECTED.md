# Protected confirmation runtime

The protected profile is separate from ordinary development and test clusters.
It runs a dedicated project-local PostgreSQL 15 cluster with SCRAM authentication
on every local connection, separate random role credentials, no TCP listener, and
an installed executable addressed by its SHA-256 digest. It does not install a
system service or change system accounts. The host operator, database owner,
root, and kernel remain trusted. This is rootless namespace isolation, not
independent Unix accounts or independent human scientific review.

## Initialize and operate

Requirements: Debian PostgreSQL client tools, extracted local server packages,
`bubblewrap` with enabled unprivileged user namespaces, and a built executable.

```bash
cargo build --workspace --locked --offline
scripts/kerrco-protected init
scripts/kerrco-protected probe
scripts/kerrco-protected status
scripts/kerrco-protected research validation runner-identity
scripts/kerrco-protected stop
scripts/kerrco-protected start
```

`init` preserves recognized existing state, applies source-checked migrations,
provisions finite permissions, and installs the current build as a new immutable
snapshot. Existing snapshots and frozen requests keep their old runner identity. A preflight identity check rejects a mismatched installed runner before consuming any disclosure; installation does not silently migrate an old frozen request.
Use `init` explicitly after rebuilding to install the new executable. A retained exact version can be selected with `scripts/kerrco-protected --runner HASH validator validation run REQUEST_HASH`; the launcher verifies its installed bytes and frozen identity before any debit. `start`
resumes the existing installation. There is no protected reset or automatic
restore command, and no lease reclamation or disclosure refund.

Runtime state is `.runtime/protected`, mode0700, outside Git. `secrets` contains
separate mode0600 generated passwords; never copy them into a repository, a
request, a public artifact, or chat. `public/inbox` is the operator's staging area
for research/ingestion JSON. `private/inbox` is the staging area for sealed source
bundles and independent operator records. Both appear as `/inbox` within their
respective runtime. Research cannot see the private inbox, host home, source
checkout, credential directory, database files, or other processes' namespaces.

The fixed command wrappers are:

| Wrapper | Database login | Files and network |
|---|---|---|
| `research` | `kerrco_research` | Public artifacts read/write, public inbox read-only; no external network |
| `ingest` | `kerrco_ingest` | Public artifacts read/write, public inbox read-only; host network for fixed HTTPS providers |
| `web` | `kerrco_web` | Public artifacts read-only, public inbox read-only; host network for explicit loopback HTTP |
| `operator` | `kerrco_validation_operator` | Private inbox read-only and private state read/write; no external network |
| `validator` | `kerrco_validator` | Private inbox read-only and private state read/write; no external network |

Every sandbox receives only its own credential through an anonymous options descriptor; credentials are absent from host process arguments and disk argument files. All mount the database socket
directory **read-only**: existing socket connections work, while socket replacement
and fake-server credential relaying are denied. The executable and system tools
are read-only. A new mount, PID, IPC, UTS, user and (except ingest/web) network
namespace, dropped capabilities, disabled nested user namespaces, no-new-privileges,
private temporary files, and closed inherited descriptors enforce the tested
local boundary. CPU, address space, output-file and descriptor bounds apply.
There is no aggregate process-count cgroup or persistent disk quota: availability
under malicious fork or disk-exhaustion attacks is not qualified.

An administrator can deliberately invoke any wrapper or inspect host state. Do
not run untrusted research directly on the host and call that protected. The
ordinary `kerrco-local` trust-authenticated development profile is not a protected
validation environment.

## Frozen sealed replay

The command sequence is intentionally split across identities:

```bash
scripts/kerrco-protected research validation propose-policy /inbox/policy.json
scripts/kerrco-protected operator validation register-family /inbox/family.json
scripts/kerrco-protected operator validation register-partition /inbox/partition.json
scripts/kerrco-protected operator validation approve-policy POLICY_HASH REVIEW_HASH
scripts/kerrco-protected research validation submit /inbox/request.json
scripts/kerrco-protected operator validation review-request REQUEST_HASH
scripts/kerrco-protected operator validation approve-request REQUEST_HASH REVIEW_HASH
scripts/kerrco-protected validator validation run REQUEST_HASH
scripts/kerrco-protected research validation status REQUEST_HASH
```

Those commands implement review capability; executing them is an operator action,
not evidence that a genuine independent methodological review has occurred. A
review reference is a content digest of retained review evidence, not a magic
approval flag. No real policy or calibration approval has been supplied by this
implementation's synthetic software tests.

`PrivatePartition.private_payload` is a strict `sealed-replay-bundle/1` object:

- `dataset`: complete `dataset-input/1`, exact source content;
- `calendar`: complete licensed `session-calendar/1`;
- `benchmark`: `{strategy, execution}`;
- `candidates`: map of candidate digest to `{strategy, execution}`.

A request may bind `complete_program_identity` to the independently reviewed complete research program. Missing or mismatched program identity cannot qualify a claim, even with an approved policy and binary.

All identity domains use SHA256(domain UTF-8 + NUL + canonical JSON), with sorted
object keys and exact financial strings. Source snapshot identity uses
`sealed-dataset-input/1` over the exact dataset. Strategy and execution identities
use `strategy/1` and `execution/1`. Candidate identity uses
`confirmation-candidate/1` over `[strategy_id, execution_id]`. The enclosing
partition digest freezes calendar, benchmark execution, candidate definitions,
source payload and exposure attestation together. The policy's benchmark ID
binds the strategy; the partition additionally binds its execution configuration.

The fixed runner enforces an explicit action-free unadjusted history, complete
calendar coverage, matching universes and initial capital, synchronous interval
deliveries, full nominal intraday intervals (no closing stubs), monotonic availability, exact candidate/spec identities, installed
runner identity, declared sampling frequency, fixed estimand, and aggregate work
bounds. It computes all returns privately from source bars. The only supported
estimand is `mean paired net simple return`. No return-vector import, executable
callback, arbitrary SQL or plugin can become a protected measurement.

The disclosure debit commits before private data is read. Each family lineage
and each overlapping cohort is spent once globally. New names, descendants,
aliases, linked families, failures, cancellation, crashes and expiry cannot
replenish it. Exact completed retries return the same historical coarse report without
re-reading data, accompanied by current review context. A late family merge that
reveals multiple prior disclosures appends permanent review holds; effective
qualification becomes false while original reports remain immutable. Invalid private computation yields a fixed INVALID envelope;
private parsing errors, observations and numerical precision are not printed.
Synthetic inputs always remain INCONCLUSIVE. Matching independent complete-program
calibration approval is required for any conditional research claim; even that
claim has `live_eligible=false`.

The operator must identify all overlap and prior exposure. The software cannot
infer undisclosed off-platform research or make widely known history unknown.
See [the statistical/control-plane contract](../implementation/VALIDATION.md).

## Preservation and verification

Preserve the entire protected cluster, credentials, installed binary snapshots,
private files and newest disclosure ledger in owner-only backups. An old database
restore must never create a fresh evidentiary budget. No automatic protected
restore/reset path is exposed. Disaster recovery, independently retained spent
checkpoints, remote backups and production recovery acceptance remain separate
operating work; ordinary development restore checks do not qualify them.

```bash
scripts/kerrco-protected probe
scripts/test-protected
```

The first command exercises real denied access and credential impersonation. The
second performs actual SCRAM-authenticated, sandboxed research/operator/validator
round trips using explicitly synthetic private bars. It tests the trusted replay,
exact cached retries, family/cohort exhaustion, lineage, cancellation, malformed
frozen specifications, and public-artifact leak checks. It never approves
calibration or provides market evidence. Generated synthetic attempts remain in
the protected audit history; they are not seeded qualified strategies.
