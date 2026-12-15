"""Record golden replay tapes from the Python procedure runner.

Runs the engine test suites with the runner instrumented, and writes every
distinct run and resume it sees to ``tests/golden/procedure_tapes.json``. Each
tape holds the call's exact inputs and digests of what came back, split into
three tiers so another executor (the Rust core) can be checked step by step:

- ``outcome``: status, outputs, events, changes, spending, waiting prompt, values
- ``text``: the trace and explanation lines
- ``state``: the saved session that a later resume starts from

Sets inside the runner (``facts``, ``fired``) are sorted before hashing, because
Python does not keep their order between processes.

Usage, from ``engine/``::

    python3 tools/record_procedure_tapes.py            # record
    python3 tools/record_procedure_tapes.py --check    # replay and compare
"""

from __future__ import annotations

import argparse
import copy
import json
import sys
import unittest
from pathlib import Path

ENGINE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ENGINE))

from dmcore import core_bridge, procedures  # noqa: E402
from dmcore.contract import canonical, digest_of  # noqa: E402

TAPES = ENGINE / "tests" / "golden" / "procedure_tapes.json"

# Suites that exercise the procedure runner. Kept explicit so a recording is repeatable.
SUITES = (
    "tests.test_procedures",
    "tests.test_procedure_operand",
    "tests.test_runtime",
    "tests.test_contract",
    "tests.test_blank_authoring",
    "tests.test_book_plan",
    "tests.test_examples",
    "tests.test_one_compiler",
    "tests.test_no_fake_fields",
    "tests.test_procedure_sets",
    "tests.test_reaction_limit",
    "tests.test_workbench",
    "tests.test_release",
    "tests.test_paper_rule",
    "tests.test_procedure_play",
)

OUTCOME_KEYS = (
    "status", "reason", "outputs", "events", "mutations", "captures", "spent", "ended",
    "unlocked", "conditions", "zones", "waiting", "values", "settled", "originals",
)
TEXT_KEYS = ("trace", "explanation")
UNORDERED_SESSION_KEYS = ("facts", "fired")


def _plain(value):
    """A JSON-safe deep copy, or None when the value cannot be written as JSON."""
    try:
        return json.loads(canonical(value))
    except (TypeError, ValueError):
        return None


def normal_session(session: dict) -> dict:
    data = copy.deepcopy(session)
    for key in UNORDERED_SESSION_KEYS:
        if isinstance(data.get(key), list):
            data[key] = sorted(data[key], key=canonical)
    # The document is pinned by its own digest on the tape.
    data.pop("document", None)
    return data


def digests(result: dict) -> dict:
    outcome = {key: result[key] for key in OUTCOME_KEYS if key in result}
    text = {key: result.get(key) for key in TEXT_KEYS}
    session = result.get("session")
    return {
        "outcome": digest_of(outcome),
        "text": digest_of(text),
        "state": digest_of(normal_session(session)) if isinstance(session, dict) else None,
        "status": result.get("status"),
    }


