"""What the retired Python rules answered, kept as fixed expected values.

``python_games/answers.json`` holds each question that a test here asks and the
answer the Python rules gave to it on 30 December 2026, the last day the
repository held them. A question that was never asked of them has no answer, so
a new test writes down its own expected numbers.
"""

import json
import os
from pathlib import Path
from types import SimpleNamespace

KEPT = Path(__file__).parent / "python_games" / "answers.json"
ANSWERS = json.loads(KEPT.read_text(encoding="utf-8")) if KEPT.is_file() else {}


class Rules:
    """A part of the Python rules by name, such as ``Rules("engines").tiny.test``."""

    def __init__(self, path):
        self.path = path

    def __getattr__(self, name):
        return Rules(f"{self.path}.{name}")

    def __call__(self, *args, **how):
        plain = [list(value) if isinstance(value, range) else value for value in args]
        key = f"{self.path} {json.dumps([plain, how], sort_keys=True, default=str)}"
        if os.environ.get("ASK_PYTHON"):
            _ask(self.path, key, args, how)
        held = ANSWERS[key]
        return SimpleNamespace(**held["said"]) if "said" in held else held["is"]


def _ask(path, key, args, how):
    import dataclasses
    import importlib

    if path == "gate":
        from dmcore.gate import Gate
        said = Gate(**{k: v for k, v in how.items() if k != "natural"}).resolve(how["natural"])
    elif path == "lantern":
        said = _lantern(*args)
    else:
        parts = path.split(".")
        try:
            home = importlib.import_module("dmcore." + ".".join(parts[:-1]))
        except ModuleNotFoundError:
            home = importlib.import_module("dmcore." + ".".join(parts[:-2]))
            home = getattr(home, parts[-2])
        said = getattr(home, parts[-1])(*args, **how)
    if dataclasses.is_dataclass(said):
        kept = {f.name: getattr(said, f.name) for f in dataclasses.fields(said)}
        kept.update({name: getattr(said, name) for name, value in vars(type(said)).items() if isinstance(value, property)})
        held = {"said": kept}
    else:
        held = {"is": said}
    ANSWERS[key] = json.loads(json.dumps(held, default=str))


def _lantern(action, target, face=None):
    from dmcore import kernels
    book = json.loads((KEPT.parent / "rulesets" / "lantern-struggle.json").read_text(encoding="utf-8"))["kernels"]
    seats = {"ada": kernels.initial_actor_state(book), "mark": kernels.initial_actor_state(book, opposition=True)}
    held = lambda name: {seat: state[f"kernel_{name}"] for seat, state in seats.items()}
    return kernels.resolve(book, action, "ada", target, held("resources"), lambda _sides: face,
                           tracks=held("tracks"), hands=held("hand"))


def _keep():
    """Each test process adds what it asked to the one file."""
    import fcntl
    with open(KEPT.with_suffix(".lock"), "w") as turn:
        fcntl.flock(turn, fcntl.LOCK_EX)
        rows = json.loads(KEPT.read_text(encoding="utf-8")) if KEPT.is_file() else {}
        rows.update(ANSWERS)
        body = ",\n".join(f"{json.dumps(k)}: {json.dumps(v)}" for k, v in sorted(rows.items()))
        KEPT.write_text("{\n" + body + "\n}\n", encoding="utf-8")


if os.environ.get("ASK_PYTHON"):
    import atexit
    atexit.register(_keep)
