"""Run one piece of acceptance evidence and judge the result.

A file that exists is not evidence. The runner has to collect the named test
and pass it. A skip, an empty file, a missing id, or a failure rejects the
category. Pytest paths, ``cargo:crate/tests/file.rs::test_name``, and
``playwright:e2e/tests/file.spec.ts`` are the supported identities.

Two categories that collect the same test are not independent. A Rust identity
is one integration-test target and one exact test name. A Playwright title is
an exact match, not a substring.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

_COUNT = re.compile(r"(\d+) (passed|failed|skipped|errors?|xfailed|xpassed)")
_TIME = re.compile(r" in \d+(?:\.\d+)?(?:ms|s|m|h)|\(\d+(?:\.\d+)?(?:ms|s|m|h)\)")
_CARGO = re.compile(
    r"test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored; "
    r"(\d+) measured; (\d+) filtered out"
)
_CARGO_CASE = re.compile(r"^test (.+?) \.\.\. (ok|FAILED|ignored)\b", re.M)
_PLAYWRIGHT_MARK = {"✓": "passed", "✔": "passed", "✘": "failed", "×": "failed", "-": "skipped"}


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


def _parts(file: str) -> tuple[str, ...]:
    return tuple(part for part in Path(file).parts if part not in {".", ""})


def _integration_target(file: str) -> str | None:
    parts = _parts(file)
    if len(parts) == 3 and parts[1] == "tests" and parts[2].endswith(".rs"):
        return Path(parts[2]).stem
    if len(parts) == 4 and parts[1] == "tests" and parts[3] == "main.rs":
        return parts[2]
    return None


def _playwright_file(file: str) -> str:
    parts = list(_parts(file))
    if parts and parts[0] != "e2e":
        parts = ["e2e", *parts]
    return Path(*parts).as_posix() if parts else ""


def _selector(spec: str) -> str | None:
    if spec.startswith("cargo:"):
        _file, separator, name = spec[len("cargo:") :].partition("::")
        return name if separator and name else None
    if spec.startswith("playwright:"):
        _file, separator, name = spec[len("playwright:") :].partition("::")
        return name if separator and name else None
    return None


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
        target = _integration_target(file)
        parts = _parts(file)
        if not separator or not selector or target is None or not parts:
            return None
        manifest = root / parts[0] / "Cargo.toml"
        return (
            [
                "cargo",
                "test",
                "--locked",
                "--manifest-path",
                str(manifest),
                "--test",
                target,
                selector,
                "--",
                "--exact",
            ],
            root,
        )
    if kind == "playwright":
        body = spec[len("playwright:") :]
        file, separator, selector = body.partition("::")
        relative = Path(file)
        if relative.parts and relative.parts[0] == "e2e":
            relative = Path(*relative.parts[1:])
        command = ["npx", "playwright", "test", relative.as_posix(), "--reporter=line"]
        if relative.parts[:1] == ("tables",):
            # These start their own host, so they have a configuration of their own.
            command.extend(["--config", "tables.config.ts", "--project", "chromium"])
        if separator and selector:
            # Playwright matches the project, the file, and the title. The title is the end.
            command.extend(["-g", f"{re.escape(selector)}$"])
        return command, root / "e2e"
    return None


def collect_identities(root: Path, spec: str) -> set[str]:
    """Tests this spec would run, as stable ids.

    Pytest ids come from collection. Rust ids are the integration target and
    the exact test name. A Playwright file covers every title in that file.
    """
    kind, file = split_spec(spec)
    if kind == "pytest":
        return _collect_pytest(root, spec)
    if kind == "cargo":
        target = _integration_target(file)
        selector = _selector(spec)
        parts = _parts(file)
        if target is None or not selector or not parts:
            return set()
        return {f"{parts[0]}::{target}::{selector}"}
    if kind == "playwright":
        canonical = _playwright_file(file)
        if not canonical:
            return set()
        selector = _selector(spec)
        if selector:
            return {f"{canonical}::{selector}"}
        return {f"{canonical}::*"}
    return set()


def identities_overlap(left: set[str], right: set[str]) -> bool:
    if left & right:
        return True
    return _covers(left, right) or _covers(right, left)


def _covers(group: set[str], specific: set[str]) -> bool:
    for item in group:
        if not item.endswith("::*"):
            continue
        prefix = item[:-1]
        if any(test.startswith(prefix) for test in specific):
            return True
    return False


def _collect_pytest(root: Path, spec: str) -> set[str]:
    command = [
        sys.executable,
        "-m",
        "pytest",
        "--collect-only",
        "-q",
        "--tb=no",
        "-p",
        "no:cacheprovider",
        f"--rootdir={root}",
        spec,
    ]
    env = os.environ.copy()
    env["PYTEST_ADDOPTS"] = ""
    env["PYTHONPATH"] = os.pathsep.join([str(root / "engine"), env.get("PYTHONPATH", "")])
    try:
        result = subprocess.run(
            command,
            cwd=root,
            env=env,
            capture_output=True,
            text=True,
        )
    except OSError:
        return set()
    file = Path(spec.split("::", 1)[0]).as_posix()
    root_prefix = root.resolve().as_posix().rstrip("/") + "/"
    found: set[str] = set()
    for raw in result.stdout.splitlines():
        node = raw.strip().replace("\\", "/")
        if not node or " collected" in node:
            continue
        if node.startswith(root_prefix):
            node = node[len(root_prefix) :]
        if node.startswith("::"):
            node = f"{file}{node}"
        elif ".py::" not in node:
            continue
        found.add(node)
    return found


def _counts(output: str) -> dict[str, int]:
    counts = {"passed": 0, "failed": 0, "skipped": 0, "error": 0, "xfailed": 0}
    # The summary can sit above a web-server log, so the whole output is read.
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    for line in lines:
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


def judge_output(
    kind: str,
    code: int,
    output: str,
    expected: str | None = None,
) -> EvidenceResult:
    if kind == "cargo":
        return _judge_cargo(code, output, expected)
    result = _judge_counted(code, output)
    if kind == "playwright" and expected:
        return _judge_named_playwright(result, output, expected)
    return result


def _judge_counted(code: int, output: str) -> EvidenceResult:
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


def _cargo_summary(code: int, output: str) -> EvidenceResult:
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


def _judge_cargo(code: int, output: str, expected: str | None) -> EvidenceResult:
    if expected is None:
        return _cargo_summary(code, output)
    cases = _CARGO_CASE.findall(output)
    named = [status for name, status in cases if name == expected]
    others = [name for name, _status in cases if name != expected]
    if "FAILED" in named:
        return EvidenceResult(False, "failed")
    if others:
        if "ok" in named:
            return EvidenceResult(False, "matched a different test")
        if "ignored" in named:
            return EvidenceResult(False, "skipped")
        return EvidenceResult(False, "was not collected")
    if "ok" in named:
        return _cargo_summary(code, output)
    if "ignored" in named:
        return EvidenceResult(False, "skipped")
    return _cargo_summary(code, output)


_ANSI = re.compile(r"\x1B\[[0-9;]*[A-Za-z]")


def _playwright_cases(output: str) -> list[tuple[str, str]]:
    cases: list[tuple[str, str]] = []
    for raw in output.splitlines():
        stripped = _ANSI.sub("", raw).strip()
        if not stripped or "›" not in stripped:
            continue
        status = _PLAYWRIGHT_MARK.get(stripped[0])
        if status is None and re.match(r"\[\d+/\d+\]", stripped):
            # The line reporter names the test as it runs and puts the verdict in the summary.
            status = "ran"
        if status is None:
            continue
        title = stripped.split("›")[-1].strip()
        title = re.sub(r"\s*\([\d.]+(?:ms|s|m|h)\)\s*$", "", title)
        if title:
            cases.append((title, status))
    return cases


def _judge_named_playwright(
    counted: EvidenceResult,
    output: str,
    expected: str,
) -> EvidenceResult:
    cases = _playwright_cases(output)
    named = [status for title, status in cases if title == expected]
    others = [title for title, status in cases if title != expected]
    if "failed" in named:
        return EvidenceResult(False, "failed")
    if ("passed" in named or "ran" in named) and others:
        return EvidenceResult(False, "matched a different test")
    if "passed" in named or "ran" in named:
        if counted.ok:
            return counted
        return EvidenceResult(False, counted.detail or "failed")
    if "skipped" in named:
        return EvidenceResult(False, "skipped")
    if others or counted.ok:
        return EvidenceResult(False, "was not collected")
    return counted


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
    output = result.stdout + "\n" + result.stderr
    verdict = judge_output(kind, result.returncode, output, _selector(spec))
    if kind == "playwright" and not verdict.ok:
        # Keep the register verdict concise and expose the browser error in pytest capture.
        print(output[-4000:], file=sys.stderr)
    return verdict
