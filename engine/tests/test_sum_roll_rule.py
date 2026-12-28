"""Rust and Python refuse the same summed totals when a book is published."""

import unittest

from dmcore import core_bridge
from dmcore.procedures import construct, document, publication_errors

ROLL = {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6}
TOTAL = {"read": "die", "reading": "sum"}
STORE = {"op": "set", "name": "total", "type": "number", "value": TOTAL}


def _light(amount):
    return {"op": "adjust", "resource": "light", "amount": amount}


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class SumRollRule(unittest.TestCase):
    def test_both_publishers_agree(self):
        for refused, steps in (
            (True, [ROLL, _light({"lit": 1})]),
            (True, [ROLL, STORE]),
            (False, [ROLL]),
            (False, [ROLL, _light(TOTAL)]),
            (False, [ROLL, STORE, _light({"ref": "total"})]),
        ):
            doc = document([construct("try", "Try", steps)], revision="sum", resources=[
                {"id": "light", "min": 0, "max": 9, "initial": 1, "owner": "personal"},
            ])
            found = [row["message"] for row in publication_errors(doc)]
            bundle = core_bridge.compile_bundle({
                "id": "sum", "name": "Sum", "family": "blank", "sheet": "written", "procedures": doc,
            })
            native = [str(row.get("message")) for row in bundle.get("diagnostics") or []]
            with self.subTest(steps=steps):
                self.assertEqual(any("sum roll" in row for row in found), refused, found)
                self.assertEqual(any("sum roll" in row for row in native), refused, native)


if __name__ == "__main__":
    unittest.main()
