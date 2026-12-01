# Protected independent confirmation

The protected confirmation path has separate authenticated research, operator,
and validator identities. It freezes candidate, execution, policy, search,
external-history, runner, partition, and information-family references before
measurement. It can issue an immutable conditional research claim; it never
authorizes capital or broker execution.

The ordinary `diagnose` and walk-forward commands remain exploratory diagnostics.
An attractive diagnostic, passing unit test, public historical snapshot, or
permission test is not independent confirmation or measured calibration.

## Authority and storage

The protected database is `kerrco_quant_protected`. Its cluster must authenticate
every connection, including local Unix-socket connections, using independently
held credentials. Research must have neither a trust-authenticated alternate
login nor validator/operator role membership. The launcher must keep validator
files, environment, socket alternatives, credentials, and installed program
writes outside research's filesystem and process namespaces. The host operator,
database owner, kernel, and root remain trusted administrators.

`migrations/research/0006_validation.sql` creates the private
`quant_validation_private` schema. No runtime principal receives schema usage,
table privileges, sequence privileges, or arbitrary SQL execution there.
`quant_validation` exposes fixed `SECURITY DEFINER` entry points with a pinned
`pg_catalog` search path and fully qualified private references. Every entry
point checks `session_user`, which is not a JSON field and does not change with
`SET ROLE`.

| Authenticated identity | Permitted actions |
|---|---|
| `kerrco_research` | Propose a frozen typed policy, submit a frozen candidate family, read its coarse request status/report |
| `kerrco_validation_operator` | Register canonical family/holdout/cohort mappings, inspect frozen request metadata, approve policy/request/calibration references, cancel an unfinished disclosure |
| `kerrco_validator` | Irreversibly reserve disclosure, read its exact sealed input once, finalize an immutable fixed-schema report |
| `kerrco_web` | No protected schema or API access |

The provisioner applies `quant_app::validation::ROLE_GRANTS_SQL` after creating
the three logins. The migration deliberately creates no passwords or implicit
role memberships. A research process cannot approve its own policy or request.
An operator approves an independently authored research proposal; this is a
permission boundary, not proof that the operator's scientific review was sound.

## Frozen objects and trusted runner

`ConfirmationPolicy` requires an explicit estimand, sampling interval, benchmark,
minimum effect, finite-family error/confidence, candidate bound, minimum evidence,
bootstrap replication/block rule/seed, assumptions, justification, and fixed
coarse disclosure schema. There is no supplied universal acceptance threshold.

`FrozenConfirmation` binds the exact strategy and execution references of every
candidate, sorted candidate identities, family, partition, policy, installed
runner, complete search manifest, and declared external history. The operator's
family definition binds the same search and external-history references. Mutable
approval rows cannot replace an earlier review: reviews and definitions are
append-only and exact idempotent calls must match their original payloads.
An explicit `complete_program_identity` must match the independently reviewed
calibration's exact discovery program. Legacy requests missing this optional
field retain their original content identity and remain unqualified.

The holdout `PrivatePartition` includes a canonical overlapping-cohort identity,
source snapshot, previous-exposure attestation, and private source payload. The
trusted fixed Rust runner must decode this payload as sealed source bars plus
frozen typed strategy/execution definitions, verify every content reference,
compute candidate and benchmark outcomes itself, and enforce exact synchronized
evaluation timestamps. It must never accept researcher-supplied hidden return
series, executable paths, SQL, arbitrary scripts, or precomputed qualification
claims. The generic private payload in the control-plane library is a storage
envelope, not an alternate measurement endpoint.

Historical data may already be familiar or previously observed. The operator
must record that exposure and refuse an independence claim that the history
cannot support. Filesystem secrecy cannot make famous historical outcomes
unknown to humans or pretrained models.

## Irreversible disclosure protocol

1. Research proposes the frozen policy and request. The operator independently
   reviews the policy, full candidate family, history, partition, and runner.
