#!/usr/bin/env python3
"""Finite lifecycle tests using copied launchers and a synthetic local child.
Never loads actual credentials, connects to a database or calls a provider.
"""
import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest

ROOT=Path(__file__).resolve().parents[1]
KEY='SYNTHETIC_STREAM_TEST_KEY'
SECRET='SYNTHETIC_STREAM_TEST_SECRET'

class StreamLauncherTest(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name);scripts=self.root/'scripts';scripts.mkdir()
        for name in ['kerrco-stream','kerrco-alpaca']:shutil.copy2(ROOT/'scripts'/name,scripts/name)
        protected=self.root/'.runtime/protected';protected.mkdir(parents=True,mode=0o700)
        protected.parent.chmod(0o700)
        (protected/'FORMAT').write_text('kerrco-protected/1\n')
        self.credentials=self.root/'credentials'
        self.credentials.write_text('ALPACA_API_KEY='+KEY+'\nALPACA_SECRET_KEY='+SECRET+'\n');self.credentials.chmod(0o600)
        self.plan=self.root/'plan.json'
        fields={'schema':'market-stream-plan/1','feed':'iex','symbols':['AAA'],'source_reference':'owned synthetic fixture','attested_at':0,'license':{'source':'fixture','reference':'synthetic','permitted_use':'tests','storage_permitted':True,'research_permitted':True,'ai_use_permitted':False,'redistribution_permitted':False,'expires_at':10},'not_before':0,'expires_at':10,'max_connections':1,'max_wall_seconds':1,'max_frames':10,'max_frame_bytes':1024,'max_total_bytes':4096,'max_observations':10,'maximum_idle_seconds':1,'minimum_interval_seconds':1}
        self.plan.write_text(json.dumps(fields))
        self.fake=scripts/'kerrco-protected'
        self.fake.write_text('''#!/usr/bin/python3
import json,os,sys,time
from pathlib import Path
root=Path(__file__).resolve().parent.parent
assert sys.argv[1:3]==['ingest','feed-stream']
op=sys.argv[3]
if op=='register':print(json.dumps({'plan_id':'a'*64}))
elif op=='status':print(json.dumps({'metadata_only':True,'plans':[]}))
elif op=='close':print(json.dumps({'allowance_refunded':False}))
elif op=='capture':
 (root/'started').write_text('synthetic child started')
 if (root/'finish').exists():
  print(os.environ['APCA_API_KEY_ID'])
  print(os.environ['APCA_API_SECRET_KEY'],file=sys.stderr)
 else:time.sleep(30)
else:sys.exit(2)
''');self.fake.chmod(0o700)
        self.script=scripts/'kerrco-stream'
        self.addCleanup(self.cleanup_process)

    def call(self,*args):
        return subprocess.run(['/usr/bin/python3',str(self.script),'--credentials-file',str(self.credentials),*args],env={'PATH':'/usr/bin:/bin','HOME':str(self.root),'LANG':'C.UTF-8'},stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=15)

    def cleanup_process(self):
        if (self.root/'.runtime/protected/public/market-stream/process.json').exists():self.call('stop')

    def wait_started(self):
        for _ in range(200):
            if (self.root/'started').exists():return
            time.sleep(0.01)
        self.fail('managed synthetic child did not start')

    def test_real_child_start_status_stop_reset_preserves_evidence(self):
        result=self.call('start',str(self.plan));self.assertEqual(result.returncode,0,result.stderr)
        self.wait_started()
        state=self.call('status');self.assertEqual(state.returncode,0,state.stderr)
        self.assertTrue(json.loads(state.stdout)['managed_process_running'])
        self.assertEqual(self.call('reset').returncode,2)
        self.assertEqual(self.call('stop').returncode,0)
        self.assertFalse(json.loads(self.call('status').stdout)['managed_process_running'])
        reset=self.call('reset');self.assertEqual(reset.returncode,0,reset.stderr)
        self.assertFalse(json.loads(reset.stdout)['database_debits_reset'])
        self.assertTrue((self.root/'started').exists())
        self.assertTrue(list((self.root/'.runtime/protected/public/market-stream').glob('process-*.json')))

    def test_second_start_cannot_replace_running_plan(self):
        self.assertEqual(self.call('start',str(self.plan)).returncode,0);self.wait_started()
        self.assertEqual(self.call('start',str(self.plan)).returncode,2)

    def test_completed_child_log_redacts_both_synthetic_credentials(self):
        (self.root/'finish').touch()
        self.assertEqual(self.call('start',str(self.plan)).returncode,0);self.wait_started()
        for _ in range(200):
            logs=list((self.root/'.runtime/protected/public/market-stream').glob('*.log'))
            if logs and '[REDACTED]'in logs[0].read_text():break
            time.sleep(0.01)
        self.assertTrue(logs)
        text=logs[0].read_text();self.assertNotIn(KEY,text);self.assertNotIn(SECRET,text);self.assertIn('[REDACTED]',text)

    def test_status_and_reset_do_not_read_credentials(self):
        self.credentials.unlink()
        self.assertEqual(self.call('status').returncode,0)
        self.assertEqual(self.call('reset').returncode,0)

    def test_paid_arbitrary_or_credential_fields_rejected_before_staging(self):
        original=json.loads(self.plan.read_text())
        for changes in [{'feed':'sip'},{'endpoint':'wss://example.com'},{'API_KEY':KEY},{'max_wall_seconds':True}]:
            self.plan.write_text(json.dumps(dict(original,**changes)))
            self.assertEqual(self.call('start',str(self.plan)).returncode,2)
        self.assertFalse((self.root/'started').exists())

    def test_reflected_credentials_in_input_are_not_persisted(self):
        value=json.loads(self.plan.read_text());value['source_reference']=SECRET;self.plan.write_text(json.dumps(value))
        self.assertEqual(self.call('start',str(self.plan)).returncode,2)
        self.assertFalse((self.root/'.runtime/protected/public/inbox').exists())

    def test_process_identity_mismatch_refuses_signal(self):
        self.assertEqual(self.call('start',str(self.plan)).returncode,0);self.wait_started()
        path=self.root/'.runtime/protected/public/market-stream/process.json'
        original=path.read_bytes();state=json.loads(original);state['process_identity']['start_ticks']='0';path.write_text(json.dumps(state))
        self.assertEqual(self.call('stop').returncode,2)
        path.write_bytes(original);self.assertEqual(self.call('stop').returncode,0)

    def test_close_requires_exact_identity_and_never_refunds(self):
        self.assertEqual(self.call('close','bad;command').returncode,2)
        result=self.call('close','a'*64);self.assertEqual(result.returncode,0,result.stderr)
        self.assertFalse(json.loads(result.stdout)['allowance_refunded'])

    def test_other_pid_namespace_cannot_hide_and_reset_existing_recorder(self):
        self.assertEqual(self.call('start',str(self.plan)).returncode,0);self.wait_started()
        path=self.root/'.runtime/protected/public/market-stream/process.json'
        original=path.read_bytes();state=json.loads(original);state['pid_namespace']='pid:[synthetic-other-namespace]';path.write_text(json.dumps(state))
        for operation in ['status','stop','reset']:
            self.assertEqual(self.call(operation).returncode,2)
        self.assertTrue(path.exists())
        path.write_bytes(original);self.assertEqual(self.call('stop').returncode,0)

if __name__=='__main__':unittest.main()
