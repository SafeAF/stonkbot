#!/usr/bin/env python3
"""Independent integer/Decimal oracle for synthetic observed-bar signal replay.

The reference rescans the original capture prefix at every transition instead
of invoking or translating the Rust incremental reducer/normalizer. No source,
database, network, credentials, fills, or trading authority are used here.
"""
import argparse
from copy import deepcopy
from decimal import Decimal, localcontext
import hashlib
import json
from pathlib import Path
import subprocess

NS = 1_000_000_000
U64 = (1 << 64) - 1
ROOT = Path(__file__).resolve().parents[2]


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"),
                      ensure_ascii=False, allow_nan=False).encode()


def identity(domain, value):
    return hashlib.sha256(domain.encode() + b"\0" + canonical(value)).hexdigest()


def money(micros):
    return f"{micros // 1_000_000}.{micros % 1_000_000:06d}"


def _grid(request):
    return [(symbol, session["date"], start, min(start + 300, session["close"]))
            for symbol in request["symbols"]
            for session in request["calendar"]["sessions"]
            for start in range(session["open"], session["close"], 300)]


def _gap(grid, reason, missing):
    symbol, session, start, end = grid
    return dict(symbol=symbol, session=session, start=start, end=end,
                reason=reason, missing_minute_starts=missing)


def _unique(minutes):
    rows = {}
    for row in minutes:
        assert row["schema"] == "minute-observation/1"
        assert row["event_at_ns"] % (60 * NS) == 0
        assert row["event_at_ns"] + 60 * NS < row["captured_at_ns"]
        assert 0 <= row["volume"] <= U64
        prices = [int(row[k + "_micros"]) for k in ("open", "high", "low", "close")]
        o, h, low, c = prices
        assert 0 < low <= min(o, c) <= max(o, c) <= h
        key = row["symbol"], row["event_at_ns"], row["captured_at_ns"]
        assert key not in rows or rows[key] == row, "conflicting equal-capture input"
        rows[key] = row
    return sorted(rows.values(), key=lambda r: (r["captured_at_ns"], r["symbol"], r["event_at_ns"]))


def reference_timeline(request, minutes):
    """Slow finite prefix scan: select by event+receipt, then aggregate exact ints."""
    rows = _unique(minutes)
    request_id = identity("observed-five-minute-request/1", request)
    grids = _grid(request)
    versions, final = [], {}
    outside, partial = [], []
    for row in rows:
        event = row["event_at_ns"] // NS
        matching = [g for g in grids if g[0] == row["symbol"] and g[2] <= event and event + 60 <= g[3]]
        if not matching:
            outside.append(identity("minute-observation/1", row))
        elif matching[0][3] - matching[0][2] < 300:
            partial.append(identity("minute-observation/1", row))
    for capture in sorted({r["captured_at_ns"] for r in rows}):
        # Recompute each touched interval solely from its original receipt prefix.
        for grid in grids:
            symbol, _, start, end = grid
            if end - start != 300 or not any(
                    r["symbol"] == symbol and start * NS <= r["event_at_ns"] < end * NS
                    and r["captured_at_ns"] == capture for r in rows):
                continue
            selected = []
            missing = []
            for event in range(start, end, 60):
                candidates = [r for r in rows if r["symbol"] == symbol
                              and r["event_at_ns"] == event * NS and r["captured_at_ns"] <= capture]
                if candidates:
                    selected.append(max(candidates, key=lambda r: r["captured_at_ns"]))
                else:
                    missing.append(event)
            prior = final.get((symbol, start))
            previous = version_id(prior) if prior else None
            ids = [identity("minute-observation/1", r) for r in selected]
            volume = sum(r["volume"] for r in selected)
            if missing or volume > U64:
                version = dict(schema="observed-five-minute-blocked-version/1", request_id=request_id,
                               interval=_gap(grid, "missing_constituents" if missing else "volume_overflow", missing),
                               available_at_ns=capture, constituent_observation_ids=ids,
                               previous_transition=previous)
                wrapped = dict(state="blocked", version=version)
            else:
                available = max(r["captured_at_ns"] for r in selected)
                bar = dict(symbol=symbol, session=grid[1], start=start, end=end,
                           available_at=available // NS + 1,
                           open=money(int(selected[0]["open_micros"])),
                           high=money(max(int(r["high_micros"]) for r in selected)),
                           low=money(min(int(r["low_micros"]) for r in selected)),
                           close=money(int(selected[-1]["close_micros"])), volume=volume)
                version = dict(schema="observed-five-minute-bar-version/1", request_id=request_id, bar=bar,
                               available_at_ns=available, constituent_observation_ids=ids,
                               previous_transition=previous)
                wrapped = dict(state="complete", version=version)
            final[(symbol, start)] = wrapped
            versions.append(wrapped)
    return dict(schema="observed-five-minute-timeline/1", request_id=request_id, request=request,
                versions=versions, missing_intervals=reference_gaps(grids, final),
                out_of_session_observation_ids=outside, partial_bucket_observation_ids=partial,
                exact_duplicates_reused=len(minutes) - len(rows), qualified=False, live_eligible=False,
                continuous_coverage_established=False)


