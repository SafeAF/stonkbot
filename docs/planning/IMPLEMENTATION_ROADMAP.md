# Phased implementation roadmap

Status: proposed implementation work packages, 2026-12-01. The user separately authorized local implementation after the planning assignment; see [actual implementation status](../implementation/STATUS.md). **This roadmap itself grants no production, scientific, spending or live-capital authority.** Subphases are intended as separate reviewable local commits after future authorization; no remote push, deployment, purchase or live action follows from a phase pass. G0–G8 refer to [acceptance gates](ACCEPTANCE_GATES.md). Durations are rough engineering effort assumptions in [costs](COST_ESTIMATES.md), not deadlines.

Each subphase must name its exact predecessor, contract version, target, scope, checks and explicit exclusions before work. Deliver code only when separately authorized, and retain passed/failed/skipped/unrun evidence. A blocked later dependency need not stop useful earlier offline research. Review policy/architecture impacts before implementation rather than silently deciding foundational behavior in code.

## Phase 0 — Architecture and specification

**Purpose:** establish requirements, financial/temporal/authority contracts and the smallest useful slice. **Dependencies/prerequisites:** repository/environment inventory and the operator's planning assignment; no runtime infrastructure.

| Subphase | Independently reviewable tasks / output |
|---|---|
| 0A — Contracts | Requirements coverage, architecture/ADRs, threat model, data/DSL/accounting/risk/statistical contracts, proposed repository boundaries |
| 0B — Research and challenge | Official provider/broker evidence with unknowns, original statistical literature, framework alternatives, cost arithmetic, adversarial findings and revisions |
| 0C — Acceptance record | Operator reviews defaults/open questions; designate first licensed data route and scientific-review owner; record accepted versus deferred choices and bounded next authorization |

**Database changes:** none. **Security:** only inspect nonsecret environment and public sources; preserve planning-only boundary. **Tests:** document link/coverage/contract consistency checks; conceptual adversarial review. **Gate/DoD:** G0 planning artifacts and review complete; operator acceptance remains a separate pending decision. **Risks:** unverified gated API/license terms, costly bespoke engine, ambiguous validation objectives. **Exclusions:** code scaffolding, dependencies, provider keys/calls, provisioning, trading and deployment. The original planning-only assignment stopped here; the later implementation authorization is recorded separately.

## Phase 1 — Market data foundation

**Purpose:** license-aware ingestion and exact reproducible data snapshots. **Dependencies/prerequisites:** accepted G0 core contracts; a qualified allowed dataset/use; bounded fixtures or separately authorized data credentials/acquisition. No funded account.

| Subphase | Tasks / deliverables |
|---|---|
| 1A — Catalog and contracts | Establish minimal Rust workspace and typed catalog only when authorized; permanent instrument/calendar IDs, raw object/manifest contract, bounded fixture importer, CLI status/report |
| 1B — One real daily source | Implement provider adapter for SPY/IEF within actual lifetimes; sanitized requests, resumable pagination/backfill, exact raw preservation, normalization and quality/quarantine; licensed real-data snapshot receipt |
| 1C — Frequencies and replay inputs | Expand configurable candidate basket; daily/hourly/five-minute interval/session contracts, action revisions, duplicate/gap/correction handling, manifest reader/replay stream and restore proof |

**Database changes:** catalog/license/instrument/symbol/calendar/raw-object/dataset-manifest/quality/ingestion-job subset. **Security:** ingestion credentials confined; research reads immutable allowed objects; no model/provider tool access. **Tests:** schema/coverage/hash publication, DST/early-close, no-trade versus missing bar, revised value availability, ticker reuse, action data, interrupted import and backup restore. **Gate/DoD:** G1 exact snapshot can be restored and read identically; PIT claims bounded to actual timestamp/vintage evidence. **Risks:** licensing and revised-only history, adjustment semantics, incomplete actions. **Exclusions:** signals/alpha claims, sealed evaluation/live execution, ticks/news/fundamentals/futures. Fixtures alone may pass structural 1A, never the real-data 1B gate.

## Phase 2 — Deterministic backtesting and accounting

**Purpose:** one supported causal interpreter/ledger and independently checkable result. **Dependencies/prerequisites:** G1 data manifests; frozen numeric/order/cash/settlement conventions and hand-calculated fixtures. Approve the engine fit decision before broad custom work.

