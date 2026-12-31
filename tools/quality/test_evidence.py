import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.quality.evidence import (
    collect_identities,
    command_for,
    identities_overlap,
    judge_output,
    run_evidence,
)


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
        # A macOS Studio run of requirement 22 finished in 1.2 minutes.
        self.assertTrue(judge_output("playwright", 0, "1 passed (1.2m)\n").ok)
        missing = judge_output("playwright", 1, "Error: No tests found")
        self.assertEqual(missing.detail, "collected no tests")

    def test_a_table_in_a_browser_runs_with_its_own_configuration(self):
        """Requirement 22: these tests start their own host, and the site's configuration skips them."""
        root = Path("somewhere")
        spec = "playwright:e2e/tables/ids.spec.ts::the browser reuses an id"
        command, folder = command_for(root, spec)
        self.assertEqual(folder, root / "e2e")
        self.assertEqual(command[:4], ["npx", "playwright", "test", "tables/ids.spec.ts"])
        self.assertIn("tables.config.ts", command)
        site, _ = command_for(root, "playwright:e2e/tests/axe.spec.ts::a name")
        self.assertNotIn("--config", site)

    def test_a_playwright_minute_duration_still_counts_a_pass(self):
        """Requirement 22: a passed desk run whose summary is in minutes is evidence."""
        title = "the browser reuses a player id, a GM id, and every outstanding id"
        summary = "  1 passed (1.2m)\n"
        self.assertTrue(judge_output("playwright", 0, summary).ok)
        line = (
            "[1/1] [chromium] › tables/ids.spec.ts:38:5 › "
            f"{title} (1.2m)\n"
            f"{summary}"
            "[WebServer] campaign server stopped\n"
        )
        self.assertTrue(judge_output("playwright", 0, line, expected=title).ok)
        failed = judge_output("playwright", 1, "  1 failed (1.2m)\n")
        self.assertEqual(failed.detail, "failed")
        other = (
            "[1/1] [chromium] › tables/ids.spec.ts:38:5 › a different desk check\n"
            "  1 passed (1.2m)\n"
        )
        missed = judge_output("playwright", 0, other, expected=title)
        self.assertEqual(missed.detail, "was not collected")

    def test_cargo_and_playwright_commands_name_the_exact_test(self):
        root = Path("/tmp/enedi")
        cargo, cwd = command_for(root, "cargo:core/tests/saves.rs::saves")
        self.assertEqual(cwd, root)
        self.assertEqual(
            cargo,
            [
                "cargo",
                "test",
                "--locked",
                "--manifest-path",
                str(root / "core" / "Cargo.toml"),
                "--test",
                "saves",
                "saves",
                "--",
                "--exact",
            ],
        )
        self.assertIsNone(command_for(root, "cargo:core/tests/saves.rs"))
        self.assertIsNone(command_for(root, "cargo:core/src/lib.rs::saves"))
        browser, browser_cwd = command_for(
            root, "playwright:e2e/tests/journey.spec.ts::player joins"
        )
        self.assertEqual(browser_cwd, root / "e2e")
        self.assertEqual(
            browser,
            [
                "npx",
                "playwright",
                "test",
                "tests/journey.spec.ts",
                "--reporter=line",
                "-g",
                f"{re.escape('player joins')}$",
            ],
        )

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

    def test_an_ignored_rust_test_is_not_covered_by_a_different_passing_test(self):
        def fake_run(command, **_kwargs):
            self.assertEqual(command[command.index("--test") + 1], "saves")
            self.assertEqual(command[command.index("--") - 1], "saves")
            self.assertEqual(command[-2:], ["--", "--exact"])
            output = (
                "running 1 test\n"
                "test saves ... ignored\n"
                "\n"
                "test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; "
                "0 filtered out; finished in 0.00s\n"
                "\n"
                "running 1 test\n"
                "test saves_other ... ok\n"
                "\n"
                "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
                "0 filtered out; finished in 0.00s\n"
            )
            return subprocess.CompletedProcess(command, 0, stdout=output, stderr="")

        with patch("tools.quality.evidence.subprocess.run", fake_run):
            result = run_evidence(Path("."), "cargo:fixture/tests/saves.rs::saves")
        self.assertFalse(result.ok)
        self.assertEqual(result.detail, "skipped")

    @unittest.skipUnless(shutil.which("cargo"), "cargo is not installed")
    def test_cargo_rejects_an_ignored_test_when_a_similar_name_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            crate = root / "fixture"
            (crate / "tests").mkdir(parents=True)
            (crate / "Cargo.toml").write_text(
                "[package]\nname = 'fixture'\nversion = '0.0.0'\nedition = '2021'\n"
            )
            (crate / "tests" / "saves.rs").write_text(
                "#[test]\n#[ignore]\nfn saves() {}\n\n#[test]\nfn saves_other() {}\n"
            )
            (crate / "tests" / "other.rs").write_text("#[test]\nfn saves_other() {}\n")
            lock = subprocess.run(
                ["cargo", "generate-lockfile", "--offline"],
                cwd=crate,
                capture_output=True,
                text=True,
            )
            if lock.returncode != 0:
                lock = subprocess.run(
                    ["cargo", "generate-lockfile"],
                    cwd=crate,
                    capture_output=True,
                    text=True,
                    check=True,
                )
            result = run_evidence(root, "cargo:fixture/tests/saves.rs::saves")
        self.assertFalse(result.ok)
        self.assertEqual(result.detail, "skipped")

    def test_a_rust_pass_counts_only_when_that_exact_test_passed(self):
        exact = (
            "running 1 test\n"
            "test saves ... ok\n"
            "\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
            "0 filtered out; finished in 0.00s\n"
        )
        self.assertTrue(judge_output("cargo", 0, exact, expected="saves").ok)
        other = (
            "running 1 test\n"
            "test saves_other ... ok\n"
            "\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
            "0 filtered out; finished in 0.00s\n"
        )
        missed = judge_output("cargo", 0, other, expected="saves")
        self.assertEqual(missed.detail, "was not collected")
        extra = (
            "running 2 tests\n"
            "test saves ... ok\n"
            "test saves_other ... ok\n"
            "\n"
            "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; "
            "0 filtered out; finished in 0.00s\n"
        )
        self.assertEqual(
            judge_output("cargo", 0, extra, expected="saves").detail,
            "matched a different test",
        )

    def test_a_playwright_title_does_not_match_a_longer_title(self):
        def fake_run(command, **_kwargs):
            self.assertIn("joins$", command)
            self.assertNotIn("^joins$", command)
            output = (
                "  ✓  1 [chromium] › tests/journey.spec.ts:3:1 › joins the table (5ms)\n"
                "  1 passed (0.4s)\n"
            )
            return subprocess.CompletedProcess(command, 0, stdout=output, stderr="")

        with patch("tools.quality.evidence.subprocess.run", fake_run):
            result = run_evidence(Path("."), "playwright:e2e/tests/journey.spec.ts::joins")
        self.assertEqual(result.detail, "was not collected")
        exact = (
            "  ✓  1 [chromium] › tests/journey.spec.ts:3:1 › joins (5ms)\n"
            "  1 passed (0.4s)\n"
        )
        self.assertTrue(judge_output("playwright", 0, exact, expected="joins").ok)
        line = (
            "[1/1] [chromium] › tables/ids.spec.ts:38:5 › "
            "the browser reuses a player id, a GM id, and every outstanding id\n"
            "  1 passed (750ms)\n"
        )
        self.assertTrue(
            judge_output(
                "playwright",
                0,
                line,
                expected="the browser reuses a player id, a GM id, and every outstanding id",
            ).ok
        )
        minute = (
            "[1/1] [chromium] › tables/ids.spec.ts:38:5 › "
            "the browser reuses a player id, a GM id, and every outstanding id\n"
            "  1 passed (1.2m)\n"
        )
        self.assertTrue(
            judge_output(
                "playwright",
                0,
                minute,
                expected="the browser reuses a player id, a GM id, and every outstanding id",
            ).ok
        )

    def test_a_playwright_file_covers_a_title_inside_it(self):
        root = Path("/tmp/enedi")
        file_ids = collect_identities(root, "playwright:e2e/tests/journey.spec.ts")
        title_ids = collect_identities(root, "playwright:e2e/tests/journey.spec.ts::joins")
        alias_ids = collect_identities(root, "playwright:tests/journey.spec.ts::joins")
        self.assertTrue(identities_overlap(file_ids, title_ids))
        self.assertTrue(identities_overlap(title_ids, alias_ids))
        other = collect_identities(root, "playwright:e2e/tests/journey.spec.ts::leaves")
        self.assertFalse(identities_overlap(title_ids, other))


if __name__ == "__main__":
    unittest.main()
