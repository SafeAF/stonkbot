#!/usr/bin/env python3
"""Independent NumPy/SciPy numerical oracle; no statistical qualification."""
import json, math, subprocess, tempfile
from pathlib import Path
import numpy as np
from scipy import stats

BINARY = Path(__file__).resolve().parents[2] / 'target/debug/kerrco'

def invoke(request, success=True):
    with tempfile.TemporaryDirectory(prefix='kerrco-oracle-') as directory:
        path=Path(directory)/'input.json'
        path.write_text(json.dumps(request, allow_nan=False))
        p=subprocess.run([str(BINARY),'stats','--input',str(path)],capture_output=True,text=True,timeout=30)
        if not success:
            assert p.returncode != 0, p.stdout
            return
        assert p.returncode == 0, p.stderr
        return json.loads(p.stdout)

def adjusted(p, method):
    # Adjusted-p-value approach differs from the Rust rejection loops.
    p=np.asarray(p); order=np.argsort(p,kind='stable'); n=len(p)
    if method=='holm':
        q=np.maximum.accumulate(p[order]*(n-np.arange(n)))
    else:
        factor=sum(1/i for i in range(1,n+1)) if method=='by' else 1
        q=np.minimum.accumulate((p[order]*n*factor/np.arange(1,n+1))[::-1])[::-1]
    answer=np.empty(n,dtype=bool);answer[order]=np.minimum(1,q)<=.05
    return answer.tolist()

def close(actual,expected,tol=1e-10):
    if expected is None:
        assert actual is None, (actual,expected)
    else:
        assert math.isfinite(actual) and math.isclose(actual,expected,rel_tol=tol,abs_tol=tol*max(abs(expected),1e-300)),(actual,expected)

datasets=[[-.04,-.03,-.02,-.01,.01,.02,.03,.04],[-.06,-.02,-.01,0,.005,.01,.02,.25],[.0125]*8,[0.]*8,[-.02,.01,.03,-1,.2,.1,-.05,.04],[-4e120,-3e120,-2e120,-1e120,1e120,2e120,3e120,4e120],[-4e-300,-3e-300,-2e-300,-1e-300,1e-300,2e-300,3e-300,4e-300]]
for index,values in enumerate(datasets):
    r={'returns':values,'benchmark_sharpe':.2,'p_values':[0,.001,.01,.03,.03,.04,.2,1], 'bootstrap':{'seed':7123+index,'replicates':8192,'expected_block_length':2.5}}
    actual=invoke(r);repeat=invoke(r);assert actual==repeat
    x=np.asarray(values);scale=max(abs(x));z=x/scale if scale else np.zeros_like(x)
    mean=np.mean(z);sd=np.std(z,ddof=1);vary=np.any(z!=z[0])
    s=actual['summary'];assert abs(s['mean']-float(mean*scale)) <= 64*np.finfo(float).eps*scale;close(s['sample_sd'],float(sd*scale))
    skew=float(stats.skew(z,bias=True)) if vary else None
    kurt=float(stats.kurtosis(z,fisher=False,bias=True)) if vary else None
    close(s['skewness'],skew);close(s['pearson_kurtosis'],kurt)
    psr=None
    if vary:
        sr=mean/sd;v=1-skew*sr+(kurt-1)*sr*sr/4
        psr=float(stats.norm.cdf((sr-.2)*math.sqrt((len(z)-1)/v))) if v>0 else None
    if psr is None: assert actual['psr'] is None
    else: assert abs(actual['psr']-psr)<2e-7
    if any(x < -1): dd=None
    elif any(x == -1): dd=1.
    else:
        wealth=np.r_[0,np.cumsum(np.log1p(x))];dd=float(max(-np.expm1(wealth-np.maximum.accumulate(wealth))))
    close(s['max_drawdown'],dd)
    for method in ['holm','bh','by']:assert actual[method]==adjusted(r['p_values'],method)
    # Exact mean/variance of the circular stationary-bootstrap chain, via FFT.
    means=np.asarray(actual['bootstrap_means'])/(scale or 1);n=len(z);center=z-np.mean(z)
    gamma=np.fft.ifft(abs(np.fft.fft(center))**2).real/n
    h=np.arange(1,n);variance=(n*gamma[0]+2*np.sum((n-h)*(.6**h)*gamma[h]))/(n*n)
    assert np.all(means>=min(z)-1e-14) and np.all(means<=max(z)+1e-14)
    assert abs(np.mean(means)-np.mean(z)) <= 8*math.sqrt(max(0,variance)/len(means))+1e-14
    assert abs(np.var(means)-variance) <= max(.15*variance,1e-14)
    assert actual['qualified'] is False and actual['live'] is False
    print(f'PASS independent numerical case {index+1}')
invalid={'returns':[],'benchmark_sharpe':0,'p_values':[], 'bootstrap':{'seed':1,'replicates':1,'expected_block_length':2.5}}
invoke(invalid,False)
invalid['returns']=[1,2,3,4];invalid['bootstrap']['expected_block_length']=.5;invoke(invalid,False)
invalid['bootstrap']['expected_block_length']=2.5;invalid['p_values']=[-1];invoke(invalid,False)
print('PASS numerical input rejection; no calibration or research qualification established')
