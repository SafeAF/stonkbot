#!/usr/bin/env python3
"""Offline paper-wrapper controls. Every key below is synthetic."""
import contextlib
import importlib.machinery
import importlib.util
import io
import os
from pathlib import Path
import tempfile
import types
import unittest
from unittest import mock

SCRIPT=Path(__file__).resolve().parents[1]/"scripts/kerrco-broker"
loader=importlib.machinery.SourceFileLoader("broker_launcher_test",str(SCRIPT))
spec=importlib.util.spec_from_loader(loader.name,loader)
launcher=importlib.util.module_from_spec(spec)
loader.exec_module(launcher)
KEY="OFFLINE_SYNTHETIC_BROKER_KEY"
SECRET="OFFLINE_SYNTHETIC_BROKER_SECRET"


class BrokerLauncherTest(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name)
        self.credentials=self.root/"credentials"
        self.credentials.write_text(f"export ALPACA_API_KEY={KEY}\nexport ALPACA_SECRET_KEY='{SECRET}'\n")
        self.credentials.chmod(0o600)
        patch=mock.patch.object(launcher,"ROOT",self.root)
        patch.start()
        self.addCleanup(patch.stop)
        patch=mock.patch.dict(os.environ,{},clear=True)
        patch.start()
        self.addCleanup(patch.stop)

    def main(self,args):
        return launcher.main(["--credentials-file",str(self.credentials),*args])

    def action(self,operation="send",enabled=True):
        args=[operation,"a"*64]
        if operation!="activate":
            args.append("kq-fixture")
        args.extend(["--expected-version","2","--event-id","event-a","--account","account-a"])
        if enabled:
            args.append("--enable-paper-trading" if operation=="activate" else "--enable-paper-orders")
        return args

    def test_check_has_no_dispatch_or_credential_output(self):
        out=io.StringIO()
        with mock.patch.object(launcher,"dispatch") as run,contextlib.redirect_stdout(out):
            self.assertEqual(self.main(["check"]),0)
        run.assert_not_called()
        self.assertNotIn(KEY,out.getvalue())
        self.assertNotIn(SECRET,out.getvalue())
        self.assertIn('"orders_submitted": 0',out.getvalue())

    def test_read_only_fixed_commands_keep_secrets_out_of_arguments(self):
        for args,expected in [(["read","account"],["execution","broker-read","account"]),(["read","asset","SPY"],["execution","broker-read","asset","SPY"]),(["read","order","kq-fixture"],["execution","broker-read","order","kq-fixture"])]:
            with mock.patch.object(launcher,"dispatch",return_value=0) as run:
                self.assertEqual(self.main(args),0)
                native,secrets,timeout=run.call_args.args
                self.assertEqual(native,expected)
                self.assertNotIn(KEY," ".join(native))
                self.assertNotIn(SECRET," ".join(native))
                self.assertEqual(secrets,{"APCA_API_KEY_ID":KEY,"APCA_API_SECRET_KEY":SECRET})
                self.assertEqual(timeout,120)

    def test_mutations_require_explicit_flag_before_credentials_are_read(self):
        for operation in ("activate","send","cancel"):
            with mock.patch.object(launcher.literal,"credentials") as read, self.assertRaises(launcher.SafeError):
                self.main(self.action(operation,False))
            read.assert_not_called()

    def test_flags_preserve_exact_account_version_and_current_time(self):
        with mock.patch.object(launcher.time,"time",return_value=123),mock.patch.object(launcher,"dispatch",return_value=0) as run:
            self.assertEqual(self.main(self.action()),0)
        argv=run.call_args.args[0]
        self.assertEqual(argv[:4],["execution","send","a"*64,"kq-fixture"])
        self.assertEqual(argv[argv.index("--confirm-account")+1],"account-a")
        self.assertEqual(argv[argv.index("--at")+1],"123")
        self.assertEqual(argv[argv.index("--expected-version")+1],"2")

    def test_shell_arguments_invalid_symbols_and_non_digest_lanes_are_denied(self):
        for args in (["read","asset","SPY;touch /tmp/bad"],["read","order","$(whoami)"],["read","asset","../SPY"]):
            with self.assertRaises(launcher.SafeError):
                self.main(args)
        args=self.action()
        args[1]="not-a-digest"
        with self.assertRaises(launcher.SafeError):
            self.main(args)

    def test_negative_version_and_infinite_timeout_are_denied(self):
        args=self.action()
        args[args.index("--expected-version")+1]="-1"
        with self.assertRaises(launcher.SafeError):
            self.main(args)
        with self.assertRaises(launcher.SafeError):
            self.main(["--timeout-seconds","1201","check"])

    def test_literal_parser_never_sources_unrelated_shell(self):
        marker=self.root/"executed"
        with self.credentials.open("a") as stream:
            stream.write(f"touch {marker}\nexport UNRELATED=$(touch {marker})\n")
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(self.main(["check"]),0)
        self.assertFalse(marker.exists())

    def test_unsafe_credential_permissions_are_rejected(self):
        self.credentials.chmod(0o644)
        with self.assertRaises(launcher.SafeError):
            self.main(["check"])

    def fake_wrapper(self,body):
        scripts=self.root/"scripts"
        scripts.mkdir()
        script=scripts/"kerrco-protected"
        script.write_text("#!/usr/bin/python3\n"+body)
        script.chmod(0o700)

    def test_actual_child_output_is_redacted(self):
        self.fake_wrapper("import os,sys\nprint(os.environ['APCA_API_KEY_ID'])\nprint(os.environ['APCA_API_SECRET_KEY'],file=sys.stderr)\n")
        out,err=io.StringIO(),io.StringIO()
        with contextlib.redirect_stdout(out),contextlib.redirect_stderr(err):
            self.assertEqual(launcher.dispatch(["execution","broker-read","account"],{"APCA_API_KEY_ID":KEY,"APCA_API_SECRET_KEY":SECRET},2),0)
        self.assertNotIn(KEY,out.getvalue())
        self.assertNotIn(SECRET,err.getvalue())
        self.assertIn("[REDACTED]",out.getvalue())
        self.assertIn("[REDACTED]",err.getvalue())

    def test_actual_timeout_terminates_child(self):
        self.fake_wrapper("import time\ntime.sleep(30)\n")
        with self.assertRaises(launcher.SafeError):
            launcher.dispatch(["execution","broker-read","account"],{},0.05)

    def test_no_live_route_or_arbitrary_program(self):
        with contextlib.redirect_stderr(io.StringIO()):
            for args in (["live"],["read","https://live.example"],["run","/bin/sh"]):
                with self.assertRaises(SystemExit):
                    self.main(args)

    def test_finite_poll_uses_exact_staged_marks_and_original_identity(self):
        args=["poll-fills","a"*64,"2026-01-01T00:00:00Z","2026-01-02T00:00:00Z","/inbox/marks.json","--fee-micros","10000","--expected-version","5","--event-id","poll-a","--account","account-a","--resolve-client-order-id","kq-original"]
        with mock.patch.object(launcher,"dispatch",return_value=0) as run:
            self.assertEqual(self.main(args),0)
        native=run.call_args.args[0]
        self.assertEqual(native[:3],["execution","poll-fills","a"*64])
        self.assertIn("/inbox/marks.json",native)
        self.assertIn("kq-original",native)
        self.assertNotIn("--enable-paper-orders",native)
        args[4]="/inbox/../secret.json"
        with mock.patch.object(launcher.literal,"credentials") as read,self.assertRaises(launcher.SafeError):
            self.main(args)
        read.assert_not_called()

    def test_recovery_has_no_order_flag_and_binds_exact_checkpoint(self):
        args=["recover-paper","a"*64,"/inbox/recovery.json","--expected-version","7","--event-id","recovery-1","--account","account-a","--resume","b"*64]
        with mock.patch.object(launcher,"dispatch",return_value=0) as run:
            self.assertEqual(self.main(args),0)
        native=run.call_args.args[0]
        self.assertEqual(native[:4],["execution","recover-paper","a"*64,"/inbox/recovery.json"])
        self.assertEqual(native[native.index("--resume")+1],"b"*64)
        self.assertNotIn("--enable-paper-orders",native)
        self.assertNotIn("--enable-paper-trading",native)
        for field,value in [(2,"/inbox/../escape.json"),(6,"x"*41),(10,"not-a-digest")]:
            changed=args.copy();changed[field]=value
            with mock.patch.object(launcher.literal,"credentials") as read,self.assertRaises(launcher.SafeError):
                self.main(changed)
            read.assert_not_called()


if __name__=="__main__":
    unittest.main()
