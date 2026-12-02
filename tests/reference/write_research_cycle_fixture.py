#!/usr/bin/env python3
"""Write owned, explicitly synthetic bounded-cycle inputs. No network or imports."""
import argparse
import hashlib
import json
import pathlib
import re


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=pathlib.Path)
    parser.add_argument("--namespace", required=True)
    parser.add_argument("--dataset-id", default="0" * 64)
    parser.add_argument("--catalog-id", default="0" * 64)
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9_-]{1,64}", args.namespace):
        parser.error("namespace must be 1..64 ASCII identifier characters")
    if not all(re.fullmatch(r"[0-9a-f]{64}", x) for x in (args.dataset_id, args.catalog_id)):
        parser.error("imported dataset/catalog IDs must be lowercase SHA256 identities")
    nonce = hashlib.sha256(args.namespace.encode()).hexdigest()[:12].upper().translate(
        str.maketrans("0123456789ABCDEF", "ABCDEFGHIJKLMNOP"))
    evidence = {"schema": "synthetic-cycle-catalog-evidence/1", "namespace": args.namespace,
                "claim": "Owned software fixture; no exchange listing or market evidence.",
                "qualified": False, "live_eligible": False}
    evidence_bytes = json.dumps(evidence, sort_keys=True, separators=(",", ":")).encode()
    evidence_hash = hashlib.sha256(evidence_bytes).hexdigest()
    fixture = pathlib.Path(__file__).resolve().parents[1] / "fixtures/reference-dataset.json"
    dataset = json.loads(fixture.read_text())
    dataset["corporate_action_basis"] = "synthetic_no_actions"
    dataset["price_adjustment"] = "unadjusted"
    dataset["license"]["reference"] = "owned cycle fixture " + args.namespace
    symbols = {"SPY": "QA" + nonce, "IEF": "QB" + nonce}
    for bar in dataset["bars"]:
        bar["symbol"] = symbols[bar["symbol"]]
    catalog = {"schema": "instrument-catalog/1", "observed_at": 1, "known_at": 1,
               "availability_basis": "synthetic_fixture", "source_reference": args.namespace,
               "license": dataset["license"], "instruments": []}
    for original, symbol in sorted(symbols.items()):
        catalog["instruments"].append({
            "permanent_id": "synthetic-cycle:" + args.namespace + ":" + original,
            "kind": "equity", "currency": "USD", "venue": "SYNTHETIC",
            "listing_start": 1, "listing_end": None,
            "symbols": [{"symbol": symbol, "valid_from": 1, "valid_until": None, "known_at": 1}],
            "lot_size": 1, "tick_size": "0.01", "multiplier": "1", "expiry": None,
            "exposure": None, "factors": [], "evidence_hashes": [evidence_hash]})
    cycle = {"schema": "deterministic-research-cycle/1", "template": "lagged-trend/1",
             "title": "Owned synthetic lagged-trend fixture " + args.namespace,
             "mechanism": "Unverified synthetic engineering example only; no economic claim.",
             "failure_conditions": ["Replay, provenance or lifecycle invariants disagree."],
             "dataset": args.dataset_id, "catalog": args.catalog_id, "action_evidence": None,
             "windows": [3, 5], "exposure_bps": 5000,
             "execution": {"initial_cash": "10000", "spread_bps": 2, "slippage_bps": 5,
                           "fee": "0.01", "max_participation_bps": 100,
                           "risk": {"max_gross_bps": 10000, "max_position_bps": 10000,
                                    "max_order_micros": "1000000000000", "max_orders": 10000,
                                    "allow_leveraged": False}},
             "citations": [], "hypothesis_parents": [], "campaign_parents": [],
             "budget": {"max_trials": 3, "max_job_attempts": 9, "max_wall_seconds": 60,
                        "max_artifact_bytes": 268435456}, "validation": None}
    args.output.mkdir(parents=True, exist_ok=True)
    for name, value in (("dataset.json", dataset), ("catalog.json", catalog), ("cycle.json", cycle)):
        (args.output / name).write_text(json.dumps(value, sort_keys=True, indent=2) + "\n")
    (args.output / "evidence.json").write_bytes(evidence_bytes)
    print(json.dumps({"output": str(args.output), "evidence_hash": evidence_hash,
                      "requires_imported_ids": "0" * 64 in (args.dataset_id, args.catalog_id),
                      "provider_calls": 0, "qualified": False, "live_eligible": False}))


if __name__ == "__main__":
    main()
