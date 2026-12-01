# Database and artifact design

Status: illustrative design, 2026-12-01. No migrations or schema have been implemented. Use PostgreSQL transactional metadata and immutable files for bulky events/results. Begin with the Phase 1 subset; avoid creating live tables until that boundary is authorized.

## Entity map

```mermaid
erDiagram
  HYPOTHESIS ||--o{ STRATEGY_VERSION : formalizes
  HYPOTHESIS ||--o{ EVIDENCE_LINK : supported_or_contradicted
  SOURCE ||--o{ EVIDENCE_LINK : grounds
  STRATEGY_VERSION ||--o{ EXPERIMENT : evaluated_by
  EXPERIMENT ||--|{ TRIAL : enumerates
  TRIAL ||--o{ RUN_ATTEMPT : executed_as
  DATASET_MANIFEST ||--o{ RUN_ATTEMPT : pins
  RUN_ATTEMPT ||--o{ ARTIFACT : produces
  VALIDATION_POLICY ||--o{ VALIDATION_SUBMISSION : governs
  STRATEGY_VERSION ||--o{ VALIDATION_SUBMISSION : submitted
  VALIDATION_SUBMISSION ||--o{ VALIDATION_REPORT : produces
  STRATEGY_VERSION ||--o{ LIFECYCLE_EVENT : transitions
  VALIDATION_REPORT ||--o{ HUMAN_AUTHORIZATION : supports
  HUMAN_AUTHORIZATION ||--o{ TRADING_INTENT : bounds
  TRADING_INTENT ||--o{ RISK_RESERVATION : requires
  TRADING_INTENT ||--o{ BROKER_ORDER : dispatches
  BROKER_ORDER ||--o{ FILL_EVENT : receives
  FILL_EVENT ||--|| JOURNAL : posts
  JOURNAL ||--|{ POSTING : balances
```

These are logical relations; private validation reports and execution authority are not writable foreign-key targets in the research database. Gateways exchange verified signed manifests across databases. A research mirror has provenance and observation time and cannot become an authority source.

| Group / phase | Proposed tables and essential fields | Constraints |
|---|---|---|
| Catalog / P1 | `providers`, `license_versions`, `instruments`, `symbol_intervals`, `calendar_versions`, `raw_objects`, `dataset_versions`, `dataset_objects`, `quality_findings` | Permanent instrument IDs; nonoverlapping symbol intervals per venue; raw content hash/size unique; immutable manifests reference existing objects; availability contract and license attached |
| Kernel proof / P2 | `engine_builds`, `semantic_bundles`, `strategy_versions`, `run_manifests`, `result_artifacts` | Canonical digest unique; exact dependency hashes; event prefix and initial-state identity; bounded artifact sizes |
| Registry / P3 | `hypotheses`, `experiments`, `trial_definitions`, `trial_edges`, `run_attempts`, `validation_policy_versions`, `validation_submissions`, `lifecycle_events` | Registered before result disclosure; parameter assignment distinct from retries; immutable failed/cancelled attempts; state transitions compare expected predecessor |
| Private validation / P3 | `sealed_manifests`, `cohort_access`, `query_reservations`, `private_validation_runs`, `disclosures` | Separate database/user/storage; atomic finite query consumption by campaign and dataset lineage; one request key maps to one result; releases not editable by research |
| Knowledge / P4 | `sources`, `claims`, `evidence_links`, `contradictions`, `genealogy_edges`, `summaries`, `source_spans`, `research_questions` | Directional relation type; provenance/digest/citation anchors; FTS indexes; summary never replaces its sources |
| Jobs/providers / P4 | `jobs`, `job_attempts`, `budget_accounts`, `budget_reservations`, `provider_requests`, `tool_calls`, `audit_events` | Tenant/principal scope, deadline, fenced attempt token, idempotency key, worst-case monetary reservation; append-only attempt history |
| Paper / P5 | `paper_sessions`, `observations`, `intent_events`, `sim_orders`, `fill_events`, `journals`, `postings`, `lots`, `reconciliation_runs` | Explicit environment everywhere; unique source fill key; posted journal atomic with economic position projection |
| Portfolio / P6 | `allocation_policy_versions`, `allocation_runs`, `virtual_books`, `allocation_lines`, `attribution_events` | Sum of virtual books plus house account equals aggregate; no hidden generated cash or positions |
| Isolated execution / P7 | `authorization_manifests`, `revocation_events`, `account_state`, `risk_policy_versions`, `risk_decisions`, `reservations`, `order_outbox`, `broker_orders`, `broker_events`, ledger tables | Signed identity/account/environment binding; monotonic account revision/epoch; unique logical intent+revision; unknown orders reserved; no research grants |