class Recorder:
    def __init__(self):
        self.documents: dict[str, dict] = {}
        self.tapes: dict[str, dict] = {}

    def _doc(self, doc) -> str | None:
        plain = _plain(doc)
        if plain is None:
            return None
        key = digest_of(plain)
        self.documents.setdefault(key, plain)
        return key

    def keep(self, call: dict, result) -> None:
        if not isinstance(result, dict) or call is None:
            return
        plain_result = _plain(result)
        if plain_result is None:
            return
        call = dict(call)
        call["expect"] = digests(plain_result)
        key = digest_of({k: v for k, v in call.items() if k != "expect"})
        self.tapes.setdefault(key, call)

    def install(self) -> None:
        recorder = self
        original_start = procedures.Runner.start
        original_resume = procedures.resume

        def start(self, procedure_id, inputs=None, *, actor="table"):
            # Capture the runner exactly as start() sees it. Subclasses (the table's
            # TableRunner) roll through the engine's dice, so they are not tapes.
            call = None
            if type(self) is procedures.Runner:
                session = _plain(self.to_dict())
                listeners = _plain(self.listeners)
                if session is not None and listeners is not None:
                    call = {
                        "kind": "start",
                        "document": recorder._doc(self.doc),
                        "session": normal_session(session),
                        "listeners": listeners,
                        "break_after_pay": bool(getattr(self, "break_after_pay", False)),
                        "procedure": procedure_id,
                        "inputs": _plain(inputs or {}),
                        "actor": actor,
                    }
            result = original_start(self, procedure_id, inputs, actor=actor)
            recorder.keep(call, result)
            return result

        def resume(session, choice=None, *, break_after_pay=False):
            data = session["session"] if (
                isinstance(session, dict) and "document" not in session and "session" in session
            ) else session
            plain = _plain(data)
            call = None
            if plain is not None:
                call = {
                    "kind": "resume",
                    "document": recorder._doc(data.get("document")),
                    "session": normal_session(plain),
                    "applied_before": sorted((plain.get("applied") or {}).keys()),
                    "choice": _plain(choice),
                    "break_after_pay": bool(break_after_pay),
                }
            result = original_resume(session, choice, break_after_pay=break_after_pay)
            recorder.keep(call, result)
            return result

        procedures.Runner.start = start
        procedures.resume = resume

    def write(self, path: Path) -> None:
        payload = {
            "version": 1,
            "about": "Golden tapes from dmcore.procedures. Regenerate with tools/record_procedure_tapes.py.",
            "documents": dict(sorted(self.documents.items())),
            "tapes": [self.tapes[key] for key in sorted(self.tapes)],
        }
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(payload, sort_keys=True, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


def record() -> int:
    recorder = Recorder()
    recorder.install()
    loader = unittest.TestLoader()
    suite = unittest.TestSuite(loader.loadTestsFromName(name) for name in SUITES)
    outcome = unittest.TextTestRunner(verbosity=0, stream=sys.stderr).run(suite)
    if not outcome.wasSuccessful() or not recorder.tapes:
        print("Recording failed, original tapes retained", file=sys.stderr)
        return 1
    recorder.write(TAPES)
    print(f"{len(recorder.tapes)} tapes, {len(recorder.documents)} documents -> {TAPES.relative_to(ENGINE)}")
    return 0 if outcome.wasSuccessful() else 1


def replay(tape: dict, documents: dict, executor: str = core_bridge.PYTHON) -> dict:
    """Run one tape through the selected bridge and return its digests."""
    doc = copy.deepcopy(documents[tape["document"]])
    if tape["kind"] == "start":
        session = copy.deepcopy(tape["session"])
        session["document"] = doc
        runner = procedures.Runner.from_dict(session)
        runner.listeners = copy.deepcopy(tape["listeners"])
        runner.break_after_pay = tape["break_after_pay"]
        result = core_bridge.start_runner(
            executor, runner, tape["procedure"], copy.deepcopy(tape["inputs"]), actor=tape["actor"]
        )
    else:
        session = copy.deepcopy(tape["session"])
        session["document"] = doc
        result = core_bridge.resume(
            executor, session, copy.deepcopy(tape["choice"]), break_after_pay=tape["break_after_pay"]
        )
    return digests(_plain(result))


def check(executor: str = core_bridge.PYTHON) -> int:
    if executor == core_bridge.RUST and not core_bridge.rust_available():
        print("EXECUTOR_UNAVAILABLE: no Rust executor to compare", file=sys.stderr)
        return 2
    data = json.loads(TAPES.read_text(encoding="utf-8"))
    failures = 0
    for index, tape in enumerate(data["tapes"]):
        try:
            got = replay(tape, data["documents"], executor)
        except Exception as exc:  # a tape that now raises is a difference too
            got = {"error": f"{type(exc).__name__}: {exc}"}
        if got != tape["expect"]:
            failures += 1
            if failures <= 10:
                print(f"tape {index} ({tape['kind']} {tape.get('procedure', '')}): expected {tape['expect']}, got {got}")
    print(f"{len(data['tapes']) - failures}/{len(data['tapes'])} tapes match")
    return 1 if failures else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="replay the tapes instead of recording")
    parser.add_argument("--executor", choices=core_bridge.EXECUTORS, default=core_bridge.PYTHON)
    args = parser.parse_args()
    if args.executor != core_bridge.PYTHON and not args.check:
        parser.error("use --check when selecting the Rust executor")
    return check(args.executor) if args.check else record()


if __name__ == "__main__":
    sys.exit(main())
