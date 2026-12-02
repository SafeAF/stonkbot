#!/usr/bin/env python3
"""Independent exact Decimal reference for synthetic macro/fundamental views.

No Rust normalizer, provider, database, model, credentials, or market data.
"""
import argparse
from copy import deepcopy
from datetime import datetime, timezone
from decimal import Decimal, localcontext, ROUND_DOWN
import hashlib
import json
import random
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False).encode()


def identity(domain, value):
    return hashlib.sha256(domain.encode() + b"\0" + canonical(value)).hexdigest()


def wire(value):
    value = Decimal(value)
    sign, digits, exponent = value.as_tuple()
    coefficient = int("".join(map(str, digits))) * (-1 if sign else 1)
    if exponent > 0:
        coefficient *= 10 ** exponent
        exponent = 0
    while coefficient and exponent < 0 and coefficient % 10 == 0:
        coefficient //= 10
        exponent += 1
    return dict(coefficient=str(coefficient), scale=-exponent if coefficient else 0)


def number(value):
    with localcontext() as context:
        context.prec = 100
        return Decimal(value["coefficient"]).scaleb(-value["scale"])


def day(value):
    return int(datetime.strptime(value, "%Y-%m-%d").replace(tzinfo=timezone.utc).timestamp())


def reference_as_of(dataset, request):
    captures = {identity("research-series-capture/1", c): c for c in dataset["captures"]}
    groups = {}
    for row in dataset["observations"]:
        if row["available_at"] < request["decision_at"]:
            key = canonical(row["key"]), canonical(row["period"])
            groups.setdefault(key, []).append(row)
    values = []
    for rows in groups.values():
        rank = max((r["edition_date"], r["available_at"]) for r in rows)
        rows = [r for r in rows if (r["edition_date"], r["available_at"]) == rank]
        first = rows[0]
        state = "ambiguous" if any(r["value"] != first["value"] for r in rows) else "missing" if first["value"] is None else "value"
        if request["decision_at"] - first["available_at"] > request["maximum_knowledge_age_seconds"]:
            state = "stale_knowledge"
        if request["decision_at"] - (day(first["period"]["end"]) + 86400) > request["maximum_period_age_days"] * 86400:
            state = "stale_period"
        values.append(dict(key=first["key"], period=first["period"], edition_date=first["edition_date"],
                           available_at=first["available_at"], observation_ids=sorted(identity("research-series-observation/1", r) for r in rows),
                           source_hashes=sorted({captures[r["capture_id"]]["raw_hash"] for r in rows}),
                           state=state, value=first["value"] if state == "value" else None))
    values.sort(key=lambda r: ({"sec_companyfacts": 0, "bls_archive": 1}[r["key"]["provider"]], r["key"]["entity"], r["key"]["concept"], r["key"]["unit"], r["period"]["start"] or "", r["period"]["end"]))
    return dict(schema="research-series-as-of/1", request_id=identity("research-series-as-of-request/1", request),
                dataset_id=request["dataset_id"], decision_at=request["decision_at"], values=values,
                quarantined_source_text_excluded=True, ai_use_permitted=False,
                original_publication_proven=False, qualified=False, live_eligible=False)


def reference_feature(dataset, request):
    values = reference_as_of(dataset, request["as_of"])["values"]
    spec = request["feature"]
    selected = [next((v for v in values if v["key"] == spec[name]["key"] and v["period"] == spec[name]["period"]), None)
                for name in ("left", "right") if name in spec]
    state = "unavailable" if any(v is None for v in selected) else "blocked_input" if any(v["state"] != "value" for v in selected) else "value"
    value = None
    if state == "value":
        with localcontext() as context:
            context.prec = 90
            a = number(selected[0]["value"])
            b = number(selected[1]["value"]) if len(selected) > 1 else None
            if spec["op"] == "level":
                value = wire(a)
            elif spec["op"] == "difference":
                value = wire(a - b)
            elif b == 0:
                state = "undefined_or_overflow"
            else:
                result = a / b if spec["op"] == "ratio" else (a - b) / b
                value = wire(result.quantize(Decimal("0.000000000001"), rounding=ROUND_DOWN))
    return dict(schema="research-series-feature/1", request_id=identity("research-series-feature-request/1", request),
                dataset_id=request["as_of"]["dataset_id"], state=state, value=value,
                units="ratio" if spec["op"] in ("ratio", "percent_change") else spec["left"]["key"]["unit"],
                observation_ids=sorted({item for v in selected if v for item in v["observation_ids"]}),
                source_hashes=sorted({item for v in selected if v for item in v["source_hashes"]}),
                rounding="exact_level_difference; ratio_truncated_toward_zero_at_12_decimal_places",
                ai_use_permitted=False, qualified=False, live_eligible=False)


def check(dataset, request, snapshot):
    assert snapshot == reference_as_of(dataset, request), "exact independent temporal selection differs"


