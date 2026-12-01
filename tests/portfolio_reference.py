#!/usr/bin/env python3
"""Independent NumPy/SciPy portfolio oracle. No research/live qualification."""
import json
from pathlib import Path
import subprocess
import tempfile
import numpy as np
from scipy import optimize

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / 'target/debug/kerrco'


def invoke(request, success=True):
    with tempfile.TemporaryDirectory(prefix='kerrco-portfolio-oracle-') as directory:
        path = Path(directory) / 'request.json'
        path.write_text(json.dumps(request, allow_nan=False))
        run = subprocess.run([str(BINARY), 'portfolio', 'allocate', str(path)],
                             capture_output=True, text=True, timeout=30)
    if not success:
        assert run.returncode != 0, run.stdout
        return None
    assert run.returncode == 0, run.stderr
    result = json.loads(run.stdout)
    assert result['qualified'] is False and result['live_eligible'] is False
    assert sum(result['weights_bps'].values()) + result['cash_bps'] == 10000
    return result


def request(values, kind, shrinkage=0):
    names = [f'ASSET{chr(65 + i)}' for i in range(values.shape[1])]
    method = {'kind': kind}
    if kind in ['minimum_variance', 'equal_risk_contribution']:
        method['shrinkage'] = shrinkage
    return {
        'schema': 'portfolio-allocation/1', 'universe': names,
        'method': method,
        'observations': [
            {'period_end': i + 1, 'available_at': i + 1,
             'returns': dict(zip(names, row.tolist()))}
            for i, row in enumerate(values)
        ],
        'at': len(values) + 1, 'window': len(values),
        'min_observations': len(values), 'max_observation_age_seconds': 3,
        'gross_bps': 10000, 'lower_bps': 0, 'upper_bps': 10000,
        'target_volatility': None, 'volatility_floor': 1e-6,
        'max_turnover_bps': 10000, 'previous_weights_bps': {},
    }


def oracle(values, kind, shrinkage, upper=1):
    cov = np.cov(values, rowvar=False, ddof=1)
    n = len(cov)
    if kind == 'equal_weight':
        w = np.ones(n) / n
    elif kind == 'inverse_volatility':
        w = 1 / np.sqrt(np.diag(cov))
        w /= sum(w)
    else:
        shrunk = cov * (1 - shrinkage) + np.diag(np.diag(cov)) * shrinkage
        normalized = shrunk / np.max(np.diag(shrunk))
        if kind == 'minimum_variance':
            answer = optimize.minimize(
                lambda x: x @ normalized @ x, np.ones(n) / n,
                jac=lambda x: 2 * normalized @ x,
                bounds=[(0, upper)] * n,
                constraints={'type': 'eq', 'fun': lambda x: sum(x) - 1,
                             'jac': lambda x: np.ones(n)},
                method='SLSQP', options={'ftol': 1e-14, 'maxiter': 10000})
            assert answer.success, answer.message
            w = answer.x
        else:
            # Independent log-coordinate root solve for equal risk budgets.
            answer = optimize.root(
                lambda z: np.exp(z) * (normalized @ np.exp(z)) - np.ones(n),
                np.zeros(n), method='hybr', options={'xtol': 1e-11})
            assert answer.success, answer.message
            x = np.exp(answer.x)
            w = x / sum(x)
    return w, cov


rng = np.random.default_rng(20261201)
cases = []
for n in [2, 3, 5]:
    mixing = rng.normal(size=(n, n))
    cov = mixing @ mixing.T + np.diag(np.arange(1, n + 1))
    cov *= .0001 / np.max(np.diag(cov))
    cases.append(rng.multivariate_normal(np.zeros(n), cov, size=120))
for index, values in enumerate(cases):
    for kind in ['equal_weight', 'inverse_volatility', 'minimum_variance',
                 'equal_risk_contribution']:
        shrinkage = .35
        r = request(values, kind, shrinkage)
        result = invoke(r)
        assert result == invoke(r), 'non-deterministic repeated allocation'
        expected, cov = oracle(values, kind, shrinkage)
        observed = np.array([result['weights_bps'][s] / 10000 for s in r['universe']])
        assert np.max(abs(observed - expected)) <= .000100001, (kind, observed, expected)
        if kind != 'equal_weight':
            forecast = np.sqrt(observed @ cov @ observed)
            assert abs(result['estimated_volatility_per_observation'] - forecast) < 1e-12
        if kind == 'equal_risk_contribution':
            shrunk = cov * (1 - shrinkage) + np.diag(np.diag(cov)) * shrinkage
            contributions = observed * (shrunk @ observed) / (observed @ shrunk @ observed)
            reported = np.array([result['risk_contribution_fractions'][s] for s in r['universe']])
            assert max(abs(reported - contributions)) < 1e-12
            assert max(abs(contributions - 1 / len(contributions))) < .002
        print(f'PASS independent portfolio numerical case {index+1} {kind}')

# Constrained optimizer: independent SciPy solution at a binding upper bound.
values = np.array([[-.01,-.02],[-.01,.02],[.01,-.02],[.01,.02]])
r = request(values, 'minimum_variance', .5)
r['upper_bps'] = 6000
result = invoke(r)
assert list(result['weights_bps'].values()) == [6000, 4000]
expected, _ = oracle(values, 'minimum_variance', .5, upper=.6)
assert max(abs(expected - [.6, .4])) < 1e-8
# A target below the estimated volatility creates explicit cash; no leverage.
r = request(cases[1], 'inverse_volatility')
base = invoke(r)
r['target_volatility'] = base['estimated_volatility_per_observation'] * .4
scaled = invoke(r)
assert 5999 <= scaled['cash_bps'] <= 6001
assert scaled['estimated_volatility_per_observation'] <= r['target_volatility'] + 1e-12
# A future row changes the bound input identity but cannot change present weights.
r = request(cases[0], 'minimum_variance', .2)
base = invoke(r)
r['observations'].append({'period_end': r['at'], 'available_at': r['at']+1,
                          'returns': {s: .5 for s in r['universe']}})
assert invoke(r)['weights_bps'] == base['weights_bps']
# Reject singular/no shrinkage, stale/missing vectors and infeasible integer caps.
singular = np.tile(np.array([-.01, .01, -.02, .02])[:, None], (1, 2))
r = request(singular, 'minimum_variance', 0)
invoke(r, False)
r['method']['shrinkage'] = .5
invoke(r)
r = request(cases[0], 'minimum_variance', .2)
r['at'] += 10
invoke(r, False)
r = request(cases[0], 'minimum_variance', .2)
del r['observations'][0]['returns'][r['universe'][0]]
invoke(r, False)
r = request(cases[0], 'minimum_variance', .2)
r['upper_bps'] = 4999
invoke(r, False)
print('PASS independent portfolio constraints, lagging and input rejection; no qualification established')
