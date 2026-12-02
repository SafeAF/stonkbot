#!/usr/bin/env python3
"""Actual CLI/PostgreSQL prospective journey using only invented source frames.

The dedicated test database must already have frozen migration29 and role
grants. No keys, network providers, broker transport, or actual source values.
"""
from copy import deepcopy
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time
from urllib.parse import urlsplit, urlunsplit
import uuid

ROOT = Path(__file__).resolve().parents[1]
parts = urlsplit(os.environ["KERRCO_TEST_DATABASE_URL"])
assert parts.path == "/kerrco_quant_test", "dedicated disposable database required"
os.umask(0o077)
proof = ROOT / ".runtime/test/prospective-paper" / uuid.uuid4().hex
proof.mkdir(parents=True, mode=0o700)
state = proof / "state"
state.mkdir(mode=0o700)
base = [str(ROOT / "target/debug/kerrco"), "--state-dir", str(state)]
clean_env = {"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}
checks = 0
fixtures = []


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def identity(domain, value):
    return hashlib.sha256(domain.encode() + b"\0" + canonical(value)).hexdigest()


def role_url(role):
    return urlunsplit(parts._replace(netloc=role + "@localhost"))


def literal(value):
    return "'" + str(value).replace("'", "''") + "'"


def sql(statement, *, role="kerrco_admin", allowed=True, error=None):
    global checks
    result = subprocess.run(["psql", role_url(role), "-XAt", "-v", "ON_ERROR_STOP=1"],
                            input=statement, text=True, capture_output=True, env=clean_env, timeout=20)
    (proof / f"sql-{checks}.stdout").write_text(result.stdout)
    (proof / f"sql-{checks}.stderr").write_text(result.stderr)
    assert (result.returncode == 0) == allowed, ("unexpected synthetic SQL result", checks, str(proof))
    if error:
        assert error in result.stderr, ("different synthetic SQL denial", checks, str(proof))
    checks += 1
    return result.stdout.strip()


def command(label, *args, allowed=True):
    result = subprocess.run(base + list(map(str, args)), env=dict(clean_env, KERRCO_DATABASE_URL=role_url("kerrco_research")),
                            text=True, capture_output=True, timeout=30)
    (proof / (label + ".stdout")).write_text(result.stdout)
    (proof / (label + ".stderr")).write_text(result.stderr)
    assert (result.returncode == 0) == allowed, (label, "unexpected synthetic CLI result", str(proof))
    return json.loads(result.stdout) if allowed else result.stderr


def now():
    return int(sql("SELECT extract(epoch FROM clock_timestamp())::bigint"))


def wait_until(at):
    # The maximum wait in this journey is a few seconds; no provider is polled.
    while time.time() < at + 0.05:
        time.sleep(min(0.05, max(0.001, at + 0.05 - time.time())))


def publish(raw):
    digest = hashlib.sha256(raw).hexdigest()
    (state / "objects" / digest).write_bytes(raw)
    return digest


def license_(label, expiry):
    return dict(source="owned synthetic " + label, reference="no actual provider data",
                permitted_use="software testing only", storage_permitted=True, research_permitted=True,
                ai_use_permitted=False, redistribution_permitted=False, expires_at=expiry)


class Fixture:
    def __init__(self, label, *, missing=False, lead=8):
        self.label = label
        created = now()
        self.decision = created + lead
        self.expiry = self.decision + 10
        end = (created - 2) // 60 * 60
        start = end - 300
        self.calendar = dict(schema="session-calendar/1", name="owned prospective " + label,
                             timezone_reference="UTC synthetic", source_reference="owned fixture",
                             license=license_("calendar", created + 3600),
                             sessions=[dict(date=datetime.fromtimestamp(start, timezone.utc).strftime("%Y-%m-%d"), open=start, close=end + 1800)])
        self.strategy = dict(schema="strategy/1", name="owned synthetic close", frequency="five_minute", universe=["AAA"],
                             signal=dict(op="gt", left=dict(op="close", symbol="AAA", lag=0),
                                         right=dict(op="constant", value="1", unit="price")),
                             on_true_bps=5000, on_false_bps=0, max_holding_bars=None)
        stream = dict(schema="market-stream-plan/1", feed="iex", symbols=["AAA"],
                      source_reference="owned prospective " + label + uuid.uuid4().hex,
                      attested_at=created - 60, license=license_(label, created + 3600), not_before=created - 60,
                      expires_at=created + 1800, max_connections=1, max_wall_seconds=60, max_frames=20,
                      max_frame_bytes=16384, max_total_bytes=65536, max_observations=100,
                      maximum_idle_seconds=10, minimum_interval_seconds=1)
        self.stream_id = identity("market-stream-plan/1", stream)
        self.attempt = hashlib.sha256(uuid.uuid4().bytes).hexdigest()
        captured = (created - 1) * 10**9
        points = []
        normalized = []
        for minute in range(4 if missing else 5):
            event = start + minute * 60
            stamp = datetime.fromtimestamp(event, timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
            points.append(dict(T="b", S="AAA", t=stamp, o=10, h=10, l=10, c=10, v=100))
            normalized.append(dict(schema="minute-observation/1", symbol="AAA", event_at_ns=event * 10**9,
                                   captured_at_ns=captured, open_micros="10000000", high_micros="10000000",
                                   low_micros="10000000", close_micros="10000000", volume=100, kind="original"))
        raw = canonical(points)
        self.raw_hash = publish(raw)
        self.raw = raw
        for row in normalized:
            row["raw_hash"] = self.raw_hash
        normalized_hash = publish(canonical(normalized))
        build = hashlib.sha256((ROOT / "target/debug/kerrco").read_bytes()).hexdigest()
        sql("BEGIN;INSERT INTO quant.market_stream_plans(id,definition)VALUES(" + literal(self.stream_id) + "," + literal(canonical(stream).decode()) + "::jsonb);"
            "INSERT INTO quant.market_stream_attempts(id,plan_id,ordinal,build_hash)VALUES(" + literal(self.attempt) + "," + literal(self.stream_id) + ",1," + literal(build) + ");"
            "INSERT INTO quant.market_stream_frames(attempt_id,sequence,received_at_ns,raw_hash,bytes,normalized_hash,observations,disposition)VALUES(" + literal(self.attempt) + ",1," + str(captured) + "," + literal(self.raw_hash) + "," + str(len(raw)) + "," + literal(normalized_hash) + "," + str(len(normalized)) + ",'observations');COMMIT")
        fixtures.append(self)
        request = dict(schema="prospective-paper-request/1", stream_plan_id=self.stream_id, calendar=self.calendar,
                       strategy=self.strategy, decisions=[self.decision], expires_at=self.expiry,
                       maximum_look_delay_seconds=2, maximum_bar_age_seconds=300, maximum_processing_seconds=10,
                       initial_cash_micros="1000000000", sleeve_capital_micros="1000000000",
                       portfolio_policy=dict(max_sleeves=64, max_open_orders=256, max_mark_age_seconds=300,
                       max_gross_bps=10000, max_symbol_bps=10000, max_order_micros="1000000000000"),
                       model=dict(latency_seconds=0, order_lifetime_seconds=60, spread_bps=0, slippage_bps=0,
                                  price_bound_bps=1000, fee_micros="10000", max_participation_bps=10000))
        path = proof / (label + ".request.json")
        path.write_bytes(canonical(request))
        self.status = command(label + "-register", "prospective", "register", path)
        self.id = self.status["plan_id"]
        self.freeze = json.loads(sql("SELECT definition FROM quant.prospective_plans WHERE id=" + literal(self.id)))
        self.portfolio_id = self.freeze["portfolio_id"]
        assert self.freeze["paper"]["registered_at"] < self.decision

    def step(self, label):
        self.status = command(self.label + "-" + label, "prospective", "step", self.id)
        return self.status

    def report(self):
        value = json.loads((state / "objects" / self.status["report_hash"]).read_text())
        assert value["session_id"] == self.id
        assert not any(value[k] for k in ("native_fill_parity_established", "qualified", "broker_authority", "live_eligible"))
        return value["report"]

    def head(self):
        return sql("SELECT version||':'||snapshot_hash FROM quant.portfolio_heads WHERE portfolio_id=" + literal(self.portfolio_id))


try:
    assert sql("SELECT current_database()") == "kerrco_quant_test"
    assert sql("SELECT to_regclass('quant.prospective_ticks') IS NOT NULL") == "t"
    command("initialize-owned-store", "feed-stream", "status")
    main = Fixture("main")
    wait_until(main.freeze["paper"]["registered_at"] + 1)
    main.step("initial-process")
    assert main.status["ticks"] == 1 and main.status["portfolio_version"] == 2
    initial_head = main.head()
    # Separate processes share one permanent session gate and exact tick clock.
    wait_until(main.status["last_at_ns"] // 10**9 + 1)
    blocker = subprocess.Popen(["psql", role_url("kerrco_admin"), "-XqAt", "-v", "ON_ERROR_STOP=1"],
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                               text=True, env=clean_env)
    blocker.stdin.write("BEGIN;SELECT version FROM quant.portfolio_heads WHERE portfolio_id=" + literal(main.portfolio_id) + " FOR UPDATE;SELECT 'synthetic_head_locked';\n")
    blocker.stdin.flush()
    while blocker.stdout.readline().strip() != "synthetic_head_locked":
        assert blocker.poll() is None, "synthetic row-lock process exited"
    processes = [subprocess.Popen(base + ["prospective", "step", main.id],
                 env=dict(clean_env, KERRCO_DATABASE_URL=role_url("kerrco_research")), stdout=subprocess.PIPE,
                 stderr=subprocess.PIPE, text=True) for _ in range(2)]
    try:
        deadline = time.monotonic() + 5
        while not any(process.poll() is not None for process in processes):
            assert time.monotonic() < deadline, "concurrent prospective gate did not deny promptly"
            time.sleep(0.01)
    finally:
        blocker.stdin.write("COMMIT;\n\\q\n")
        blocker.stdin.flush()
        blocker.communicate(timeout=10)
        assert blocker.returncode == 0
    statuses = []
    for i, process in enumerate(processes):
        stdout, stderr = process.communicate(timeout=30)
        (proof / f"concurrent-{i}.stdout").write_text(stdout)
        (proof / f"concurrent-{i}.stderr").write_text(stderr)
        statuses.append(process.returncode)
    assert sum(code == 0 for code in statuses) == 1
    assert main.head() == initial_head
    wait_until(main.decision)
    main.step("on-time-look")
    report = main.report()
    assert report["decisions"][0]["status"] == "applied"
    assert len(report["portfolio"]["orders"]) == 1 and not report["modeled_fills"]
    assert int(report["ticks"][-1]["reserved_cash_micros"]) == 550_500_000
    assert report["portfolio"]["aggregate"]["cash"] == "1000000000"
    ready_head = main.head()
    wait_until(main.status["last_at_ns"] // 10**9 + 1)
    # A new CLI process reconstructs the exact durable financial suffix.
    main.step("process-restart")
    assert main.head() == ready_head
    before = main.status
    (state / "objects" / main.raw_hash).write_bytes(b"owned synthetic corruption")
    command("corrupt-source-denied", "prospective", "step", main.id, allowed=False)
    (state / "objects" / main.raw_hash).write_bytes(main.raw)
    assert command("after-corruption-status", "prospective", "status", main.id) == before
    assert main.head() == ready_head

    # Rejected raw SQL cannot mutate a committed ledger head or append a tick.
    last = json.loads(sql("SELECT tick FROM quant.prospective_ticks WHERE plan_id=" + literal(main.id) + " ORDER BY ordinal DESC LIMIT 1"))
    last_id = main.status["last_tick_id"]
    bad = deepcopy(last)
    bad.update(ordinal=last["ordinal"] + 1, previous_tick_id=last_id, at_ns=0)
    insert = lambda value: "INSERT INTO quant.prospective_ticks(id,plan_id,ordinal,tick)VALUES(" + literal(identity("prospective-paper-tick/1", value)) + "," + literal(main.id) + "," + str(value["ordinal"]) + "," + literal(canonical(value).decode()) + "::jsonb)"
    sql(insert(bad), role="kerrco_research", allowed=False)
    missing_clock = deepcopy(bad)
    missing_clock.pop("at_ns")
    sql(insert(missing_clock), role="kerrco_research", allowed=False)
    sql("BEGIN;UPDATE quant.portfolio_heads SET version=version+1 WHERE portfolio_id=" + literal(main.portfolio_id) + ";" + insert(bad) + ";COMMIT", role="kerrco_research", allowed=False)
    assert main.head() == ready_head
    wait_until(main.status["last_at_ns"] // 10**9 + 1)
    wrong_head = deepcopy(bad)
    wrong_head.update(at_ns=int(sql("SELECT (extract(epoch FROM clock_timestamp())*1000000000)::bigint")), portfolio_version=last["portfolio_version"] + 1)
    sql(insert(wrong_head), role="kerrco_research", allowed=False)
    string_clock = deepcopy(last)
    string_clock.update(ordinal=last["ordinal"] + 1, previous_tick_id=last_id,
                        at_ns=str(sql("SELECT (extract(epoch FROM clock_timestamp())*1000000000)::bigint")))
    sql(insert(string_clock), role="kerrco_research", allowed=False, error="prospective_exact_tick_shape")
    assert main.head() == ready_head

    # A separate empty synthetic portfolio avoids unrelated nonempty-head and
    # unique-link guards while challenging the SQL JSON-null schedule boundary.
    probe_definition = deepcopy(main.freeze["portfolio_definition"])
    probe_definition["name"] = "owned-null-schedule-" + uuid.uuid4().hex
    probe_path = proof / "null-schedule-portfolio.json"
    probe_path.write_bytes(canonical(probe_definition))
    probe = command("null-schedule-empty-portfolio", "portfolio", "create", probe_path)
    invalid_plan = deepcopy(main.freeze)
    invalid_plan.update(portfolio_id=probe["id"], portfolio_definition=probe_definition)
    fresh = now()
    invalid_plan["paper"].update(registered_at=fresh, decisions=[None], expires_at=fresh + 60)
    assert sql("SELECT quant.valid_prospective_shape(" + literal(canonical(invalid_plan).decode()) + "::jsonb)", role="kerrco_research") == "f"
    sql("INSERT INTO quant.prospective_plans(id,stream_plan_id,portfolio_id,definition)VALUES(" +
        literal(identity("prospective-paper-session/1", invalid_plan)) + "," + literal(main.stream_id) + "," + literal(probe["id"]) + "," + literal(canonical(invalid_plan).decode()) + "::jsonb)",
        role="kerrco_research", allowed=False, error="prospective_exact_clock_shape")
    for table, key in (("prospective_plans", "id"), ("prospective_ticks", "plan_id")):
        sql("UPDATE quant." + table + " SET " + key + "=" + key + " WHERE " + key + "=" + literal(main.id), allowed=False)
        sql("DELETE FROM quant." + table + " WHERE " + key + "=" + literal(main.id), allowed=False)
    for table in ("prospective_plans", "prospective_ticks", "prospective_endings"):
        for role in ("kerrco_broker", "kerrco_model", "kerrco_source", "kerrco_ingest", "kerrco_web"):
            sql("SELECT * FROM quant." + table, role=role, allowed=False)
            sql("INSERT INTO quant." + table + " SELECT * FROM quant." + table + " WHERE false", role=role, allowed=False)
    assert sql("SELECT count(*) FROM quant.portfolio_heads WHERE portfolio_id=" + literal(main.portfolio_id), role="kerrco_broker") == "0"
    head = ready_head.split(":")
    sql("INSERT INTO quant.execution_definitions(id,account_id,portfolio_id,definition,initial_portfolio_version,initial_portfolio_hash)VALUES(" + literal(hashlib.sha256(uuid.uuid4().bytes).hexdigest()) + "," + literal("synthetic-no-broker-" + uuid.uuid4().hex) + "," + literal(main.portfolio_id) + ",'{}'," + head[0] + "," + literal(head[1]) + ")", allowed=False, error="Prospective model portfolios have no broker authority")

    wait_until(main.expiry)
    main.step("expiry-cancel")
    final = main.report()
    assert main.status["stopped"] and final["expired"]
    assert int(final["ticks"][-1]["reserved_cash_micros"]) == 0
    assert final["portfolio"]["aggregate"]["cash"] == "1000000000"
    assert all(order["state"] == "canceled" for order in final["portfolio"]["orders"].values())
    assert not final["modeled_fills"]
    command("expired-step-denied", "prospective", "step", main.id, allowed=False)

    missing = Fixture("missing", missing=True, lead=4)
    wait_until(missing.decision)
    missing.step("blocked-look")
    assert missing.report()["decisions"][0]["status"] == "blocked"
    assert not missing.report()["portfolio"]["orders"]
    command("missing-permanent-stop", "prospective", "stop", missing.id)
    command("permanent-stop-step-denied", "prospective", "step", missing.id, allowed=False)
    late = Fixture("late", lead=4)
    wait_until(late.decision + 3)
    late.step("missed-look")
    assert late.report()["decisions"][0]["status"] == "missed"
    assert not late.report()["portfolio"]["orders"]
    command("late-permanent-stop", "prospective", "stop", late.id)

    # Deliberately off-protocol negative fixture: raw SQL can record a genuine
    # on-time source/clock receipt against an unchanged empty head. It must not
    # let a later native Step manufacture that look's missing financial suffix.
    forged = Fixture("forged-on-time-empty-head", lead=4)
    wait_until(forged.decision)
    empty_head = forged.head()
    version, snapshot_hash = empty_head.split(":")
    frames = json.loads(sql("SELECT coalesce(jsonb_agg(to_jsonb(f) ORDER BY f.ordinal,f.sequence),'[]'::jsonb) FROM (SELECT a.id attempt_id,a.ordinal,f.sequence,f.received_at_ns,f.raw_hash,f.bytes,f.normalized_hash,f.observations,f.disposition FROM quant.market_stream_frames f JOIN quant.market_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=" + literal(forged.stream_id) + " ORDER BY a.ordinal,f.sequence LIMIT 10000) f"))
    fake_tick = dict(schema="prospective-paper-tick/1", plan_id=forged.id, ordinal=1,
                     at_ns=int(sql("SELECT (extract(epoch FROM clock_timestamp())*1000000000)::bigint")),
                     observation_prefix_len=5, frames=frames,
                     report_hash=hashlib.sha256(b"deliberately invalid off-protocol negative fixture; no qualifying report").hexdigest(),
                     portfolio_version=int(version), portfolio_snapshot_hash=snapshot_hash, previous_tick_id=None)
    (proof / "deliberately-forged-negative-tick.json").write_bytes(canonical(fake_tick))
    sql("INSERT INTO quant.prospective_ticks(id,plan_id,ordinal,tick)VALUES(" + literal(identity("prospective-paper-tick/1", fake_tick)) + "," + literal(forged.id) + ",1," + literal(canonical(fake_tick).decode()) + "::jsonb)", role="kerrco_research")
    wait_until(forged.decision + 3)
    denial = command("forged-on-time-native-completion-denied", "prospective", "step", forged.id, allowed=False)
    assert "historical tick differs from exact financial replay" in denial
    assert forged.head() == empty_head
    assert sql("SELECT count(*) FROM quant.prospective_ticks WHERE plan_id=" + literal(forged.id)) == "1"
    command("forged-negative-permanent-stop", "prospective", "stop", forged.id)
finally:
    for fixture in fixtures:
        if hasattr(fixture, "id") and sql("SELECT EXISTS(SELECT 1 FROM quant.prospective_endings WHERE plan_id=" + literal(fixture.id) + ")") == "f":
            # A failed attempt remains durable, but this test owns no continuing
            # worker. Permanent Stop freezes its last model state explicitly.
            command(fixture.label + "-finally-permanent-stop", "prospective", "stop", fixture.id)
        sql("INSERT INTO quant.market_stream_endings(attempt_id,receipt)VALUES(" + literal(fixture.attempt) + ",'{\"synthetic_only\":true,\"outcome\":\"operator_closed_unresolved\",\"allowance_refunded\":false}') ON CONFLICT DO NOTHING")

receipt = dict(schema="synthetic-prospective-paper-workflow/1", passed=True, synthetic_only=True,
               predecision_registration=True, durable_process_restart=True, concurrent_step_fenced=True,
               modeled_reservations_in_existing_ledger=True, missing_and_late_no_orders=True,
               expired_pending_reservations_released=True, permanent_stop_freezes=True,
               corrupt_source_denied=True, wrong_clock_and_head_rollback=True,
               null_schedule_and_string_clock_denied=True,
               forged_on_time_tick_cannot_backfill_ledger=True,
               broker_lane_isolation=True, immutable_sql_and_role_checks=True, actual_sql_checks=checks,
               provider_calls=0, broker_orders=0, modeled_fills=0, raw_actual_values_printed=False,
               proof_directory=str(proof))
(proof / "JOURNEY-PROOF.json").write_text(json.dumps(receipt, sort_keys=True, indent=2) + "\n")
print(json.dumps(receipt, sort_keys=True))
