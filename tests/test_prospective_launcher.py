#!/usr/bin/env python3
"""Actual child lifecycle with a synthetic launcher; no database or network."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[1]


class ProspectiveLauncherTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        scripts = self.root / 'scripts'
        scripts.mkdir()
        for name in ('kerrco-prospective', 'kerrco-alpaca'):
            shutil.copy2(ROOT / 'scripts' / name, scripts / name)
        protected = self.root / '.runtime/protected'
        protected.mkdir(parents=True, mode=0o700)
        protected.parent.chmod(0o700)
        (protected / 'FORMAT').write_text('kerrco-protected/1\n')
        self.base = protected / 'public/prospective-paper'
        fake = scripts / 'kerrco-protected'
        fake.write_text('''#!/usr/bin/python3
import json,os,sys,time
from pathlib import Path
root=Path(__file__).resolve().parent.parent
assert sys.argv[1:3]==['research','prospective']
assert not any('KEY' in k or 'SECRET' in k for k in os.environ)
op=sys.argv[3]
if op in ('status','register'):print(json.dumps({'plan_id':'a'*64,'metadata_only':True}))
elif op=='stop':
 (root/'terminated').touch()
 print(json.dumps({'stopped':True,'holdings_preserved':True}))
elif op=='run':
 (root/'started').touch()
 time.sleep(30)
else:sys.exit(2)
''')
        fake.chmod(0o700)
        self.script = scripts / 'kerrco-prospective'
        self.addCleanup(self.cleanup_process)

    def call(self, *args):
        return subprocess.run(['/usr/bin/python3', str(self.script), *args],
                              env={'PATH': '/usr/bin:/bin', 'HOME': str(self.root),
                                   'ALPACA_API_KEY': 'SHOULD_NOT_PROPAGATE',
                                   'LANG': 'C.UTF-8'},
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=15)

    def start(self):
        result = self.call('start', 'a' * 64, '--max-ticks', '10',
                           '--max-wall-seconds', '60', '--poll-seconds', '1')
        self.assertEqual(result.returncode, 0, result.stderr)
        for _ in range(200):
            if (self.root / 'started').exists():
                return
            time.sleep(0.01)
        self.fail('synthetic child did not start')

    def cleanup_process(self):
        if (self.base / 'process.json').exists():
            self.call('stop')

    def test_stop_restart_reset_preserve_durable_plan(self):
        self.start()
        self.assertTrue(json.loads(self.call('status').stdout)['managed_process_running'])
        self.assertEqual(self.call('reset').returncode, 2)
        self.assertEqual(self.call('terminate', 'a' * 64).returncode, 2)
        self.assertEqual(self.call('stop').returncode, 0)
        self.assertFalse((self.root / 'terminated').exists())
        self.start()
        self.assertEqual(self.call('stop').returncode, 0)
        self.assertEqual(self.call('reset').returncode, 0)
        self.assertTrue(list(self.base.glob('process-*.json')))
        self.assertFalse((self.root / 'terminated').exists())

    def test_permanent_freeze_is_explicit(self):
        self.assertEqual(self.call('terminate', 'a' * 64).returncode, 0)
        self.assertTrue((self.root / 'terminated').exists())

    def test_duplicate_start_and_identity_mismatch_fail_closed(self):
        self.start()
        self.assertEqual(self.call('start', 'b' * 64, '--max-ticks', '1',
                                   '--max-wall-seconds', '1').returncode, 2)
        path = self.base / 'process.json'
        original = path.read_bytes()
        value = json.loads(original)
        value['process_identity']['start_ticks'] = '0'
        path.write_text(json.dumps(value))
        self.assertEqual(self.call('stop').returncode, 2)
        path.write_bytes(original)
        self.assertEqual(self.call('stop').returncode, 0)

    def test_bounds_and_credential_fields_rejected_before_launch(self):
        self.assertEqual(self.call('start', 'a' * 64, '--max-ticks', '101',
                                   '--max-wall-seconds', '1').returncode, 2)
        path = self.root / 'request.json'
        path.write_text(json.dumps({'schema': 'prospective-paper-request/1',
                                    'API_KEY': 'synthetic'}))
        self.assertEqual(self.call('register', str(path)).returncode, 2)
        self.assertFalse((self.root / 'started').exists())


if __name__ == '__main__':
    unittest.main()
