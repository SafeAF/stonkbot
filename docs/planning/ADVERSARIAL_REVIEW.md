# Adversarial architecture review and revisions

Status: conceptual review completed and design revised, 2026-12-01. This is not implementation qualification, independent human acceptance or a claim of profitable research.

## Review method and limits

Three parallel reasoning agents developed data/broker, scientific and kernel alternatives. Their child sessions could not access tools; they supplied drafts and conceptual critiques only. The coordinating agent performed repository inspection, public-source verification, file writing and integration. Separate engine/scientific reviewers challenged the coordinator's integration assumptions, including permission, broker races and inference claims. They reviewed supplied design contracts/summaries, not a filesystem audit of the final corpus, and ran no tests. The coordinator's source/consistency review supplements that limited independent conceptual review; no reviewer is presented as an independent human quantitative-finance expert.

## Findings and design dispositions

“Addressed in design” means a requirement/gate was added or scope narrowed. It does not mean working software or an external service has demonstrated the control.

| ID / severity | Adversarial finding | Revision / future gate |
|---|---|---|
| AR01 Critical | Local fresh positions cannot prevent a protective order and emergency exit both selling the same shares | [Broker](BROKER_INTEGRATION.md)/[risk](RISK_MANAGEMENT.md): verified reduce-only/OCO, or confirmed competing-order cancellation plus all fills/coherent reconciliation before new reduction; otherwise human pause. G5/G7 |
| AR02 Critical | A database lease cannot stop a partitioned/old gateway sending, or instantly revoke an in-flight request | One active account gateway, no automatic overlapping failover; prove old sender cannot transmit; ordered revocation plus honest in-flight limitation. G7 |
| AR03 High | Manual/other-client orders bypass local locks; similar REST polls do not establish coherent state | Dedicated exclusive-entry account; external intervention pauses; broker contract watermark/barrier required, applied fill/action prefix verified. G7 |
| AR04 High | Opposing pending orders and uncapped market prices defeat naive worst-case risk | Feasible-fill reservation without optimistic offsets; broker price-bounded initial live vocabulary; valuation loss remains possible. G5/G7 |
| AR05 High | Visible strategy hash misses changed adapters/rounding/data/runner dependencies | Transitive semantic/run/validation/deployment identities and actual loaded-byte verification, distinct historical snapshots versus approved live feed contract. G2/G7 |
| AR06 High | Compromised UI can display small paper approval while signing large live scope | Trusted signer independently decodes/renders canonical protected fields; key outside research. G7 |
| AR07 High | Research-controlled prices/multipliers or stale projection can undermine execution risk | Execution-owned qualified feed/instrument metadata and applied-event watermarks, not researcher-supplied values. G7 |
| AR08 High | Query limits can be reset through clones/aliases/errors; pass/fail still leaks | Charge before hidden read including failures/crashes/logs, globally across information/cohort lineage; cached identical receipt only. G3 |
| AR09 High | Finite holdout budget is not a statistical validity theorem | Freeze candidate set, allocator, benchmark, estimand, family correction/selector and stop rule; one-shot protected confirmation proposal, no repeated “small peeks.” G3 |
| AR10 High | Pretrained models/humans may know historical outcomes already | Historical protection ≠ historical ignorance; bounded claims and prospectively frozen complete procedure before live review. G3/G5 |
| AR11 High | Repeated final calibration redesigns can cherry-pick a favorable bound even with fresh seeds | Register every final program version/attempt; one final attempt or preallocated calibration uncertainty across retries/versions, separate from internal false-promotion target. G3/G4 |
| AR12 High | All-null calibration alone cannot establish strong FDR behavior with real signals present | Explicit global-null simulator claim; reviewed mixed-null/alternative cases/ground truth before stronger claims; positive-control power gates. G3/G4 |
| AR13 High | “Whole adaptive program” is vague under mutable models, memory, caches and human selection | Define event as automated recommendation entering review, freeze state/budgets/selection and scope provider-version limitations; human cannot rescue scientific failure. G4 |
| AR14 High | Arbitrary Python can conceal thousands of internal trials behind one run | Trusted planner enumerates registered candidates/reviewed scripts for qualifiable search; unrestricted notebook history is uncontrolled exploration and cannot inherit complete-search claims. G3/G4 |
| AR15 Medium | Validator sharing the kernel can share the same bug or become a signing confused deputy | Protected allowlisted runners and fixed report schema; hand-derived financial/timing cases, independent Python reference and original-paper numerical checks. G2/G3 |
| AR16 Medium | Hashes and append-only tables do not establish PIT truth or resist administrator tampering | Availability basis/precision/revision limitations explicit; append-only under runtime roles, independent checkpoints/backups, root/owner residual risk disclosed. G1/G7 |
| AR17 Medium | One-person operations/security can cost more than useful research; shared-host exhaustion remains | Narrow daily/long-only/cash/one-account envelope, research-only exit option, quotas/reserved resources, separate execution boundary and operator attention gate. Every phase |
| AR18 High external | Free-data premise fails for some intended licensed AI/business uses | Verified FRED restriction, business/personal distinctions, all cached/derived source paths gated, no subscription/rights assumed. G1/G8 |
| AR19 High | Authority expiry does not cancel orders already accepted, and revocation cannot recall in-flight messages | Separate submission validity from signed accepted-order lifetime/time-in-force; ordered stop/cancel, reservation and reconciliation until terminal evidence. G7 |
| AR20 High | Fencing an old process does not eliminate a previously sent request arriving late | Durably mark potentially-sent before network I/O; crash/timeout/not-found remains unknown until authoritative recovery, possibly indefinite pause. G5/G7 |

