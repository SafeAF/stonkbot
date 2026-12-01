# Requirements and coverage

Status: accepted assignment constraints with proposed implementation interpretation, 2026-12-01. “Must” below records a requirement; detailed designs remain proposals until operator acceptance. Acceptance evidence must distinguish implementation, verification, independent review, and human authorization.

| ID | Requirement and observable obligation | Primary design | First gate |
|---|---|---|---|
| R01 | Useful scientific output includes no eligible strategy; retain failures and contradictory evidence | [Vision](VISION.md), [knowledge](KNOWLEDGE_BASE.md) | G0, G3 |
| R02 | Six seats; no self-approval or agent override of gates | [Mandates](AGENT_MANDATES.md), [security](SECURITY_THREAT_MODEL.md) | G0, G4 |
| R03 | Debian, modest modular monolith, Rust authority, isolated Python research | [Architecture](ARCHITECTURE.md), [decisions](ARCHITECTURE_DECISIONS.md) | G0–G2 |
| R04 | Provider-independent daily/hourly/five-minute data; immutable raw and reproducible temporal snapshots | [Data](DATA_ARCHITECTURE.md) | G1; frequencies staged |
| R05 | Configurable ETF universe; leveraged/inverse denied live by default; later asset expansion | [Vision](VISION.md), [risk](RISK_MANAGEMENT.md) | G1, G7 |
| R06 | Shared deterministic strategy semantics, explicit fill uncertainty, event-driven replay | [Language](STRATEGY_LANGUAGE.md), [engine](BACKTESTING_ENGINE.md) | G2, G5 |
| R07 | Exact ledger conservation, cash/positions/corporate actions/costs; independent reference proof | [Accounting](FINANCIAL_ACCOUNTING.md) | G2 |
| R08 | Typed immutable strategies, bounded computation, no future/data/file/network capabilities | [Language](STRATEGY_LANGUAGE.md) | G2 |
| R09 | Registry precedes exploration; every parameter/variant/trial and adaptive lineage retained | [Statistics](STATISTICAL_VALIDATION.md), [database](DATABASE_DESIGN.md) | G3 |
| R10 | Reviewed statistical policy, cost/regime/factor sensitivity, finite holdout access | [Statistics](STATISTICAL_VALIDATION.md) | G3 |
| R11 | Persistent bounded research, deduplication, budget reservations, retry/cancel and no-AI mode | [Orchestration](RESEARCH_ORCHESTRATION.md) | G4 |
| R12 | Support composable strategy families without arbitrary production code | [Language](STRATEGY_LANGUAGE.md), [roadmap](IMPLEMENTATION_ROADMAP.md) | G2, G8 |
| R13 | Durable evidence and provenance; structured/full-text retrieval before optional embeddings | [Knowledge](KNOWLEDGE_BASE.md) | G3–G4 |
| R14 | Enforced lifecycle, actor/evidence gates, exact-version human approvals and revocations | [Lifecycle](ACCEPTANCE_GATES.md) | G3–G7 |
| R15 | Virtual strategy books, real aggregate book, competing signals, attribution, zero allocation | [Portfolio](PORTFOLIO_MANAGEMENT.md), [accounting](FINANCIAL_ACCOUNTING.md) | G6 |
| R16 | Broker abstraction with paper and Schwab feasibility, no funded account for development | [Brokers](BROKER_INTEGRATION.md) | G5, G7 |
| R17 | Atomic aggregate risk, pending/unknown orders reserved, fail-closed and explicit exposure recovery | [Risk](RISK_MANAGEMENT.md) | G5–G7 |
| R18 | Deterministic execution, idempotent local effects, ambiguous-network reconciliation | [Brokers](BROKER_INTEGRATION.md), [risk](RISK_MANAGEMENT.md) | G5, G7 |
| R19 | Comprehensive trust boundaries and compromised-researcher denial tests | [Security](SECURITY_THREAT_MODEL.md) | G0, G4, G7 |
| R20 | OpenAI/xAI/local/mock capability adapters, schema validation and cost controls | [Providers in orchestration](RESEARCH_ORCHESTRATION.md) | G4 |
| R21 | Operator screens clearly label backtest, paper, live and uncertainty | [Interface](OPERATOR_INTERFACE.md) | G3–G7 |
| R22 | Durable queues, session-aware schedules, observability, backup and recovery | [Operations](OPERATIONS.md), [orchestration](RESEARCH_ORCHESTRATION.md) | G1–G7 |
| R23 | Invariant/property/fault/browser/endurance tests and repeated no-signal programs | [Testing](TESTING_STRATEGY.md) | Every gate |
| R24 | Workload-based resource/cost estimates with assumptions and uncertain entitlements | [Costs](COST_ESTIMATES.md) | G0, reestimate each phase |
| R25 | Small reviewable subphases, prerequisites, exclusions, objective gates | [Roadmap](IMPLEMENTATION_ROADMAP.md) | Every gate |
| R26 | Inspect environment; evaluate adoption; consult originals/current APIs; adversarial revision | [Decisions](ARCHITECTURE_DECISIONS.md), [references](REFERENCES.md), [review](ADVERSARIAL_REVIEW.md) | G0 |
| R27 | Planning only; no dependencies installed, paid calls, credentials, trades, provisioning, pushes or deployment | [README](README.md) | This assignment |

## Nonfunctional contracts

Determinism means identical normalized event stream, pinned semantic bundle, initial book, execution assumptions, seeds, and runtime profile produce the same authoritative decisions and ledger; it does not mean stochastic provider text is reproducible. Record hosted responses as artifacts; replay them in tests. Statistical numerical tolerances must be reviewed and versioned separately from exact money/quantity invariants.

Use least privilege and bounded CPU/memory/disk/network/token consumption. A failed parser, unknown order state, unresolved data correction, missing provenance, exhausted budget, or absent statistical prerequisite yields a visible stopped/inconclusive/rejected state. It cannot be treated as approval. Recoverability and non-duplication take priority over availability. No promised backtest throughput, profit, capital size, or unattended authentication period is established by this plan.

Planning coverage is complete when each requirement has a design, a phase, an evidence requirement, and an explicit unresolved decision if necessary. Operational qualification remains unstarted.