| Subphase | Tasks / deliverables |
|---|---|
| 2A — Fit and language | Time-box LEAN/NautilusTrader fit spike without live credentials; choose adopt/build ADR; strict AST/typechecker/canonical bundle, bounded indicator/warmup/missing semantics |
| 2B — Events and money | Pure event clock/order model, explicit bar ambiguity/cost/partial-fill policies; historical-cost journal, lot/receivable/payable/reservation projections; independent Python arithmetic reference |
| 2C — Reference end-to-end | Cash/buy-hold baseline plus simple frozen trend reference; exact parameter assignments, benchmark metrics, trade/equity/drawdown/exposure report, complete run manifest and replay |

**Database changes:** semantic/build/strategy/run/result artifacts; local journal test/run objects as needed, no live account tables. **Security:** offline bounded interpreter, Python isolated, no arbitrary strategy executable. **Tests:** golden 1,023 USD round-trip fixture, split basis, no same-close fill, future poison, stop/target ambiguity if stops supported, malformed AST/resource limits, deterministic replay and independent differential cases. **Gate/DoD:** G2 arithmetic/causality/reference receipts; unsupported execution features fail explicitly. **Risks:** custom financial bugs, floating portability, optimistic fills. **Exclusions:** strategy optimization as profit proof, autonomy, broker order capability, shorts/margin/derivatives. Reference backtests remain exploratory until Phase 3 policy.

## Phase 3 — Experiment registry and independent validation

**Purpose:** prevent attractive results outrunning valid inference. **Dependencies/prerequisites:** G2; independent methodology review identifying estimand, null/benchmark, minimum effect, confidence/error objectives and available evidence. No arbitrary default significance or trade-count approvals.

| Subphase | Tasks / deliverables |
|---|---|
| 3A — Registry and lifecycle | Register all parameter/feature/window/manual variants before results; genealogy/search disclosure, immutable attempts and role-enforced lifecycle; basic research/strategy report UI |
| 3B — Validation methods | Chronological nested/walk-forward splits, purge/embargo fixtures, dependence-aware uncertainty, cost/regime/factor/capacity sensitivity, PSR/DSR/PBO diagnostics only after reference qualification; reviewed primary finite-family decision policy |
| 3C — Private confirmation and calibration | Separate validator user/DB/files, protected runner and atomic finite-disclosure gate; whole deterministic research-program null/power calibration with fresh final seeds; signed bounded report and independent review |

**Database changes:** hypotheses/experiments/trials/attempts/policies/lifecycle; private sealed manifests/query reservations/reports/disclosures. **Security:** hostile research-role denial of raw files/metadata/caches/logs; signature key private; no researcher-chosen runner. **Tests:** exhaustive small method cases, invalid assumptions/sample handling, every trial retained, clone/alias query-budget attack, full-program null/power bounds and restore of consumed-query checkpoint. **Gate/DoD:** G3 reproducible evidence and scoped false-promotion/power calibration; all scientific parameters approved and missing evidence blocks promotion. **Risks:** adaptive/off-platform/pretraining contamination, limited history, simulator misspecification. **Exclusions:** unrestricted repeated holdout, automatic live/paper promotion, reusable-holdout invention, continuous LLM discovery. Inconclusive/no eligible strategy is a valid completed result.

## Phase 4 — Bounded autonomous AI research

**Purpose:** useful continuous proposals and disconfirmation under existing scientific authority. **Dependencies/prerequisites:** G3; provider/privacy/license permission, separately authorized model spend or deterministic mocks/local inference. Real model quality is unmeasured until tested.

| Subphase | Tasks / deliverables |
|---|---|
| 4A — Durable orchestration | Typed jobs/leases/fences/cancel, compute/disk/LLM reservations, schedules/backpressure, no-AI mode; source/evidence/contradiction/genealogy full-text catalog |
| 4B — Mandates and adapters | OpenAI/xAI/local/mock adapters with capability checks, schemas/usage/artifacts, limited tools; exact/structural duplicate detection, templates and scoped hypothesis/experiment proposals |
| 4C — Quality and containment | Evaluate useful hypotheses, citations, negative findings, duplicates and cost against deterministic baseline; calibrate actual adaptive program where authorized; daily/weekly reports and run-away/poisoning/endurance exercises |

