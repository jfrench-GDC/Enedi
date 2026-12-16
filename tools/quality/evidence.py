"""Run one piece of acceptance evidence and judge the result.

A file that exists is not evidence. The runner has to collect the named test
and pass it. A skip, an empty file, a missing id, or a failure rejects the
category. Pytest paths, ``cargo:crate/tests/file.rs::test_name``, and
``playwright:e2e/tests/file.spec.ts`` are the supported identities.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

_COUNT = re.compile(r"(\d+) (passed|failed|skipped|errors?|xfailed|xpassed)")
_TIME = re.compile(r" in \d+(?:\.\d+)?s|\(\d+(?:\.\d+)?s\)")
_CARGO = re.compile(
    r"test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored; "
    r"(\d+) measured; (\d+) filtered out"
)


@dataclass(frozen=True)
class EvidenceResult:
    ok: bool
    detail: str = ""


def split_spec(spec: str) -> tuple[str, str]:
    if spec.startswith("cargo:"):
        return "cargo", spec[len("cargo:") :].split("::", 1)[0]
    if spec.startswith("playwright:"):
        return "playwright", spec[len("playwright:") :].split("::", 1)[0]
    return "pytest", spec.split("::", 1)[0]


def looks_like_test(kind: str, file: str) -> bool:
    name = Path(file).name.lower()
    if name in {"readme.md", "readme"}:
        return False
    folded = file.replace("\\", "/")
    if kind == "pytest":
        return name.endswith(".py") and "test" in name
    if kind == "cargo":
        return name.endswith(".rs") and ("test" in name or "/tests/" in f"/{folded}")
    if kind == "playwright":
        return name.endswith((".spec.ts", ".spec.js", ".test.ts", ".test.js"))
    return False


def command_for(root: Path, spec: str) -> tuple[list[str], Path] | None:
    kind, _file = split_spec(spec)
    if kind == "pytest":
        return (
            [
                sys.executable,
                "-m",
                "pytest",
                "-q",
                "--tb=line",
                "-p",
                "no:cacheprovider",
                f"--rootdir={root}",
                spec,
            ],
            root,
        )
    if kind == "cargo":
        body = spec[len("cargo:") :]
        file, separator, selector = body.partition("::")
        if not separator or not selector:
            return None
        parts = Path(file).parts
        if not parts:
            return None
        manifest = root / parts[0] / "Cargo.toml"
        return (
            ["cargo", "test", "--locked", "--manifest-path", str(manifest), selector],
            root,
        )
    if kind == "playwright":
        body = spec[len("playwright:") :]
        file, separator, selector = body.partition("::")
        relative = Path(file)
        if relative.parts and relative.parts[0] == "e2e":
            relative = Path(*relative.parts[1:])
        command = ["npx", "playwright", "test", str(relative), "--reporter=line"]
        if separator and selector:
            command.extend(["-g", selector])
        return command, root / "e2e"
    return None


def _counts(output: str) -> dict[str, int]:
    counts = {"passed": 0, "failed": 0, "skipped": 0, "error": 0, "xfailed": 0}
    tail = [line.strip() for line in output.splitlines() if line.strip()][-12:]
    for line in tail:
        if not _TIME.search(line) and not re.fullmatch(
            r"(?:\d+ (?:passed|failed|skipped|errors?|xfailed|xpassed)(?:, )?)+",
            line,
        ):
            continue
        for number, label in _COUNT.findall(line):
            key = "error" if label.startswith("error") else label
            if key == "xpassed":
                key = "passed"
            if key in counts:
                counts[key] += int(number)
    return counts


def judge_output(kind: str, code: int, output: str) -> EvidenceResult:
    if kind == "cargo":
        return _judge_cargo(code, output)
    if code == 4:
        return EvidenceResult(False, "was not collected")
    if code == 5 or "no tests ran" in output or "No tests found" in output:
        return EvidenceResult(False, "collected no tests")
    counts = _counts(output)
    if counts["failed"] or counts["error"] or counts["xfailed"]:
        return EvidenceResult(False, "failed")
    if counts["skipped"]:
        return EvidenceResult(False, "skipped")
    if code != 0:
        return EvidenceResult(False, "failed")
    if counts["passed"] < 1:
        return EvidenceResult(False, "collected no tests")
    return EvidenceResult(True, "")


def _judge_cargo(code: int, output: str) -> EvidenceResult:
    matches = _CARGO.findall(output)
    if not matches:
        return EvidenceResult(False, "failed" if code else "collected no tests")
    passed = failed = ignored = filtered = 0
    status_ok = code == 0
    for status, count_passed, count_failed, count_ignored, _measured, count_filtered in matches:
        passed += int(count_passed)
        failed += int(count_failed)
        ignored += int(count_ignored)
        filtered += int(count_filtered)
        if status.lower() != "ok":
            status_ok = False
    if failed or not status_ok:
        return EvidenceResult(False, "failed")
    if passed < 1 and ignored:
        return EvidenceResult(False, "skipped")
    if passed < 1:
        detail = "was not collected" if filtered else "collected no tests"
        return EvidenceResult(False, detail)
    return EvidenceResult(True, "")


def run_evidence(root: Path, spec: str) -> EvidenceResult:
    kind, _file = split_spec(spec)
    prepared = command_for(root, spec)
    if prepared is None:
        return EvidenceResult(False, "was not collected")
    command, cwd = prepared
    env = os.environ.copy()
    if kind == "pytest":
        env["PYTEST_ADDOPTS"] = ""
        env["PYTHONPATH"] = os.pathsep.join([str(root / "engine"), env.get("PYTHONPATH", "")])
    try:
        result = subprocess.run(
            command,
            cwd=cwd,
            env=env,
            capture_output=True,
            text=True,
        )
    except OSError:
        return EvidenceResult(False, "failed")
    return judge_output(kind, result.returncode, result.stdout + "\n" + result.stderr)
