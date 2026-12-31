#!/usr/bin/env python3
"""Agent and CI entry point for the test commands of this repository.

Run from anywhere as ``python tools/agent_ci.py``. The repository root is the
directory that contains this file's parent. The engine suite uses working
directory ``engine/``. A skipped Studio ``cargo test`` does not count as green.

Default (no flags, or ``--all``), in order:

1. ``cargo build --locked`` of ``enedi_host`` and the example ``test_table``,
   which the engine and Studio tests start.
2. ``cargo test --locked`` for ``web/``, the website.
3. ``python -m pytest`` with working directory ``engine/``, one worker for each
   processor. Every table in it plays on the Rust rules. ``--rules`` runs the
   files in ``RULES_PYTEST`` alone, for the Windows job.
4. ``cargo fmt --check``, ``cargo test --locked``, and
   ``cargo clippy --locked --all-targets -- -D warnings`` for ``core/``. The
   test ``executor_tapes`` replays the reference tapes.
5. ``cargo test`` for ``studio/Cargo.toml`` with working directory ``studio/``
   and ``RUNE_PERF_WARN=0``. Some of these tests check a table's state with a
   Python test file, and find this interpreter through ``DM_PYTHON``. Then
   ``STUDIO_REPEATS``, which compiles Studio itself.

``--core``, ``--engine``, ``--studio``, ``--rules``, and ``--studio-book`` are
the slices CI jobs call.

Packaging, signing, Studio's browser build, dependency install, and the
rules-core review upload stay in the workflow. They are setup or publish
steps, not this gate.

Each command is printed before it runs. The process exits on the first
non-zero status. Pass, fail, skip, and ignored counts are whatever the tool
printed. ``--list`` prints the commands and does not run them.
"""

from __future__ import annotations

import argparse
import os
import re
import shlex
import subprocess
import sys
from dataclasses import dataclass
from importlib.util import find_spec
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# What a table does with the rules, for a system that does not run the whole suite.
RULES_PYTEST = (
    "tests/test_table_authority.py",
    "tests/test_automation_modes.py",
    "tests/test_requirement_50_regression.py",
    *(p.relative_to(ROOT / "engine").as_posix()
      for p in sorted((ROOT / "engine/tests").glob("test_m2_*.py"))),
)

# The Studio tests that write a book and play it at a table.
STUDIO_BOOK = "tests::play_rules::"

# This file repeats tests that --core and --studio run. The acceptance register runs
# it as evidence, so only the full gate has it here.
STUDIO_REPEATS = "tests/test_m5_requirements.py"

# One worker for each processor. An idle worker takes tests from a busy one.
# Without pytest-xdist the same tests run one after another.
SIDE_BY_SIDE = ("-n", "auto", "--dist", "worksteal") if find_spec("xdist") else ()

_PYTEST_SUMMARY = re.compile(
    r"\d+\s+(?:passed|failed|skipped|error|errors|xfailed|xpassed|warning|warnings)\b",
    re.IGNORECASE,
)


@dataclass
class Step:
    """One process. ``argv`` is what runs."""

    kind: str
    argv: list[str]
    cwd: Path
    env: dict[str, str]
    display_env: tuple[tuple[str, str], ...] = ()
    manifest: str = ""

    def line(self) -> str:
        rendered = " ".join(shlex.quote(part) for part in self.argv)
        prefix = " ".join(f"{key}={value}" for key, value in self.display_env)
        if prefix:
            rendered = f"{prefix} {rendered}"
        notes: list[str] = []
        if self.cwd != ROOT:
            notes.append(f"working-directory: {self.cwd.relative_to(ROOT).as_posix()}")
        if self.manifest:
            notes.append(f"manifest: {self.manifest}")
        if notes:
            return f"$ ({' '.join(notes)}) {rendered}"
        return f"$ {rendered}"


def _env(updates: dict[str, str]) -> dict[str, str]:
    env = os.environ.copy()
    env.update(updates)
    return env


def _python(*args: str) -> list[str]:
    return [sys.executable, "-u", *args]


def host_step() -> Step:
    # The engine and Studio tests start these programs. Building them here keeps
    # the tests off a missing or an out-of-date one.
    return Step(
        kind="build",
        argv=["cargo", "build", "--locked", "--manifest-path", "core/Cargo.toml",
              "--bin", "enedi_host", "--example", "test_table"],
        cwd=ROOT,
        env=_env({}),
    )


def _engine_pytest(*args: str) -> Step:
    updates = {"PYTHONDONTWRITEBYTECODE": "1"}
    return Step(
        kind="pytest",
        argv=_python("-m", "pytest", "-q", "-p", "no:cacheprovider", *args),
        cwd=ROOT / "engine",
        env=_env(updates),
        display_env=tuple(updates.items()),
    )


def engine_pytest_step(part: str | None = None) -> Step:
    share = [f"--part={part}", "tests"] if part else []
    return _engine_pytest(
        "-rs", "--durations=15", *SIDE_BY_SIDE, f"--ignore={STUDIO_REPEATS}", *share
    )


def web_step() -> Step:
    return Step(
        kind="cargo",
        argv=["cargo", "test", "--locked", "--manifest-path", "web/Cargo.toml"],
        cwd=ROOT,
        env=_env({}),
    )


