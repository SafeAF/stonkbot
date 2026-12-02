#!/usr/bin/env python3
"""Actual-session, coarse-only bridge checks in the disposable test database.

The sole new report is an explicitly synthetic INVALID negative fixture. No
calibration approval, qualified report, live bundle, provider request, or order
is created. Existing lineage holds and one-shot histories remain untouched.
"""
import hashlib
import json
import os
import subprocess
import uuid
from urllib.parse import urlsplit, urlunsplit


parts = urlsplit(os.environ["KERRCO_TEST_DATABASE_URL"])
assert parts.path == "/kerrco_quant_test", "dedicated disposable test DB required"
checks = 0
nonce = uuid.uuid4().hex


def query(role, statement, allowed=True):
    global checks
    target = urlunsplit(parts._replace(netloc=role + "@localhost"))
    result = subprocess.run(
        ["psql", target, "-XAt", "-v", "ON_ERROR_STOP=1", "-c", statement],
        capture_output=True, text=True, timeout=30,
    )
    checks += 1
    # Never echo unexpected SQL results, which could contain protected data.
    assert (result.returncode == 0) == allowed, (
        role, "unexpected SQL permission/result", result.returncode,
    )
    return result.stdout.strip()


def sql(value):
    return "'" + value.replace("'", "''") + "'"


def json_sql(value):
    return sql(json.dumps(value, sort_keys=True, separators=(",", ":"))) + "::jsonb"


