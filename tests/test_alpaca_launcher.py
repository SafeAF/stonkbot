#!/usr/bin/env python3
"""Offline security/lifecycle tests. Every credential below is synthetic."""
import contextlib
import importlib.machinery
import importlib.util
import io
import json
import os
from pathlib import Path
import tempfile
import types
import unittest
from unittest import mock

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/kerrco-alpaca"
loader = importlib.machinery.SourceFileLoader("alpaca_launcher_test", str(SCRIPT))
spec = importlib.util.spec_from_loader(loader.name, loader)
launcher = importlib.util.module_from_spec(spec)
loader.exec_module(launcher)

KEY = "SYNTHETICKEYFOROFFLINETESTONLY"
SECRET = "SYNTHETICSECRETFOROFFLINETESTONLY"


class LauncherTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.patch = mock.patch.object(launcher, "ROOT", self.root)
        self.patch.start()
        self.addCleanup(self.patch.stop)

    def private_file(self, name, body):
        path = self.root / name
        path.write_text(body)
        path.chmod(0o600)
        return path

    def key_file(self, text=None):
        return self.private_file("credentials", text or f'export ALPACA_API_KEY={KEY}\nexport ALPACA_SECRET_KEY="{SECRET}"\n')

    def request(self, name="request.json", **changes):
        request = {
            "schema": "feed-request/1", "provider": "alpaca", "symbols": ["SPY"],
            "start_date": "2024-01-02", "end_date": "2024-01-03", "frequency": "daily",
            "entitlement": {"feed": "iex"}, "limits": {"max_requests": 8, "max_pages": 8}, "calendar": None,
        }
        request.update(changes)
        return self.private_file(name, json.dumps(request))

    def plan(self, **changes):
        plan = {"schema": "alpaca-acquisition-plan/1", "requests": ["request.json"], "max_attempts": 2,
                "not_before": 100, "expires_at": 1000, "minimum_interval_seconds": 60}
        plan.update(changes)
        return self.private_file("plan.json", json.dumps(plan))

    def plan_args(self, path):
        return types.SimpleNamespace(plan=path, profile="test", timeout_seconds=1)

    def test_unquoted_aliases_and_unrelated_shell_never_execute(self):
        marker = self.root / "executed"
        path = self.key_file(f'touch {marker}\nexport OTHER=$(touch {marker})\nexport ALPACA_API_KEY={KEY}\nexport ALPACA_SECRET_KEY=\'{SECRET}\' # literal\n')
        self.assertEqual(launcher.credentials(path, {}), {"APCA_API_KEY_ID": KEY, "APCA_API_SECRET_KEY": SECRET})
        self.assertFalse(marker.exists())

    def test_json_quoted_aliases(self):
        path = self.key_file(f'"ALPACA_API_KEY": "{KEY}",\n"ALPACA_SECRET_KEY": "{SECRET}",\n')
        self.assertEqual(launcher.credentials(path, {})["APCA_API_KEY_ID"], KEY)

    def test_canonical_aliases_and_identical_duplicates(self):
        path = self.key_file(f'APCA_API_KEY_ID="{KEY}"\nALPACA_API_KEY={KEY}\nALPACA_API_KEY={KEY}\nAPCA_API_SECRET_KEY={SECRET}\n')
        self.assertEqual(len(launcher.credentials(path, {"ALPACA_API_KEY": KEY})), 2)

    def test_commands_expansions_and_compounds_are_refused(self):
        for bad in ('$(touch /tmp/never)', '`whoami`', '"$HOME"', f'{KEY}; touch /tmp/never', f'"{KEY}" && true', '"bad\\nkey"', '"unterminated'):
            with self.subTest(bad=bad):
                with self.assertRaises(launcher.SafeError):
                    launcher.credentials(self.key_file(f'ALPACA_API_KEY={bad}\nALPACA_SECRET_KEY={SECRET}\n'), {})

    def test_conflicting_duplicate_environment_and_aliases_refused(self):
        for text, env in (
            (f'ALPACA_API_KEY={KEY}\nALPACA_API_KEY=DIFFERENT\nALPACA_SECRET_KEY={SECRET}\n', {}),
            (f'ALPACA_API_KEY={KEY}\nAPCA_API_KEY_ID=DIFFERENT\nALPACA_SECRET_KEY={SECRET}\n', {}),
            (f'ALPACA_API_KEY={KEY}\nALPACA_SECRET_KEY={SECRET}\n', {"ALPACA_API_KEY": "DIFFERENT"}),
        ):
            with self.assertRaises(launcher.SafeError):
                launcher.credentials(self.key_file(text), env)

    def test_private_regular_owned_inode_required(self):
        path = self.key_file()
        path.chmod(0o644)
        with self.assertRaises(launcher.SafeError): launcher.credentials(path, {})
        path.chmod(0o600)
        linked = self.root / "link"
        linked.symlink_to(path)
        with self.assertRaises(launcher.SafeError): launcher.credentials(linked, {})
        os.link(path, self.root / "hardlink")
        with self.assertRaises(launcher.SafeError): launcher.credentials(path, {})
        fifo = self.root / "fifo"
        os.mkfifo(fifo)
        with self.assertRaises(launcher.SafeError): launcher.credentials(fifo, {})

    def test_owner_mismatch_refused_before_read(self):
        path = self.key_file()
        actual = path.stat()
        fake = types.SimpleNamespace(st_mode=actual.st_mode, st_uid=os.getuid() + 1, st_nlink=1, st_size=actual.st_size)
        with mock.patch.object(launcher.os, "fstat", return_value=fake), self.assertRaises(launcher.SafeError):
            launcher.credentials(path, {})

    def test_check_emits_no_values_or_lengths(self):
        out = io.StringIO()
        with mock.patch.dict(os.environ, {}, clear=True), contextlib.redirect_stdout(out):
            self.assertEqual(launcher.main(["--credentials-file", str(self.key_file()), "check"]), 0)
        result = out.getvalue()
        self.assertNotIn(KEY, result)
        self.assertNotIn(SECRET, result)
        self.assertEqual(json.loads(result), {"credentials": "configured", "literal_only": True, "provider_requests": 0})

    def test_free_only_strict_requests(self):
        launcher.request_body(self.request())
        for changes in ({"provider": "massive"}, {"entitlement": {"feed": "sip"}}, {"APCA_API_KEY_ID": KEY},
                        {"limits": {"max_requests": 1001, "max_pages": 1}}, {"limits": {"max_requests": True, "max_pages": 1}}):
            with self.subTest(changes=changes), self.assertRaises(launcher.SafeError):
                launcher.request_body(self.request(**changes))
        bad = self.private_file("duplicate.json", '{"schema":"feed-request/1","schema":"feed-request/1"}')
        with self.assertRaises(launcher.SafeError): launcher.request_body(bad)

    def test_register_refuses_nested_unknown_and_credential_fields_before_staging(self):
        for changes in (
            {"entitlement": {"feed": "iex", "ALPACA_SECRET_KEY": SECRET}},
            {"entitlement": {"feed": "iex", "unrecognized": "refuse"}},
            {"entitlement": {"feed": "iex", "license": {"APCA_API_KEY_ID": KEY}}},
            {"limits": {"max_requests": 1, "max_pages": 1, "unknown": "refuse"}},
            {"calendar": {"schema": "session-calendar/1", "sessions": [], "unrecognized": "refuse"}},
            {"calendar": {"sessions": [{"date": "2024-01-02", "secret_key": SECRET}]}},
            {"symbols": [{"alpaca_secret_key": SECRET}]},
        ):
            request = self.request(**changes)
            with self.subTest(changes=changes), mock.patch.dict(os.environ, {}, clear=True), mock.patch.object(launcher, "stage") as stage, self.assertRaises(launcher.SafeError):
                launcher.main(["--profile", "test", "register", str(request)])
            stage.assert_not_called()
        self.assertFalse((self.root / ".runtime").exists())

    def test_core_dump_limit_is_disabled_before_credential_read(self):
        events = []
        def limit(which, value):
            self.assertEqual((which, value), (launcher.resource.RLIMIT_CORE, (0, 0)))
            events.append("limit")
        def read(*_):
            self.assertEqual(events, ["limit"])
            events.append("credentials")
            return {"APCA_API_KEY_ID": KEY, "APCA_API_SECRET_KEY": SECRET}
        with mock.patch.object(launcher.resource, "setrlimit", side_effect=limit), mock.patch.object(launcher, "credentials", side_effect=read), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(launcher.main(["check"]), 0)
        self.assertEqual(events, ["limit", "credentials"])

    def test_failure_to_disable_core_dumps_never_reads_credentials(self):
        with mock.patch.object(launcher.resource, "setrlimit", side_effect=OSError), mock.patch.object(launcher, "credentials") as read, self.assertRaises(launcher.SafeError):
            launcher.main(["check"])
        read.assert_not_called()

    def test_staging_immutable_and_profile_bound(self):
        body = launcher.request_body(self.request())
        staged = launcher.stage("test", body)
        self.assertEqual(Path(staged).read_bytes(), body)
        self.assertEqual(launcher.stage("test", body), staged)
        Path(staged).chmod(0o600)
        Path(staged).write_text("changed")
        with self.assertRaises(launcher.SafeError): launcher.stage("test", body)
        with self.assertRaises(launcher.SafeError): launcher.stage("protected", body)

    def test_request_secret_persistence_guard(self):
        body = launcher.request_body(self.request(entitlement={"feed": "iex", "reference": SECRET}))
        with self.assertRaises(launcher.SafeError): launcher.exclude_credentials(body, {"secret": SECRET})

    def test_dispatch_fixed_argv_environment_only_and_redacted_outputs(self):
        scripts = self.root / "scripts"
        scripts.mkdir()
        fake = scripts / "kerrco-local"
        fake.write_text('#!/usr/bin/python3\nimport os,sys,json\nassert sys.argv[1:3]==["run","feed-acquire"]\nassert os.environ["KERRCO_PROFILE"]=="test"\nassert "BASH_ENV" not in os.environ\nassert "ALPACA_API_KEY" not in os.environ\nassert not any(os.environ["APCA_API_KEY_ID"] in v for v in sys.argv)\nprint(os.environ["APCA_API_KEY_ID"])\nprint(os.environ["APCA_API_SECRET_KEY"],file=sys.stderr)\n')
        fake.chmod(0o700)
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = launcher.dispatch("test", "acquire", "/fixed/staged.json", {"APCA_API_KEY_ID": KEY, "APCA_API_SECRET_KEY": SECRET}, 2)
        self.assertEqual(code, 0)
        self.assertEqual(out.getvalue(), "[REDACTED]\n")
        self.assertEqual(err.getvalue(), "[REDACTED]\n")

    def test_protected_profile_forwards_only_fixed_ingestion_command(self):
        scripts = self.root / "scripts"
        scripts.mkdir()
        fake = scripts / "kerrco-protected"
        fake.write_text('#!/usr/bin/python3\nimport sys\nassert sys.argv[1:]==["ingest","feed-register","/inbox/fixed.json"]\n')
        fake.chmod(0o700)
        self.assertEqual(launcher.dispatch("protected", "register", "/inbox/fixed.json", {}, 2), 0)

    def test_dispatch_timeout_is_finite(self):
        scripts = self.root / "scripts"
        scripts.mkdir()
        fake = scripts / "kerrco-local"
        fake.write_text('#!/usr/bin/python3\nimport time\ntime.sleep(30)\n')
        fake.chmod(0o700)
        with self.assertRaises(launcher.SafeError):
            launcher.dispatch("test", "acquire", "/fixed.json", {}, 0.05)

    def test_register_uses_no_credentials(self):
        request = self.request()
        with mock.patch.dict(os.environ, {}, clear=True), mock.patch.object(launcher, "dispatch", return_value=0) as dispatch:
            self.assertEqual(launcher.main(["--profile", "test", "register", str(request)]), 0)
        self.assertEqual(dispatch.call_args.args[1], "register")
        self.assertEqual(dispatch.call_args.args[3], {})

    def test_plan_debits_before_dispatch_and_resumes_same_request(self):
        self.request()
        args = self.plan_args(self.plan())
        def inspect(*_):
            states = list((self.root / ".runtime/test/acquisition-plans").glob("*.state.json"))
            state = json.loads(states[0].read_text())
            self.assertEqual(state["attempts"], 1)
            self.assertEqual(state["next_index"], 0)
            self.assertEqual(state["receipts"][0]["state"], "started")
            return 1
        with mock.patch.object(launcher.time, "time", return_value=200), mock.patch.object(launcher, "dispatch", side_effect=inspect):
            self.assertEqual(launcher.run_plan(args, {}), 1)
        with mock.patch.object(launcher.time, "time", return_value=220), mock.patch.object(launcher, "dispatch") as dispatch, contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(launcher.run_plan(args, {}), 0)
        dispatch.assert_not_called()
        self.assertEqual(json.loads(out.getvalue())["state"], "not_due")
        with mock.patch.object(launcher.time, "time", return_value=260), mock.patch.object(launcher, "dispatch", return_value=0):
            self.assertEqual(launcher.run_plan(args, {}), 0)
        state = json.loads(next((self.root / ".runtime/test/acquisition-plans").glob("*.state.json")).read_text())
        self.assertEqual((state["attempts"], state["next_index"]), (2, 1))
        with mock.patch.object(launcher.time, "time", return_value=320), mock.patch.object(launcher, "dispatch") as dispatch, contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(launcher.run_plan(args, {}), 0)
        dispatch.assert_not_called()
        self.assertEqual(json.loads(out.getvalue())["state"], "completed")

    def test_plan_crash_retains_started_debit(self):
        self.request()
        args = self.plan_args(self.plan(max_attempts=1))
        with mock.patch.object(launcher.time, "time", return_value=200), mock.patch.object(launcher, "dispatch", side_effect=launcher.SafeError("interrupted")), self.assertRaises(launcher.SafeError):
            launcher.run_plan(args, {})
        with mock.patch.object(launcher.time, "time", return_value=300), mock.patch.object(launcher, "dispatch") as dispatch, contextlib.redirect_stdout(io.StringIO()) as out:
            launcher.run_plan(args, {})
        dispatch.assert_not_called()
        self.assertEqual(json.loads(out.getvalue())["state"], "exhausted")

    def test_plan_expiry_and_attempt_bounds(self):
        self.request()
        for changes in ({"max_attempts": 65}, {"minimum_interval_seconds": 59}, {"expires_at": 4000000}, {"extra": "refuse"}):
            with self.subTest(changes=changes), self.assertRaises(launcher.SafeError):
                launcher.run_plan(self.plan_args(self.plan(**changes)), {})
        with mock.patch.object(launcher.time, "time", return_value=1001), mock.patch.object(launcher, "dispatch") as dispatch, contextlib.redirect_stdout(io.StringIO()) as out:
            launcher.run_plan(self.plan_args(self.plan()), {})
        dispatch.assert_not_called()
        self.assertEqual(json.loads(out.getvalue())["state"], "expired")

    def test_plan_request_replacement_cannot_reset_retained_queue(self):
        self.request()
        args = self.plan_args(self.plan())
        with mock.patch.object(launcher.time, "time", return_value=200), mock.patch.object(launcher, "dispatch", return_value=1):
            launcher.run_plan(args, {})
        self.request(symbols=["QQQ"])
        with mock.patch.object(launcher.time, "time", return_value=300), mock.patch.object(launcher, "dispatch") as dispatch, self.assertRaises(launcher.SafeError):
            launcher.run_plan(args, {})
        dispatch.assert_not_called()

    def test_plan_path_alias_cannot_bypass_frozen_source_binding(self):
        self.request()
        args = self.plan_args(self.plan())
        with mock.patch.object(launcher.time, "time", return_value=200), mock.patch.object(launcher, "dispatch", return_value=1):
            launcher.run_plan(args, {})
        (self.root / "subdirectory").mkdir()
        args.plan = self.root / "subdirectory/../plan.json"
        self.request(symbols=["QQQ"])
        with mock.patch.object(launcher.time, "time", return_value=300), mock.patch.object(launcher, "dispatch") as dispatch, self.assertRaises(launcher.SafeError):
            launcher.run_plan(args, {})
        dispatch.assert_not_called()

    def test_combined_frozen_plan_stays_within_re_readable_bound(self):
        request = self.request()
        args = self.plan_args(self.plan())
        with mock.patch.object(launcher, "MAX_FILE", request.stat().st_size + 5), mock.patch.object(launcher, "dispatch") as dispatch, self.assertRaises(launcher.SafeError):
            launcher.run_plan(args, {})
        dispatch.assert_not_called()
        self.assertFalse((self.root / ".runtime").exists())


if __name__ == "__main__":
    unittest.main()
