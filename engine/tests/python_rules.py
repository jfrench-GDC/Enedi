"""What the retired Python rules answered, kept as fixed expected values.

``python_games/answers.json`` holds each question that a test here asks and the
answer the Python rules gave to it on 30 December 2026, the last day the
repository held them. A question that was never asked of them has no answer, so
a new test writes down its own expected numbers.
"""

import json
from pathlib import Path
from types import SimpleNamespace

ANSWERS = json.loads((Path(__file__).parent / "python_games" / "answers.json").read_text(encoding="utf-8"))


class Rules:
    """A part of the Python rules by name, such as ``Rules("engines").tiny.test``."""

    def __init__(self, path):
        self.path = path

    def __getattr__(self, name):
        return Rules(f"{self.path}.{name}")

    def __call__(self, *args, **how):
        plain = [list(value) if isinstance(value, range) else value for value in args]
        key = f"{self.path} {json.dumps([plain, how], sort_keys=True, default=str)}"
        held = ANSWERS[key]
        return SimpleNamespace(**held["said"]) if "said" in held else held["is"]