def version_id(wrapped):
    return identity(wrapped["version"]["schema"], wrapped["version"])


def reference_gaps(grids, state, decision_ns=None):
    gaps = []
    for grid in grids:
        if decision_ns is not None and grid[3] * NS > decision_ns:
            continue
        version = state.get((grid[0], grid[2]))
        if version is None:
            partial = grid[3] - grid[2] < 300
            gaps.append(_gap(grid, "partial_session_bucket" if partial else "missing_constituents",
                             [] if partial else list(range(grid[2], grid[3], 60))))
        elif version["state"] == "blocked":
            gaps.append(version["version"]["interval"])
    return gaps


def reference_snapshot(timeline, at_ns):
    state = {}
    for wrapped in timeline["versions"]:
        v = wrapped["version"]
        if v["available_at_ns"] < at_ns:
            b = v["bar"] if wrapped["state"] == "complete" else v["interval"]
            state[(b["symbol"], b["start"])] = wrapped
    return dict(schema="observed-five-minute-snapshot/1", request_id=timeline["request_id"],
                decision_at_ns=at_ns, versions=[v["version"] for _, v in sorted(state.items()) if v["state"] == "complete"],
                missing_intervals=reference_gaps(_grid(timeline["request"]), state, at_ns),
                qualified=False, live_eligible=False, continuous_coverage_established=False)


def warmup(node, required):
    op = node["op"]
    if op in ("close", "sma", "return", "volatility"):
        count = node["lag"] + 1 if op == "close" else node["window"] + (op in ("return", "volatility"))
        required[node["symbol"]] = max(required.get(node["symbol"], 0), count)
    for key in ("left", "right", "value"):
        if isinstance(node.get(key), dict):
            warmup(node[key], required)


def expr(node, history):
    op = node["op"]
    if op == "constant":
        return Decimal(node["value"])
    if op in ("close", "sma", "return", "volatility"):
        values = [Decimal(b["close"]) for b in history.get(node["symbol"], [])]
        needed = node["lag"] + 1 if op == "close" else node["window"] + (op in ("return", "volatility"))
        if len(values) < needed:
            return None
        if op == "close":
            return values[-needed]
        values = values[-needed:]
        if op == "sma":
            return sum(values) / Decimal(needed)
        if op == "return":
            return values[-1] / values[0] - 1
        if node["window"] < 2:
            return None
        returns = [b / a - 1 for a, b in zip(values, values[1:])]
        mean = sum(returns) / Decimal(len(returns))
        return (sum((r - mean) ** 2 for r in returns) / Decimal(len(returns) - 1)).sqrt()
    a, b = expr(node["left"], history), expr(node["right"], history)
    if a is None or b is None:
        return None
    if op == "add":
        return a + b
    if op == "subtract":
        return a - b
    if op == "multiply":
        return a * b
    if op == "divide":
        if b == 0:
            raise ArithmeticError("division by zero")
        return a / b
    raise AssertionError(op)


def condition(node, history):
    op = node["op"]
    if op in ("gt", "lt"):
        a, b = expr(node["left"], history), expr(node["right"], history)
        return None if a is None or b is None else (a > b if op == "gt" else a < b)
    if op == "not":
        value = condition(node["value"], history)
        return None if value is None else not value
    a, b = condition(node["left"], history), condition(node["right"], history)
    if op == "and":
        return False if a is False or b is False else None if a is None or b is None else True
    if op == "or":
        return True if a is True or b is True else None if a is None or b is None else False
    raise AssertionError(op)