def fmt_step() -> Step:
    return Step(
        kind="fmt",
        argv=["cargo", "fmt", "--manifest-path", "core/Cargo.toml", "--check"],
        cwd=ROOT,
        env=_env({}),
    )


def core_test_step() -> Step:
    return Step(
        kind="cargo",
        argv=["cargo", "test", "--locked", "--manifest-path", "core/Cargo.toml"],
        cwd=ROOT,
        env=_env({}),
    )


def clippy_step() -> Step:
    return Step(
        kind="clippy",
        argv=[
            "cargo",
            "clippy",
            "--locked",
            "--manifest-path",
            "core/Cargo.toml",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
        cwd=ROOT,
        env=_env({}),
    )


def studio_step(only: str = "") -> Step:
    # Studio's lookup can select an unrelated system installation of Python.
    updates = {"RUNE_PERF_WARN": "0", "DM_PYTHON": sys.executable}
    return Step(
        kind="cargo",
        argv=["cargo", "test", *([only] if only else [])],
        cwd=ROOT / "studio",
        env=_env(updates),
        display_env=tuple(updates.items()),
        manifest="studio/Cargo.toml",
    )


def build_plan(args: argparse.Namespace) -> list[Step]:
    full = args.all or not (
        args.core or args.engine or args.studio or args.rules or args.studio_book
    )
    steps: list[Step] = []
    if full or args.engine or args.rules or args.studio or args.studio_book:
        steps.append(host_step())
    if full or args.engine:
        # Only the engine suite is split. The website's tests run beside part 1.
        if args.part is None or args.part.startswith("1/"):
            steps.append(web_step())
        steps.append(engine_pytest_step(args.part))
    if args.rules:
        steps.append(_engine_pytest(*SIDE_BY_SIDE, *RULES_PYTEST))
    if full or args.core:
        steps.extend([fmt_step(), core_test_step(), clippy_step()])
    if full or args.studio:
        steps.append(studio_step())
    if args.studio_book:
        steps.append(studio_step(STUDIO_BOOK))
    if full:
        steps.append(_engine_pytest(STUDIO_REPEATS))
    return steps


def _summaries(kind: str, output: str) -> list[str]:
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    if kind == "pytest":
        final = [
            line
            for line in lines
            if _PYTEST_SUMMARY.search(line) and re.search(r"\bin\s+\d+(?:\.\d+)?s\b", line)
        ]
        if final:
            return final[-1:]
        matched = [line for line in lines if _PYTEST_SUMMARY.search(line)]
        return matched[-1:]
    if kind == "cargo":
        # Keep ignored counts. Cargo prints one result line per target.
        return [line for line in lines if line.startswith("test result:")]
    return []


def _report(kind: str, output: str, code: int) -> None:
    summaries = _summaries(kind, output)
    if summaries:
        for line in summaries:
            print(f"counts: {line}", flush=True)
        return
    print(f"counts: exit {code}, no pass/fail summary in the output", flush=True)


def _run(step: Step) -> tuple[int, str]:
    print(step.line(), flush=True)
    try:
        proc = subprocess.Popen(
            step.argv,
            cwd=step.cwd,
            env=step.env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
    except OSError as exc:
        print(str(exc), flush=True)
        _report(step.kind, "", 127)
        return 127, ""
    assert proc.stdout is not None
    chunks: list[str] = []
    for line in proc.stdout:
        sys.stdout.write(line)
        sys.stdout.flush()
        chunks.append(line)
    code = proc.wait()
    output = "".join(chunks)
    _report(step.kind, output, code)
    return code, output


def execute(steps: list[Step]) -> int:
    for step in steps:
        code, _output = _run(step)
        if code != 0:
            return code
    return 0


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--all", action="store_true", help="full agent gate (also the default)")
    parser.add_argument(
        "--core",
        action="store_true",
        help="cargo fmt --check, cargo test --locked, and clippy -D warnings",
    )
    parser.add_argument(
        "--engine",
        action="store_true",
        help="cargo test in web/, then pytest from engine/",
    )
    parser.add_argument(
        "--part",
        metavar="N/M",
        help="with --engine: run part N of M of the engine suite, for machines that share it",
    )
    parser.add_argument(
        "--studio",
        action="store_true",
        help="cargo test in studio/",
    )
    parser.add_argument(
        "--rules",
        action="store_true",
        help="the engine tests of what a table does with the rules (the Windows job)",
    )
    parser.add_argument(
        "--studio-book",
        action="store_true",
        help="the Studio tests that write a book and play it (the Windows job)",
    )
    parser.add_argument("--list", action="store_true", help="print the commands and do not run them")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    if not (ROOT / "core" / "Cargo.toml").is_file():
        print("core/Cargo.toml not found next to tools/agent_ci.py", file=sys.stderr)
        return 2
    args = parse_args(argv)
    steps = build_plan(args)
    if args.list:
        for step in steps:
            print(step.line())
        return 0
    code = execute(steps)
    if code != 0:
        print(f"agent gate: failed (exit {code})", flush=True)
        return code
    print("agent gate: passed", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
