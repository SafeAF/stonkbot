# Kerrco Quant

A local quantitative research platform in Rust with authenticated Alpaca/Massive data adapters, protected once-only confirmation, and durable multi-sleeve internal-paper portfolio management. It retains immutable data and execution evidence and serves a read-only operator interface.

**Live routing remains disabled.** Free Alpaca IEX acquisition has been exercised with locally configured credentials: a six-month SPY request produced 127 complete daily bars and two captured corporate actions. Verification campaigns remain synthetic. Corrected history and captured-action replay are exploratory; protected reports never authorize capital.

The [architecture and phased plan](docs/planning/README.md), [implementation status](docs/implementation/STATUS.md), and [local operations guide](docs/operations/LOCAL.md) distinguish working features from unimplemented and unqualified gates.

## Run locally

Debian prerequisites: Rust/Cargo 1.89 or newer; PostgreSQL 15 client tools; `dpkg-deb`, `apt-get`, `prlimit`; Python 3 with NumPy/SciPy for independent verification; bubblewrap and enabled unprivileged user namespaces for protected validation.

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

## Data, protected validation and portfolios

See [feed contracts](docs/implementation/FEEDS.md), [protected operations](docs/operations/PROTECTED.md), and [portfolio management](docs/implementation/PORTFOLIO.md).

```bash
scripts/kerrco-local run feed-register config/examples/alpaca-feed.json
# Configure provider credentials locally before explicitly acquiring data:
scripts/kerrco-local run feed-acquire config/examples/alpaca-feed.json
scripts/kerrco-local run portfolio create config/examples/paper-portfolio.json
scripts/kerrco-local run portfolio list
# Independent protected profile, actual SCRAM + namespace isolation:
scripts/kerrco-protected init
scripts/kerrco-protected probe
```

The example feed declaration deliberately fails validation: replace its false rights permissions, dates and zero expiry with your actual reviewed entitlement before either feed command. The [free Alpaca launcher](docs/operations/ALPACA.md) safely reads literal credentials from the user-selected private file and supports bounded backfill plans. Acquired snapshots do not certify an action-free history. [Action evidence](docs/implementation/ACTION_EVIDENCE.md) permits explicit captured-record replay after authenticated review, while retaining unknown completeness. Portfolio events operate only on internal hypothetical capital.

The protected dashboard uses its own persisted database and port:

```bash
scripts/kerrco-protected web-start --port 8788
scripts/kerrco-protected status
scripts/kerrco-protected web-stop
```

Open **http://127.0.0.1:8788**. See [protected dashboard operations](docs/operations/PROTECTED_WEB.md).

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

Financial amounts in result artifacts use exact integer micro-USD strings. Quantities are whole shares. Backtests use immediate internal cash settlement, not a qualified brokerage cash-account settlement model. Unknown or action-dependent unadjusted histories require dataset-bound reviewed evidence and `--actions EVIDENCE_ID`; adjusted prices remain rejected. See [action replay semantics](docs/implementation/ACTIONS.md).

Local state, caches, backups, logs and build products are ignored by Git. No remote push or deployment is part of this implementation.
