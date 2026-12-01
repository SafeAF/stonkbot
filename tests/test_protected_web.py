#!/usr/bin/env python3
"""Synthetic identity, lifecycle and isolation checks; no real keys or bars."""
import contextlib
import hashlib
import importlib.machinery
import importlib.util
import io
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import types
import unittest
from unittest import mock

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/kerrco-protected"
LOADER = importlib.machinery.SourceFileLoader("protected_web_test", str(SCRIPT))
SPEC = importlib.util.spec_from_loader(LOADER.name, LOADER)
runtime = importlib.util.module_from_spec(SPEC)
LOADER.exec_module(runtime)


class ProtectedWebTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.base = Path(self.temp.name)
        self.base.chmod(0o700)
        patch = mock.patch.object(runtime, "BASE", self.base)
        patch.start()
        self.addCleanup(patch.stop)

    def receipt(self, port=8788):
        return {"schema": "protected-web-process/1", "pid": 55555, "start_time": 12345,
                "port": port, "started_at": 1000}

    def row(self, receipt=None):
        receipt = receipt or self.receipt()
        return {"pid": receipt["pid"], "ppid": 1, "start_time": receipt["start_time"],
                "uid": os.getuid(), "state": "S", "argv": runtime.web_argv(receipt["port"])}

    def test_exact_parent_identity_rejects_pid_reuse_and_argument_changes(self):
        receipt = self.receipt()
        for changes in ({"start_time": 12346}, {"uid": os.getuid() + 1},
                        {"argv": ["python", "unrelated"]},
                        {"argv": runtime.web_argv(8789)}):
            with self.subTest(changes=changes), mock.patch.object(runtime, "proc_info", return_value={**self.row(), **changes}):
                self.assertEqual(runtime.web_identity(receipt), "identity_mismatch")
        with mock.patch.object(runtime, "proc_info", return_value=self.row()):
            self.assertEqual(runtime.web_identity(receipt), "running")
        with mock.patch.object(runtime, "proc_info", return_value=None):
            self.assertEqual(runtime.web_identity(receipt), "stopped")
        with mock.patch.object(runtime, "proc_info", return_value={**self.row(), "state": "Z"}):
            self.assertEqual(runtime.web_identity(receipt), "stopped")

    def test_proc_parser_reads_actual_start_identity(self):
        row = runtime.proc_info(os.getpid())
        self.assertEqual(row["pid"], os.getpid())
        self.assertEqual(row["uid"], os.getuid())
        self.assertGreater(row["start_time"], 0)
        self.assertTrue(row["argv"])
        self.assertIsNone(runtime.proc_info(-1))

    def test_owner_only_receipt_and_no_follow_files(self):
        receipt = self.receipt()
        runtime.write_web_receipt(receipt)
        self.assertEqual(runtime.read_web_receipt(), receipt)
        path = self.base / runtime.WEB_RECEIPT
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        path.chmod(0o644)
        with self.assertRaises(SystemExit): runtime.read_web_receipt()
        path.unlink()
        target = self.base / "target"
        target.write_text("unchanged")
        path.symlink_to(target)
        with self.assertRaises(OSError): runtime.read_web_receipt()
        self.assertEqual(target.read_text(), "unchanged")

    def test_receipt_rejects_unbounded_or_malformed_identity(self):
        for change in ({"pid": True}, {"start_time": 0}, {"port": 0}, {"port": 8788.5}, {"extra": "x"}):
            with self.subTest(change=change):
                path = self.base / runtime.WEB_RECEIPT
                path.write_text(json.dumps({**self.receipt(), **change}))
                path.chmod(0o600)
                with self.assertRaises(SystemExit): runtime.read_web_receipt()
        path.write_text("x" * 4097)
        with self.assertRaises(SystemExit): runtime.read_web_receipt()

    def test_stale_or_foreign_receipt_never_signals_an_unrelated_pid(self):
        runtime.write_web_receipt(self.receipt())
        with mock.patch.object(runtime, "web_identity", return_value="identity_mismatch"), mock.patch.object(runtime.os, "kill") as kill:
            with self.assertRaises(SystemExit): runtime.stop_web_locked()
            kill.assert_not_called()
        self.assertTrue((self.base / runtime.WEB_RECEIPT).exists())
        with mock.patch.object(runtime, "web_identity", return_value="stopped"), mock.patch.object(runtime.os, "kill") as kill:
            runtime.stop_web_locked()
            kill.assert_not_called()
        self.assertFalse((self.base / runtime.WEB_RECEIPT).exists())

    def test_verified_interrupt_and_descendant_term_cleanup_are_bounded(self):
        receipt = self.receipt()
        runtime.write_web_receipt(receipt)
        child = {"pid": 55556, "start_time": 555, "uid": os.getuid(), "argv": ["synthetic-child"]}
        alive = {receipt["pid"]: True, child["pid"]: True}
        def send(pid, sig):
            if sig == signal.SIGTERM: alive[pid] = False
        ticks = iter(range(100))
        with mock.patch.object(runtime, "web_identity", side_effect=lambda _: "running" if alive[receipt["pid"]] else "stopped"), \
             mock.patch.object(runtime, "descendants", return_value=[child]), \
             mock.patch.object(runtime, "same_process", side_effect=lambda _: alive[child["pid"]]), \
             mock.patch.object(runtime.os, "kill", side_effect=send) as kill, \
             mock.patch.object(runtime.time, "monotonic", side_effect=lambda: next(ticks)), \
             mock.patch.object(runtime.time, "sleep"):
            runtime.stop_web_locked()
        self.assertEqual(kill.call_args_list, [mock.call(receipt["pid"], signal.SIGINT), mock.call(receipt["pid"], signal.SIGTERM), mock.call(child["pid"], signal.SIGTERM)])
        self.assertFalse((self.base / runtime.WEB_RECEIPT).exists())

    def test_web_start_fixed_command_clean_environment_and_private_log(self):
        child = types.SimpleNamespace(pid=55555, poll=lambda: None)
        with mock.patch.object(runtime, "web_lock", side_effect=contextlib.nullcontext), \
             mock.patch.object(runtime, "start") as start, mock.patch.object(runtime, "verify_base"), \
             mock.patch.object(runtime, "web_health", side_effect=[False, True, True]), \
             mock.patch.object(runtime, "proc_info", return_value=self.row()), \
             mock.patch.object(runtime.subprocess, "Popen", return_value=child) as launch, \
             mock.patch.dict(os.environ, {"ALPACA_SECRET_KEY": "SYNTHETIC-SECRET", "BASH_ENV": "/untrusted"}), \
             contextlib.redirect_stdout(io.StringIO()) as output:
            runtime.web_start(8788)
        start.assert_called_once()
        self.assertEqual(launch.call_args.args[0], runtime.web_argv(8788))
        self.assertTrue(launch.call_args.kwargs["start_new_session"])
        self.assertEqual(set(launch.call_args.kwargs["env"]), {"PATH", "LANG", "HOME", "TMPDIR"})
        self.assertEqual((self.base / "web.log").stat().st_mode & 0o777, 0o600)
        self.assertEqual(json.loads(output.getvalue())["web"]["url"], "http://127.0.0.1:8788")
        self.assertNotIn("SYNTHETIC-SECRET", output.getvalue())

    def test_existing_web_is_idempotent_and_port_change_is_refused(self):
        runtime.write_web_receipt(self.receipt())
        with mock.patch.object(runtime, "web_lock", side_effect=contextlib.nullcontext), \
             mock.patch.object(runtime, "web_identity", return_value="running"), \
             mock.patch.object(runtime, "web_health", return_value=True), \
             mock.patch.object(runtime.subprocess, "Popen") as launch, contextlib.redirect_stdout(io.StringIO()):
            runtime.web_start(8788)
            with self.assertRaises(SystemExit): runtime.web_start(8789)
        launch.assert_not_called()

    def test_health_requires_exact_safe_json_over_fixed_loopback_get(self):
        for status, body, content, expected in (
            (200, b'{"ok":true,"live_enabled":false}', "application/json", True),
            (200, b'{"ok":true,"live_enabled":true}', "application/json", False),
            (200, b'{"ok":true,"live_enabled":false}', "text/html", False),
            (500, b'{}', "application/json", False),
            (200, b'x' * 4097, "application/json", False),
        ):
            response = mock.Mock(status=status)
            response.read.return_value = body
            response.getheader.return_value = content
            connection = mock.Mock()
            connection.getresponse.return_value = response
            with self.subTest(body=body[:40]), mock.patch.object(runtime.http.client, "HTTPConnection", return_value=connection) as client:
                self.assertEqual(runtime.web_health(8788), expected)
            client.assert_called_once_with("127.0.0.1", 8788, timeout=1)
            connection.request.assert_called_once_with("GET", "/health", headers={"Host": "127.0.0.1:8788"})

    def test_operator_public_artifacts_are_readonly_and_credentials_stay_in_memfd(self):
        binary = b"synthetic installed runner"
        digest = hashlib.sha256(binary).hexdigest()
        (self.base / "bin").mkdir()
        executable = self.base / "bin" / digest
        executable.write_bytes(binary)
        executable.chmod(0o500)
        (self.base / "INSTALL.json").write_text(json.dumps({"binary_sha256": digest}))
        seen = []
        def inspect(argv, **kwargs):
            self.assertNotIn("SYNTHETIC-PASSWORD", " ".join(argv))
            fd = kwargs["pass_fds"][0]
            os.lseek(fd, 0, os.SEEK_SET)
            seen.append(os.read(fd, 65536).decode().split("\0"))
            return types.SimpleNamespace(returncode=0)
        with mock.patch.object(runtime, "verify_base"), mock.patch.object(runtime, "env", return_value={"PGPASSWORD": "SYNTHETIC-PASSWORD"}), \
             mock.patch.object(runtime.subprocess, "run", side_effect=inspect):
            self.assertEqual(runtime.sandbox("operator", ["status"]), 0)
        index = seen[0].index("/research-state")
        self.assertEqual(seen[0][index-2:index], ["--ro-bind", str(self.base / "public/state")])
        self.assertIn("SYNTHETIC-PASSWORD", seen[0])
        self.assertIn("/inbox", seen[0])

    def test_stop_orders_verified_web_before_postgresql(self):
        order = []
        with mock.patch.object(runtime.sys, "argv", [str(SCRIPT), "stop"]), mock.patch.object(runtime, "verify_identity"), \
             mock.patch.object(runtime, "web_lock", side_effect=contextlib.nullcontext), \
             mock.patch.object(runtime, "stop_web_locked", side_effect=lambda: order.append("web")), \
             mock.patch.object(runtime, "PGDATA", self.base), mock.patch.object(runtime, "running", return_value=True), \
             mock.patch.object(runtime.subprocess, "run", side_effect=lambda *a, **k: order.append("postgres")):
            (self.base / "PG_VERSION").write_text("15")
            runtime.main()
        self.assertEqual(order, ["web", "postgres"])

    def test_port_bounds_and_unknown_web_start_flags(self):
        self.assertEqual(runtime.port_number("8788"), 8788)
        for bad in (0, 1023, 65536, True, "0.0.0.0:8788", "8788.5"):
            with self.subTest(bad=bad), self.assertRaises(Exception): runtime.port_number(bad)
        with mock.patch.object(sys, "argv", [str(SCRIPT), "web-start", "--host", "0.0.0.0"]), \
             mock.patch.object(runtime, "web_start") as start, contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit): runtime.main()
            start.assert_not_called()


if __name__ == "__main__":
    unittest.main()
