#!/usr/bin/env python3
"""Independent Decimal/math.comb inversion of reported binomial bounds.

Pass a synthetic `evidence calibration-run` JSON receipt. This script does not
load market data, source text, credentials, a database, or an external provider.
"""
import argparse
import decimal
import json
import math
from pathlib import Path

D = decimal.Decimal
decimal.getcontext().prec = 70


def cdf(k, n, p):
    if k >= n:
        return D(1)
    return sum((D(math.comb(n, j)) * p**j * (1 - p)**(n - j) for j in range(k + 1)), D(0))


def reference(k, n, error):
    def invert(k, target):
        lo, hi = D(0), D(1)
        for _ in range(100):
            mid = (lo + hi) / 2
            if cdf(k, n, mid) > target:
                lo = mid
            else:
                hi = mid
        return (lo + hi) / 2
    return D(0) if k == 0 else invert(k - 1, 1 - error), D(1) if k == n else invert(k, error)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    value = json.loads(args.report.read_text())
    report = value.get("report", value)
    assert report["schema"] == "complete-program-calibration-report/1"
    assert report["live_eligible"] is False
    assert report["independently_reviewed"] is False
    assert report["qualified_for_bounded_research_claim"] is False
    checked = 0
    for split in ("calibration", "final_fresh_seed_test"):
        for metric in ("null_false_promotions", "positive_control_promotions"):
            b = report[split][metric]
            expected = reference(b["successes"], b["trials"], D(str(b["one_sided_error"])))
            for field, ref in zip(("lower", "upper"), expected):
                assert abs(D(str(b[field])) - ref) < D("2e-11"), (split, metric, field, b[field], ref)
                checked += 1
    print(json.dumps({"oracle": "independent-decimal-binomial-tail-inversion/1", "bounds_checked": checked, "result": "PASS", "live_eligible": False}))


if __name__ == "__main__":
    main()
