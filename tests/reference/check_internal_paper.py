#!/usr/bin/env python3
"""Independent Decimal checks of synthetic internal-paper cash/causality.

Inputs are generated owned fixtures. This script has no provider, database,
credential, source-store or order capability. Rust supplies no expected values.
"""
import argparse
import copy
from decimal import Decimal, ROUND_CEILING, ROUND_FLOOR
import hashlib
import json
from pathlib import Path
import random
import subprocess

ROOT = Path(__file__).resolve().parents[2]
MICRO = Decimal(1_000_000)
QUANTUM = Decimal("0.000001")


def identity(domain, value):
    raw = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()
    return hashlib.sha256(domain.encode() + b"\0" + raw).hexdigest()


def observation(start, price_micros=10_000_000, volume=100):
    return dict(schema="minute-observation/1", symbol="AAA", event_at_ns=start * 10**9,
                captured_at_ns=(start + 60) * 10**9 + 500_000_000,
                open_micros=str(price_micros), high_micros=str(price_micros),
                low_micros=str(price_micros), close_micros=str(price_micros),
                volume=volume, kind="original", raw_hash=f"{start:064x}")


def case(target, fee, spread, slippage, buffer_bps, participation):
    calendar = dict(schema="session-calendar/1", name="owned Decimal oracle", timezone_reference="UTC fixture",
                    source_reference="synthetic only", license=dict(source="synthetic", reference="owned fixture",
                    permitted_use="software testing", storage_permitted=True, research_permitted=True,
                    ai_use_permitted=False, redistribution_permitted=False, expires_at=None),
                    sessions=[dict(date="1970-01-01", open=120, close=3720)])
    strategy = dict(schema="strategy/1", name="owned close predicate", frequency="five_minute", universe=["AAA"],
                    signal=dict(op="gt", left=dict(op="close", symbol="AAA", lag=0),
                                right=dict(op="constant", value="1", unit="price")),
                    on_true_bps=target, on_false_bps=0, max_holding_bars=None)
    plan = dict(schema="internal-paper-plan/1", strategy_id=identity("strategy/1", strategy),
                calendar_id=identity("session-calendar/1", calendar), registered_at=100, decisions=[421], expires_at=2000,
                maximum_look_delay_seconds=0, maximum_bar_age_seconds=300,
                initial_cash_micros="1000000000", sleeve_capital_micros="1000000000",
                portfolio_policy=dict(max_sleeves=64, max_open_orders=256, max_mark_age_seconds=300,
                max_gross_bps=10000, max_symbol_bps=10000, max_order_micros="1000000000000"),
                model=dict(latency_seconds=0, order_lifetime_seconds=1500, spread_bps=spread, slippage_bps=slippage,
                           price_bound_bps=buffer_bps, fee_micros=str(fee), max_participation_bps=participation))
    return dict(plan=plan, strategy=strategy, calendar=calendar,
                minutes=[observation(120 + i * 60) for i in range(5)],
                ticks=[dict(at=421, observation_prefix_len=5)])


def run(runner, data):
    result = subprocess.run([str(runner)], input=json.dumps(data), text=True, capture_output=True,
                            timeout=20, check=False)
    if result.returncode:
        raise AssertionError(f"synthetic harness failed: {result.stderr[:1000]}")
    return json.loads(result.stdout)