2. Validator first checks only immutable metadata through `preflight_runner`.
   A different installed executable is rejected before any disclosure debit.
   The launcher also protects older installed binaries and permits only exact
   allowlisted validator arguments.
3. Validator calls `reserve(request_id, lease_seconds)` as a standalone committed
   transaction. A global lock atomically checks and consumes both the family
   and overlapping-cohort resources **before any private read**.
4. Validator calls `read_reserved(request_id, fence)` once. The database changes
   the reservation to `reading` before releasing the sealed payload. The client
   validates content identities before executing the fixed runner.
5. Validator submits one frozen report through `finish`. The database checks
   the exact request/policy/runner, lease, cancellation, immutable fence, fixed
   outcome, calibration approval, and `live_eligible=false`.
6. Research may read only the predefined coarse report. Numerical diagnostics,
   hidden return series, and internal report precision remain private.

A family and an overlapping cohort each have a global budget of exactly one.
There is no runtime reset, lease renewal, requeue, reclaim, cancellation refund,
or delete endpoint. A crash before reading, a lost read response, an invalid
measurement, expiry, or cancellation leaves the resource spent. A stale fence
cannot read or publish. A successful exact retry returns the immutable historical
coarse report and current independent-review context without reading the holdout
again; changed historical reports fail.

Only the trusted operator can register aliases or assign cohort identities.
Partitions containing the same or overlapping observations must share a cohort.
The database prevents resetting a known cohort by renaming its dataset, family,
request, or candidate. Migration `0009_validation_lineage.sql` also debits the
entire declared undirected transitive family lineage: ancestors, descendants,
aliases, cycles, and links registered after an earlier disclosure share the
spent resource. Family registration and disclosure reservation use the same
advisory lock. Traversal stops on a finite reviewed resource bound of 2,048
family definitions and 16,384 declared links; it never silently truncates a
lineage to grant access. The database cannot infer arbitrary undocumented overlap or
off-platform search: those mappings and completeness attestations require
independent review. Restore must preserve the newest spent-resource ledger;
restoring an old whole cluster is not permission to query an old holdout again.

Migration `0011_validation_lineage_review.sql` handles new information about
previously consumed families. If a later declared relationship joins multiple
spent disclosures, it appends permanent independent-review holds for every
affected request and preserves its historical report. Responses separate
`historical_report` from `current_review`; the latter sets `review_required=true`,
`effective_qualified_for_bounded_research_claim=false`, and
`effective_outcome=REVIEW_REQUIRED`. Cached responses expose the current hold.
A held unfinished measurement cannot publish a new qualification. No runtime
endpoint releases a hold or restores the disclosure budget.

Cancellation serializes against report publication by locking the reservation.
A completed report cannot be cancelled or rewritten. Leases bound acceptance
time, while their expiry never replenishes evidentiary resources.

## Statistical scope

`quant_core::confirmation::confirm` accepts only exactly aligned synchronous
candidate and benchmark net simple returns for the complete frozen family. It
calculates paired excess means and deterministic stationary-bootstrap basic
one-sided lower intervals with Bonferroni allocation across that family. The
same deterministic bootstrap index sequence is used across all candidates,
preserving synchronous cross-candidate dependence. There is no selection of
seeds or block lengths after observing the result. The empirical tail must have
enough replication resolution for the declared maximum family.

These intervals are approximations conditional on the reviewed stationarity,
dependence, moment, benchmark, execution, chronology, and information-history
assumptions. They are not finite-sample distribution-free guarantees. Insufficient
observations, unsupported block history, or degenerate excess returns produce
`INCONCLUSIVE`; malformed alignment, invalid observations, or runner failures
produce an invalid measurement or a spent unfinished reservation.

