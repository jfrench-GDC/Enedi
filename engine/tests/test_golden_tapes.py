"""The Python runner still reproduces every recorded golden tape.

The same tapes are the conformance suite for the Rust core (``core/``). When a
change to the runner is intended, re-record with ``tools/record_procedure_tapes.py``
and say why in the commit.
"""

import importlib.util
import json
import sys
import unittest
from pathlib import Path


def _load_recorder():
    """Load the tape recorder without binding the name ``tools``.

    Studio pytest runs with ``engine/`` on ``sys.path``. ``from tools....``
    would make ``engine/tools`` the top-level package ``tools`` and hide the
    repository package. This file is loaded as ``engine_procedure_tapes``.
    """
    path = Path(__file__).resolve().parents[1] / "tools" / "record_procedure_tapes.py"
    spec = importlib.util.spec_from_file_location("engine_procedure_tapes", path)
    if spec is None or spec.loader is None:
        raise ImportError(f"cannot load procedure tape recorder from {path}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


_recorder = _load_recorder()
TAPES = _recorder.TAPES
replay = _recorder.replay


class GoldenTapeTests(unittest.TestCase):
    def test_every_tape_replays_with_the_same_digests(self):
        data = json.loads(Path(TAPES).read_text(encoding="utf-8"))
        self.assertGreater(len(data["tapes"]), 100)
        different = []
        for index, tape in enumerate(data["tapes"]):
            if replay(tape, data["documents"]) != tape["expect"]:
                different.append(index)
        self.assertEqual(different, [], f"{len(different)} tapes changed")


if __name__ == "__main__":
    unittest.main()
