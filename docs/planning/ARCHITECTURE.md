# Architecture

Status: proposed, 2026-12-01. Read [decisions](ARCHITECTURE_DECISIONS.md) for alternatives and [security](SECURITY_THREAT_MODEL.md) for the limits of each boundary.

## Deployment and trust boundaries

Build one modular application, a pure Rust kernel, PostgreSQL metadata, and immutable local files. Processes differ where permission requires it; six logical seats do not imply six services. The following is the eventual shape; Phase 1 has only an ingestion command and catalog, Phase 2 adds offline replay, and no execution process exists until paper/live phases.

```mermaid
flowchart LR
  U[Operator] --> WEB[Axum operator UI]
  WEB --> APP[Application commands and durable jobs]
  EXT[Untrusted providers] --> ING[Allowlisted ingestion adapter]
  ING --> RAW[Immutable raw objects]
  RAW --> NORM[Normalizer and quality gate]
  NORM --> DATA[Versioned Parquet manifests]
  APP --> RDB[(Research PostgreSQL)]
  APP --> RW[Restricted research workers]
  RW --> K[Pure Rust strategy simulation ledger kernel]
  DATA --> RW
  APP --> GATE[Validation submission gateway]
  GATE --> VAL[Isolated validator runner]
  SEALED[Private dataset store] --> VAL
  VAL --> VDB[(Private validation catalog)]
  VAL --> REPORT[Limited signed result artifacts]
  REPORT --> RDB
  U --> CTRL[Separate approval control]
  CTRL --> SIGN[Human authorization manifest]
  SIGN --> EXE[Deterministic execution and risk process]
  FEED[Qualified live feed] --> EXE
  EXE --> EDB[(Execution ledger and reservations)]
  EXE <--> BR[Broker]
```

Workers consume input bundles, not arbitrary SQL/network tools. The research UI may request eligible transitions but has no execution credential, approval signing key, or role capable of creating authoritative live approvals. Displaying an approval form is not authority to sign. A separate local control command/service authenticates the human and validates the full evidence bundle. Execution verifies signatures, revocation epoch, policy ceilings and runtime capability without trusting the research database.

Initially separate validator Linux user and database with private dataset directory are sufficient against a compromised unprivileged research process. They are not isolation from host root or a kernel exploit. Before live capital, use a separately administered execution host or VM with an isolated database/secret store and minimal authenticated message intake. Keeping execution on the research workstation is not the default live architecture.

## Modules and eventual crates

Start with three crates only when implementation is authorized. Names below describe ownership rather than scaffolding requested now.

| Boundary | Initial location | Responsibility and forbidden dependencies |
|---|---|---|
| Domain, strategy AST, interpreter, indicators | `crates/quant-core/src/strategy` | Typed values and time-bounded data views; no SQL/HTTP/filesystem/provider SDK |
| Simulation and financial ledger | `quant-core/src/simulation`, `ledger` | Ordered events, postings, accounting invariants; no wall clock or hidden randomness |
| Risk and portfolio rules | `quant-core/src/risk`, `portfolio` added later | Pure checks/allocation; side effects committed by application transaction |
| Commands, registry, workflow and reports | `crates/quant-app` | Permissions, state transitions, jobs, metadata transactions; calls kernel |
| PostgreSQL, data readers, providers, Axum/CLI | `crates/quant-adapters` | Explicit I/O ports, bounded parsing, environment-specific capabilities |
| Validator launch profile | App binary under `q-validate` | Private input mapping and reviewed policy; Python stats subprocess without network |
| Execution boundary, Phase 5/7 | Separate binary; extract `quant-execution` if useful | Same kernel; restricted broker adapter and account transaction owner; no LLM dependency |

Python notebooks never become an alternate authoritative live interpreter. Scientific reports use pinned NumPy/SciPy/Polars packages and a minimal independent accounting reference. Python may explore unsupported ideas, but such results are labeled exploratory until represented and revalidated in supported semantics.

Proposed future repository layout:

```text
Cargo.toml                 # only after implementation authorization
crates/{quant-core,quant-app,quant-adapters}/
research/{reference,notebooks}/
schemas/{strategy,experiment,approval}/
migrations/{research,validation,execution}/
tests/{fixtures,reference,properties,faults,browser}/
ops/{systemd,runbooks}/
docs/{planning,decisions,operations}/
```

Runtime data, credentials, notebooks with private data, and generated artifacts live outside Git under separately owned state directories. Immutable artifacts are SHA-256 addressed with typed manifests, schema versions, byte sizes and media types. Atomic publication writes a temporary object, flushes, renames, then transactionally registers its hash. Readers verify checksums before use. Orphan objects can be quarantined; a database row never points to a partially published object.

## Core ports and event flow

Illustrative contracts, not application code:

```text
Decision = evaluate(StrategyBundle, AsOfDataView, StrategyState, PortfolioView)
Proposal = plan(Decision, InstrumentContract, ExecutionPolicy)
RiskDecision = check(Proposal, AccountSnapshot, Reservations, RiskPolicy, Authority)
Event = {schema, event_id, source_id, source_sequence?, event_time,
         publication_time?, ingestion_time, available_time, payload_hash}
```

One observation clock advances all interpreters. Historical replay swaps a clock and fill adapter; paper/live replace ingestion/execution adapters. Backtesting and live share decisions and order semantics, not an assertion that a bar simulator reproduces actual fills. Data readiness and feature semantics are identical and explicitly pinned.

Research flow: registered hypothesis → frozen experiment/variants → reserved compute → bounded worker → verified artifact import → exploratory report → gated validator → signed validation report → paper nomination. All transitions use compare-and-swap versions and actor-specific permissions. No research output itself grants capital.

Trading flow: qualified observation → supported strategy bundle → intent with deterministic id → aggregate allocation/netting → one account transaction locks authoritative state, checks authority/risk and reserves capacity → durable outbox → dispatch/recheck → broker reconciliation → deduplicated fill import → ledger → attribution. The network is outside the transaction; ambiguous submissions retain reservation and block replacement until resolved. See [risk](RISK_MANAGEMENT.md) and [brokers](BROKER_INTEGRATION.md).

## Growth without a distributed platform

PostgreSQL row leases plus bounded workers replace a message broker. LISTEN/NOTIFY may wake workers but is not durable delivery. Parquet stores large history; DuckDB queries registered manifests offline with extension/network access disabled. Do not expose arbitrary DuckDB SQL or external-file functions to agents. PostgreSQL stores searchable metadata and current transactional authority rather than every price tick.

Later a small VPS may host ingestion, paper monitoring, and a private UI while the workstation handles research. Transfer immutable allowlisted bundles over authenticated transport, verify hashes and leases, and tolerate disconnected workers. Never stretch a local path assumption or open database port across the internet. Distributed workers are justified only after measured saturation and a review of licensing, data egress and validation leakage. Execution has a single fenced account owner; research scalability never introduces multiple order dispatchers for one account.
