# Bounded engine fit and adoption decision

Date: 2026-12-01. Scope: roadmap 2A tool inspection, existing custom fixture execution, and primary documentation review. The comparative LEAN/Nautilus execution gate remains **pending**. No engine, package, container, SDK or toolchain was installed; no provider credential or account was used.

Run `python3 scripts/engine-fit --output NEW_RECEIPT.json` after the normal build, or pass an exact existing `target/debug/deps/quant_core-HEX` with `--test-binary`. The script runs six finite, exact-name offline tests directly from that executable, with an empty credential environment and ten seconds per child. It records the executable digest, selected source hashes and fixture output. It does not run Cargo. A direct binary receipt does not independently prove that the binary was built from the current source; the canonical build receipt supplies that link. A missing fixture, zero-test match, child failure, timeout or absent executable fails the custom check. Foreign engines remain `UNRUN`, including when a tool exists but no pinned engine and fixture translator have been supplied. Exit zero means the custom controls passed, not that comparative fit passed.

The local inspection found Python 3.11.2, no `lean`, `dotnet` or `nautilus` executable on PATH, and no `lean` or `nautilus_trader` distribution in that Python environment. This is a bounded installation inventory; it does not search other user environments or contact a container daemon. The retained [execution receipt](evidence/engine-fit-20261201.json) has the observed paths, reasons, exact fixtures and hashes.

## Required fixture contract

| Existing custom check | Meaning and comparison requirement |
|---|---|
| `ledger::tests::golden` | Start with USD 1,000, buy ten at USD 10 with USD 1 fee, receive USD 0.50 per share, sell ten at USD 12 with USD 1 fee: cash USD 1,023, realized trading gain USD 20, fees USD 2. Compare integer monetary postings and final balances, not just a return percentage. |
| `ledger::tests::split_basis_idempotency_tamper` | A 3:1 split preserves exact lot basis; residual basis is released exactly, identical event reuse is idempotent, conflicting reuse and journal tampering are denied. |
| `simulation::tests::no_same_close_and_replay` | A signal cannot fill at the close that created it; the first independent next interval is used and repeat replay is identical. |
| `simulation::tests::future_price_cannot_change_earlier_decision` | Future price poisoning leaves earlier decisions and the already eligible fill unchanged. |
| Split action fixture | Split basis/NAV remain exact; fresh post-action observations are required. |
| Dividend action fixture | Ex-date entitlement survives a sale, remains a receivable, and does not become spendable before payment. |

These tests establish bounded software behavior. They do not qualify strategy profitability, all accounting cases, whole-framework correctness or production execution. An adopted engine must receive the same raw events, availability times, initial balances, fees, quantity precision and action/payment timeline, then export its actual event/journal path for an independent comparison. Unmatched semantics must fail explicitly or be a documented, qualified adapter transformation.

## Primary-source capability assessment

The following API observations were checked against official project documentation on 2026-12-01. They are capability evidence and design judgments, not local execution results. Neither mutable upstream branch was selected as an adopted dependency.

| Requirement | LEAN | NautilusTrader | Implication for Kerrco |
|---|---|---|---|
| Engine boundary | Event-driven C#/Python engine with modular models; local CLI backtests use Docker. [Upstream repository](https://github.com/QuantConnect/Lean) | Shared Rust kernel and explicit data/execution clients across backtest, sandbox and live. [Architecture](https://nautilustrader.io/docs/latest/concepts/architecture/) | Both can be independent comparators. Adoption still needs exact source/build/config identities and Kerrco authority boundaries. |
| Bar chronology and partial fills | Built-in backtest fill models assume complete fills; custom models support partial execution. [Fill models](https://www.quantconnect.com/docs/v2/writing-algorithms/reality-modeling/trade-fills/key-concepts) | Bars form synthetic OHLC updates; `ts_init` must represent interval close, with completed bars delivered after matching. [Bar execution](https://nautilustrader.io/docs/latest/concepts/backtesting/bar-execution/) | Translate and test availability, next-event eligibility, volume participation and ambiguous paths. A matching close-to-close return is insufficient. |
| Equity actions | Raw/split-adjusted backtests credit dividends on ex-date; brokerage sync can credit after payment. [Corporate actions](https://www.quantconnect.com/docs/v2/writing-algorithms/securities/asset-classes/us-equity/corporate-actions) | Selected docs establish backtest configuration and custom modules, not this project's exact split/receivable/payment contract. [Backtesting](https://nautilustrader.io/docs/latest/concepts/backtesting/) | LEAN's documented default differs from Kerrco's ex-date receivable/pay-date cash rule. Neither engine's action parity was measured. |
| Numeric/toolchain/license | Apache-2.0 core; C#/.NET and Python integration. [Upstream repository](https://github.com/QuantConnect/Lean) | LGPL-3.0 core; optional HyperSync builds add MPL-2.0 code. Current upstream documents distinct integer precision modes and newer Rust/Python requirements. [Upstream repository](https://github.com/nautechsystems/nautilus_trader) | Pin the exact release/features and review dependency/data licenses, precision conversions, rounding and toolchain before installation or adoption. This document is not legal clearance. |
| State authority | Custom models do not implement Kerrco's protected holdout, evidence or capital authorization contract. | Built-in cache/portfolio/event handling does not replace Kerrco's protected holdout, evidence or capital authorization contract. | This is a project fit inference: avoid two independently writable financial ledgers; choose one authoritative ledger and reconcile imported events. |

## ADR 2A: retain the custom MVP within its tested scope

Decision: retain the existing Rust kernel for the current bounded, long-only USD cash equity/ETF research MVP and its shared exact ledger. Treat LEAN and Nautilus as future pinned comparison/adoption candidates. Do not interpret this decision as a full production engine selection or permission to broaden the financial model. Tool absence prevents the planned executable comparison; documentation alone cannot settle maintainability, throughput or semantic parity.

The immediate benefit is preserving the executable reference contract and current immutable evidence, protected validation and portfolio transaction boundaries. The cost is maintaining a custom interpreter, simulator and financial kernel; every extension adds independent verification work. An adopted engine may reduce maintenance substantially, but an adapter plus two financial authorities can add reconciliation work instead. No comparative implementation time, throughput, memory or maintenance measurement was fabricated.

Revisit before adding new asset classes, derivatives, margin/shorting, broad intrabar order support or a second production engine. The next fit run must pin an upstream commit/release and features, run the above fixture translations through both actual engines, retain failed and unsupported cases, compare exact outputs and resource use, review dependency/data licenses, and record which ledger is authoritative. Adoption requires a new scoped decision with that evidence. Existing exploratory research, synthetic tests and this ADR confer no scientific or capital approval.