def financial_reference(data):
    """Closed cash/share recurrence with Decimal currency, independent of Rust ledger."""
    model = data["plan"]["model"]
    fee = Decimal(model["fee_micros"]) / MICRO
    cash = Decimal(1000)
    limit = (Decimal(10) * (Decimal(1) + Decimal(model["price_bound_bps"]) / 10000)).quantize(QUANTUM, rounding=ROUND_CEILING)
    target = int((cash * Decimal(data["strategy"]["on_true_bps"]) / 10000 / Decimal(10)).to_integral_value(rounding=ROUND_FLOOR))
    reserved_each = limit + fee
    ordered = min(target, int((cash / reserved_each).to_integral_value(rounding=ROUND_FLOOR)))
    remaining = ordered
    shares = 0
    fees = Decimal(0)
    fills = []
    for source in data["minutes"][5:]:
        capacity = source["volume"] * model["max_participation_bps"] // 10000
        price = (Decimal(source["open_micros"]) / MICRO *
                 (Decimal(1) + Decimal(model["spread_bps"] + model["slippage_bps"]) / 10000)).quantize(QUANTUM, rounding=ROUND_CEILING)
        if capacity == 0 or price > limit or remaining == 0:
            continue
        amount = min(remaining, capacity)
        cash -= Decimal(amount) * price + fee
        fees += fee
        remaining -= amount
        shares += amount
        fills.append((amount, int(price * MICRO), int(fee * MICRO)))
    return dict(cash=int(cash * MICRO), shares=shares, fees=int(fees * MICRO),
                ordered=ordered, remaining=remaining, reserved=int(remaining * reserved_each * MICRO), fills=fills)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runner", type=Path, default=ROOT / "target/debug/examples/internal_paper_oracle")
    args = parser.parse_args()
    rng = random.Random(190721)
    checks = 0
    for _ in range(40):
        spread, slippage = rng.choice([(0, 0), (2, 7), (17, 31)])
        data = case(rng.choice([2500, 5000, 10000]), rng.choice([0, 10000, 1_000_000]),
                    spread, slippage, rng.choice([100, 500, 1000]), rng.choice([1000, 2500, 10000]))
        for i in range(5):
            start = 480 + i * 60
            data["minutes"].append(observation(start, rng.choice([9_750_001, 10_000_000, 10_100_003, 20_000_000]), rng.choice([0, 1, 3, 20, 100])))
            data["ticks"].append(dict(at=start + 61, observation_prefix_len=6 + i))
        expected = financial_reference(data)
        report = run(args.runner, data)
        portfolio = report["portfolio"]
        assert int(portfolio["aggregate"]["cash"]) == expected["cash"]
        assert portfolio["sleeves"]["strategy"]["quantities"].get("AAA", 0) == expected["shares"]
        assert int(portfolio["aggregate"]["fees"]) == expected["fees"]
        assert int(report["ticks"][-1]["reserved_cash_micros"]) == expected["reserved"]
        actual = [(f["quantity"], int(f["price_micros"]), int(f["fee_micros"])) for f in report["modeled_fills"]]
        assert actual == expected["fills"]
        for fill in report["modeled_fills"]:
            assert fill["inferred_interval_start"] > fill["order_created_at"]
            assert fill["booked_at"] > fill["inferred_interval_end"]
            assert fill["inferred"] is True
        assert not any(report[k] for k in ("native_fill_parity_established", "qualified", "broker_authority", "live_eligible"))
        prefix = copy.deepcopy(data)
        prefix["ticks"] = prefix["ticks"][:2]
        # Keeping unseen future input values cannot change a frozen tick prefix.
        earlier = run(args.runner, prefix)
        assert earlier["ticks"] == report["ticks"][:2]
        assert earlier["decisions"] == report["decisions"]
        expired = copy.deepcopy(data)
        expired["ticks"].append(dict(at=2000, observation_prefix_len=len(expired["minutes"])))
        terminal = run(args.runner, expired)
        assert int(terminal["ticks"][-1]["reserved_cash_micros"]) == 0
        assert int(terminal["portfolio"]["aggregate"]["cash"]) == expected["cash"]
        checks += 12

    # Clock/prefix controls are challenged separately from the numerical recurrence.
    data = case(5000, 10000, 0, 0, 1000, 10000)
    data["ticks"] = [dict(at=500, observation_prefix_len=5)]
    missed = run(args.runner, data)
    assert missed["decisions"][0]["status"] == "missed" and not missed["portfolio"]["orders"]
    data["ticks"] = [dict(at=421, observation_prefix_len=4), dict(at=500, observation_prefix_len=5)]
    blocked = run(args.runner, data)
    assert blocked["decisions"][0]["status"] == "blocked" and not blocked["portfolio"]["orders"]
    print(json.dumps(dict(schema="internal-paper-reference-check/1", synthetic_cases=42,
                         numerical_and_control_checks=checks + 2, passed=True, provider_calls=0,
                         broker_orders=0, qualified=False), sort_keys=True))


if __name__ == "__main__":
    main()
