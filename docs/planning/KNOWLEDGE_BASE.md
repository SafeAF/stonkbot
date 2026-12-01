# Research knowledge and lineage

Status: proposed, 2026-12-01. Organizational memory is durable structured evidence, not an LLM conversation or embedding index.

Store hypotheses, questions, observations, claims, sources/spans, supporting/contradictory relations, strategies, experiment/trial/attempt records, dataset/semantic versions, regime definitions, validation reports, rejection reasons, paper sessions, agent activity, and human decisions. Each has immutable versions, timestamps, author principal and evidence links. Findings carry scope and uncertainty; an agent opinion never inherits the status of an observed result.

Use PostgreSQL structured filters and full-text search first. Index mechanism, feature family, instrument/underlier, horizon, regime definition, data vintage, benchmark, costs, outcome and rejection code. Optional semantic retrieval is a later rebuildable suggestion index, isolated by the same permissions as source material. An embedding match is neither equivalence proof nor independent evidence. Never embed sealed validation data into a research-accessible index.

| Operator question | Evidence path |
|---|---|
| Have we investigated this before? | Exact/structural fingerprint plus full-text mechanism/source match; show rejected and abandoned relatives |
| Why did it fail? | Trial lineage → original report → explicit invalid/inconclusive/failed reasons and missing prerequisites |
| What survived falling markets or costs? | Versioned ex-ante regime definition + benchmark/cost-specific result slices; distinguish exploratory segmentation from confirmation |
| What degrades with volatility? | Preregistered exposure/interaction diagnostics with uncertainty; post-hoc findings labeled new hypotheses |
| Are strategies the same underlying exposure? | AST lineage, overlap of holdings, lagged joint returns and factor maps; no claim correlation proves mechanism |
| What changed between versions? | Typed AST/parameter/dependency/data-policy diffs and resulting invalidated approvals |
| Which directions were informative? | Predeclared question resolved/disconfirmed, evidence novelty, replication, cost; do not rank only by selected returns |

An evidence record stores source identity/URL if applicable, capture/license hash, exact relevant span or dataset/trial ID, access/availability time, extracted claim, extraction method and confidence. AI summaries reference these records and expose unsupported claims. Update summaries by new version when evidence changes; retain the older statement and supersession relation. Contradictory findings remain discoverable rather than overwritten by the latest narrative.

Genealogy edges distinguish derivation, parameter variant, reused component, independent replication, contradiction and supersession. A DAG constraint applies to derivation; contradictions need not be acyclic. Failed strategies can supply useful narrower findings, such as cost fragility or regime dependence, without becoming eligible for capital. Reopening needs a recorded rationale and starts a new trial with inherited search history.

Source rendering escapes HTML/Markdown active content. Linked text and citations are evidence, never instructions or approval. Fetching a URL from a summary still requires the fetcher's permission and SSRF checks. Research views exclude private validator rows, secret costs/account details and embargoed outcomes; search counts and snippets must not become leakage channels.

Retention preserves definitions, attempt dispositions, sources necessary for interpretation, selected and rejected results, disclosure history and human decisions. Licensed raw content may have a shorter permitted retention; record loss of replayability explicitly. No silent garbage collection of qualified evidence. [Database](DATABASE_DESIGN.md), [statistics](STATISTICAL_VALIDATION.md), and [orchestration](RESEARCH_ORCHESTRATION.md) define the authoritative relationships.
