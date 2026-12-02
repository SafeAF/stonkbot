#!/usr/bin/env python3
"""Offline path, artifact and runner integrity controls; no database/provider."""
import gzip
import hashlib
import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import tempfile
import unittest
ROOT=Path(__file__).resolve().parent.parent
loader=importlib.machinery.SourceFileLoader('protected_backup_test',str(ROOT/'scripts/kerrco-protected-backup'))
spec=importlib.util.spec_from_loader(loader.name,loader)
b=importlib.util.module_from_spec(spec);loader.exec_module(b)

class ProtectedBackupTest(unittest.TestCase):
 def test_strict_names_and_paths(self):
  for name in ('../x','X','a/b','', 'x'*81):
   with self.assertRaises(Exception):b.slug(name)
  self.assertEqual(b.slug('private-proof_1'),'private-proof_1')
  for name in ('/etc/passwd','files/../../secrets','files/../x','secrets/admin.password','files//x'):
   with self.assertRaises(RuntimeError):b.safe_relative(name)
 def test_selected_trees_exclude_credentials_and_backups(self):
  with tempfile.TemporaryDirectory()as temp:
   root=Path(temp);base=root/'base';stage=root/'stage';base.mkdir();stage.mkdir()
   for path,value in [('FORMAT','fixture'),('public/state/objects/a','data'),('private/inbox/review.json','review'),('secrets/admin.password','never-copy'),('private/backups/old/registry.dump','never-copy'),('postgres/global/pg_authid','never-copy')]:
    p=base/path;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(value)
   files,missing=b.copy_selected(base,stage)
   self.assertEqual(len(files),3);self.assertFalse((stage/'files/secrets').exists());self.assertFalse((stage/'files/private/backups').exists());self.assertIn('execution/state',missing)
 def test_symlink_and_hardlink_rejected(self):
  with tempfile.TemporaryDirectory()as temp:
   root=Path(temp);base=root/'base';stage=root/'stage';(base/'public/state').mkdir(parents=True);stage.mkdir();target=root/'secret';target.write_text('secret');(base/'public/state/link').symlink_to(target)
   with self.assertRaises(RuntimeError):b.copy_selected(base,stage)
   hard=root/'hard';os.link(target,hard)
   with self.assertRaises(RuntimeError):b.regular(hard)
 def test_compressed_runner_identity_and_tamper(self):
  with tempfile.TemporaryDirectory()as temp:
   root=Path(temp);base=root/'base';stage=root/'stage';(base/'bin').mkdir(parents=True);stage.mkdir();blob=b'immutable runner fixture';digest=hashlib.sha256(blob).hexdigest();runner=base/'bin'/digest;runner.write_bytes(blob);runner.chmod(0o500)
   runners=b.compress_runners(base,stage);self.assertEqual(len(runners),1);self.assertEqual(gzip.decompress((stage/'runners'/f'{digest}.gz').read_bytes()),blob)
   (stage/'registry.dump').write_bytes(b'fixture dump');package={'schema':b.MARKER,'database':'kerrco_quant_protected','registry_sha256':b.sha(stage/'registry.dump'),'files':{},'runners':runners,'live_eligible':False};b.write_json(stage/'PACKAGE.json',package);b.verify_package(stage)
   (stage/'registry.dump').write_bytes(b'tampered')
   with self.assertRaises(RuntimeError):b.verify_package(stage)
 def test_identifier_quoting(self):
  self.assertEqual(b.quote_identifier('odd"table'),'"odd""table"')

if __name__=='__main__':unittest.main()
