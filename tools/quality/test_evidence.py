import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.quality.evidence import command_for, judge_output, run_evidence


class EvidenceJudgement(unittest.TestCase):
    def test_pytest_summaries_match_a_real_run(self):
        self.assertTrue(judge_output("pytest", 0, ". [100%]\n1 passed in 0.00s").ok)
        skipped = judge_output("pytest", 0, "s [100%]\n1 skipped in 0.00s")
        self.assertEqual(skipped.detail, "skipped")
        failed = judge_output("pytest", 1, "F [100%]\n1 failed in 0.00s")
        self.assertEqual(failed.detail, "failed")
        empty = judge_output("pytest", 5, "\nno tests ran in 0.00s\n")
        self.assertEqual(empty.detail, "collected no tests")
        missing = judge_output(
            "pytest",
            4,
            "ERROR: not found: test_node.py::test_absent\n\nno tests ran in 0.00s\n",
        )
        self.assertEqual(missing.detail, "was not collected")

    def test_cargo_must_pass_a_collected_test(self):
        passed = (
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
            "0 filtered out; finished in 0.01s"
        )
        self.assertTrue(judge_output("cargo", 0, passed).ok)
        filtered = (
            "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; "
            "4 filtered out; finished in 0.01s"
        )
        self.assertEqual(judge_output("cargo", 0, filtered).detail, "was not collected")
        ignored = (
            "test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; "
            "0 filtered out; finished in 0.01s"
        )
        self.assertEqual(judge_output("cargo", 0, ignored).detail, "skipped")
        self.assertEqual(judge_output("cargo", 101, "could not compile").detail, "failed")

    def test_playwright_skip_and_pass_lines_are_both_counted(self):
        output = "1 skipped\n1 passed (1.2s)\n"
        self.assertEqual(judge_output("playwright", 0, output).detail, "skipped")
        self.assertTrue(judge_output("playwright", 0, "1 passed (0.4s)\n").ok)
        missing = judge_output("playwright", 1, "Error: No tests found")
        self.assertEqual(missing.detail, "collected no tests")

    def test_cargo_and_playwright_commands_name_the_test(self):
        root = Path("/tmp/enedi")
        cargo, cwd = command_for(root, "cargo:core/tests/test_fixture.rs::test_fixture_1")
        self.assertEqual(cwd, root)
        self.assertEqual(cargo[0], "cargo")
        self.assertIn("--locked", cargo)
        self.assertIn("test_fixture_1", cargo)
        self.assertIsNone(command_for(root, "cargo:core/tests/test_fixture.rs"))
        browser, browser_cwd = command_for(
            root, "playwright:e2e/tests/journey.spec.ts::player joins"
        )
        self.assertEqual(browser_cwd, root / "e2e")
        self.assertEqual(browser[:2], ["npx", "playwright"])
        self.assertIn("tests/journey.spec.ts", browser)
        self.assertEqual(browser[-2:], ["-g", "player joins"])

    def test_the_runner_dispatches_cargo_and_rejects_an_uncollected_filter(self):
        def fake_run(command, **_kwargs):
            self.assertIn("--locked", command)
            self.assertIn("test_missing", command)
            output = (
                "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; "
                "2 filtered out; finished in 0.00s\n"
            )
            return subprocess.CompletedProcess(command, 0, stdout=output, stderr="")

        with patch("tools.quality.evidence.subprocess.run", fake_run):
            result = run_evidence(Path("."), "cargo:core/tests/test_fixture.rs::test_missing")
        self.assertEqual(result.detail, "was not collected")


if __name__ == "__main__":
    unittest.main()
