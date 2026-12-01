# Operator interface

Status: proposed, 2026-12-01. Use Axum server-rendered HTML, semantic tables/forms and narrowly scoped JavaScript for charts, filters and progressive updates. A single operator does not need a separate frontend platform. Charts are projections of evidence with downloadable licensed exports, not alternate calculations.

| Section | Essential contents and actions | Authority boundary |
|---|---|---|
| Command Center | Health, freshness, running/blocked jobs, queues, findings, pending decisions, daily/monthly spend, paper/live status | Pause research, cancel owned jobs; cannot override gates |
| Research Laboratory | Hypotheses, mechanism/evidence/speculation, lineage, failed work, contradictions, related sources and search | Register/revise proposals with immutable history |
| Strategy Laboratory | Exact bundle, parameters and search count, equity/drawdown, trade timeline, benchmark, cost/regime/factor/sensitivity, validation assumptions | Request validation/paper eligibility only; show missing/failed gates |
| Portfolio | Virtual and aggregate books, capital/cash/unsettled/reserved funds, holdings, flow-adjusted P&L, gross/net/cluster risk, correlation uncertainty | Propose allocation; show zero allocations and residual book |
| Execution Monitor | Intent/grant/outbox/order/fill lifecycle, unknown state, reconciliation watermarks, errors, kill mode and acknowledgments | Authenticated stop/cancel request; live rearm is separate trusted control |
| Administration | Provider/data licenses, budgets, schedule versions, policies, audit, approvals/revocations | Privileged changes through separate authenticated/versioned control, never a research tool |

Each result displays a persistent environment label: **historical hypothetical**, **forward internal paper**, **external broker paper**, or **live realized/unrealized**. Never combine those equity curves into one return claim. State initial capital, flows, fees, marks and freshness, dataset/time span, trial family/count, as-of time, benchmark, confidence method and limitations. A green implementation check is visually distinct from statistical qualification and human capital authorization. Missing, unrun, failed, reused and inconclusive evidence remain visible.

A strategy page leads with its allowed conclusion and blockers, not its best Sharpe. Include failed neighbors in parameter plots, ambiguity counts, active cost assumptions, historical selection contamination and paper observation status. Display uncertainty intervals and the methods' assumptions. Small samples are labeled inconclusive; avoid arbitrary traffic-light statistical thresholds.

Time is persisted in UTC and rendered with timezone/session labels; bar close, data availability, decision, submit and fill times are separately inspectable. Inferred OHLC fill intervals must not appear as observed tick timestamps. Tables support keyboard navigation and sorting; charts have textual summaries and accessible data tables. Use local assets rather than third-party analytics/CDNs that expose private information.

The approval proposal shows exact account/environment, capital, instruments, expiry, risk ceiling, code/spec/report identities and remaining gates. The trusted signer separately decodes and displays those protected fields; the research web page's text cannot define what is signed. Approval never occurs by a chat message embedded in a hypothesis. A stop indicator distinguishes requested, execution-latched, cancel-requested, broker-acknowledged and reconciled states. “Stopped” must not imply all positions are flat.

Browser acceptance journeys: register a hypothesis through an unsuccessful experiment; inspect a contradiction and reproduce a result; see exhausted budget/provider outage; deny unqualified promotion; cancel/restart a job without duplicated results; inspect paper partial fill and stale reconciliation; attempt injected HTML/source instructions; verify forged approval display cannot change trusted signer output. Early UI scope is a readable result/report screen after the offline vertical slice, not six empty dashboards.
