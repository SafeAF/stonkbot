# Kerrco Quant planning package

Prepared 2026-12-01 as the completed planning-only assignment. The user subsequently authorized implementation and requested continued autonomous local work. The [implementation status](../implementation/STATUS.md) and [operations guide](../operations/LOCAL.md) describe the code and its actual limits. This planning package remains the proposed target architecture; its gates are not automatically passed by the prototype. No paid provider request, brokerage action, remote deployment or push has been performed.

## Executive report

**Recommendation:** a Rust modular monolith using Axum/SQLx/PostgreSQL, a pure shared strategy/accounting/risk kernel, immutable versioned Parquet and local DuckDB analytics. Use isolated workers for research and protected validation, and add a separately isolated deterministic execution boundary only if live operation is eventually justified. Python supplies exploratory science and independent reference calculations, not a second production strategy authority. The six seats are logical mandates with enforced permissions, not six permanent LLM services.

**Major decisions:** typed bounded immutable strategy AST; transitive content identities linking data/build/validation/authorization; deterministic durable jobs and budgets; independent validator permissions with finite disclosures and preregistered inference; double-entry money plus quantity/lot accounting; account-wide atomic risk reservations; a single exclusive broker gateway with reconciliation after ambiguity; human-only exact-scope live capital authority. Zero allocation and informative failed research are successful possible outcomes.

**Alternatives:** assess LEAN and NautilusTrader against the core fixtures before broad custom-engine work. LEAN brings a C#/Python stack; NautilusTrader is Rust-centered but still needs contract/license/toolchain review. Python/vectorized frameworks may support exploration/reference checks. A SPA, six microservices, Redis/Kafka/Kubernetes, mandatory embeddings/GPU and unrestricted AI production code add costs without an initial demonstrated need. [Decision register](ARCHITECTURE_DECISIONS.md), [framework comparison](BACKTESTING_ENGINE.md).

**Initial vertical slice:** licensed daily SPY/IEF data within actual lifetimes → immutable manifest → frozen cash/buy-hold and simple trend reference specifications with every variant registered → causal replay and exact ledger → independent reference/statistical report. These strategies test machinery, not profitability. The useful research MVP ends at Phase 3, autonomous MVP at Phase 4 and paper MVP at Phase 5; none grants live readiness. Proposed future repository boundaries are `crates/{quant-core,quant-app,quant-adapters}`, `research`, `schemas`, phase-owned `migrations`, `tests` and `ops`, detailed in [architecture](ARCHITECTURE.md).

| Phase | Outcome |
|---|---|
| 0 | Architecture/contracts, evidence and adversarial review; operator acceptance separate |
| 1 | Licensed historical data, temporal normalization, immutable snapshots and replay inputs |
| 2 | Shared strategy interpreter, conservative simulation, exact accounting and reference proof |
| 3 | Registry, independent statistical policy/validation and calibrated bounded selection |
| 4 | Durable research knowledge, bounded provider-independent agents and useful no-AI mode |
| 5 | Internal/external paper protocol/reconciliation and frozen prospective observations |
| 6 | Multi-strategy attribution, netting, aggregate risk and reviewed allocation |
| 7 | Optional restricted live operation under separate human capital/action authority |
| 8 | Rights-cleared data/method/instrument expansion and measured scaling |

**Resources/cost:** the existing Debian workstation is adequate for a bounded pilot, subject to its shared load. Start one or two limited workers; no GPU/VPS is required. Fixtures need no paid service. Illustrative small research/paper budgets use free qualified data or observed individual data tiers, plus backup/energy and explicitly capped optional AI. The example paper budget is $124/month with a $99 feed, $10 backup and $15 VPS assumptions, before AI/energy. Business classification can materially change costs; no individual tier is assumed suitable for Kerrco business use. Thousands of experiments/day require measured throughput/storage and scientific value. [Detailed arithmetic and effort assumptions](COST_ESTIMATES.md).

