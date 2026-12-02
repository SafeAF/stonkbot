#!/usr/bin/env python3
"""Actual synthetic retained-frame -> frozen signal replay CLI/SQL journey.

Requires the dedicated migrated test database. All prices are invented here;
there are no keys, external HTTP/WebSocket calls, orders, or budget resets.
"""
from copy import deepcopy
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import time
from urllib.parse import urlsplit, urlunsplit
import uuid

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("observed_oracle", ROOT / "tests/reference/check_observed_replay.py")
oracle = importlib.util.module_from_spec(spec)
spec.loader.exec_module(oracle)
canonical, identity, NS = oracle.canonical, oracle.identity, oracle.NS
parts = urlsplit(os.environ["KERRCO_TEST_DATABASE_URL"])
assert parts.path == "/kerrco_quant_test", "dedicated disposable database required"
os.umask(0o077)
proof = ROOT / ".runtime/test/observed-replay" / uuid.uuid4().hex
proof.mkdir(parents=True, mode=0o700)
state = proof / "state"
state.mkdir(mode=0o700)
base = [str(ROOT / "target/debug/kerrco"), "--state-dir", str(state)]
clean_env = {"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}
checks = 0
owned_fixtures = []


def role_url(role):
    return urlunsplit(parts._replace(netloc=role + "@localhost"))


def sql(statement, *, role="kerrco_admin", allowed=True):
    global checks
    result = subprocess.run(["psql", role_url(role), "-XAt", "-v", "ON_ERROR_STOP=1"],
                            input=statement, text=True, capture_output=True, env=clean_env, timeout=15)
    assert (result.returncode == 0) == allowed, (role, "unexpected synthetic SQL status", str(proof))
    checks += 1
    return result.stdout.strip()


def literal(value):
    return "'" + str(value).replace("'", "''") + "'"


def run(label, *args, allowed=True):
    env = dict(clean_env, KERRCO_DATABASE_URL=role_url("kerrco_research"))
    result = subprocess.run(base + list(map(str, args)), env=env, capture_output=True, text=True, timeout=20)
    (proof / (label + ".stdout")).write_text(result.stdout)
    (proof / (label + ".stderr")).write_text(result.stderr)
    assert (result.returncode == 0) == allowed, (label, "unexpected synthetic CLI status", str(proof))
    return json.loads(result.stdout) if allowed else result.stderr


def publish(raw):
    digest = hashlib.sha256(raw).hexdigest()
    path = state / "objects" / digest
    path.write_bytes(raw)
    return digest


def license_(label, expiry=None):
    return dict(source="owned synthetic " + label, reference="no actual market data or provider transport",
                permitted_use="software testing only", storage_permitted=True, research_permitted=True,
                ai_use_permitted=False, redistribution_permitted=False, expires_at=expiry)


def frame(rows, captured):
    """Render exact numeric JSON and independently construct typed observations."""
    points = []
    for row in rows:
        timestamp = datetime.fromtimestamp(row["event_at_ns"] // NS, timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        fields = ["\"T\":" + json.dumps("b" if row["kind"] == "original" else "u"),
                  "\"S\":" + json.dumps(row["symbol"]), "\"t\":" + json.dumps(timestamp)]
        fields.extend(json.dumps(short) + ":" + oracle.money(int(row[long + "_micros"]))
                      for short, long in (("o", "open"), ("h", "high"), ("l", "low"), ("c", "close")))
        fields.append("\"v\":" + str(row["volume"]))
        points.append("{" + ",".join(fields) + "}")
    raw = ("[" + ",".join(points) + "]").encode()
    raw_hash = publish(raw)
    normalized = [dict(row, raw_hash=raw_hash, captured_at_ns=captured) for row in rows]
    normalized_hash = publish(canonical(normalized))
    return dict(raw_hash=raw_hash, normalized_hash=normalized_hash, bytes=len(raw),
                captured=captured, rows=normalized)


class Fixture:
    def __init__(self, label, expiry=None):
        now = int(time.time())
        self.label = label
        self.capture_second = now
        # Explicit non-epoch-five-minute anchor, safely before the receipt.
        end = (now - 2) // 60 * 60
        if end % 300 == 0:
            end -= 60
        start = end - 600
        expiry = expiry or now + 3600
        self.plan = dict(schema="market-stream-plan/1", feed="iex", symbols=["AAA"],
                         source_reference="owned synthetic CLI qualification " + label + uuid.uuid4().hex,
                         attested_at=now - 60, license=license_(label, expiry), not_before=now - 60,
                         expires_at=expiry, max_connections=1, max_wall_seconds=60, max_frames=20,
                         max_frame_bytes=16384, max_total_bytes=65536, max_observations=100,
                         maximum_idle_seconds=10, minimum_interval_seconds=1)
        self.plan_id = identity("market-stream-plan/1", self.plan)
        self.attempt = hashlib.sha256((label + uuid.uuid4().hex).encode()).hexdigest()
        self.calendar = dict(schema="session-calendar/1", name="owned synthetic " + label,
                             timezone_reference="explicit UTC fixture; no exchange calendar claim",
                             source_reference="owned synthetic", license=license_("calendar"),
                             sessions=[dict(date=datetime.fromtimestamp(start, timezone.utc).strftime("%Y-%m-%d"),
                                            open=start, close=end + 1800)])
        self.strategy = dict(schema="strategy/1", name="owned synthetic two-bucket SMA",
                             frequency="five_minute", universe=["AAA"],
                             signal=dict(op="gt", left=dict(op="close", symbol="AAA", lag=0),
                                         right=dict(op="sma", symbol="AAA", window=2)),
                             on_true_bps=7000, on_false_bps=0, max_holding_bars=2)
        rows = []
        for minute in range(10):
            price = (10 if minute < 5 else 20) * 1_000_000 + (minute % 5) * 10000
            rows.append(dict(schema="minute-observation/1", symbol="AAA", event_at_ns=(start + minute * 60) * NS,
                             open_micros=str(price), high_micros=str(price + 1_000_000), low_micros=str(price - 1_000_000),
                             close_micros=str(price + 250000), volume=10 + minute, kind="original"))
        self.original = frame(rows, (now - 1) * NS)
        revision = deepcopy(rows[-1]); revision.update(kind="revision", close_micros="5000000", low_micros="4000000", volume=30)
        self.revision = frame([revision], now * NS)
        self.minutes = self.original["rows"] + self.revision["rows"]
        self.control = canonical([dict(T="success", msg="owned synthetic ignored control frame")])
        control_hash = publish(self.control)
        build = hashlib.sha256((ROOT / "target/debug/kerrco").read_bytes()).hexdigest()
        statements = ["BEGIN", "INSERT INTO quant.market_stream_plans(id,definition)VALUES(" + literal(self.plan_id) + "," + literal(canonical(self.plan).decode()) + "::jsonb)",
                      "INSERT INTO quant.market_stream_attempts(id,plan_id,ordinal,build_hash)VALUES(" + literal(self.attempt) + "," + literal(self.plan_id) + ",1," + literal(build) + ")",
                      "INSERT INTO quant.market_stream_frames(attempt_id,sequence,received_at_ns,raw_hash,bytes,observations,disposition)VALUES(" + literal(self.attempt) + ",1," + str((now - 1) * NS) + "," + literal(control_hash) + "," + str(len(self.control)) + ",0,'control')"]
        for sequence, value in enumerate((self.original, self.revision), 2):
            statements.append(self.insert_frame(sequence, value))
        statements.append("COMMIT")
        sql(";".join(statements))
        self.last_sequence = 3
        owned_fixtures.append(self)

    def insert_frame(self, sequence, value):
        return "INSERT INTO quant.market_stream_frames(attempt_id,sequence,received_at_ns,raw_hash,bytes,normalized_hash,observations,disposition)VALUES(" + literal(self.attempt) + "," + str(sequence) + "," + str(value["captured"]) + "," + literal(value["raw_hash"]) + "," + str(value["bytes"]) + "," + literal(value["normalized_hash"]) + "," + str(len(value["rows"])) + ",'observations')"

    def register(self):
        while int(time.time()) <= self.capture_second:
            time.sleep(0.05)
        request = dict(schema="observed-replay-request/1", stream_plan_id=self.plan_id,
                       calendar=self.calendar, strategy=self.strategy,
                       decisions=[self.capture_second - 1, self.capture_second, self.capture_second + 1],
                       maximum_bar_age_seconds=300)
        path = proof / (self.label + ".request.json")
        path.write_bytes(canonical(request))
        registered = run(self.label + "-register", "observed", "register", path)
        assert registered["result_hash"] is None
        self.frozen_id = registered["plan_id"]
        self.freeze = json.loads(sql("SELECT definition FROM quant.observed_replay_plans WHERE id=" + literal(self.frozen_id)))
        assert len(self.freeze["frames"]) == 3, "ignored frame was omitted from frozen prefix"
        assert self.freeze["frames"][0]["disposition"] == "control"
        return self.frozen_id

    def verify_result(self, status):
        result = json.loads((state / "objects" / status["result_hash"]).read_text())
        timeline = json.loads((state / "objects" / status["timeline_hash"]).read_text())
        assert hashlib.sha256(canonical(result)).hexdigest() == status["result_hash"]
        assert hashlib.sha256(canonical(timeline)).hexdigest() == status["timeline_hash"]
        assert result["frozen_plan_id"] == self.frozen_id
        assert result["timeline_hash"] == status["timeline_hash"]
        case = dict(request=dict(schema="observed-five-minute-request/1", symbols=self.plan["symbols"], calendar=self.calendar),
                    minutes=self.minutes, strategy=self.strategy, replay_plan=self.freeze["replay"])
        oracle.check(case, dict(timeline=timeline, report=result["report"], snapshots=[]))
        (proof / (self.label + ".oracle-case.json")).write_bytes(canonical(case))
        (proof / (self.label + ".oracle-actual.json")).write_bytes(canonical(dict(timeline=timeline, report=result["report"], snapshots=[])))
        assert [d["status"] for d in result["report"]["decisions"]] == ["blocked", "ready", "ready"]
        assert [d["truth"] for d in result["report"]["decisions"]] == ["missing", "true", "false"]
        for flag in ("prospective_evidence", "corporate_actions_applied", "continuous_transport_established", "qualified", "live_eligible"):
            assert result[flag] is False
        assert result["retrospective"] is True and result["known_coverage_gaps"] is True
        return result


try:
    assert sql("SELECT current_database()") == "kerrco_quant_test"
    assert sql("SELECT to_regclass('quant.observed_replay_results') IS NOT NULL") == "t"
    run("initialize-owned-store", "feed-stream", "status")
    main = Fixture("main")
    plan_id = main.register()
    # Registration validates the reducer's full calendar structure, before any
    # frozen plan is persisted or retained source objects are opened.
    registered_count = sql("SELECT count(*) FROM quant.observed_replay_plans")
    for label in ("non-minute-open", "nanosecond-session-overflow"):
        invalid = deepcopy(main.freeze["request"])
        session = invalid["calendar"]["sessions"][0]
        if label == "non-minute-open":
            session["open"] += 1
        else:
            session["open"] = 10_000_000_020
            session["close"] = session["open"] + 1800
        invalid_path = proof / (label + ".request.json")
        invalid_path.write_bytes(canonical(invalid))
        run(label + "-registration-denied", "observed", "register", invalid_path, allowed=False)
        assert sql("SELECT count(*) FROM quant.observed_replay_plans") == registered_count
    first = run("first-run", "observed", "run", plan_id)
    assert (first["decisions"], first["ready"], first["blocked"]) == (3, 2, 1)
    main.verify_result(first)
    assert run("exact-repeat", "observed", "run", plan_id) == first
    assert run("show-existing", "observed", "show", plan_id) == first

    # A later source revision is valid and retained, but outside this frozen prefix.
    later = deepcopy(main.revision["rows"][0])
    later.update(close_micros="25000000", high_micros="26000000")
    later.pop("captured_at_ns"); later.pop("raw_hash")
    new_frame = frame([later], time.time_ns() - 1_000_000)
    sql(main.insert_frame(4, new_frame))
    assert run("after-later-frame", "observed", "run", plan_id) == first
    assert sql("SELECT jsonb_array_length(definition->'frames') FROM quant.observed_replay_plans WHERE id=" + literal(plan_id)) == "3"

    # Cached success never bypasses verification of the original retained bytes.
    path = state / "objects" / main.original["raw_hash"]
    original_bytes = path.read_bytes()
    path.write_bytes(b"owned synthetic corruption")
    run("cached-result-corrupt-source-denied", "observed", "run", plan_id, allowed=False)
    path.write_bytes(original_bytes)
    assert run("restored-original-exact-result", "observed", "run", plan_id) == first

    for table, key in (("observed_replay_plans", "id"), ("observed_replay_results", "plan_id")):
        for statement in ("UPDATE quant." + table + " SET " + key + "=" + key + " WHERE " + key + "=" + literal(plan_id),
                          "DELETE FROM quant." + table + " WHERE " + key + "=" + literal(plan_id)):
            sql(statement, allowed=False)
        for role in ("kerrco_broker", "kerrco_model", "kerrco_source", "kerrco_ingest", "kerrco_web"):
            sql("SELECT * FROM quant." + table, role=role, allowed=False)
            sql("INSERT INTO quant." + table + " SELECT * FROM quant." + table + " WHERE false", role=role, allowed=False)
            sql("SET ROLE kerrco_research", role=role, allowed=False)
    assert sql("SELECT count(*) FROM quant.observed_replay_results WHERE plan_id=" + literal(plan_id)) == "1"
    # A DB-only negative identity fixture tests authenticated actor stamping. It is
    # deliberately never run or presented as an application-valid frozen plan.
    actor_probe = hashlib.sha256(("actor-probe" + uuid.uuid4().hex).encode()).hexdigest()
    sql("INSERT INTO quant.observed_replay_plans(id,stream_plan_id,definition,principal)VALUES(" +
        literal(actor_probe) + "," + literal(main.plan_id) + "," + literal(canonical(main.freeze).decode()) +
        "::jsonb,'kerrco_admin')", role="kerrco_research")
    assert sql("SELECT principal FROM quant.observed_replay_plans WHERE id=" + literal(actor_probe)) == "kerrco_research"

    # Rights are current even on an already-computed result, without relabeling or
    # renewing the original source declaration. The rights window and final wait are bounded to 45 seconds.
    expiry = int(time.time()) + 45
    expiring = Fixture("expiring", expiry=expiry)
    expiring_id = expiring.register()
    expiring_result = run("expiring-first-run", "observed", "run", expiring_id)
    expiring.verify_result(expiring_result)
    while int(time.time()) < expiry:
        time.sleep(0.1)
    run("expired-cached-result-denied", "observed", "run", expiring_id, allowed=False)
    assert sql("SELECT count(*) FROM quant.observed_replay_results WHERE plan_id=" + literal(expiring_id)) == "1"

finally:
    # Retain a terminal record even when an assertion fails. These are only
    # attempts committed by this process; no allowances are refunded or reset.
    for fixture in owned_fixtures:
        sql("INSERT INTO quant.market_stream_endings(attempt_id,receipt)VALUES(" + literal(fixture.attempt) + ",'{\"synthetic_only\":true,\"outcome\":\"operator_closed_unresolved\",\"allowance_refunded\":false}') ON CONFLICT DO NOTHING")
receipt = dict(schema="synthetic-observed-replay-workflow/1", passed=True, synthetic_only=True,
               exact_integer_decimal_oracle=True, strict_capture_equality=True, revision_signal_flip=True,
               frozen_prefix_preserved_after_append=True, exact_repeat_result=True, ignored_frame_retained=True,
               cached_corrupt_source_denied=True, expired_rights_cached_result_denied=True,
               invalid_calendar_registration_denied_before_persistence=True,
               immutable_sql_checks=True, owned_attempts_closed_in_finally=True, actual_sql_checks=checks,
               provider_requests=0, orders=0, fills=0, holdings_simulated=False,
               raw_values_printed=False, proof_directory=str(proof))
(proof / "JOURNEY-PROOF.json").write_text(json.dumps(receipt, sort_keys=True, indent=2) + "\n")
print(json.dumps(receipt, sort_keys=True))
