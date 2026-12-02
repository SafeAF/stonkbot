#!/usr/bin/env python3
"""Historical synthetic capture recovery through the real CLI; no transport.

Requires a migrated dedicated disposable kerrco_quant_test database. Fixtures
explicitly assert unverified transport origin and do not reset prior history.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time
from urllib.parse import urlsplit, urlunsplit
import uuid

ROOT = Path(__file__).resolve().parent.parent
parts = urlsplit(os.environ["KERRCO_TEST_DATABASE_URL"])
assert parts.path == "/kerrco_quant_test", "dedicated disposable database required"
os.umask(0o077)
proof = ROOT / ".runtime/test/source-recovery" / uuid.uuid4().hex
proof.mkdir(mode=0o700, parents=True)
state = proof / "state"
state.mkdir(mode=0o700)
env = {"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8",
       "KERRCO_DATABASE_URL": urlunsplit(parts._replace(netloc="kerrco_source@localhost"))}
base = [str(ROOT / "target/debug/kerrco"), "--state-dir", str(state)]
now = int(time.time())
captured = (now // 86400 - 1) * 86400 + 100
namespace = uuid.uuid4().hex.upper()


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def identity(domain, value):
    return hashlib.sha256(domain.encode() + b"\0" + canonical(value)).hexdigest()


def literal(value):
    return "'" + value.replace("'", "''") + "'"


def admin(statement):
    result = subprocess.run(
        ["psql", urlunsplit(parts._replace(netloc="kerrco_admin@localhost")),
         "-XAt", "-v", "ON_ERROR_STOP=1"], input=statement, text=True,
        env={"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"},
        capture_output=True, timeout=30)
    assert result.returncode == 0, "test-only metadata fixture/query failed"
    return result.stdout.strip()


assert admin("SELECT current_database()") == "kerrco_quant_test"


def run(label, *args, success=True, timeout=30):
    result = subprocess.run(base + [str(x) for x in args], env=env,
                            text=True, capture_output=True, timeout=timeout)
    (proof / (label + ".stdout")).write_text(result.stdout)
    (proof / (label + ".stderr")).write_text(result.stderr)
    assert (result.returncode == 0) == success, (label, "unexpected CLI status", str(proof))
    return json.loads(result.stdout) if success else result.stderr


def source_request(label, expires=None):
    return {"provider": "bls_timeseries", "capture_window_start": captured // 86400 * 86400,
            "series": ["SYNTHETIC_" + namespace], "start_year": 2025, "end_year": 2025,
            "units": "owned synthetic recovery " + label,
            "user_agent": "Kerrco synthetic offline recovery fixture",
            "maximum_bytes": 4096,
            "rights": {"schema": "external-source-rights/1", "reference": "owned fixture",
                       "asserted_by": "synthetic test only", "expires_at": expires or now + 3600,
                       "storage": True, "research": True, "ai_use": False,
                       "redistribution": False}}


raw = canonical({"status": "REQUEST_SUCCEEDED", "message": [], "Results": {"series": [
    {"seriesID": "SYNTHETIC_" + namespace, "data": [
        {"year": "2025", "period": "M01", "value": "1.25", "footnotes": []},
        {"year": "2025", "period": "M02", "value": "-", "footnotes": []}]}]}})


def retain_capture(label, *, payload=raw, request=None, raw_hash=None, changes=None,
                   absent_request=False, wrong_request_identity=False, requested_at=captured):
    request = request or source_request(label)
    request_id = identity("fixed-external-source-request/1", ["bls_timeseries", request])
    if wrong_request_identity:
        request_id = hashlib.sha256((label + namespace).encode()).hexdigest()
    if not absent_request:
        admin("INSERT INTO quant.evidence_source_requests(id,provider,request,created_at) VALUES(" +
              literal(request_id) + ",'bls_timeseries'," + literal(canonical(request).decode()) +
              "::jsonb,to_timestamp(" + str(requested_at) + ")) ON CONFLICT DO NOTHING;")
    raw_hash = raw_hash or hashlib.sha256(payload).hexdigest()
    (state / "objects").mkdir(exist_ok=True)
    if payload is not None:
        (state / "objects" / raw_hash).write_bytes(payload)
    capture = {"schema": "fixed-source-capture/1", "request_id": request_id,
               "raw_hash": raw_hash, "captured_at": captured, "actual_transport": True,
               "normalization_state": "captured_before_normalization",
               "qualified": False, "live_eligible": False}
    capture.update(changes or {})
    envelope = {"schema": "research-evidence-artifact/1", "kind": "source_acquisition",
                "content": capture, "qualified": False, "live_eligible": False}
    artifact = identity("research-evidence-artifact/1", envelope)
    admin("INSERT INTO quant.evidence_artifacts(id,kind,payload) VALUES(" + literal(artifact) +
          ",'source_acquisition'," + literal(canonical(envelope).decode()) + "::jsonb) ON CONFLICT DO NOTHING;")
    return artifact, request, request_id


def history():
    return admin("SELECT json_build_object('rows',count(*),'hash',md5(COALESCE(" +
                 "string_agg(md5(to_jsonb(t)::text),'' ORDER BY id),''))) " +
                 "FROM quant.evidence_source_requests t")


def capture_history():
    return admin("SELECT json_build_object('rows',count(*),'hash',md5(COALESCE(" +
                 "string_agg(md5(to_jsonb(t)::text),'' ORDER BY id),''))) " +
                 "FROM quant.evidence_artifacts t WHERE kind='source_acquisition'")


def recovery_rows(capture):
    return int(admin("SELECT count(*) FROM quant.evidence_artifacts WHERE kind='source_recovery' " +
                     "AND payload#>>'{content,capture_artifact}'=" + literal(capture)))


run("initialize-owned-store", "evidence", "list")
main_capture, request, request_id = retain_capture("main")
bad_raw, _, _ = retain_capture("invalid-normalizer", payload=b"{}")
missing_bytes = raw + b"\n"
missing_hash = hashlib.sha256(missing_bytes).hexdigest()
missing, _, _ = retain_capture("missing-raw", payload=None, raw_hash=missing_hash)
corrupt, _, _ = retain_capture("corrupt-raw", payload=b"corrupt", raw_hash="c" * 64)
oversized, _, _ = retain_capture("oversized-raw", payload=b" " * 4097)
linked_bytes = raw + b"  "
linked_hash = hashlib.sha256(linked_bytes).hexdigest()
linked, _, _ = retain_capture("symlink-raw", payload=None, raw_hash=linked_hash)
linked_target = proof / "synthetic-link-target.json"
linked_target.write_bytes(linked_bytes)
(state / "objects" / linked_hash).symlink_to(linked_target)
fifo_hash = hashlib.sha256(("fifo" + namespace).encode()).hexdigest()
fifo, _, _ = retain_capture("fifo-raw", payload=None, raw_hash=fifo_hash)
os.mkfifo(state / "objects" / fifo_hash, mode=0o600)
future, _, _ = retain_capture("future", changes={"captured_at": now + 3600})
absent, _, _ = retain_capture("absent-request", absent_request=True)
wrong_id, _, _ = retain_capture("wrong-request-id", wrong_request_identity=True)
predates_debit, _, _ = retain_capture("predates-debit", requested_at=captured + 1)
debit_window, _, _ = retain_capture("debit-window", requested_at=captured - 86400)
wrong_window, _, _ = retain_capture("wrong-window", changes={"captured_at": captured + 86400})
not_capture, _, _ = retain_capture("wrong-schema", changes={"schema": "source-import/1"})
expired, _, _ = retain_capture("expired", request=source_request("expired", now - 1))
# This short-lived declaration proves current rights are checked after a proof
# exists too. Its original capture/rights remain immutable throughout the test.
expiry = int(time.time()) + 5
short, _, _ = retain_capture("short-lived", request=source_request("short-lived", expiry))
before = history()
captures_before = capture_history()
short_result = run("short-lived-first", "evidence", "source-recover", short)
assert short_result["reused"] is False

first = run("recover-yesterday", "evidence", "source-recover", main_capture)
assert first["actual_transport"] is False and first["additional_provider_requests"] == 0
assert first["source_debits_added"] == 0 and first["reused"] is False
assert first["origin_evidence"] == "retained_artifact_transport_claim_unverified"
assert first["captured_at"] == captured and first["request_id"] == request_id
assert first["result"]["records"] == 2 and first["result"]["ai_use_permitted"] is False
dataset = json.loads((state / "objects" / first["result"]["object_hash"]).read_text())
assert all(r["captured_at"] == r["available_at"] == captured for r in dataset["records"])
assert [r["numeric_value"] for r in dataset["records"]] == [1.25, None]
retained = json.loads((state / "objects" / first["recovery_object_hash"]).read_text())
assert retained["raw_hash"] == hashlib.sha256(raw).hexdigest()
assert retained["normalization_result"] == first["result"]
artifact_count = admin("SELECT count(*) FROM quant.evidence_artifacts")
again = run("recover-exact-repeat", "evidence", "source-recover", main_capture)
assert again["reused"] is True and again["normalization_recomputed"] is True
for field in ("recovery_artifact_id", "recovery_object_hash", "runner_id", "normalizer_id", "result"):
    assert again[field] == first[field]
assert admin("SELECT count(*) FROM quant.evidence_artifacts") == artifact_count

for label, capture in (("malformed-retained", bad_raw), ("missing-retained", missing),
                       ("corrupt-retained", corrupt), ("oversized-retained", oversized),
                       ("symlink-retained", linked), ("fifo-retained", fifo)):
    for reused in (False, True):
        failure = run(label + str(reused), "evidence", "source-recover", capture, success=False, timeout=5)
        assert "reused=" + str(reused).lower() in failure and "recovery_artifact_id=" in failure
        if label in ("oversized-retained", "symlink-retained", "fifo-retained"):
            assert "raw object" in failure
    assert recovery_rows(capture) == 1
(state / "objects" / missing_hash).write_bytes(missing_bytes)
restored = run("deliberate-restored-object-retry", "evidence", "source-recover", missing)
assert restored["reused"] is False and restored["additional_provider_requests"] == 0
assert recovery_rows(missing) == 2, "original missing-object failure was replaced"
for label, capture in (("future-denied", future), ("absent-request-denied", absent),
                       ("request-identity-denied", wrong_id), ("wrong-window-denied", wrong_window),
                       ("capture-before-debit-denied", predates_debit),
                       ("debit-outside-window-denied", debit_window),
                       ("wrong-schema-denied", not_capture), ("expired-rights-denied", expired)):
    run(label, "evidence", "source-recover", capture, success=False)
    assert recovery_rows(capture) == 0
run("unknown-capture-denied", "evidence", "source-recover", "f" * 64, success=False)

request_path, raw_path = proof / "request.json", proof / "raw.json"
request_path.write_bytes(canonical(request))
raw_path.write_bytes(raw)
imported = run("generic-yesterday-import", "evidence", "source-import", request_path,
               "--raw", raw_path, "--captured-at", captured)
assert imported["actual_transport"] is False
assert imported["capture_time_basis"] == "operator_declared_local_import"
assert "capture_artifact" not in imported and "origin_evidence" not in imported

while int(time.time()) < expiry:
    time.sleep(min(1, expiry - time.time()))
failure = run("cached-expired-rights-denied", "evidence", "source-recover", short, success=False)
assert "expired" in failure and recovery_rows(short) == 1
assert history() == before, "recovery/import changed irreversible source-request history"
assert capture_history() == captures_before, "recovery rewrote original acquisition artifacts"
assert re.fullmatch(r"[0-9a-f]{64}", first["normalizer_id"])
receipt = {"schema": "synthetic-retained-source-recovery/1", "passed": True,
           "capture_time_preserved": True, "next_day_recovery": True,
           "exact_repeat_retains_same_proof": True, "failure_proofs_retained": 6,
           "current_rights_checked_after_cached_success": True,
           "source_request_history_unchanged": True, "legacy_origin_unverified": True,
           "original_acquisition_history_unchanged": True,
           "provider_requests": 0, "source_debits_added_by_recovery": 0,
           "raw_values_printed": False, "proof_directory": str(proof)}
(proof / "JOURNEY-PROOF.json").write_text(json.dumps(receipt, sort_keys=True, indent=2) + "\n")
print(json.dumps(receipt, sort_keys=True))