**Principal risks:** adaptive search/holdout contamination, revised history, common kernel mistakes, optimistic OHLC fills, insufficient effective forward evidence, and LLM historical knowledge. Compromised research, forged promotion, secrets/data poisoning, concurrent orders and ambiguous broker recovery are major security/operational risks. Null-program calibration is conditional on its simulator and uncertainty budget; it is not a market guarantee. [Scientific policy](STATISTICAL_VALIDATION.md), [threat model](SECURITY_THREAT_MODEL.md), [adversarial review](ADVERSARIAL_REVIEW.md).

**External dependencies and unresolved judgment:** market-data rights and availability evidence, broker account/API/auth/consistency semantics, scientific effect/error/confidence/power policy, operational attention and eventual capital limits. FRED's inspected AI-related use restriction blocks that route pending documented resolution; Schwab detailed contracts remain unverified. No provider purchase or live broker is selected. Defaults chosen without further operator guidance—including USD long-only cash whole shares, daily regular sessions, initial fixtures, monolith/DSL, no paid AI and zero live capital—are proposals listed in [open questions](OPEN_QUESTIONS.md).

**Original first implementation recommendation:** Phase 1A's offline catalog/import-manifest slice with fixture quality checks and a disposable restore proof. Local implementation was subsequently authorized; see the status record for the completed scope. Real provider acquisition follows only with actual rights and a spending envelope. [Detailed roadmap](IMPLEMENTATION_ROADMAP.md).

## Documentation index

| Area | Documents |
|---|---|
| Intent and coverage | [VISION](VISION.md), [REQUIREMENTS](REQUIREMENTS.md) |
| Structure and choices | [ARCHITECTURE](ARCHITECTURE.md), [ARCHITECTURE_DECISIONS](ARCHITECTURE_DECISIONS.md), [DATABASE_DESIGN](DATABASE_DESIGN.md) |
| Data and trading core | [DATA_ARCHITECTURE](DATA_ARCHITECTURE.md), [STRATEGY_LANGUAGE](STRATEGY_LANGUAGE.md), [BACKTESTING_ENGINE](BACKTESTING_ENGINE.md), [FINANCIAL_ACCOUNTING](FINANCIAL_ACCOUNTING.md) |
| Science and organization | [STATISTICAL_VALIDATION](STATISTICAL_VALIDATION.md), [AGENT_MANDATES](AGENT_MANDATES.md), [RESEARCH_ORCHESTRATION](RESEARCH_ORCHESTRATION.md), [KNOWLEDGE_BASE](KNOWLEDGE_BASE.md) |
| Capital and execution | [PORTFOLIO_MANAGEMENT](PORTFOLIO_MANAGEMENT.md), [RISK_MANAGEMENT](RISK_MANAGEMENT.md), [BROKER_INTEGRATION](BROKER_INTEGRATION.md) |
| Security and operations | [SECURITY_THREAT_MODEL](SECURITY_THREAT_MODEL.md), [OPERATOR_INTERFACE](OPERATOR_INTERFACE.md), [OPERATIONS](OPERATIONS.md), [COST_ESTIMATES](COST_ESTIMATES.md) |
| Delivery and review | [IMPLEMENTATION_ROADMAP](IMPLEMENTATION_ROADMAP.md), [ACCEPTANCE_GATES](ACCEPTANCE_GATES.md), [TESTING_STRATEGY](TESTING_STRATEGY.md), [ADVERSARIAL_REVIEW](ADVERSARIAL_REVIEW.md) |
| Uncertainty and sources | [OPEN_QUESTIONS](OPEN_QUESTIONS.md), [REFERENCES](REFERENCES.md) |

## Reading and acceptance conventions

The assignment's constraints are accepted requirements; architecture/defaults are proposals. “Observed” external facts have dated primary links, estimates have assumptions, and unknowns stay open. Diagrams/schemas/interfaces are illustrative contracts only. Append-only/immutable means under declared runtime roles and audited procedures, not protection from host/database root. A document gate is not an implemented control, a backtest is not forward evidence, and a model review is not independent human acceptance.

Read this index, the decision register and open questions first; then the relevant contract plus its roadmap/gate before implementing a subphase. Any future change to semantics, data knowledge, inference or authority must update its identities and dependent qualification. Retain all historical outcomes and stop at the authorized phase boundary.