def check(case, actual):
    expected = reference_timeline(case["request"], case["minutes"])
    assert actual["timeline"] == expected, "five-minute version timeline differs from independent exact prefix scan"
    for at, snapshot in zip(case.get("snapshot_at_ns", []), actual.get("snapshots", []), strict=True):
        assert snapshot == reference_snapshot(expected, at), "strict nanosecond snapshot differs"
    plan, strategy = case["replay_plan"], case["strategy"]
    report = actual["report"]
    assert report["schema"] == "observed-strategy-replay/1"
    plan_id = identity("observed-strategy-plan/1", plan)
    assert report["plan_id"] == plan_id
    assert report["strategy_id"] == identity("strategy/1", strategy) == plan["strategy_id"]
    assert report["calendar_id"] == identity("session-calendar/1", case["request"]["calendar"]) == plan["calendar_id"]
    assert report["source_request_id"] == expected["request_id"]
    assert report["source_timeline_id"] == identity("observed-five-minute-timeline/1", expected)
    assert report["scope"] == "retrospective_signal_only"
    for flag in ("holdings_simulated", "max_holding_bars_simulated", "broker_authority", "qualified", "live_eligible"):
        assert report[flag] is False
    required = {s: 1 for s in strategy["universe"]}
    warmup(strategy["signal"], required)
    previous = None
    for at, decision in zip(plan["decisions"], report["decisions"], strict=True):
        blockers, selected, history = [], [], {}
        # At a shared close/open second, the new session owns the instant.
        session = next((s for s in reversed(case["request"]["calendar"]["sessions"]) if s["open"] <= at <= s["close"]), None)
        visible = reference_snapshot(expected, at * NS)["versions"]
        if session is None:
            blockers.append(("outside_declared_session", None, None))
        else:
            end = session["open"] + (at - session["open"]) // 300 * 300
            if end == session["open"]:
                blockers.append(("no_completed_full_bucket", None, None))
            else:
                for symbol, count in sorted(required.items()):
                    if at - end > plan["maximum_bar_age_seconds"]:
                        blockers.append(("stale_latest_expected_bucket", symbol, end))
                    slots = (end - session["open"]) // 300
                    if count > slots:
                        blockers.append(("insufficient_same_session_warmup", symbol, end))
                    for bucket_end in range(end - (min(count, slots) - 1) * 300, end + 1, 300):
                        version = next((v for v in visible if v["bar"]["symbol"] == symbol and v["bar"]["end"] == bucket_end), None)
                        if version is None:
                            blockers.append(("missing_latest_expected_bucket" if bucket_end == end else "missing_warmup_bucket", symbol, bucket_end))
                        else:
                            bar = version["bar"]
                            history.setdefault(symbol, []).append(bar)
                            selected.append(dict(version_id=identity(version["schema"], version), symbol=symbol,
                                                 start=bar["start"], end=bar["end"], captured_at_ns=version["available_at_ns"],
                                                 available_at=version["available_at_ns"] // NS + 1))
        truth, target = "missing", None
        if not blockers:
            try:
                with localcontext() as context:
                    context.prec = 60
                    value = condition(strategy["signal"], history)
                if value is None:
                    blockers.append(("missing_signal", None, None))
                else:
                    truth = "true" if value else "false"
                    target = strategy["on_true_bps"] if value else strategy["on_false_bps"]
            except ArithmeticError:
                blockers.append(("signal_evaluation_failed", None, None))
        assert [(b["code"], b["symbol"], b["expected_end"]) for b in decision["blockers"]] == blockers
        assert decision["selected_versions"] == selected
        assert (decision["at"], decision["status"], decision["truth"], decision["target_bps"]) == (at, "blocked" if blockers else "ready", truth, target)
        intents = [] if target is None else [dict(schema="observed-allocation-intent/1", symbol=s,
                    target_bps=target // len(strategy["universe"]), metadata_only=True) for s in strategy["universe"]]
        assert decision["allocation_intents"] == intents
        assert decision["previous_decision_id"] == previous
        for key, value in (("plan_id", plan_id), ("strategy_id", report["strategy_id"]), ("calendar_id", report["calendar_id"])):
            assert decision[key] == value
        material = [decision[k] for k in ("plan_id", "strategy_id", "calendar_id", "at", "status", "truth", "target_bps", "blockers", "selected_versions", "allocation_intents", "previous_decision_id")]
        assert decision["id"] == identity("observed-strategy-decision/1", material)
        previous = decision["id"]
    return {"versions": len(expected["versions"]), "decisions": len(report["decisions"])}


def synthetic_case():
    license_ = dict(source="owned synthetic", reference="no market data", permitted_use="software testing",
                    storage_permitted=True, research_permitted=True, ai_use_permitted=False,
                    redistribution_permitted=False, expires_at=None)
    calendar = dict(schema="session-calendar/1", name="synthetic session anchor", timezone_reference="UTC fixture",
                    source_reference="owned synthetic", license=license_, sessions=[dict(date="1970-01-01", open=120, close=1500),
                    dict(date="1970-01-02", open=86520, close=87420)])
    request = dict(schema="observed-five-minute-request/1", symbols=["AAA", "BBB"], calendar=calendar)
    strategy = dict(schema="strategy/1", name="synthetic same DSL", frequency="five_minute", universe=["AAA", "BBB"],
                    signal=dict(op="gt", left=dict(op="close", symbol="AAA", lag=0),
                                right=dict(op="sma", symbol="AAA", window=2)),
                    on_true_bps=7001, on_false_bps=0, max_holding_bars=2)
    rows = []
    for symbol in request["symbols"]:
        for bucket in range(3):
            for minute in range(5):
                start = 120 + bucket * 300 + minute * 60
                price = (10 + bucket * 10 + minute) * 1_000_000 + 123456
                rows.append(dict(schema="minute-observation/1", symbol=symbol, event_at_ns=start * NS,
                                 captured_at_ns=(start + 60) * NS + NS // 2, open_micros=str(price),
                                 high_micros=str(price + 2_000_000), low_micros=str(price - 1_000_000),
                                 close_micros=str(price + 1_000_000), volume=minute + 7,
                                 kind="original", raw_hash=hashlib.sha256(f"{symbol}-{start}".encode()).hexdigest()))
    # A revision precedes the original fifth constituent; first complete version
    # must already contain it. Another revision changes a past signal later.
    early = deepcopy(rows[0]); early.update(captured_at_ns=410 * NS, kind="revision", volume=100)
    later = deepcopy(rows[9]); later.update(captured_at_ns=725 * NS, kind="revision", close_micros="5000000", low_micros="4000000")
    overflow = deepcopy(rows[10]); overflow.update(captured_at_ns=1100 * NS, kind="revision", volume=U64)
    tail = deepcopy(rows[0]); tail.update(event_at_ns=1320 * NS, captured_at_ns=1400 * NS)
    outside = deepcopy(rows[0]); outside.update(event_at_ns=60 * NS, captured_at_ns=121 * NS)
    rows.extend([early, later, overflow, tail, outside, deepcopy(rows[0])])
    # Explicit missing constituent in BBB's third bucket; no shortened bar.
    rows = [r for r in rows if not (r["symbol"] == "BBB" and r["event_at_ns"] == 840 * NS)]
    decisions = [119, 420, 421, 720, 721, 725, 726, 1021, 1100, 1101, 1499, 1500, 1501, 86521, 86821]
    plan = dict(schema="observed-strategy-plan/1", strategy_id=identity("strategy/1", strategy),
                calendar_id=identity("session-calendar/1", calendar), frozen_at=100000,
                decisions=decisions, maximum_bar_age_seconds=180)
    return dict(request=request, minutes=rows, strategy=strategy, replay_plan=plan, now_seconds=100000,
                snapshot_at_ns=[420 * NS + NS // 2, 420 * NS + NS // 2 + 1, 1100 * NS, 1100 * NS + 1, 1500 * NS])


def qualify(runner):
    base = synthetic_case()
    cases = [base]
    for signal in [dict(op="lt", left=dict(op="return", symbol="AAA", window=1), right=dict(op="constant", value="0.5", unit="ratio")),
                   dict(op="gt", left=dict(op="volatility", symbol="AAA", window=2), right=dict(op="constant", value="0.001", unit="ratio")),
                   dict(op="gt", left=dict(op="divide", left=dict(op="close", symbol="AAA", lag=0), right=dict(op="constant", value="0", unit="ratio")), right=dict(op="constant", value="1", unit="price"))]:
        case = deepcopy(base)
        case["strategy"]["signal"] = signal
        if signal["left"]["op"] == "volatility":
            # The separate BBB gap must not prevent exercising the independent
            # sample-volatility arithmetic on a ready three-bucket history.
            case["strategy"]["universe"] = ["AAA"]
        case["replay_plan"]["strategy_id"] = identity("strategy/1", case["strategy"])
        cases.append(case)
    adjacent = deepcopy(base)
    adjacent["request"]["calendar"]["sessions"][1].update(open=1500, close=2400)
    adjacent["replay_plan"]["calendar_id"] = identity("session-calendar/1", adjacent["request"]["calendar"])
    adjacent["replay_plan"]["decisions"] = [1499, 1500, 1501, 1801]
    for row in base["minutes"]:
        if 120 * NS <= row["event_at_ns"] < 420 * NS and row["kind"] == "original":
            row = deepcopy(row)
            row["event_at_ns"] += 1380 * NS
            row["captured_at_ns"] += 1380 * NS
            adjacent["minutes"].append(row)
    cases.append(adjacent)
    totals = {"versions": 0, "decisions": 0}
    for case in cases:
        result = subprocess.run([str(runner)], input=canonical(case), capture_output=True, timeout=30)
        assert result.returncode == 0, result.stderr.decode()
        actual = json.loads(result.stdout)
        counts = check(case, actual)
        for key in totals:
            totals[key] += counts[key]
    # New valid future overflow cannot rewrite any earlier fixed-plan decision.
    prefix = deepcopy(base)
    prefix["minutes"] = [r for r in base["minutes"] if r["captured_at_ns"] < 1100 * NS]
    old = json.loads(subprocess.run([str(runner)], input=canonical(prefix), capture_output=True, check=True, timeout=30).stdout)
    full = json.loads(subprocess.run([str(runner)], input=canonical(base), capture_output=True, check=True, timeout=30).stdout)
    assert [d for d in old["report"]["decisions"] if d["at"] <= 1100] == [d for d in full["report"]["decisions"] if d["at"] <= 1100]
    # Equal-capture conflict is an integrity error, never input-order authority.
    conflict = deepcopy(base); poison = deepcopy(conflict["minutes"][0]); poison["volume"] += 1; conflict["minutes"].append(poison)
    result = subprocess.run([str(runner)], input=canonical(conflict), capture_output=True, timeout=30)
    assert result.returncode != 0
    oversized_work = deepcopy(base)
    oversized_work["snapshot_at_ns"] = list(range(1000))
    oversized_work["request"]["symbols"] = ["S" + chr(65 + n) for n in range(16)]
    oversized_work["request"]["calendar"]["sessions"] = [dict(date=f"1970-02-{n + 1:02d}", open=n * 86400, close=(n + 1) * 86400) for n in range(28)]
    bounded = subprocess.run([str(runner)], input=canonical(oversized_work), capture_output=True, timeout=5)
    assert bounded.returncode != 0 and b"five million" in bounded.stderr, "diagnostic snapshot work cap missing"
    reference = reference_timeline(base["request"], base["minutes"])
    first = next(v["version"] for v in reference["versions"] if v["state"] == "complete" and v["version"]["bar"]["symbol"] == "AAA")
    assert first["bar"]["open"] == "10.123456" and first["bar"]["close"] == "15.123456"
    assert first["bar"]["high"] == "16.123456" and first["bar"]["low"] == "9.123456"
    assert first["bar"]["volume"] == 138, "known integer reference total"
    assert first["available_at_ns"] == 420 * NS + NS // 2
    return dict(schema="independent-observed-replay-oracle/1", passed=True, synthetic_only=True,
                cases=len(cases), equal_capture_conflict_denied=True, future_revision_prefix_preserved=True,
                diagnostic_work_bound_enforced=True,
                provider_requests=0, orders=0, **totals)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runner", type=Path, default=ROOT / "target/debug/examples/observed_replay")
    parser.add_argument("--case", type=Path)
    parser.add_argument("--actual", type=Path)
    args = parser.parse_args()
    if args.case or args.actual:
        assert args.case and args.actual
        print(json.dumps(check(json.loads(args.case.read_text()), json.loads(args.actual.read_text())), sort_keys=True))
    else:
        print(json.dumps(qualify(args.runner), sort_keys=True))
