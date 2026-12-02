#!/usr/bin/env python3
"""Fresh synthetic CLI evidence journey; no source/model/broker transport calls.

Requires the built binary and migrated dedicated disposable database. Every run
retains its own inputs/receipts and spends distinct preregistered world seeds.
An interrupted execution is never retried under its old seed authority.
"""
import copy
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time
import uuid
from urllib.parse import urlsplit, urlunsplit


ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "tests/fixtures/evidence"
parts = urlsplit(os.environ["KERRCO_TEST_DATABASE_URL"])
assert parts.path == "/kerrco_quant_test", "dedicated disposable test DB required"
os.umask(0o077)
proof = ROOT / ".runtime/test/evidence-workflows" / uuid.uuid4().hex
proof.mkdir(mode=0o700, parents=True, exist_ok=False)
state = proof / "state"
state.mkdir(mode=0o700)
env = {
    "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8",
    "KERRCO_DATABASE_URL": urlunsplit(parts._replace(netloc="kerrco_research@localhost")),
}
base = [str(ROOT / "target/debug/kerrco"), "--state-dir", str(state)]


def admin(statement):
    result = subprocess.run(
        ["psql", urlunsplit(parts._replace(netloc="kerrco_admin@localhost")),
         "-XAt", "-v", "ON_ERROR_STOP=1", "-c", statement],
        env={"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"},
        capture_output=True, text=True, timeout=30,
    )
    assert result.returncode == 0, "test-only database metadata query failed"
    return result.stdout.strip()


def write(name, value):
    path = proof / (name + ".json")
    path.write_text(json.dumps(value, sort_keys=True, indent=2) + "\n")
    return path


def run(label, *args, success=True):
    result = subprocess.run(base + [str(arg) for arg in args], env=env,
                            capture_output=True, text=True, timeout=180)
    (proof / (label + ".stdout")).write_text(result.stdout)
    (proof / (label + ".stderr")).write_text(result.stderr)
    assert (result.returncode == 0) == success, (label, "unexpected CLI result; private receipt retained", str(proof))
    if not success:
        return None
    value = json.loads(result.stdout)
    write(label, value)
    return value


def object_from(receipt, key):
    identifier = receipt[key]
    assert len(identifier) == 64 and set(identifier) <= set("0123456789abcdef")
    return json.loads((state / "objects" / identifier).read_text())


def calibration_history(plan_id):
    assert len(plan_id) == 64 and set(plan_id) <= set("0123456789abcdef")
    return json.loads(admin("""
      SELECT json_build_object(
        'worlds',(SELECT count(*)FROM quant.evidence_world_reservations WHERE plan_id='%s'),
        'executions',(SELECT count(*)FROM quant.evidence_calibration_executions WHERE plan_id='%s'),
        'reports',(SELECT count(*)FROM quant.evidence_calibration_reports WHERE plan_id='%s'),
        'world_history',(SELECT md5(coalesce(string_agg(to_jsonb(x)::text,'' ORDER BY world_id),''))
          FROM quant.evidence_world_reservations x WHERE plan_id='%s'),
        'execution_history',(SELECT md5(coalesce(string_agg(to_jsonb(x)::text,'' ORDER BY plan_id),''))
          FROM quant.evidence_calibration_executions x WHERE plan_id='%s')
      )
    """ % ((plan_id,) * 5)))


assert admin("SELECT current_database()") == "kerrco_quant_test"
plan_input = json.loads((FIXTURES / "calibration-plan.json").read_text())
# Fresh, nonoverlapping, preregistered u64 seed sets for every independent run.
# The script never searches for a successful outcome or retries a failed debit.
seed_start = int.from_bytes(os.urandom(6), "big") * 1000
trials = 50
plan_input["calibration_seeds"] = list(range(seed_start, seed_start + trials))
plan_input["final_seeds"] = list(range(seed_start + trials, seed_start + 2 * trials))
plan_path = write("frozen-calibration-plan", plan_input)
registered = run("calibration-register", "evidence", "calibration-register", plan_path)
plan_id = registered["plan_id"]
frozen = calibration_history(plan_id)
assert frozen["worlds"] == 4 * trials and frozen["executions"] == frozen["reports"] == 0
assert run("calibration-register-reuse", "evidence", "calibration-register", plan_path) == registered
assert calibration_history(plan_id) == frozen
calibration = run("calibration-run", "evidence", "calibration-run", plan_id)
assert calibration["reused"] is False
for flag in ("independently_reviewed", "qualified_for_bounded_research_claim", "live_eligible"):
    assert calibration["report"][flag] is False
