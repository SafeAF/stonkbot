# Portfolio and allocation design

Status: proposed, 2026-12-01. Live allocation defaults to zero. Allocation algorithms, windows, rebalance schedules and portfolio combinations are themselves registered research variants, subject to [statistical policy](STATISTICAL_VALIDATION.md).

## Methods and uncertainty

| Method | Use | Limitation / proposed treatment |
|---|---|---|
| Cash and equal weight | First transparent comparison and independent arithmetic reference | Define eligible set, residual cash, rebalance cadence and costs. Equal weighting several semiconductor strategies still concentrates one exposure. |
| Volatility targeting | Scale a frozen base portfolio with lagged risk estimates | Forecast error, jumps and procyclical turnover remain. Explicit volatility floor and gross/leverage ceilings prevent unlimited scaling; target is not a promise. |
| Risk parity / equal risk contribution | Allocate estimated joint risk under constraints | Depends on covariance, definition of risk group and feasibility; no expected-return guarantee. Low measured volatility can dominate allocation and fail in stress. |
| Fractional Kelly | Later research into bounded log-growth allocation | Estimated means and tails are unreliable, especially after selection. No fixed fraction is universally safe; never plug a selected backtest mean directly into live sizing. |
| Constrained shrinkage covariance/minimum variance | Later correlation-aware alternative | Regularization reduces some estimation noise, not regime/model risk. Preregister target/window/intensity and compare to simple baselines after costs. |

Original portfolio sources include [Kelly 1956](https://onlinelibrary.wiley.com/doi/10.1002/j.1538-7305.1956.tb03809.x), [Maillard, Roncalli and Teïletche ERC](https://doi.org/10.3905/jpm.2010.36.4.060), and [Ledoit–Wolf shrinkage manuscript](https://ledoit.net/honey.pdf). Some publisher/full-text access was limited during planning; implementation requires original numerical examples and independent checks before admission. No source's historical results establish usefulness for this ETF universe.

For weights w and covariance S, volatility risk contribution is `w_i*(S*w)_i / sqrt(w' S w)`. Define whether risk units are instruments, strategies or economic clusters. Singular/indefinite covariance, missing/stale inputs, negative/undefined volatility, infeasible constraints and numerical failure yield explicit no-allocation/inconclusive states; never silently relax risk bounds. Any regularization/projection is a logged versioned rule. Fit only on information available before rebalance, and apply synchronous joint resampling for uncertainty.

Capital eligibility begins with validated, frozen versions and later forward evidence; uncertain benefit can justify zero allocation even after a research qualification. AI proposes allocations, deterministic software calculates them, risk enforces ceilings, and a human authorizes nonzero live scope. Dynamic research/paper budget changes do not grant dynamic authority to exceed the signed live ceiling. Return forecasts should be shrunken/stressed; a complex mean-variance optimizer is deferred until it demonstrates value over simpler constrained baselines.

## Aggregate exposure and attribution

Track dated holdings/underlier overlap, sector/beta/duration/commodity/volatility exposure, observed correlations and their estimation windows, gross/net/leverage, cash/unsettled/reserved capital, liquidity, turnover and stressed loss. ETF holdings/factor maps have their own availability and revision evidence; do not apply today's portfolio constituents retrospectively. Correlations can converge in crises. Diversification requires distinct economic exposure and implementation capacity, not different entry rules.

Initially one paper strategy per segregated virtual account simplifies proof. Phase 6 adds virtual sleeves over one aggregate broker account. Every decision stores desired positions; an allocator resolves competing signals and computes external target deltas with explicit cost/turnover/no-trade rules. Account risk still reserves all feasible fills. Netting opposing **unsubmitted** target demands is distinct from netting outstanding broker orders, which can fill in either order and remain risk commitments.

Allocation lines bind sleeve, intent, instrument, desired quantity, allocated quantity, policy/input hash and deterministic priority/pro-rata rule. Partial fills and real fees are attributed by a fixed reproducible rule. Unallocated rounding/manual/external balances go into an explicit house account. Internal transfers use a declared observable valuation convention, create no external fills/cash and cannot award both sides favorable execution prices. Standalone simulated sleeve performance is labeled separately from netted shared-account performance.

Invariants: virtual quantities/cash/receivables/reserves plus house balances equal aggregate; allocated external fills equal actual fills; fees and rounding sum exactly; transfers conserve total equity; no strategy acquires capital beyond its ceiling through an offsetting sleeve. Degradation suspends future intents but does not erase ownership of existing holdings. A suspended/retired sleeve remains attributable until its holdings/orders/claims are resolved under policy.

Monitoring uses predeclared forward metrics, exposure/cost drift and sequential-look rules. A warning may suspend deterministically, but resetting limits/re-allocating requires the proper reviewed policy/authorization path. Do not repeatedly retune a strategy in response to the same paper period and continue calling that period out of sample.