**Database changes:** provider requests/tools/cost ledgers/jobs/attempts, sources/claims/spans/contradictions/genealogy/summary versions. **Security:** untrusted content, egress-only provider/fetch roles, offline scientific workers, no secrets/holdout to models without explicit capability. **Tests:** schema refusals/incomplete outputs, billed-unknown timeout, concurrent budget exhaustion/restart, malicious content/code, lease/cancel races, outage with useful deterministic work, adaptive null/power gate. **Gate/DoD:** G4 bounded useful workflow and measurable evidence quality; mocks qualify structure only, real-provider claims require their own receipt. **Risks:** cost escalation, duplicate ideas, citation fabrication, latent historical knowledge. **Exclusions:** continuous idle model sessions, model policy overrides, agent production code/install, capital.

## Phase 5 — Paper trading and prospective evidence

**Purpose:** qualify live input timing/operational order state and observe a frozen procedure prospectively. **Dependencies/prerequisites:** G3 plus qualified live-data use; G4 is needed for AI-driven nomination, but deterministic manually registered research can reach paper without LLMs. Explicit paper-profile activation; no funded account.

| Subphase | Tasks / deliverables |
|---|---|
| 5A — Internal paper | Qualified feed/archive, same strategy kernel, internal fill/ledger service, single account lane/reservations, recorded observation replay, health/kill UI |
| 5B — External paper | Separate Alpaca paper profile, capability/auth contract, one gateway/outbox, client ID lookup, streams/history/reconcile and restart/unknown recovery; redacted receipts |
| 5C — Prospective monitoring | Freeze candidate/portfolio/cost/look schedule; observe adequate effective forward evidence; compare internal/external fills and missing dividends/fees explicitly; independent operating review |

**Database changes:** paper sessions, qualified observations, intents/orders/fills/journals/lots/reservations/reconcile events and auth-health metadata; paper secrets outside DB artifacts. **Security:** separate account/environment/endpoints and broker-only role; no live credentials or authority. **Tests:** replay decision parity, partial/cancel/replace/unknown races, missing streams, auth expiry, kill and restart, real paper receipts plus labeled synthetic protocol faults, frozen-period leakage. **Gate/DoD:** G5 reconciled paper operation and bounded forward claim; operational G5 may complete before statistical eligibility if history is insufficient. **Risks:** unrealistic broker paper fills, feed mismatch, small sample, human response burden. **Exclusions:** live orders, presumed impact/capacity proof, futures, leverage. Paper P&L is never relabeled live return.

## Phase 6 — Multi-strategy portfolio management

**Purpose:** conserve aggregate economics while sharing finite capital across sleeves. **Dependencies/prerequisites:** G5, registered allocator policy, reviewed attribution/netting rules and complete account risk. Zero weights remain valid.

| Subphase | Tasks / deliverables |
|---|---|
| 6A — Virtual books | Desired positions, allocations, house residual, actual-fill/fee attribution, deterministic netting of unsubmitted demands and complete audit |
| 6B — Risk/allocators | Equal-weight reference first; lagged vol target and correlation/underlier constraints; optional shrinkage/ERC only after source/solver reference gates; allocation research registry |
| 6C — Degradation and review | Flow-adjusted attribution, constrained rebalance/no-trade policy, suspended-sleeve holdings ownership, forward drift/look policy, concurrent stress/independent portfolio review |

**Database changes:** policy/allocation runs/lines, virtual books/attribution/house account, versioned overlap/factor maps. **Security:** allocator cannot exceed signed account/strategy ceilings; research cannot publish live policy. **Tests:** virtual sum equals actual quantities/cash/fees, duplicate underliers, singular/infeasible covariance, two-strategy reserve race, opposing pending fills, split/late-fill attribution, allocator null-program search accounting. **Gate/DoD:** G6 exact aggregate/sleeve conservation and reviewed joint net-cost evidence. **Risks:** false diversification, unstable means/covariance, attribution masquerading as independent return. **Exclusions:** Kelly default allocation, automatic discretionary limit increases, live execution unless Phase 7 separately passed.

## Phase 7 — Restricted live execution

**Purpose:** optional tightly bounded operation with independent capital authority. **Dependencies/prerequisites:** relevant G3/G5/G6 receipts, adequate frozen prospective evidence, current broker API/terms/auth/data rights, dedicated account and exclusive entry, separated execution host/DB/keys, direct broker recovery path and operator availability. Reject/narrow live scope if these cannot be maintained.

