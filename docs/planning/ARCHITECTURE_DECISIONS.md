# Architecture decisions and alternatives

Status: proposed choices, not accepted implementation authorization. Date: 2026-12-01. External facts have links; other rows are design judgments. Revisit conditions prevent a preference becoming an accidental permanent constraint.

## Inspected baseline

The local repository `/home/sam/source/stonkbot` is empty, on unborn `main`, with no commits or tracked application files. No applicable parent/repository `AGENTS.md` was found. The configured origin is `https://github.com/SafeAF/stonkbot`; remote state was not fetched or changed. No reusable local application or tests exist. Inspection excluded credential directories.

The workstation reports Debian 12, Rust/Cargo 1.89.0, Python 3.11.2, PostgreSQL client 15.19, Ryzen 7 5700G (8 cores/16 threads), approximately 58 GiB total RAM with 14 GiB available at inspection, and approximately 174 GiB filesystem space available. DuckDB CLI was not found on PATH. These are observations, not a reserved resource grant, server inventory or compatibility qualification. No database connections, installs or running-service changes were made. Pin a supported PostgreSQL release and Rust MSRV during implementation; do not infer a local server from the client binary.

| ADR | Proposed decision | Alternative considered; reason and revisit trigger |
|---|---|---|
| A01 | Modular monolith with isolated workers; split execution only at a real trust boundary | Six agents as six network services add failure modes and cost without scientific independence. Revisit only measured scaling or separate ownership. |
| A02 | Rust pure financial/interpreter kernel; Python bounded science | All Python could reduce initial work, but unrestricted dynamic runtime increases the trusted financial surface. All Rust would duplicate mature statistical work. Benchmark and independently check numerical boundaries before adding native bindings. |
| A03 | Axum, SQLx, PostgreSQL; server-rendered HTML | Rails would offer faster CRUD and mature administration; using two authoritative business runtimes conflicts with the stated Rust preference without a demonstrated payoff. A SPA adds state and build dependencies for a single operator. Revisit if UI interaction genuinely needs client complexity. |
| A04 | Parquet manifests and DuckDB analytical reads; PostgreSQL metadata | TimescaleDB/clickhouse/object store unnecessary for 15 ETFs. Use Polars for Python work. Evaluate Rust Parquet/Arrow reader memory and stable ordering in Phase 1. Avoid copying the same history into every engine. |
| A05 | PostgreSQL durable jobs with explicit leases/fencing and artifact import | Redis/Celery/Temporal/Kafka introduce another operational authority. A queue library may be adopted only if it exposes required cancellation, attempts and fenced commits. |
| A06 | Typed declarative strategy AST, immutable semantic bundle | Arbitrary Python/Rust plugins make AI-produced production code and capability isolation much harder. WASM is optional later and still needs bounded imports and deterministic semantics. Unsupported research cannot silently become execution. |
| A07 | Build a small, tested authoritative core; adopt formats, scientific packages, protocol clients selectively | A complete adopted engine could save major effort. [Engine comparison](BACKTESTING_ENGINE.md) evaluates LEAN/NautilusTrader and Python research alternatives; use them as qualification/reference candidates rather than claim custom code is intrinsically safer. Before committing Phase 2 scope, run a separately authorized fit spike against required accounting/temporal fixtures and compare maintenance cost. |
| A08 | Separate validation dataset permissions plus finite disclosure budget | Random train/test splits leak time; repeated sealed tests contaminate holdout. A distinct model only changes prose, not statistical independence. Fresh forward evidence is the replenishable resource. |
| A09 | Long-only cash whole shares, regular sessions, next-observation execution initially | Short/margin/options/futures and intrabar path reconstruction enlarge accounting and inference risks. Admit each through an instrument capability and requalification gate. |
| A10 | Internal paper first; external paper adapter next; broker unresolved for live | Schwab access/auth terms are gated and cannot be promised unattended. A paper broker is not a fill oracle. See [broker feasibility](BROKER_INTEGRATION.md). |
| A11 | Default-deny live approvals signed outside research UI and verified by execution | Database booleans or model assertions are forgeable under research compromise. Signatures do not protect against the sole operator's compromised administration key. |
| A12 | No mandatory embeddings, GPU or continuous LLM | Structured metadata/full-text first; cheap deterministic hypothesis templates and scheduled tasks preserve no-provider operation. Add semantic search only if evaluation shows materially better duplicate detection. |
| A13 | Content identity includes interpreter, indicator, data and execution dependencies | Hashing only a JSON strategy permits hidden semantic drift. Historical datasets pin snapshots; live authority pins data contracts and logs each observed snapshot rather than freezing future data. |
| A14 | Separate execution datastore/host before live capital | Schemas and RLS alone cannot protect against superuser/host compromise. Initial validation isolation is against unprivileged agents, not absolute data secrecy. |

## Adoption policy

Prefer existing maintained components where contracts can be checked: exchange calendars, Parquet/Arrow readers, statistics, cryptographic primitives, HTTP/OAuth libraries, plotting, PostgreSQL and systemd. Do not implement cryptography, timezone rules, OAuth or covariance algorithms from scratch for novelty. Pin artifacts, inspect licenses and transitive dependencies, maintain small golden fixtures, and avoid scraping fragile undocumented APIs as a scientific foundation.

Every proposed dependency gets purpose, version/MSRV, license, update owner, isolation needs, tests, offline behavior, and removal path. Dependency evaluation is future authorized work; nothing was installed here. Avoid a large Rust/Python binding layer until batch file contracts are demonstrably inadequate.

## Decision records during implementation

Each accepted ADR records operator/reviewer, timestamp, alternative, evidence and implications. Changing a data-availability policy, fill semantics, financial precision, statistical decision rule or approval binding creates a new version and an impact review. A recent package release is not sufficient reason to reinterpret accepted historical artifacts.
