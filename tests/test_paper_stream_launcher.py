#!/usr/bin/env python3
"""Synthetic offline controls for the private PAPER observation wrapper."""
import contextlib
import importlib.machinery
import importlib.util
import io
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest import mock

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/kerrco-paper-stream"
loader = importlib.machinery.SourceFileLoader("paper_stream_launcher_test", str(SCRIPT))
spec = importlib.util.spec_from_loader(loader.name, loader)
launcher = importlib.util.module_from_spec(spec)
loader.exec_module(launcher)
KEY, SECRET = "SYNTHETIC_PAPER_STREAM_KEY", "SYNTHETIC_PAPER_STREAM_SECRET"


class PaperStreamLauncherTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for module in (launcher, launcher.broker, launcher.literal):
            patch = mock.patch.object(module, "ROOT", self.root)
            patch.start()
            self.addCleanup(patch.stop)
        patch = mock.patch.dict(os.environ, {}, clear=True)
        patch.start()
        self.addCleanup(patch.stop)
        self.credentials = self.root / "synthetic-credentials"
        self.credentials.write_text(f"export ALPACA_API_KEY='{KEY}'\nexport ALPACA_SECRET_KEY='{SECRET}'\n")
        self.credentials.chmod(0o600)
        base = self.root / ".runtime/protected"
        base.mkdir(parents=True, mode=0o700)
        (self.root / ".runtime").chmod(0o700)
        (base / "FORMAT").write_text("kerrco-protected/1\n")
        self.plan = self.root / "synthetic-plan.json"
        value = dict(schema="paper-stream-plan/1", lane_id="a" * 64, account_id="synthetic-account", bundle_id="b" * 64,
                     build_hash="c" * 64, not_before=100, expires_at=200, max_connections=1, max_wall_seconds=5,
                     max_frames=10, max_frame_bytes=1024, max_total_bytes=4096, maximum_idle_seconds=1,
                     minimum_interval_seconds=1, predecessor_plan_id=None,
                     license=dict(source="owned synthetic", reference="offline fixture", permitted_use="testing",
                                  storage_permitted=True, research_permitted=True, ai_use_permitted=False,
                                  redistribution_permitted=False, expires_at=200))
        self.plan.write_text(json.dumps(value))

    def main(self, args):
        return launcher.main(["--credentials-file", str(self.credentials), *args])

    def test_check_parses_literals_without_dispatch_or_disclosure(self):
        out = io.StringIO()
        with mock.patch.object(launcher, "dispatch") as run, contextlib.redirect_stdout(out):
            self.assertEqual(self.main(["check"]), 0)
        run.assert_not_called()
        self.assertNotIn(KEY, out.getvalue())
        self.assertNotIn(SECRET, out.getvalue())
        self.assertIn('"provider_requests": 0', out.getvalue())

    def test_metadata_commands_never_read_or_pass_credentials(self):
        for args, native in [(["status"], ["paper-stream", "status"]),
                             (["close", "d" * 64], ["paper-stream", "close", "d" * 64]),
                             (["link-recovery", "a" * 64, "e" * 64], ["paper-stream", "link-recovery", "a" * 64, "e" * 64])]:
            with mock.patch.object(launcher.literal, "credentials") as read, mock.patch.object(launcher, "dispatch", return_value=0) as run:
                self.assertEqual(self.main(args), 0)
            read.assert_not_called()
            self.assertEqual(run.call_args.args, (native, {}, 120))

    def test_plan_staging_is_private_immutable_and_has_no_key_read(self):
        with mock.patch.object(launcher.literal, "credentials") as read, mock.patch.object(launcher, "dispatch", return_value=0) as run:
            self.assertEqual(self.main(["register", str(self.plan)]), 0)
            first = run.call_args.args
            self.assertEqual(self.main(["register", str(self.plan)]), 0)
            self.assertEqual(run.call_args.args, first)
        read.assert_not_called()
        path = self.root / ".runtime/protected/execution/inbox" / Path(first[0][2]).name
        self.assertTrue(path.is_file())
        self.assertEqual(path.stat().st_mode & 0o777, 0o400)
        self.assertFalse((self.root / ".runtime/protected/public").exists())
        self.assertEqual(json.loads(path.read_text())["account_id"], "synthetic-account")

    def test_capture_only_passes_explicit_paper_identity_with_secret_environment(self):
        with mock.patch.object(launcher, "dispatch", return_value=0) as run:
            self.assertEqual(self.main(["capture", "a" * 64, "--account", "synthetic-account"]), 0)
        native, secrets, timeout = run.call_args.args
        self.assertEqual(native, ["paper-stream", "capture", "a" * 64, "--confirm-account", "synthetic-account"])
        self.assertEqual(secrets, {"APCA_API_KEY_ID": KEY, "APCA_API_SECRET_KEY": SECRET})
        self.assertNotIn(KEY, " ".join(native))
        self.assertNotIn(SECRET, " ".join(native))
        self.assertEqual(timeout, 120)

    def test_capture_refuses_credential_value_in_account_argument(self):
        with mock.patch.object(launcher, "dispatch") as run, self.assertRaises(launcher.SafeError):
            self.main(["capture", "a" * 64, "--account", KEY])
        run.assert_not_called()

    def test_handoff_requires_reviewed_predecessor_and_exact_link(self):
        value = json.loads(self.plan.read_text())
        value["predecessor_plan_id"] = "d" * 64
        self.plan.write_text(json.dumps(value))
        with mock.patch.object(launcher, "dispatch", return_value=0) as run:
            self.assertEqual(self.main(["handoff", str(self.plan), "--recovery-link", "e" * 64]), 0)
        self.assertEqual(run.call_args.args[0][-2:], ["--recovery-link", "e" * 64])
        with self.assertRaises(launcher.SafeError):
            self.main(["register", str(self.plan)])

    def test_duplicate_keys_ai_rights_and_credential_fields_are_rejected(self):
        original = self.plan.read_text()
        self.plan.write_text(original[:-1] + ',"schema":"paper-stream-plan/1"}')
        with self.assertRaises(launcher.SafeError):
            self.main(["register", str(self.plan)])
        value = json.loads(original)
        value["license"]["ai_use_permitted"] = True
        self.plan.write_text(json.dumps(value))
        with self.assertRaises(launcher.SafeError):
            self.main(["register", str(self.plan)])
        value["api_key"] = KEY
        self.plan.write_text(json.dumps(value))
        with self.assertRaises(launcher.SafeError):
            self.main(["register", str(self.plan)])

    def test_symlink_fifo_and_infinite_timeout_are_refused(self):
        link = self.root / "link"
        link.symlink_to(self.plan)
        with self.assertRaises(launcher.SafeError):
            self.main(["register", str(link)])
        fifo = self.root / "fifo"
        os.mkfifo(fifo)
        with self.assertRaises(launcher.SafeError):
            self.main(["register", str(fifo)])
        with self.assertRaises(launcher.SafeError):
            self.main(["--timeout-seconds", "3621", "status"])

    def test_shell_startup_file_is_never_sourced(self):
        marker = self.root / "unrelated-shell-ran"
        with self.credentials.open("a") as stream:
            stream.write(f"touch {marker}\nexport UNRELATED=$(touch {marker})\n")
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(self.main(["check"]), 0)
        self.assertFalse(marker.exists())

    def test_orders_live_route_arbitrary_program_and_account_shell_are_unavailable(self):
        with contextlib.redirect_stderr(io.StringIO()):
            for args in (["send"], ["cancel"], ["activate"], ["live"], ["run", "/bin/sh"]):
                with self.assertRaises(SystemExit):
                    self.main(args)
        with self.assertRaises(launcher.SafeError):
            self.main(["capture", "a" * 64, "--account", "$(whoami)"])


if __name__ == "__main__":
    unittest.main()
