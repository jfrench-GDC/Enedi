#!/usr/bin/env python3
"""Agent and CI entry point for the Studio and Rules core test commands.

Run from anywhere as ``python tools/agent_ci.py``. The repository root is the
directory that contains this file's parent. An open pytest from that root is
not the Studio suite: that suite uses working directory ``engine/``. A skipped
Studio ``cargo test``, or a pytest against an already-installed ``enedi-core``,
does not count as green. This script rebuilds the wheel from this checkout
and force-reinstalls that file.

Default (no flags, or ``--all``), in order:

1. ``maturin build --locked`` for ``core/`` with the python feature, then
   ``pip install --force-reinstall`` of that wheel. On Linux the wheel keeps
   the system SQLite that CPython already loads. A repaired wheel that vendors
   a second SQLite lets another connection write while the store holds the
   campaign lock.
2. ``cargo test --locked`` for ``web/``, the browser desks.
3. ``python -m pytest`` with working directory ``engine/`` (Studio), one worker
   for each processor. That collection includes
   ``engine/tests/test_field_consumers.py``. It leaves out ``BUILDS_STUDIO``.
4. ``core/tests`` with pytest, from the repository root with
   ``PYTHONPATH=engine``. ``--rules`` runs these and the engine files in
   ``RULES_PYTEST``, for the Windows job. Step 3 has already run those here.
5. ``cargo fmt --check``, ``cargo test --locked``, and
   ``cargo clippy --locked --all-targets --features python -- -D warnings``.
6. ``cargo test`` for ``studio/Cargo.toml`` with working directory ``studio/``
   and ``RUNE_PERF_WARN=0``. Studio uses the gate interpreter through ``DM_PYTHON``.
   Then the ``BUILDS_STUDIO`` files, which compile Studio themselves.
7. From ``engine/``: ``python tools/record_procedure_tapes.py --check``, then
   the same command with ``--executor rust``.

``--core``, ``--engine``, ``--studio``, and ``--tapes`` are the slices CI
jobs call. Each installs the wheel it needs. ``--tapes`` without ``--executor`` replays Python and then Rust.
``--executor rust`` is the Rust replay alone.

Packaging, signing, the wasm32 browser check, dependency install, and the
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
from dataclasses import dataclass, field
from importlib.util import find_spec
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WHEELS = ROOT / "wheels"

# The Rules core workflow list. Do not shorten it. The Studio suite is a
# separate command with working directory engine/. test_m2_pile_game.py is
# --studio-book, because it compiles Studio.
RULES_PYTEST = (
    "core/tests",
    "engine/tests/test_core_bridge.py",
    "engine/tests/test_procedure_play.py",
    "engine/tests/test_campaign_executor.py",
    "engine/tests/test_live_dice.py",
    "engine/tests/test_nested_procedures.py",
    "engine/tests/test_one_compiler.py",
    "engine/tests/test_rust_authority.py",
    "engine/tests/test_authoring_roundtrip.py",
    "engine/tests/test_m2_neutrality.py",
    *(p.relative_to(ROOT).as_posix() for p in sorted((ROOT / "engine/tests").glob("test_m2_*.py"))
      if p.name not in ("test_m2_neutrality.py", "test_m2_pile_game.py")),
)

# These run ``cargo test`` in studio/, so they belong where Studio is compiled.
# test_m5_requirements.py repeats tests that --core and --studio run. The
# acceptance register runs that file as evidence, so only the full gate has it here.
STUDIO_BOOK = "tests/test_m2_pile_game.py"
STUDIO_REPEATS = "tests/test_m5_requirements.py"
BUILDS_STUDIO = (STUDIO_BOOK, STUDIO_REPEATS)

# One worker for each processor. An idle worker takes tests from a busy one.
# Without pytest-xdist the same tests run one after another.
SIDE_BY_SIDE = ("-n", "auto", "--dist", "worksteal") if find_spec("xdist") else ()

_PYTEST_SUMMARY = re.compile(
    r"\d+\s+(?:passed|failed|skipped|error|errors|xfailed|xpassed|warning|warnings)\b",
    re.IGNORECASE,
)


@dataclass
class Step:
    """One process. ``argv`` is what runs. ``display_argv`` is that command
    with a placeholder substituted for ``--list`` before a wheel exists."""

    kind: str
    argv: list[str]
    cwd: Path
    env: dict[str, str]
    display_env: tuple[tuple[str, str], ...] = ()
    manifest: str = ""
    wheel_install: bool = False
    display_argv: list[str] = field(default_factory=list)

    def line(self) -> str:
        shown = self.display_argv or self.argv
        rendered = " ".join(shlex.quote(part) for part in shown)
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


def maturin_step() -> Step:
    argv = [
        "maturin",
        "build",
        "--locked",
        "--manifest-path",
        "core/Cargo.toml",
        "--features",
        "python",
        "-o",
        "wheels",
    ]
    # POSIX locks are per process. A vendored SQLite is a second library, so
    # CPython's sqlite3 can BEGIN IMMEDIATE while NativeStore holds the writer.
    if sys.platform.startswith("linux"):
        argv.extend(["--compatibility", "linux", "--auditwheel", "skip"])
    return Step(
        kind="build",
        argv=argv,
        cwd=ROOT,
        env=_env({}),
    )


def install_step() -> Step:
    """Placeholder until ``maturin build`` names the wheel it just wrote."""
    real = _python(
        "-m",
        "pip",
        "install",
        "--force-reinstall",
        "--no-index",
        "wheels/<enedi-core wheel from that build>",
    )
    return Step(
        kind="build",
        argv=real,
        display_argv=real,
        cwd=ROOT,
        env=_env({}),
        wheel_install=True,
    )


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
    ignored = [f"--ignore={path}" for path in BUILDS_STUDIO]
    share = [f"--part={part}", "tests"] if part else []
    return _engine_pytest("-rs", "--durations=15", *SIDE_BY_SIDE, *ignored, *share)


def studio_pytest_step(full: bool) -> Step:
    return _engine_pytest(*(BUILDS_STUDIO if full else (STUDIO_BOOK,)))


def web_step() -> Step:
    return Step(
        kind="cargo",
        argv=["cargo", "test", "--locked", "--manifest-path", "web/Cargo.toml"],
        cwd=ROOT,
        env=_env({}),
    )


def rules_pytest_step(files: tuple[str, ...]) -> Step:
    updates = {"PYTHONPATH": "engine"}
    return Step(
        kind="pytest",
        argv=_python("-m", "pytest", "-q", *SIDE_BY_SIDE, *files),
        cwd=ROOT,
        env=_env(updates),
        display_env=tuple(updates.items()),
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
            "--features",
            "python",
            "--",
            "-D",
            "warnings",
        ],
        cwd=ROOT,
        env=_env({}),
    )


def studio_step() -> Step:
    # Studio's Finder lookup can select an unrelated system installation.
    # Exercise the wheel that this gate installed in the active interpreter.
    updates = {"RUNE_PERF_WARN": "0", "DM_PYTHON": sys.executable}
    return Step(
        kind="cargo",
        argv=["cargo", "test"],
        cwd=ROOT / "studio",
        env=_env(updates),
        display_env=tuple(updates.items()),
        manifest="studio/Cargo.toml",
    )


def tape_step(executor: str | None) -> Step:
    argv = _python("tools/record_procedure_tapes.py", "--check")
    if executor:
        argv.extend(["--executor", executor])
    return Step(kind="tapes", argv=argv, cwd=ROOT / "engine", env=_env({}))


def build_plan(args: argparse.Namespace) -> list[Step]:
    named = (
        args.core or args.engine or args.studio or args.tapes or args.rules or args.studio_book
    )
    full = args.all or (not named and args.executor is None)
    # Only the engine suite is split. What goes with it runs beside part 1.
    first = args.part is None or args.part.startswith("1/")
    steps: list[Step] = []
    if full or args.engine or args.rules or args.studio or args.studio_book:
        steps.append(maturin_step())
        steps.append(install_step())
    if full or args.engine or args.studio:
        steps.append(host_step())
    if full or args.engine:
        if first:
            steps.append(web_step())
        steps.append(engine_pytest_step(args.part))
    if (full or args.engine or args.rules) and first:
        # The engine suite has run the rest of the rules list by now.
        steps.append(rules_pytest_step(RULES_PYTEST if args.rules else ("core/tests",)))
    if full or args.core:
        steps.extend([fmt_step(), core_test_step(), clippy_step()])
    if full or args.studio:
        steps.append(studio_step())
    if full or args.studio or args.studio_book:
        steps.append(studio_pytest_step(full))
    if full or args.tapes:
        which = None if full else args.executor
        if which in (None, "python"):
            steps.append(tape_step(None))
        if which in (None, "rust"):
            steps.append(tape_step("rust"))
    return steps


def _snapshot(directory: Path) -> dict[str, int]:
    if not directory.is_dir():
        return {}
    return {path.name: path.stat().st_mtime_ns for path in directory.glob("*.whl")}


def _new_wheels(before: dict[str, int]) -> list[Path]:
    if not WHEELS.is_dir():
        return []
    found: list[Path] = []
    for path in WHEELS.glob("*.whl"):
        if "enedi" not in path.name:
            continue
        if before.get(path.name) != path.stat().st_mtime_ns:
            found.append(path)
    return sorted(found, key=lambda path: path.stat().st_mtime_ns)


def _wheels_in_log(output: str) -> list[Path]:
    """Maturin prints the wheel it wrote. Use that if the file mtime did not move."""
    found: list[Path] = []
    for token in re.findall(r"[^\s\"']+\.whl", output):
        path = Path(token)
        if not path.is_absolute():
            path = ROOT / path
        if path.is_file() and "enedi" in path.name:
            found.append(path)
    return found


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
    if kind == "tapes":
        return [line for line in lines if "tapes match" in line]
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
    before: dict[str, int] = {}
    maturin_log = ""
    for step in steps:
        if step.argv[:1] == ["maturin"]:
            before = _snapshot(WHEELS)
            code, maturin_log = _run(step)
            if code != 0:
                return code
            continue
        if step.wheel_install:
            built = _new_wheels(before) or _wheels_in_log(maturin_log)
            if not built:
                print(step.line(), flush=True)
                print("counts: exit 1, no pass/fail summary in the output", flush=True)
                print("no wheel written to wheels/", file=sys.stderr, flush=True)
                return 1
            for wheel in built:
                relative = wheel.relative_to(ROOT).as_posix()
                step.argv = _python(
                    "-m",
                    "pip",
                    "install",
                    "--force-reinstall",
                    "--no-index",
                    relative,
                )
                step.display_argv = []
                code, _output = _run(step)
                if code != 0:
                    return code
            continue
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
        help="rebuild the core wheel, cargo test in web/, pytest from engine/, and core/tests",
    )
    parser.add_argument(
        "--part",
        metavar="N/M",
        help="with --engine: run part N of M of the engine suite, for machines that share it",
    )
    parser.add_argument(
        "--studio",
        action="store_true",
        help="rebuild the core wheel, cargo test in studio/, and the pytest file that compiles Studio",
    )
    parser.add_argument(
        "--tapes",
        action="store_true",
        help="golden tape replay from engine/ (Python, then --executor rust)",
    )
    parser.add_argument(
        "--rules",
        action="store_true",
        help="Rules core pytest file list after installing the wheel from this commit",
    )
    parser.add_argument(
        "--studio-book",
        action="store_true",
        help="install the wheel, compile Studio, and play the book its test writes (the Windows job)",
    )
    parser.add_argument(
        "--executor",
        choices=("python", "rust"),
        help="with --tapes, replay one executor",
    )
    parser.add_argument("--list", action="store_true", help="print the commands and do not run them")
    args = parser.parse_args(argv)
    if args.all and args.executor:
        parser.error("--all replays both tape executors; use --tapes --executor to select one")
    if args.executor and not args.tapes:
        parser.error("--executor filters the --tapes slice")
    return args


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