Without an operator-approved matching `ReviewedCalibration`, the result remains
`INCONCLUSIVE`, even if every lower interval looks attractive. A calibration
approval must reference the exact evidence manifest, full program identity,
null-scenario manifest, positive controls, confidence allocation, policy, runner,
matching complete discovery program, and independently reviewed scope. Every
reference must match the same approved calibration record. The policy references the evidence manifest
digest; the approval binds that evidence to the exact complete policy identity.
This avoids a circular policy/approval content hash.

The platform does not generate genuine complete-program calibration evidence
by writing these references. No production calibration, real-market alpha,
independent human scientific review, or protected confirmation pass is implied
by the implementation or its synthetic tests. With genuine reviewed evidence,
the frozen finite-family rule can report
`QUALIFIED_FOR_BOUNDED_RESEARCH_CLAIM` for a candidate whose simultaneous
conditional lower bound exceeds the precommitted minimum effect, or `FAIL`
when none does. Both keep `live_eligible=false`.

## Verification

The protected runtime has explicit lifecycle commands:

```sh
scripts/kerrco-protected init
scripts/kerrco-protected start
scripts/kerrco-protected status
scripts/kerrco-protected probe
scripts/test-protected
scripts/kerrco-protected stop
```

`init` installs the current binary by SHA-256 into the private runtime and
provisions the dedicated local SCRAM cluster. A later code build is activated
only by another explicit `init`; existing frozen runner identities continue to
name their original bytes. No system service, sudo account, provider call, or
broker action is involved. There is deliberately no protected-state reset
command that would erase consumed confirmation resources.
For an old frozen request, select an exact previously installed binary with
`scripts/kerrco-protected --runner HASH validator validation run REQUEST_ID`.
Its checksum, readonly installation, and preflight identity must still match.
Selecting another binary never authorizes a new disclosure.

Role commands execute the fixed installed binary inside their own sandbox:

```sh
scripts/kerrco-protected research validation runner-identity
scripts/kerrco-protected research validation propose-policy /inbox/policy.json
scripts/kerrco-protected operator validation register-family /inbox/family.json
scripts/kerrco-protected operator validation register-partition /inbox/partition.json
scripts/kerrco-protected research validation submit /inbox/request.json
scripts/kerrco-protected operator validation review-request REQUEST_ID
scripts/kerrco-protected operator validation approve-policy POLICY_ID REVIEW_DIGEST
scripts/kerrco-protected operator validation approve-request REQUEST_ID REVIEW_DIGEST
scripts/kerrco-protected validator validation run REQUEST_ID
scripts/kerrco-protected research validation status REQUEST_ID
```

Research `/inbox` maps to `.runtime/protected/public/inbox`; operator and
validator `/inbox` maps to `.runtime/protected/private/inbox`. Prepare private
source bundles directly in that private inbox. Review digests identify retained
independent review evidence; a fabricated digest is not a completed review.
`scripts/test-protected` generates explicitly synthetic fixtures and software
review references, exercises the actual protected role connections and runner,
and keeps all market/calibration/capital qualification flags false. Its receipt
identifies the exact installed binary and is retained under private state.

Core tests check deterministic byte-identical diagnostics, a strong signal that
remains inconclusive without calibration, invalid timestamp alignment, and
degenerate samples. `crates/quant-app/tests/confirmation_postgres.rs` is an ignored
real-PostgreSQL integration test, run only with administrative
`KERRCO_TEST_DATABASE_URL` in the disposable `kerrco_quant_test` database. It checks
private-table denial, role-impersonation denial, web denial, reservation-before-read,
once-only release, coarse disclosure, overlapping-cohort exhaustion across new
aliases/families, crash-spent behavior, cancellation, stale fences, immutable
reports, and exact completed-request retries. It must pass on a real server;
compilation or a mock is not evidence of enforced database permissions. Tests
also cover late lineage holds without historical mutation, program-mismatched
calibration rejection, no-debit runner mismatch, and direct private-core denial.

The protected launcher separately exercises actual authenticated role
connections and filesystem/process/network denial. Those results qualify the
tested local controls, not protection from a trusted host administrator or an
unmeasured scientific promotion program.