## Representative immutable contracts

```text
Experiment {
  id, hypothesis_id, registered_at, author_principal,
  family_id, parent_trials[], information_set_id,
  strategy_template_digest, parameter_assignments_digest,
  dataset_manifest_digest, benchmark_digest, costs_digest,
  split_plan_digest, primary_endpoint, selection_rule_digest,
  compute_budget, policy_digest, status_projection_version
}
RunAttempt {
  id, trial_id, attempt_no, lease_fence, input_manifest_digest,
  started_at, ended_at?, outcome, error_artifact?, output_digest?,
  runtime_profile_digest, seed, prior_disclosures_digest
}
```

A retry with identical inputs has a new attempt, not a new scientific claim or erased failure. A changed parameter, window, feature, universe, endpoint or feedback-informed design is a new trial, even if the author calls it a “fix.” Infrastructure-only reruns are separately tagged and never silently improve the reported research history.

## Transactions and authority

Use primary/unique/check/foreign-key constraints for basic identity. Cross-row journal balance and transition permissions require narrowly scoped transactional procedures or application transactions backed by privileges that deny direct table writes. Verify through hostile-role integration tests; do not rely on a Rust type to constrain other SQL clients. Deferred balancing checks are evaluated at journal commit, including empty/unbalanced journal rejection.

Account risk mutations lock the single `account_state` row before reading account-dependent state and update its revision in the same transaction. All order/fill/reserve/authority updates use this lane and consistent lock order. Validation query and LLM budgets use their own atomic reservation lanes. Use serializable isolation for multi-row decisions where appropriate, retry entire aborted transactions with the same idempotency key, and never replay external side effects inside such retries. PostgreSQL documents row locking and serialization failures; these are mechanisms to test, not automatic business correctness. [Locking](https://www.postgresql.org/docs/17/explicit-locking.html), [isolation](https://www.postgresql.org/docs/17/transaction-iso.html).

Queue claims may use `FOR UPDATE SKIP LOCKED`; its deliberately inconsistent view is appropriate for claiming work, not risk or accounting snapshots. [PostgreSQL SELECT](https://www.postgresql.org/docs/17/sql-select.html).

## Roles, append-only evidence and retention

Separate migration owner (`NOLOGIN` during runtime), UI read/command role, ingestion writer, scheduler, research result importer, validator, and execution roles. No runtime role owns schema/tables, has `BYPASSRLS`, can set privileged roles, install extensions or create functions. Explicitly revoke public schema/function defaults. RLS is defense in depth for research cohorts, never the sole execution boundary: superusers and `BYPASSRLS` roles bypass it. [PostgreSQL RLS](https://www.postgresql.org/docs/17/ddl-rowsecurity.html).

Append-only grants and hash chains deter runtime rewriting; they cannot withstand database-owner/root tampering. Periodic manifests and signed audit checkpoints are copied to independently controlled backups. Corrections append linked reversals/supersession records. Rebuildable projections identify the event prefix consumed; migrations never rewrite historic semantic inputs. Sensitive broker identity/account data stays in execution; UI gets redacted read-only mirrors.

Retain every trial definition, attempt outcome, selection/disclosure event, approval and financial event. Large intermediate files may expire only under a versioned policy that preserves the minimum reproducibility bundle; qualified result inputs cannot be silently garbage-collected. License-mandated deletion can make replay unavailable: retain a tombstone/hash/terms record where permitted and mark the affected evidence unrepeatable and ineligible for promotion. Backups must honor the same license constraints.