def identity(domain, value):
    body = json.dumps(value, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(domain.encode() + b"\0" + body).hexdigest()


def digest(label):
    return hashlib.sha256(("synthetic-scientific-bridge:" + nonce + ":" + label).encode()).hexdigest()


def rpc(role, name, *arguments):
    return query(role, "SELECT quant_validation." + name + "(" + ",".join(arguments) + ")")


def protected_history_fingerprint():
    # PostgreSQL hashes rows internally; private payloads/reports never leave it.
    return query("kerrco_admin", """
      SELECT md5(jsonb_build_object(
        'requests',(SELECT coalesce(jsonb_agg(md5(to_jsonb(x)::text) ORDER BY id),'[]')
          FROM quant_validation_private.requests x),
        'reservations',(SELECT coalesce(jsonb_agg(md5(to_jsonb(x)::text) ORDER BY request_id),'[]')
          FROM quant_validation_private.reservations x),
        'audit',(SELECT coalesce(jsonb_agg(md5(to_jsonb(x)::text) ORDER BY id),'[]')
          FROM quant_validation_private.audit x),
        'holds',(SELECT coalesce(jsonb_agg(md5(to_jsonb(x)::text) ORDER BY request_id),'[]')
          FROM quant_validation_private.lineage_review_holds x),
        'calibrations',(SELECT coalesce(jsonb_agg(md5(to_jsonb(x)::text) ORDER BY id),'[]')
          FROM quant_validation_private.calibrations x)
      )::text)
    """)


def negative_fixture():
    """Consume one synthetic disclosure through its actual authenticated RPCs."""
    policy = {
        "schema": "finite-family-confirmation/1", "estimand": "synthetic negative permission fixture",
        "sampling_interval": "daily", "benchmark_id": digest("benchmark"),
        "minimum_effect": 0.001, "family_wise_error": 0.05, "confidence": 0.95,
        "minimum_observations": 20, "maximum_candidates": 1, "bootstrap_replicates": 99,
        "expected_block_length": 3.0, "seed": 7,
        "assumptions": "SYNTHETIC permission fixture; no market inference or scientific approval " + nonce,
        "block_length_justification": "software permission fixture only",
        "calibration_evidence_id": None, "disclosure_schema": "coarse-confirmation/1",
    }
    pid = identity("confirmation-policy/1", policy)
    family = {
        "schema": "confirmation-family/1", "trial_manifest_id": digest("trials"),
        "external_history_id": digest("external-history"), "related_family_ids": [],
        "information_family_description": "SYNTHETIC INVALID bridge permission fixture " + nonce,
    }
    fid = identity("confirmation-family/1", family)
    partition = {
        "schema": "private-confirmation-partition/1", "cohort_id": digest("cohort"),
        "source_snapshot_id": digest("source"),
        "previous_exposure_attestation": "Already-public synthetic fixture; no market acceptance",
        "private_payload": {"private_marker": "synthetic_bridge_payload_must_stay_sealed"},
    }
    partition_id = identity("private-confirmation-partition/1", partition)
    request = {
        "schema": "frozen-confirmation/1", "family_id": fid, "partition_id": partition_id,
        "policy_id": pid, "runner_id": digest("not-a-market-qualified-runner"),
        "search_manifest_id": family["trial_manifest_id"],
        "declared_external_history_id": family["external_history_id"],
        "candidates": [{"candidate_id": digest("candidate"), "strategy_id": digest("strategy"),
                        "execution_id": digest("execution")}],
    }
    rid = identity("frozen-confirmation/1", request)
    review = digest("explicit-synthetic-software-review-no-scientific-approval")
    rpc("kerrco_research", "propose_policy", sql(pid), json_sql(policy))
    rpc("kerrco_validation_operator", "register_family", sql(fid), json_sql(family))
    rpc("kerrco_validation_operator", "register_partition", sql(partition_id),
        sql(partition["cohort_id"]), json_sql(partition))
    rpc("kerrco_validation_operator", "approve_policy", sql(pid), sql(review))
    rpc("kerrco_research", "submit", sql(rid), json_sql(request))
    rpc("kerrco_validation_operator", "approve_request", sql(rid), sql(review))
    reserved = json.loads(rpc("kerrco_validator", "reserve", sql(rid), "900"))
    assert reserved["state"] == "reserved" and reserved["fence"] == 1
    assert "private_payload" not in reserved
    assert query("kerrco_validator", "SELECT quant_validation.read_reserved(" + sql(rid)
                 + ",1)->'private_payload' IS NOT NULL") == "t"
    report = {
        "schema": "confirmation-report/1", "request_id": rid, "policy_id": pid,
        "runner_id": request["runner_id"], "outcome": "INVALID",
        "qualified_for_bounded_research_claim": False, "calibration_qualified": False,
        "live_eligible": False, "reason": "SYNTHETIC negative permission fixture only",
        "diagnostics": [{"private_marker": "synthetic_bridge_diagnostics_must_stay_sealed",
                         "precise_return": 123.456789012345}],
    }
    coarse = json.loads(rpc("kerrco_validator", "finish_reserved", sql(rid), "1", json_sql(report)))
    assert coarse["historical_report"]["outcome"] == "INVALID"
    assert "diagnostics" not in coarse["historical_report"]
    return rid


TOP_KEYS = {
    "schema", "request_id", "state", "eligible", "policy_id", "runner_id",
    "complete_program_identity", "calibration_evidence_id", "matching_calibration_ids", "candidates", "report",
    "current_review", "sealed_payload_excluded", "live_authority_granted",
}
COARSE_KEYS = {
    "schema", "request_id", "policy_id", "runner_id", "outcome",
    "qualified_for_bounded_research_claim", "calibration_qualified", "live_eligible", "reason",
}
REVIEW_KEYS = {"review_required", "effective_qualified_for_bounded_research_claim", "effective_outcome", "reason"}


def check_coarse(answer, expected):
    assert set(answer) == TOP_KEYS
    assert answer["schema"] == "execution-scientific-status/1"
    assert answer["request_id"] == expected["id"] and answer["eligible"] is False
    assert answer["sealed_payload_excluded"] is True and answer["live_authority_granted"] is False
    assert isinstance(answer["matching_calibration_ids"], list)
    assert len(answer["matching_calibration_ids"]) <= 256
    assert all(len(value) == 64 and set(value) <= set("0123456789abcdef")
               for value in answer["matching_calibration_ids"])
    assert set(answer["current_review"]) == REVIEW_KEYS
    assert answer["current_review"]["effective_qualified_for_bounded_research_claim"] is False
    assert answer["current_review"]["review_required"] == expected["held"]
    assert isinstance(answer["candidates"], list) and 0 < len(answer["candidates"]) <= 64
    for candidate in answer["candidates"]:
        assert set(candidate) == {"candidate_id", "strategy_id", "execution_id"}
    if expected["outcome"] is None:
        assert answer["report"] is None
        assert answer["state"] != "completed"
    else:
        assert set(answer["report"]) == {"historical_report", "current_review"}
        assert answer["report"]["current_review"] == answer["current_review"]
        historical = answer["report"]["historical_report"]
        assert set(historical) == COARSE_KEYS and historical["schema"] == "coarse-confirmation/1"
        assert historical["outcome"] == expected["outcome"] and historical["live_eligible"] is False
    encoded = json.dumps(answer)
    for secret in ["private_marker", "private_precision", "precise_return", "diagnostics",
                   "synthetic_bridge_payload_must_stay_sealed", "synthetic_bridge_diagnostics_must_stay_sealed"]:
        assert secret not in encoded


assert query("kerrco_admin", "SELECT current_database()") == "kerrco_quant_test"
assert query("kerrco_admin", "SELECT to_regprocedure('quant_validation.execution_status(text)') IS NOT NULL") == "t", "apply frozen SQL21 first"
# Rust's isolated privilege fixtures may leave this role NOLOGIN. Enable only
# this disposable cluster's synthetic validator login, never a protected role.
query("kerrco_admin", """
  DO $$BEGIN
    IF current_database()<>'kerrco_quant_test' THEN RAISE EXCEPTION 'test database required';END IF;
    IF EXISTS(SELECT 1 FROM pg_auth_members m JOIN pg_roles r ON r.oid=m.member
              WHERE r.rolname='kerrco_validator')
       OR EXISTS(SELECT 1 FROM pg_roles WHERE rolname='kerrco_validator'
          AND(rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls))
    THEN RAISE EXCEPTION 'unsafe synthetic validator fixture role';END IF;
    ALTER ROLE kerrco_validator LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
      NOINHERIT NOREPLICATION NOBYPASSRLS;
    GRANT EXECUTE ON FUNCTION quant_validation.execution_status(text)
      TO kerrco_validation_operator;
  END$$
""")
for role in ["kerrco_broker", "kerrco_research", "kerrco_web", "kerrco_model", "kerrco_source",
             "kerrco_ingest", "kerrco_validation_operator", "kerrco_validator"]:
    assert query(role, "SELECT session_user || ':' || current_user") == role + ":" + role

invalid_id = negative_fixture()
existing = json.loads(query("kerrco_admin", """
  SELECT coalesce(json_agg(json_build_object(
    'id',q.id,'outcome',r.coarse_report->>'outcome',
    'held',EXISTS(SELECT 1 FROM quant_validation_private.lineage_review_holds h WHERE h.request_id=q.id)
  ) ORDER BY q.id),'[]') FROM quant_validation_private.requests q
  LEFT JOIN quant_validation_private.reservations r ON r.request_id=q.id
  WHERE r.coarse_report IS NULL OR r.coarse_report->>'outcome' IN('INVALID','INCONCLUSIVE','FAIL')
     OR EXISTS(SELECT 1 FROM quant_validation_private.lineage_review_holds h WHERE h.request_id=q.id)
"""))
assert any(row["id"] == invalid_id and row["outcome"] == "INVALID" for row in existing)
assert any(row["outcome"] == "INCONCLUSIVE" for row in existing), "run existing confirmation PostgreSQL test first"
assert any(row["held"] for row in existing), "run existing lineage-hold PostgreSQL test first"
before = protected_history_fingerprint()
for row in existing:
    broker = json.loads(rpc("kerrco_broker", "execution_status", sql(row["id"])))
    check_coarse(broker, row)
    # A repeat inspection and an independent operator inspection are read-only.
    assert json.loads(rpc("kerrco_broker", "execution_status", sql(row["id"]))) == broker
    assert json.loads(rpc("kerrco_validation_operator", "execution_status", sql(row["id"]))) == broker

for role in ["kerrco_research", "kerrco_web", "kerrco_model", "kerrco_source", "kerrco_ingest", "kerrco_validator"]:
    query(role, "SELECT quant_validation.execution_status(" + sql(invalid_id) + ")", False)
    for target in ["kerrco_admin", "kerrco_broker", "kerrco_validation_operator"]:
        query(role, "SET ROLE " + target + "; SELECT quant_validation.execution_status(" + sql(invalid_id) + ")", False)
        query(role, "SET SESSION AUTHORIZATION " + target + "; SELECT quant_validation.execution_status(" + sql(invalid_id) + ")", False)
for role in ["kerrco_broker", "kerrco_validation_operator"]:
    for statement in ["SELECT * FROM quant_validation_private.partitions",
                      "SELECT report FROM quant_validation_private.reservations",
                      "SELECT quant_validation_private.reviewed_report(" + sql(invalid_id) + ",'{}'::jsonb)",
                      "SELECT quant_validation.read_reserved(" + sql(invalid_id) + ",1)",
                      "SET ROLE kerrco_admin"]:
        query(role, statement, False)
assert rpc("kerrco_broker", "execution_status", sql(digest("unknown-request"))) == ""
query("kerrco_broker", "SELECT quant_validation.execution_status('not-a-digest')", False)
query("kerrco_broker", "SELECT quant_validation.execution_status(NULL)", False)
assert protected_history_fingerprint() == before, "status inspections must not mutate or refund protected history"
print(json.dumps({
    "schema": "scientific-bridge-permission-probes/1", "actual_connections": checks,
    "negative_or_pending_requests": len(existing), "held_requests": sum(row["held"] for row in existing),
    "outcomes": sorted({row["outcome"] for row in existing if row["outcome"] is not None}),
    "protected_history_unchanged_by_inspection": True, "passed": True,
    "synthetic_negative_fixture_only": True, "positive_qualification_created": False,
    "provider_requests": 0, "orders": 0,
}))
