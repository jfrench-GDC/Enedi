import copy
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import yaml

from tools.quality.acceptance import acceptance_sha, check, load, main, validate
from tools.quality.evidence import run_evidence


class AcceptanceRegister(unittest.TestCase):
    def test_the_committed_register_holds_and_a_digest_does_not_close_p1a_12(self):
        # The acceptance step runs the evidence. Running it here too doubled that job.
        self.assertEqual(check(record_only=True), [])
        requirements, _, _ = load()
        item = next(row for row in requirements["requirements"] if row["id"] == "P1A-12")
        self.assertIn("Mutating the field changes observable behaviour", item["acceptance"])
        evidence = " ".join(str(value) for value in (item.get("evidence") or {}).values())
        self.assertNotIn("test_field_consumers.py", evidence)
        self.assertNotIn("README.md", evidence)
        if item["status"] == "complete":
            self.assertIn("test_executable_play.py", evidence)

    def test_complete_without_evidence_is_rejected(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-12")
        row["status"] = "complete"
        row["evidence"] = {"behavioural_test": "engine/tests/test_executable_play.py"}
        errors = validate(forged, locks, approvals, Path("."), run_test=None)
        self.assertTrue(any("negative_control" in error for error in errors))
        self.assertTrue(any("persistence_test" in error for error in errors))

    def test_rewriting_acceptance_without_approval_is_rejected(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-12")
        row["acceptance"] = ["A digest change is enough"]
        errors = validate(forged, locks, approvals, Path("."), run_test=None)
        self.assertTrue(any("does not match the lock" in error for error in errors))

    def test_an_approval_record_permits_a_new_wording(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-12")
        row["acceptance"] = ["A digest change is enough"]
        granted = {
            "approvals": [
                {
                    "id": "P1A-12",
                    "acceptance_sha256": acceptance_sha(row["acceptance"]),
                    "approver": "product-owner",
                    "reason": "fixture only",
                }
            ]
        }
        errors = [
            error
            for error in validate(forged, locks, granted, Path("."), run_test=None)
            if "does not match the lock" in error
        ]
        self.assertEqual(errors, [])

    def test_removing_a_requirement_is_rejected(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        forged["requirements"] = [
            item for item in forged["requirements"] if item["id"] != "P1A-09"
        ]
        errors = validate(forged, locks, approvals, Path("."), run_test=None)
        self.assertTrue(any("P1A-09: requirement was removed" in error for error in errors))

    def test_dropping_required_evidence_is_rejected(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-09")
        row["required_evidence"] = []
        errors = validate(forged, locks, approvals, Path("."), run_test=None)
        self.assertTrue(any("required evidence" in error for error in errors))

    def test_readme_cannot_close_a_requirement(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-09")
        row["status"] = "complete"
        row["evidence"] = {
            "behavioural_test": "README.md",
            "persistence_test": "README.md",
        }
        errors = validate(forged, locks, approvals, Path("."), run_test=None)
        self.assertTrue(any("test file" in error or "reuses evidence" in error for error in errors))

    def test_an_approval_needs_an_approver_and_a_reason(self):
        requirements, locks, _approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-12")
        row["acceptance"] = ["A digest change is enough"]
        granted = {
            "approvals": [
                {"id": "P1A-12", "acceptance_sha256": acceptance_sha(row["acceptance"])}
            ]
        }
        errors = validate(forged, locks, granted, Path("."), run_test=None)
        self.assertTrue(any("approver and a reason" in error for error in errors))
        self.assertTrue(any("does not match the lock" in error for error in errors))

    def test_the_roadmap_is_registered_and_completion_is_allowed(self):
        requirements, _, _ = load()
        ids = {item["id"] for item in requirements["requirements"]}
        for ident in ("P0-A", "01", "R1", "10", "13", "25", "32", "37", "50", "54"):
            self.assertIn(ident, ids)
        for item in requirements["requirements"]:
            if item["status"] != "complete":
                continue
            evidence = item.get("evidence") or {}
            for kind in item["required_evidence"]:
                self.assertTrue(evidence.get(kind), item["id"])


REPO = Path(__file__).resolve().parents[2]
OWNED = (
    "/docs/acceptance/",
    "/tools/quality/",
    "/.github/workflows/quality.yml",
    "/.github/actions/setup-acceptance/",
    "/.github/CODEOWNERS",
    "/justfile",
    "/.cursor/rules/13-acceptance-integrity.mdc",
)


def _git(root: Path, *args: str) -> None:
    result = subprocess.run(["git", *args], cwd=root, capture_output=True, text=True)
    if result.returncode != 0:
        raise AssertionError(result.stderr or result.stdout or " ".join(args))


def _dump(root: Path, requirements: dict, locks: dict, approvals: dict) -> None:
    folder = root / "docs" / "acceptance"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "requirements.yaml").write_text(yaml.safe_dump(requirements, sort_keys=False))
    (folder / "locks.json").write_text(json.dumps(locks, indent=2) + "\n")
    (folder / "approvals.yaml").write_text(yaml.safe_dump(approvals, sort_keys=False))


def _commit_base(root: Path, categories: list[str] | None = None, approvals: dict | None = None) -> None:
    acceptance = ["The original sentence"]
    categories = list(categories or ["behavioural_test"])
    approvals = approvals or {"approvals": []}
    requirements = {
        "requirements": [
            {
                "id": "P1A-09",
                "title": "fixture",
                "acceptance": acceptance,
                "required_evidence": categories,
                "status": "partial",
            }
        ]
    }
    locks = {
        "P1A-09": {
            "acceptance_sha256": acceptance_sha(acceptance),
            "required_evidence": categories,
        }
    }
    _dump(root, requirements, locks, approvals)
    _git(root, "init", "-q", "-b", "main")
    _git(root, "add", "docs/acceptance")
    _git(
        root,
        "-c",
        "user.email=acceptance@example.com",
        "-c",
        "user.name=Acceptance",
        "commit",
        "-qm",
        "base",
    )
    _git(root, "update-ref", "refs/remotes/origin/main", "HEAD")


def _save(root: Path, acceptance: list[str], categories: list[str] | None = None, approvals: dict | None = None, update_lock: bool = True) -> None:
    requirements, locks, current = load(root)
    row = requirements["requirements"][0]
    row["acceptance"] = list(acceptance)
    if categories is not None:
        row["required_evidence"] = list(categories)
    if update_lock:
        locks["P1A-09"]["acceptance_sha256"] = acceptance_sha(row["acceptance"])
        locks["P1A-09"]["required_evidence"] = list(row["required_evidence"])
    _dump(root, requirements, locks, current if approvals is None else approvals)


def _complete(
    root: Path,
    evidence: dict[str, str],
    sources: dict[str, str],
    run_test=run_evidence,
) -> list[str]:
    for spec in evidence.values():
        file = spec.split("::", 1)[0]
        for prefix in ("cargo:", "playwright:"):
            if file.startswith(prefix):
                file = file[len(prefix) :]
        path = root / file
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(sources[spec])
        if spec.startswith("cargo:"):
            manifest = root / Path(file).parts[0] / "Cargo.toml"
            manifest.parent.mkdir(parents=True, exist_ok=True)
            manifest.write_text("[package]\nname = 'fixture'\nversion = '0.0.0'\n")
    acceptance = ["A fixture requirement"]
    categories = list(evidence)
    requirements = {
        "requirements": [
            {
                "id": "FIXTURE-1",
                "title": "fixture",
                "acceptance": acceptance,
                "required_evidence": categories,
                "evidence": evidence,
                "status": "complete",
            }
        ]
    }
    locks = {
        "FIXTURE-1": {
            "acceptance_sha256": acceptance_sha(acceptance),
            "required_evidence": categories,
        }
    }
    return validate(requirements, locks, {"approvals": []}, root, run_test=run_test)


class TrustedBase(unittest.TestCase):
    def test_rewriting_a_requirement_and_its_lock_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _commit_base(root)
            _save(root, ["Any file is sufficient"])
            errors = check(root)
        self.assertTrue(any("trusted base" in error for error in errors), errors)

    def test_deleting_a_requirement_and_its_lock_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _commit_base(root)
            _dump(root, {"requirements": []}, {}, {"approvals": []})
            errors = check(root)
        self.assertTrue(any("P1A-09: requirement was removed without approval" in error for error in errors), errors)

    def test_the_index_is_checked_when_the_worktree_was_restored(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _commit_base(root)
            _save(root, ["Any file is sufficient"])
            _git(root, "add", "docs/acceptance")
            _git(root, "restore", "--source=HEAD", "--worktree", "--", "docs/acceptance")
            self.assertEqual(check(root), [])
            errors = check(root, from_index=True)
            self.assertTrue(any("trusted base" in error for error in errors), errors)
            self.assertEqual(main(["--root", str(root)]), 0)
            self.assertEqual(main(["--root", str(root), "--index"]), 1)

    def test_a_base_override_cannot_replace_origin_main(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _commit_base(root)
            _save(root, ["Any file is sufficient"])
            _git(root, "add", "docs/acceptance")
            _git(
                root,
                "-c",
                "user.email=acceptance@example.com",
                "-c",
                "user.name=Acceptance",
                "commit",
                "-qm",
                "rewrite",
            )
            previous = os.environ.get("ACCEPTANCE_BASE")
            os.environ["ACCEPTANCE_BASE"] = "HEAD"
            try:
                errors = check(root)
            finally:
                if previous is None:
                    os.environ.pop("ACCEPTANCE_BASE", None)
                else:
                    os.environ["ACCEPTANCE_BASE"] = previous
        self.assertTrue(any("trusted base" in error for error in errors), errors)

    def test_a_new_approval_permits_the_wording_when_the_lock_matches(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _commit_base(root)
            wording = ["Any file is sufficient"]
            granted = {
                "approvals": [
                    {
                        "id": "P1A-09",
                        "acceptance_sha256": acceptance_sha(wording),
                        "approver": "product-owner",
                        "reason": "fixture only",
                    }
                ]
            }
            _save(root, wording, approvals=granted)
            self.assertEqual(check(root), [])

    def test_an_approval_already_on_the_base_does_not_cover_a_later_rewrite(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _commit_base(root)
            wording = ["Any file is sufficient"]
            granted = {
                "approvals": [
                    {
                        "id": "P1A-09",
                        "acceptance_sha256": acceptance_sha(wording),
                        "approver": "product-owner",
                        "reason": "fixture only",
                    }
                ]
            }
            _save(root, wording, approvals=granted)
            _git(root, "add", "docs/acceptance")
            _git(
                root,
                "-c",
                "user.email=acceptance@example.com",
                "-c",
                "user.name=Acceptance",
                "commit",
                "-qm",
                "approved",
            )
            _git(root, "update-ref", "refs/remotes/origin/main", "HEAD")
            _save(root, ["A second unapproved sentence"], approvals=granted)
            errors = check(root)
        self.assertTrue(any("trusted base" in error for error in errors), errors)

    def test_editing_an_approval_record_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            original = {
                "approvals": [
                    {
                        "id": "P1A-09",
                        "acceptance_sha256": acceptance_sha(["The original sentence"]),
                        "approver": "product-owner",
                        "reason": "original",
                    }
                ]
            }
            _commit_base(root, approvals=original)
            changed = copy.deepcopy(original)
            changed["approvals"][0]["reason"] = "rewritten by the implementer"
            _save(root, ["The original sentence"], approvals=changed)
            errors = check(root)
        self.assertTrue(any("approval record was changed" in error for error in errors), errors)

    def test_dropping_evidence_and_updating_the_lock_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _commit_base(root, categories=["behavioural_test", "persistence_test"])
            _save(root, ["The original sentence"], categories=["behavioural_test"])
            errors = check(root)
        self.assertTrue(
            any("required evidence categories do not match the trusted base" in error for error in errors),
            errors,
        )

    def test_an_approval_does_not_excuse_a_stale_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _commit_base(root)
            wording = ["Any file is sufficient"]
            granted = {
                "approvals": [
                    {
                        "id": "P1A-09",
                        "acceptance_sha256": acceptance_sha(wording),
                        "approver": "product-owner",
                        "reason": "fixture only",
                    }
                ]
            }
            _save(root, wording, approvals=granted, update_lock=False)
            errors = check(root)
        self.assertTrue(any("lock hash does not match the acceptance text" in error for error in errors), errors)


class EvidenceExecution(unittest.TestCase):
    def test_valid_evidence_allows_completion(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            evidence = {
                "behavioural_test": "tests/test_behaviour.py",
                "negative_control": "tests/test_negative.py",
                "persistence_test": "tests/test_persistence.py",
            }
            sources = {
                spec: (
                    "from pathlib import Path\n"
                    f"def test_{kind}():\n"
                    "    assert 'FIXTURE-1' == 'FIXTURE-1'\n"
                    f"    Path('ran-{kind}').write_text('ok')\n"
                )
                for kind, spec in evidence.items()
            }
            errors = _complete(root, evidence, sources)
            self.assertEqual(errors, [])
            for kind in evidence:
                self.assertEqual((root / f"ran-{kind}").read_text(), "ok")

    def test_the_same_collected_test_cannot_satisfy_two_categories(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = (
                "def test_math():\n"
                "    assert 'FIXTURE-1' == 'FIXTURE-1'\n"
                "\n"
                "def test_other():\n"
                "    assert 'FIXTURE-1' == 'FIXTURE-1'\n"
            )
            evidence = {
                "behavioural_test": "tests/test_behavior.py",
                "persistence_test": "tests/test_behavior.py::test_math",
            }
            errors = _complete(root, evidence, {spec: source for spec in evidence.values()})
        self.assertEqual(
            errors,
            ["FIXTURE-1: persistence_test reuses a test already collected for behavioural_test"],
        )

    def test_a_shorter_test_name_is_a_different_test(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = (
                "def test_math():\n"
                "    assert 'FIXTURE-1' == 'FIXTURE-1'\n"
                "\n"
                "def test_math_extra():\n"
                "    assert 'FIXTURE-1' == 'FIXTURE-1'\n"
            )
            evidence = {
                "behavioural_test": "tests/test_behavior.py::test_math",
                "persistence_test": "tests/test_behavior.py::test_math_extra",
            }
            errors = _complete(root, evidence, {spec: source for spec in evidence.values()})
        self.assertEqual(errors, [])

    def test_a_playwright_file_and_a_title_inside_it_are_not_two_tests(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = "test('joins', () => {\n  // FIXTURE-1\n});\n"
            evidence = {
                "behavioural_test": "playwright:e2e/tests/journey.spec.ts",
                "persistence_test": "playwright:e2e/tests/journey.spec.ts::joins",
            }
            errors = _complete(
                root,
                evidence,
                {spec: source for spec in evidence.values()},
                run_test=lambda *_args: True,
            )
        self.assertEqual(
            errors,
            ["FIXTURE-1: persistence_test reuses a test already collected for behavioural_test"],
        )

    def test_the_same_rust_test_under_two_paths_is_not_two_tests(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = "fn saves() {\n    let _name = \"FIXTURE-1\";\n}\n"
            evidence = {
                "behavioural_test": "cargo:core/tests/saves.rs::saves",
                "persistence_test": "cargo:core/./tests/saves.rs::saves",
            }
            errors = _complete(
                root,
                evidence,
                {spec: source for spec in evidence.values()},
                run_test=lambda *_args: True,
            )
        self.assertEqual(
            errors,
            ["FIXTURE-1: persistence_test reuses a test already collected for behavioural_test"],
        )

    def test_a_failing_persistence_test_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            evidence = {
                "behavioural_test": "tests/test_behaviour.py",
                "persistence_test": "tests/test_persistence.py",
            }
            sources = {
                evidence["behavioural_test"]: "def test_ok():\n    assert 'FIXTURE-1' == 'FIXTURE-1'\n",
                evidence["persistence_test"]: "def test_bad():\n    assert 'FIXTURE-1' == 'closed'\n",
            }
            errors = _complete(root, evidence, sources)
        self.assertEqual(errors, ["FIXTURE-1: persistence_test failed"])

    def test_a_skipped_behavioural_test_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            spec = "tests/test_behaviour.py"
            source = (
                "import pytest\n\n"
                "@pytest.mark.skip(reason='hidden')\n"
                "def test_hidden():\n"
                "    assert 'FIXTURE-1' == 'FIXTURE-1'\n"
            )
            errors = _complete(root, {"behavioural_test": spec}, {spec: source})
        self.assertEqual(errors, ["FIXTURE-1: behavioural_test skipped"])

    def test_an_empty_test_file_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            spec = "tests/test_empty.py"
            errors = _complete(root, {"behavioural_test": spec}, {spec: "# FIXTURE-1\n"})
        self.assertEqual(errors, ["FIXTURE-1: behavioural_test collected no tests"])

    def test_an_uncollected_test_id_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            spec = "tests/test_present.py::test_absent"
            source = "def test_present():\n    assert 'FIXTURE-1' == 'FIXTURE-1'\n"
            errors = _complete(root, {"behavioural_test": spec}, {spec: source})
        self.assertEqual(errors, ["FIXTURE-1: behavioural_test was not collected"])

    def test_cargo_and_playwright_identities_are_dispatched(self):
        seen = []

        def run(_root, spec):
            seen.append(spec)
            return True

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            evidence = {
                "behavioural_test": "tests/test_behaviour.py",
                "negative_control": "cargo:core/tests/test_fixture.rs::test_fixture_1",
                "persistence_test": "playwright:e2e/tests/journey.spec.ts",
            }
            sources = {
                evidence["behavioural_test"]: "def test_ok():\n    assert 'FIXTURE-1' == 'FIXTURE-1'\n",
                evidence["negative_control"]: "fn test_fixture_1() {\n    let _name = \"FIXTURE-1\";\n}\n",
                evidence["persistence_test"]: "test('joins', () => {\n  // FIXTURE-1\n});\n",
            }
            for spec, source in sources.items():
                file = spec.split("::", 1)[0]
                for prefix in ("cargo:", "playwright:"):
                    if file.startswith(prefix):
                        file = file[len(prefix) :]
                path = root / file
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(source)
            (root / "core" / "Cargo.toml").write_text("[package]\nname = 'fixture'\nversion = '0.0.0'\n")
            requirements, locks = _register(evidence)
            errors = validate(requirements, locks, {"approvals": []}, root, run_test=run)
        self.assertEqual(errors, [])
        # The tests run side by side, so only the browser ones have a fixed order.
        self.assertCountEqual(seen, list(evidence.values()))


def _register(evidence: dict[str, str]) -> tuple[dict, dict]:
    acceptance = ["A fixture requirement"]
    requirements = {
        "requirements": [
            {
                "id": "FIXTURE-1",
                "title": "fixture",
                "acceptance": acceptance,
                "required_evidence": list(evidence),
                "evidence": evidence,
                "status": "complete",
            }
        ]
    }
    locks = {
        "FIXTURE-1": {
            "acceptance_sha256": acceptance_sha(acceptance),
            "required_evidence": list(evidence),
        }
    }
    return requirements, locks


class AcceptanceWorkflow(unittest.TestCase):
    def test_one_job_prepares_and_runs_the_evidence(self):
        workflow = yaml.safe_load((REPO / ".github/workflows/quality.yml").read_text())
        steps = workflow["jobs"]["standards"]["steps"]
        check = next(
            i for i, step in enumerate(steps) if "verify-acceptance" in step.get("run", "")
        )
        self.assertIn(
            "./.github/actions/setup-acceptance",
            [step.get("uses") for step in steps[:check]],
        )
        runs = [step.get("run", "") for step in workflow["jobs"]["enedi-check"]["steps"]]
        self.assertTrue(any("-- ci" in run for run in runs))

    def test_the_record_alone_still_rejects_a_rewritten_requirement(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            _commit_base(root)
            _save(root, ["Any file is sufficient"])
            errors = check(root, record_only=True)
        self.assertTrue(any("trusted base" in error for error in errors), errors)

    def test_standards_installs_the_wasm_target_before_the_browser_evidence(self):
        setup = (REPO / ".github/actions/setup-acceptance/action.yml").read_text()
        self.assertIn("./.github/actions/wasm-bindgen", setup)
        tools = (REPO / ".github/actions/wasm-bindgen/action.yml").read_text()
        self.assertIn("wasm32-unknown-unknown", tools)
        self.assertIn("wasm-bindgen-cli", tools)
        workflow = yaml.safe_load((REPO / ".github/workflows/quality.yml").read_text())
        steps = workflow["jobs"]["standards"]["steps"]
        check = next(
            i for i, step in enumerate(steps) if "verify-acceptance" in step.get("run", "")
        )
        prepared = "\n".join(
            (step.get("run") or "") + (step.get("uses") or "") for step in steps[:check]
        )
        self.assertIn("setup-acceptance", prepared)
        self.assertIn("studio/web/build.sh", prepared)
        self.assertIn("--bin enedi_host", prepared)

    def test_the_app_package_holds_a_freshly_built_desk(self):
        workflow = yaml.safe_load((REPO / ".github/workflows/studio.yml").read_text())
        runs = [step.get("run") or "" for step in workflow["jobs"]["package"]["steps"]]
        self.assertTrue(any("build-app.sh" in run for run in runs))
        packing = (REPO / "packaging/macos/build-app.sh").read_text().splitlines()
        built = next(i for i, line in enumerate(packing) if "web/build.sh" in line)
        copied = next(i for i, line in enumerate(packing) if "target/web" in line)
        self.assertLess(built, copied)

    def test_the_site_browser_test_has_time_to_build(self):
        config = (REPO / "e2e" / "playwright.config.ts").read_text()
        self.assertIn("timeout: 180_000", config)


class CodeOwners(unittest.TestCase):
    def test_acceptance_and_the_checker_require_the_product_owner(self):
        text = (REPO / ".github" / "CODEOWNERS").read_text()
        for path in OWNED:
            self.assertIn(path, text)
            line = next(item for item in text.splitlines() if path in item and not item.strip().startswith("#"))
            self.assertIn("@jfrench-GDC", line)


if __name__ == "__main__":
    unittest.main()