## Complexity challenge and narrowed architecture

The revised plan uses three initial crates with internal modules, PostgreSQL jobs, local manifests and scheduled work. It does not build six services, a vector database, GPU stack, cluster scheduler or execution service before needed. UI starts with real reports after a minimal offline slice, rather than empty dashboards. Full custom engine development is conditional on a LEAN/NautilusTrader fit comparison, recognizing bespoke finance software can be the most expensive choice.

Daily two-ETF fixtures validate plumbing, not executable liquidity or portfolio diversification. Prospective external paper qualifies only its actual protocol/model scope; synthetic fault proof stays labeled synthetic. No existing qualification, purchase, real-model quality or live readiness is asserted.

## Residual unresolved gates

Implementation and all empirical evidence remain unstarted. Actual provider rights/timestamps, Schwab detailed contract, scientific decision parameters, simulator scope/power, signing-key custody, account exclusivity, broker protection/consistency semantics and operator attention require future evidence/decisions. Administrator compromise, unexpected market behavior and financial loss cannot be eliminated by this architecture. Their presence is not a request to trade or to provision anything.

The execution reviewer assessed the supplied revisions as conceptually addressing the earlier findings, then identified AR19/AR20, which were added to the final contracts. The scientific reviewer added AR11–AR14 and narrowed the calibrated claims. These follow-ups remain conceptual assessments, not final-file/test acceptance. The findings are addressed by proposed controls, narrowed claims or deferred capability gates. No material implementation finding is marked “fixed” because no implementation exists. [Open questions](OPEN_QUESTIONS.md) and [acceptance gates](ACCEPTANCE_GATES.md) preserve the outstanding human and empirical decisions.

## Planning-artifact verification receipt

The coordinator checked 27 Markdown documents, 109 local links, index coverage of every document, requirements R01–R27, and Phases 0–8. Fenced blocks were balanced; the representative JSON parsed; the 1,023 USD accounting example and dataset row-count arithmetic were independently recalculated. Five Mermaid diagrams received textual review; no diagram renderer or browser layout test was run. Source-access limitations remain in the reference register. Repository status contains only the new planning documents on unborn `main`; no application files or commits were created. These are documentation checks, not application or statistical tests.
