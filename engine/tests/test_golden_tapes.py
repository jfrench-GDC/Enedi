"""The Python runner still reproduces every recorded golden tape.

The same tapes are the conformance suite for the Rust core (``core/``). When a
change to the runner is intended, re-record with ``tools/record_procedure_tapes.py``
and say why in the commit.
"""

import json
import unittest
from pathlib import Path

from tools.record_procedure_tapes import TAPES, replay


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
