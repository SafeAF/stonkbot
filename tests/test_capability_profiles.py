#!/usr/bin/env python3
"""Synthetic sandbox argument audit; actual SCRAM probes run separately."""
import hashlib
import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import types
import unittest
from unittest import mock

loader=importlib.machinery.SourceFileLoader('capability_runtime',str(Path(__file__).resolve().parents[1]/'scripts/kerrco-protected'))
spec=importlib.util.spec_from_loader(loader.name,loader)
runtime=importlib.util.module_from_spec(spec)
loader.exec_module(runtime)

class Capabilities(unittest.TestCase):
    def test_protected_invisible_server_lock_prevents_duplicate_start(self):
        with tempfile.TemporaryDirectory() as directory:
            data=Path(directory);lock=data/'postmaster.pid';lock.write_text('synthetic-host-pid\n')
            with mock.patch.object(runtime,'PGDATA',data),mock.patch.object(runtime,'verify_identity'),mock.patch.object(runtime,'running',return_value=False),mock.patch.object(runtime.subprocess,'run')as start:
                with self.assertRaisesRegex(SystemExit,'lock exists but process is not visible'):runtime.start()
                start.assert_not_called()
            self.assertEqual(lock.read_text(),'synthetic-host-pid\n')

    def test_local_invisible_server_lock_prevents_duplicate_start(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);(root/'scripts').mkdir()
            script=root/'scripts/kerrco-local'
            shutil.copyfile(Path(__file__).resolve().parents[1]/'scripts/kerrco-local',script)
            data=root/'.runtime/test/postgres';data.mkdir(parents=True)
            (data/'PG_VERSION').write_text('15\n');lock=data/'postmaster.pid';lock.write_text('synthetic-host-pid\n')
            binary=root/'.cache/postgres/usr/lib/postgresql/15/bin';binary.mkdir(parents=True)
            (binary/'initdb').write_text('#!/bin/sh\nexit 99\n');(binary/'initdb').chmod(0o700)
            (binary/'pg_ctl').write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$CALLS"\nexit 1\n');(binary/'pg_ctl').chmod(0o700)
            calls=root/'calls'
            result=subprocess.run(['/bin/bash',str(script),'db-start'],env={'PATH':'/usr/bin:/bin','KERRCO_PROFILE':'test','CALLS':str(calls)},capture_output=True,text=True,timeout=10)
            self.assertNotEqual(result.returncode,0)
            self.assertIn('lock exists but its process is not visible',result.stderr)
            self.assertEqual(calls.read_text().splitlines(),['-D '+str(data)+' status'])
            self.assertEqual(lock.read_text(),'synthetic-host-pid\n')

    def test_credentials_are_exclusive_and_explicit(self):
        self.assertEqual(runtime.credential_names('research'),[])
        for role in ['source','operator','validator','web']:
            self.assertEqual(runtime.credential_names(role),[])
        self.assertEqual(set(runtime.credential_names('model')),{'OPENAI_API_KEY','XAI_API_KEY','KERRCO_ENABLE_MODEL_PROVIDER'})
        self.assertNotIn('MASSIVE_API_KEY',runtime.credential_names('broker'))
        self.assertEqual(set(runtime.credential_names('live-broker')),{'KERRCO_LIVE_ALPACA_API_KEY','KERRCO_LIVE_ALPACA_SECRET_KEY'})
        self.assertNotIn('OPENAI_API_KEY',runtime.credential_names('ingest'))

    def test_separate_mounts_secrets_and_anonymous_argument_transport(self):
        with tempfile.TemporaryDirectory() as directory:
            base=Path(directory);(base/'bin').mkdir()
            blob=b'synthetic executable';digest=hashlib.sha256(blob).hexdigest()
            binary=base/'bin'/digest;binary.write_bytes(blob);binary.chmod(0o500)
            (base/'INSTALL.json').write_text(json.dumps({'binary_sha256':digest}))
            allkeys={key:'SYNTHETIC-'+key for role in ['ingest','model','broker','live-broker'] for key in runtime.credential_names(role)}
            captures=[]
            def launch(command,**kwargs):
                self.assertNotIn('SYNTHETIC',repr(command))
                fd=kwargs['pass_fds'][0]
                os.lseek(fd,0,os.SEEK_SET)
                values=os.read(fd,1024*1024).decode().split('\0')
                captures.append(values)
                self.assertEqual(kwargs['env'],{'PATH':'/usr/bin:/bin','LANG':'C.UTF-8'})
                return types.SimpleNamespace(returncode=0)
            with mock.patch.object(runtime,'BASE',base),mock.patch.object(runtime,'verify_base'),mock.patch.object(runtime,'env',return_value={'PGPASSWORD':'SYNTHETIC-DB'}),mock.patch.object(runtime.subprocess,'run',side_effect=launch),mock.patch.dict(os.environ,allkeys):
                for role,tree in [('broker','execution'),('live-broker','execution'),('model','model'),('source','source'),('research','public'),('ingest','public'),('operator','private')]:
                    self.assertEqual(runtime.sandbox(role,['status']),0)
                    values=captures[-1]
                    expected_state=base/'private/state/operator-store' if role=='operator'else base/tree/'state'
                    self.assertIn(str(expected_state),values)
                    for key,value in allkeys.items():
                        self.assertEqual(value in values,key in runtime.credential_names(role))
                    if role in ['broker','live-broker','model','source']:
                        self.assertNotIn(str(base/'public/state'),values)
                        self.assertNotIn(str(base/'private/state'),values)
                    self.assertEqual('--share-net' in values,role in ['broker','live-broker','model','source','ingest'])
                    if role=='operator':
                        self.assertIn('/research-state',values)
                        self.assertIn('/execution-state',values)

    def test_global_runner_selection_remains_validator_only(self):
        with mock.patch.object(runtime,'verify_base'),mock.patch.object(Path,'read_text',return_value='{"binary_sha256":"'+'a'*64+'"}'):
            with self.assertRaises(SystemExit):runtime.sandbox('broker',['status'],selected_runner='a'*64)

    def test_capability_cannot_redirect_database_or_state(self):
        with mock.patch.object(runtime,'verify_base'):
            for role in ['research','validator','operator','web','ingest','broker','live-broker','model','source']:
                for args in [['--database-url','postgresql://untrusted.invalid/foreign','status'],['--database-url=postgresql://untrusted.invalid/foreign','status'],['--state-dir','/tmp/foreign','status'],['--state-dir=/tmp/foreign','status']]:
                    with self.assertRaisesRegex(SystemExit,'fixed by the selected capability'):runtime.sandbox(role,args)

if __name__=='__main__':unittest.main()
