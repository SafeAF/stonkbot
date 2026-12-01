# Kerrco Quant

A local, reproducible quantitative research workbench in Rust. It imports immutable OHLCV snapshots, evaluates a typed strategy language, runs conservative historical simulations, records every executed attempt, runs bounded research jobs without an LLM, and serves a read-only operator interface.

**This is an implemented research foundation, not a qualified trading platform.** All included market histories are explicitly synthetic. Reports cannot promote strategies or authorize capital. No model provider, market-data API, or brokerage endpoint is connected.

The [architecture and phased plan](docs/planning/README.md), [implementation status](docs/implementation/STATUS.md), and [local operations guide](docs/operations/LOCAL.md) distinguish working features from unimplemented and unqualified gates.

## Run locally

Debian prerequisites: Rust/Cargo 1.89 or newer; PostgreSQL 15 client tools; `dpkg-deb`, `apt-get`, `prlimit`; Python 3 with NumPy/SciPy for independent verification.

```bash
scripts/bootstrap-local-deps
cargo build --workspace --locked --offline
scripts/kerrco-local start
```

Open **http://127.0.0.1:8787**. The first start creates a private project-local PostgreSQL cluster with a Unix socket and no TCP listener. The server package is extracted into `.cache`; no system PostgreSQL service is installed. Research and web connections use separate nonsuperuser roles. Their credentials and files share the host account, so this is not host isolation.

The UI initially reflects the real persisted registry. To exercise the synthetic fixture:

```bash
scripts/kerrco-local run import tests/fixtures/reference-dataset.json
# Use the dataset hash returned above:
scripts/kerrco-local run replay --dataset HASH --strategy tests/fixtures/buy-hold.json
scripts/kerrco-local run diagnose --dataset HASH --candidate tests/fixtures/trend.json --baseline tests/fixtures/buy-hold.json
scripts/kerrco-local run walk-forward --dataset HASH --candidate tests/fixtures/trend.json --baseline tests/fixtures/buy-hold.json
scripts/kerrco-local run research --dataset HASH --windows 5,10,20 --max-trials 3
scripts/kerrco-local run worker --max-jobs 3
scripts/kerrco-local run report
```

For an existing recognized profile:

```bash
scripts/kerrco-local resume
scripts/kerrco-local worker-start
scripts/kerrco-local status
scripts/kerrco-local worker-stop
scripts/kerrco-local stop
```

The background worker has finite job, CPU, address-space and file-descriptor limits. It only consumes explicitly registered jobs. It does not invent an endless parameter search.

## Verify

```bash
scripts/test
```

This runs formatting, warnings-as-errors linting, Rust tests, real PostgreSQL transaction/recovery tests, actual database-role denial tests, independent NumPy/SciPy checks, an independently calculated multi-instrument replay, HTTP checks, and a database-plus-artifact restore proof. Integration tests require the private local socket; restricted coding sandboxes may need an approved socket-capable invocation. The suite uses its own `test` cluster and newly created disposable databases; it never targets an existing brokerage or application database.

## Useful commands

```bash
scripts/kerrco-local run --help
scripts/kerrco-local run audit-data --dataset HASH --calendar tests/fixtures/calendar.json
scripts/kerrco-local run hypothesis tests/fixtures/hypothesis.json
scripts/kerrco-local run search trend
scripts/kerrco-local backup .runtime/backups/research-YYYYMMDD
scripts/kerrco-local restore-check .runtime/backups/research-YYYYMMDD
```

Financial amounts in result artifacts use exact integer micro-USD strings. Quantities are whole shares. Backtests use immediate internal cash settlement, not a qualified brokerage cash-account settlement model. Histories with corporate actions or unknown/adjusted prices cannot enter the application replay path; see the data contracts and limitations in the operations guide.

Local state, caches, backups, logs and build products are ignored by Git. No remote push or deployment is part of this implementation.