after = calibration_history(plan_id)
assert after["worlds"] == 4 * trials and after["executions"] == after["reports"] == 1
assert after["world_history"] == frozen["world_history"]
shown = run("calibration-show", "evidence", "calibration-show", calibration["artifact_id"])
assert shown["content_checksum_verified"] is True and shown["report"] == calibration["report"]
reused = run("calibration-run-reuse", "evidence", "calibration-run", plan_id)
assert reused["reused"] is True and reused["artifact_id"] == calibration["artifact_id"]
assert reused["qualified"] is False and reused["live_eligible"] is False
assert calibration_history(plan_id) == after
relabelled = copy.deepcopy(plan_input)
relabelled["program"]["cost_bps_per_unit_turnover"] += 1.0
run("known-worlds-new-program-denied", "evidence", "calibration-register",
    write("known-worlds-new-program", relabelled), success=False)
assert calibration_history(plan_id) == after
oracle = subprocess.run(
    ["/usr/bin/python3", str(ROOT / "tests/reference/check_calibration.py"),
     str(proof / "calibration-run.json")], capture_output=True, text=True, timeout=60,
    env={"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"},
)
(proof / "binomial-oracle.stdout").write_text(oracle.stdout)
(proof / "binomial-oracle.stderr").write_text(oracle.stderr)
assert oracle.returncode == 0
oracle_result = json.loads(oracle.stdout)
assert oracle_result["bounds_checked"] == 8 and oracle_result["result"] == "PASS"

temporal = run("temporal-import", "evidence", "temporal-import",
               FIXTURES / "temporal-dataset.json", "--source", FIXTURES / "release-source.json")
equal = run("asof-equal", "evidence", "temporal-as-of", temporal["artifact_id"],
            "--decision-at", 1700000100, "--maximum-age", 1000, "--for-ai")
later = run("asof-after", "evidence", "temporal-as-of", temporal["artifact_id"],
            "--decision-at", 1700000101, "--maximum-age", 1000, "--for-ai")
assert object_from(equal, "snapshot_hash")["values"][0]["numeric_value"] == 1.0
assert object_from(later, "snapshot_hash")["values"][0]["numeric_value"] == 2.0
assert "quarantined_text" not in object_from(later, "snapshot_hash")["values"][0]
assert later["quarantined_text_excluded"] is True and later["live_eligible"] is False

numeric = json.loads((FIXTURES / "temporal-dataset.json").read_text())
record = numeric["records"][0]
numeric["records"] = []
for label, value in (("LARGE", 1e18), ("TINY", 1e-20)):
    item = copy.deepcopy(record)
    item.update(record_id="numeric-" + label, series="SYNTHETIC_" + label, numeric_value=value)
    numeric["records"].append(item)
numeric_import = run("numeric-import", "evidence", "temporal-import", write("numeric-input", numeric),
                     "--source", FIXTURES / "release-source.json")
numeric_asof = run("numeric-asof", "evidence", "temporal-as-of", numeric_import["artifact_id"],
                   "--decision-at", 1700000101, "--maximum-age", 1000, "--for-ai")
numbers = {item["series"]: item["numeric_value"] for item in object_from(numeric_asof, "snapshot_hash")["values"]}
assert numbers == {"SYNTHETIC_LARGE": 1e18, "SYNTHETIC_TINY": 1e-20}

bls = run("bls-offline-import", "evidence", "source-import", FIXTURES / "bls-request.json",
          "--raw", FIXTURES / "bls-response.json", "--captured-at", 1700000200)
pre = run("bls-equal", "evidence", "temporal-as-of", bls["artifact_id"],
          "--decision-at", 1700000200, "--maximum-age", 1000)
post = run("bls-after", "evidence", "temporal-as-of", bls["artifact_id"],
           "--decision-at", 1700000201, "--maximum-age", 1000)
assert pre["records"] == 0 and post["records"] == 1 and bls["actual_transport"] is False