def fixture():
    rights = dict(schema="external-source-rights/1", reference="owned synthetic", asserted_by="test only",
                  expires_at=1800000000, storage=True, research=True, ai_use=False, redistribution=False)
    capture = dict(provider="sec_companyfacts", raw_hash="a" * 64, captured_at=1700000200,
                   source_reference="owned synthetic", origin="operator_declared_local_import", rights=rights)
    key = dict(provider="sec_companyfacts", entity="0000000001", concept="us-gaap:Assets", unit="USD")
    rows = []
    for end, value in [("2023-09-30", "10000000000000000.123456789012"), ("2023-10-31", "12000000000000000.123456789012")]:
        rows.append(dict(key=key, period=dict(start=None, end=end), edition_date="2023-11-01",
                         accession="0000000001-23-000001", form="10-K/A", capture_id=identity("research-series-capture/1", capture),
                         source_locator="/owned/" + end, available_at=capture["captured_at"],
                         availability=dict(basis="capture_only"), value=wire(value)))
    second = deepcopy(capture); second.update(raw_hash="b" * 64, captured_at=1700000300)
    revised = deepcopy(rows[-1]); revised.update(capture_id=identity("research-series-capture/1", second),
                                                 source_locator="/owned/revision", available_at=1700000300, value=wire("13000000000000000.123456789012"))
    dataset = dict(schema="research-series-dataset/1", captures=sorted([capture, second], key=lambda c: identity("research-series-capture/1", c)),
                   observations=rows + [revised], trust="untrusted_source_data_quarantined",
                   original_publication_proven=False, qualified=False, live_eligible=False)
    return dataset


def case(dataset, decision):
    request = dict(schema="research-series-as-of-request/1", dataset_id=identity("research-series-dataset/1", dataset),
                   decision_at=decision, maximum_knowledge_age_seconds=1000, maximum_period_age_days=365)
    selected = [dict(key=r["key"], period=r["period"]) for r in dataset["observations"][:2]]
    features = [dict(schema="research-series-feature-request/1", as_of=request, feature=dict(op=op, left=selected[1], **({"right": selected[0]} if op != "level" else {})))
                for op in ("level", "difference", "percent_change")]
    return dict(dataset=dataset, as_of=request, features=features, now=1700000400)


def qualify(runner):
    base = fixture()
    cases = [case(base, t) for t in (1700000200, 1700000201, 1700000300, 1700000301)]
    ambiguous = deepcopy(base); conflict = deepcopy(ambiguous["observations"][-1]); conflict.update(value=wire("7"), source_locator="/owned/conflict"); ambiguous["observations"].append(conflict); cases.append(case(ambiguous, 1700000301))
    missing = deepcopy(base); missing["observations"][-1]["value"] = None; cases.append(case(missing, 1700000301))
    old_period = case(base, 1700000301); old_period["as_of"]["maximum_period_age_days"] = 1; cases.append(old_period)
    stale = case(base, 1700000301); stale["as_of"]["maximum_knowledge_age_seconds"] = 1; cases.append(stale)
    # An older filed edition imported later cannot replace newer known facts.
    older = deepcopy(base); older["observations"][-1]["edition_date"] = "2023-10-31"; cases.append(case(older, 1700000301))
    # Fixed, nonadaptive exact-ratio family challenges 38-digit remainders at
    # different scales without overflowing an intermediate numerator*10^12.
    generator = random.Random(731)
    for index in range(16):
        dataset = deepcopy(base)
        dataset["observations"] = deepcopy(base["observations"][:2])
        a = generator.randrange(1, 10 ** 37)
        b = generator.randrange(a, 10 ** 38)
        scale = generator.randrange(19)
        for row, coefficient, concept in zip(dataset["observations"], (a, b), ("us-gaap:Numerator", "us-gaap:Denominator"), strict=True):
            row["key"]["concept"] = concept
            row["period"] = dict(start=None, end="2023-10-31")
            row["value"] = wire(number(dict(coefficient=str(-coefficient if index % 2 else coefficient), scale=scale)))
        item = case(dataset, 1700000301)
        selections = [dict(key=r["key"], period=r["period"]) for r in dataset["observations"]]
        item["features"] = [dict(schema="research-series-feature-request/1", as_of=item["as_of"], feature=dict(op="ratio", left=selections[0], right=selections[1]))]
        cases.append(item)
    total = 0
    for item in cases:
        result = subprocess.run([str(runner)], input=canonical(item), capture_output=True, timeout=10)
        assert result.returncode == 0, result.stderr.decode()
        actual = json.loads(result.stdout)
        check(item["dataset"], item["as_of"], actual["as_of"])
        assert actual["features"] == [reference_feature(item["dataset"], f) for f in item["features"]]
        total += len(actual["features"])
    for mutation in ("expired", "ai-enabled", "backdated-sec"):
        invalid = deepcopy(cases[1])
        if mutation == "expired":
            invalid["dataset"]["captures"][0]["rights"]["expires_at"] = 1
        elif mutation == "ai-enabled":
            invalid["dataset"]["captures"][0]["rights"]["ai_use"] = True
        else:
            invalid["dataset"]["observations"][0]["available_at"] -= 1
        invalid["as_of"]["dataset_id"] = identity("research-series-dataset/1", invalid["dataset"])
        result = subprocess.run([str(runner)], input=canonical(invalid), capture_output=True, timeout=10)
        assert result.returncode != 0
    assert number(wire("10000000000000000.123456789012")) == Decimal("10000000000000000.123456789012")
    return dict(schema="independent-research-series-reference/1", passed=True, synthetic_only=True,
                cases=len(cases), feature_comparisons=total, negative_cases=3, provider_requests=0, orders=0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runner", type=Path, default=ROOT / "target/debug/examples/research_series")
    args = parser.parse_args()
    print(json.dumps(qualify(args.runner), sort_keys=True))