| Subphase | Tasks / deliverables |
|---|---|
| 7A — Execution qualification without orders | Broker selection/contract evidence, read-only account baseline, loaded artifact verification, trusted signer/revocation, risk/price bounds, single nonoverlapping gateway and protected feed/instrument metadata |
| 7B — Restricted authorized qualification | Prepare concrete reviewed order/capital/time/account scope; obtain explicit human authority before any real order; prove limited submission/fill/cancel/reconcile and operator stop/recovery within supported semantics |
| 7C — Controlled operation | Separately approve a nonzero deployment manifest, session/attention envelope, monitoring and staged increase policy; verify every stage and retain all incidents; no automatic capital escalation |

**Database changes:** isolated account-authority/risk/reservation/outbox/broker event/ledger store, signed approval/revocation/checkpoints, redacted research mirrors only. **Security:** trusted signer independent display, no research execution access, price-bounded commands, exclusive sender, immutable installed bytes. **Tests:** all Phase 7 fault/restore/security gates; protector/exit race using verified reduce-only/OCO or confirmed cancel+reconcile; revoke in-flight limitation; real evidence only within explicit approval. **Gate/DoD:** G7 exact signed identity/capital scope plus qualified operations, with human deployment decision separate from test pass. **Risks:** irrecoverable financial loss, auth outages, incoherent broker snapshots, supply-chain/admin compromise. **Exclusions:** autonomous live approval, unlimited leverage/shorts/leveraged ETFs, derivatives/HFT, unattended operation beyond approved envelope, implied future orders from this plan.

## Phase 8 — Evidence-driven expansion

**Purpose:** add only demonstrated useful capabilities without weakening prior authority. **Dependencies/prerequisites:** stable relevant earlier gates and a concrete research question/cost case; Phase 7 is not required for advanced offline research.

| Subphase | Tasks / deliverables |
|---|---|
| 8A — New data/evidence | Rights-cleared macro vintages/direct-source releases, fundamentals/filings/news/sentiment; verified publication knowledge, source poisoning controls and permitted model disclosure |
| 8B — Strategies/instruments | Intraday opening ranges/gaps, breadth/intermarket/regime/volume combinations; richer validated indicators/statistics; futures research including micro/nano only with verified instrument/margin/roll/session contracts |
| 8C — Scale/value | Evaluate semantic search/research prioritization, stronger resampling/sequential methods, optional distributed immutable-input workers after benchmark/benefit proof |

**Database changes:** new typed dataset/instrument/action/feature schemas and policy versions; compatibility/migration lineage; distributed job transport only if justified. **Security:** new sources and network/tool capabilities require renewed threat/license review; futures execution remains a new separately authorized program. **Tests:** temporal/source/ledger/method/source-license fixtures, fresh program calibration for adaptive changes, resource/partition/egress and restore tests at measured scale. **Gate/DoD:** G8 per-capability receipt and explicit impact on old approvals; no silent historical reinterpretation. **Risks:** data costs, complexity, overfitting, model contamination, loss of one-person maintainability. **Exclusions:** all-at-once asset/platform expansion and treating a new data feed as automatically live-qualified.

## Parallel development and integration order

After contract freeze, data adapters/quality fixtures can proceed alongside pure ledger/language reference fixtures; merge only against agreed event/units/manifest contracts. Phase 3 registry/permissions and numerical reference methods can proceed in parallel after data/semantic identity exists. UI projections can follow stable command/report schemas; they cannot invent authority rules. Source/model adapters can be developed against fixtures while provider rights/spend decisions remain pending. Internal paper and broker protocol-fault harnesses can progress independently, then integrate through one canonical order state machine.

Keep one owner per shared contract/migration family, integrate in small predecessor-gated commits and run integrated receipts after merging. Parallel researchers share development knowledge and trial genealogy, never sealed outcomes. No parallel account order dispatchers or conflicting migration writers. Do not build late execution/portfolio infrastructure simply because it could be developed in parallel.

## Recommended first implementation authorization

Authorize only **1A: a bounded offline catalog/import-manifest vertical slice** after accepting G0. Its concrete result is one instrument/calendar contract, a checked local fixture import, immutable raw/normalized manifest, quality report, identical replay input and disposable restore proof. Then separately authorize 1B with the selected provider's actual retention/use rights and acquisition envelope. This avoids assuming a paid subscription, model key or brokerage account before the data contract works.