now = int(time.time())
monitor = {
    "schema": "prospective-monitor-plan/1", "hypothesis_id": hashlib.sha256(str(proof).encode()).hexdigest(),
    "strategy_id": "e" * 64, "source_contract_id": "f" * 64, "frozen_at": now,
    "looks": [now + 3, now + 30], "grace_seconds": 10, "minimum_observations": 2,
    "baseline_mean": 0.0, "baseline_scale": 1.0, "maximum_absolute_drift": 2.0,
    "maximum_missing_looks": 0, "missing_policy": "record_and_degrade_when_budget_exceeded",
    "stop_policy": "record_all_stops_restarts_contamination_and_permanent_degradation",
}
m = run("monitor-register", "evidence", "monitor-register", write("monitor-input", monitor))
monitor_id = m["plan_id"]
for version, kind in enumerate(("stop", "restart", "contamination")):
    event = {"event": kind, "at": int(time.time()), "reason": "synthetic CLI permission journey " + kind}
    result = run("monitor-" + kind, "evidence", "monitor-event", monitor_id,
                 "--expected-version", version, write("monitor-event-" + kind, event))
    assert result["version"] == version + 1 and result["snapshot"]["degraded"] is True
while int(time.time()) < monitor["looks"][0]:
    time.sleep(0.025)
event = {"event": "look", "at": int(time.time()), "look_at": monitor["looks"][0],
         "values": [0.0, 1.0], "source_hashes": [hashlib.sha256((FIXTURES / "release-source.json").read_bytes()).hexdigest()]}
event_path = write("monitor-event-look", event)
look = run("monitor-look", "evidence", "monitor-event", monitor_id,
           "--expected-version", 3, event_path)
assert len(look["snapshot"]["looks"]) == 1 and look["snapshot"]["degraded"] is True
assert look["snapshot"]["live_eligible"] is False
run("monitor-stale-version-denied", "evidence", "monitor-event", monitor_id,
    "--expected-version", 3, event_path, success=False)
current = run("monitor-show", "evidence", "monitor-show", monitor_id)
assert look["version"] == 4 and current["snapshot"]["degraded"] is True
assert current["snapshot"]["contaminated"] is True
assert current["snapshot"]["event_chain_hash"] == look["snapshot"]["event_chain_hash"]

reference_path = ROOT / "tests/fixtures/reference-dataset.json"
imported = run("synthetic-bars-import", "import", reference_path)
bars = json.loads(reference_path.read_text())["bars"]
latest = max(bar["available_at"] for bar in bars if bar["symbol"] == "SPY")
feature_request = {
    "schema": "ohlcv-feature-request/1", "dataset_id": imported["dataset"], "symbol": "SPY",
    "decision_at": latest + 1, "maximum_age": 100000, "window": 3, "frequency": "daily",
    "maximum_gap_seconds": 100000, "volatility_regime_threshold": 0.1,
}
features = run("features", "evidence", "features", write("feature-input", feature_request))
assert features["observations"] == 3 and features["live_eligible"] is False
backfill = json.loads(reference_path.read_text())
capture = int(time.time())
for bar in backfill["bars"]:
    bar["available_at"] = capture
backfilled = run("synthetic-backfill-import", "import", write("backfilled-bars", backfill))
feature_request.update(dataset_id=backfilled["dataset"], decision_at=capture + 1, maximum_age=60)
run("stale-event-fresh-capture-denied", "evidence", "features",
    write("backfill-feature-input", feature_request), success=False)

receipt = {
    "schema": "synthetic-evidence-cli-workflow/1", "passed": True,
    "calibration_plan": plan_id, "calibration_artifact": calibration["artifact_id"],
    "calibration_outcome": calibration["report"]["outcome"], "binomial_endpoints_checked": 8,
    "distinct_preregistered_worlds": 4 * trials, "execution_debits": 1,
    "cached_report_reuse_without_new_debit": True, "known_world_relabelling_denied": True,
    "database_float_roundtrip_checksum_verified": True, "strict_vintage_equality_excluded": True,
    "large_tiny_jsonb_roundtrip_verified": True, "capture_only_history_excluded": True,
    "quarantined_text_excluded": True, "monitor_stop_restart_contamination_permanent_degradation": True,
    "monitor_stale_version_denied": True, "feature_observations": 3,
    "fresh_capture_stale_market_event_denied": True, "actual_provider_requests": 0,
    "actual_model_calls": 0, "broker_orders": 0, "independently_reviewed": False,
    "qualified_for_bounded_research_claim": False, "live_eligible": False, "proof_directory": str(proof),
}
write("JOURNEY-PROOF", receipt)
print(json.dumps(receipt, sort_keys=True))
