import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.quality.commands import UNBUILT, execute


class VerificationCommands(unittest.TestCase):
    def test_verify_runs_engine_and_browser_and_records_unbuilt_commands(self):
        calls = []

        def spawn(command, cwd):
            calls.append((command, cwd))
            return 0

        with tempfile.TemporaryDirectory() as tmp:
            code = execute("verify", spawn=spawn, report_dir=Path(tmp))
            payload = json.loads((Path(tmp) / "verify.json").read_text())
        self.assertEqual(code, 0)
        self.assertTrue(payload["ok"])
        names = [item["name"] for item in payload["results"]]
        self.assertIn("engine", names)
        self.assertIn("browser", names)
        for name in UNBUILT:
            status = next(item["status"] for item in payload["results"] if item["name"] == name)
            self.assertEqual(status, "unbuilt")
            self.assertEqual(
                next(item["detail"] for item in payload["results"] if item["name"] == name),
                UNBUILT[name],
            )
        self.assertTrue(any("cargo" in part for command, _cwd in calls for part in command))
        self.assertTrue(any(cwd.name == "e2e" for _command, cwd in calls))

    def test_verify_release_fails_while_a_stage_is_unbuilt(self):
        calls = []

        def spawn(command, cwd):
            calls.append((command, cwd))
            return 0

        with tempfile.TemporaryDirectory() as tmp:
            code = execute("verify-release", spawn=spawn, report_dir=Path(tmp))
            payload = json.loads((Path(tmp) / "verify-release.json").read_text())
        self.assertEqual(code, 1)
        self.assertFalse(payload["ok"])
        statuses = {item["name"]: item["status"] for item in payload["results"]}
        self.assertEqual(statuses["engine"], "passed")
        self.assertEqual(statuses["browser"], "passed")
        for name in UNBUILT:
            self.assertEqual(statuses[name], "unbuilt")
        self.assertTrue(any("cargo" in part for command, _cwd in calls for part in command))

    def test_a_failing_engine_check_fails_verify(self):
        def spawn(command, _cwd):
            return 1 if "cargo" in command else 0

        with tempfile.TemporaryDirectory() as tmp:
            code = execute("verify", spawn=spawn, report_dir=Path(tmp))
            payload = json.loads((Path(tmp) / "verify.json").read_text())
        self.assertEqual(code, 1)
        self.assertFalse(payload["ok"])
        engine = next(item for item in payload["results"] if item["name"] == "engine")
        self.assertEqual(engine["status"], "failed")

    def test_verify_acceptance_does_not_claim_the_engine_ran(self):
        calls = []

        def spawn(command, cwd):
            calls.append(command)
            return 0

        with tempfile.TemporaryDirectory() as tmp:
            code = execute("verify-acceptance", spawn=spawn, report_dir=Path(tmp))
        self.assertEqual(code, 0)
        self.assertFalse(any("cargo" in part for command in calls for part in command))

    def test_unbuilt_commands_fail_with_their_limitation(self):
        for name, detail in UNBUILT.items():
            with tempfile.TemporaryDirectory() as tmp:
                code = execute(name, spawn=lambda *_args: 0, report_dir=Path(tmp))
                payload = json.loads((Path(tmp) / f"{name}.json").read_text())
            self.assertEqual(code, 1, name)
            self.assertFalse(payload["ok"])
            self.assertEqual(payload["results"][0]["status"], "unbuilt")
            self.assertEqual(payload["results"][0]["detail"], detail)

    def test_review_lists_open_requirements_without_forbidding_completion(self):
        # test_acceptance.py runs the register's evidence. This test reads the list.
        held = patch("tools.quality.acceptance.check", return_value=[])
        with held, tempfile.TemporaryDirectory() as tmp:
            code = execute("review", report_dir=Path(tmp))
            payload = json.loads((Path(tmp) / "review.json").read_text())
        self.assertEqual(code, 1)
        detail = payload["results"][0]["detail"]
        self.assertIn("01\tpartial\t", detail)
        self.assertNotIn("P1A-12\t", detail)
        self.assertIn("requirements are not complete", detail)


if __name__ == "__main__":
    unittest.main()
