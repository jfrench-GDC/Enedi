"""A helper keeps its outputs, captures, and branch, and the caller can read the return."""

import unittest

from tests.host import resume, EngineError, diagnose, run
from tests.steps import construct, document


def _set(name, kind, value):
    return {"op": "set", "name": name, "type": kind, "value": value}


class TestNestedProcedures(unittest.TestCase):
    def _pair(self, helper_steps, caller_steps, helper_outputs, caller_outputs, **helper_extra):
        helper = construct("helper", "Helper", helper_steps, outputs=helper_outputs)
        helper.update(helper_extra)
        caller = construct("caller", "Caller", caller_steps, outputs=caller_outputs)
        return document([caller, helper], revision="nested")

    def test_the_caller_reads_the_helper_return(self):
        doc = self._pair(
            [
                _set("n", "number", {"lit": 7}),
                {"op": "branch", "when": {"calc": "eq", "of": [{"ref": "n"}, {"lit": 7}]},
                 "then": [_set("success", "boolean", {"lit": True, "type": "boolean"})],
                 "else": [_set("success", "boolean", {"lit": False, "type": "boolean"})]},
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
                _set("face", "number", {"read": "die", "reading": "sum"}),
            ],
            [
                _set("success", "boolean", {"lit": False, "type": "boolean"}),
                _set("n", "number", {"lit": 1}),
                {"op": "call", "procedure": "helper"},
                _set("seen", "boolean", {"ref": "success"}),
                _set("got", "number", {"ref": "n"}),
                _set("got_face", "number", {"ref": "face"}),
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "against": {"lit": 1}},
            ],
            [
                {"name": "success", "type": "boolean"},
                {"name": "n", "type": "number"},
                {"name": "face", "type": "number"},
            ],
            [
                {"name": "seen", "type": "boolean"},
                {"name": "got", "type": "number"},
                {"name": "got_face", "type": "number"},
            ],
        )
        self.assertFalse(diagnose(doc))
        result = run(doc, "caller", {}, force={"die": [6, 1]})
        self.assertEqual(result["outputs"], {"seen": True, "got": 7, "got_face": 6})
        self.assertEqual(result["captures"]["die"]["faces"], [1])
        self.assertEqual(result["captures"]["helper.die.1"]["faces"], [6])
        helper = next(
            row for row in result["session"]["projection"]
            if row.get("outputs", {}).get("face") == 6
        )
        self.assertEqual(helper["outputs"], {"success": True, "n": 7, "face": 6})
        self.assertEqual(helper["captures"]["die"]["faces"], [6])

    def test_a_helper_branch_uses_its_own_value(self):
        doc = self._pair(
            [
                _set("n", "number", {"lit": 7}),
                {"op": "branch", "when": {"calc": "eq", "of": [{"ref": "n"}, {"lit": 7}]},
                 "then": [_set("band", "number", {"lit": 1})],
                 "else": [_set("band", "number", {"lit": 0})]},
            ],
            [
                _set("n", "number", {"lit": 1}),
                {"op": "call", "procedure": "helper"},
                _set("got_band", "number", {"ref": "band"}),
                {"op": "branch", "when": {"calc": "eq", "of": [{"ref": "n"}, {"lit": 7}]},
                 "then": [_set("caller_band", "number", {"lit": 1})],
                 "else": [_set("caller_band", "number", {"lit": 0})]},
            ],
            [{"name": "n", "type": "number"}, {"name": "band", "type": "number"}],
            [{"name": "got_band", "type": "number"}, {"name": "caller_band", "type": "number"}],
        )
        self.assertFalse(diagnose(doc))
        result = run(doc, "caller", {})
        self.assertEqual(result["outputs"], {"got_band": 1, "caller_band": 1})
        helper = next(row["outputs"] for row in result["session"]["projection"] if "band" in row.get("outputs", {}))
        self.assertEqual(helper, {"n": 7, "band": 1})

    def test_a_helper_does_not_borrow_an_undeclared_caller_local(self):
        doc = self._pair(
            [
                {"op": "branch", "when": {"calc": "eq", "of": [{"ref": "n"}, {"lit": 1}]},
                 "then": [_set("band", "number", {"lit": 1})],
                 "else": [_set("band", "number", {"lit": 0})]},
            ],
            [
                _set("n", "number", {"lit": 1}),
                {"op": "call", "procedure": "helper"},
            ],
            [{"name": "band", "type": "number"}],
            [],
        )
        self.assertTrue(diagnose(doc))
        with self.assertRaises(EngineError) as caught:
            run(doc, "caller", {})
        self.assertIn("missing reference n", str(caught.exception))

    def test_a_manual_helper_keeps_its_output_until_someone_continues(self):
        """07. A helper returns its own result, and a manual helper stays suspended until continue."""
        doc = self._pair(
            [_set("n", "number", {"lit": 7})],
            [
                {"op": "call", "procedure": "helper"},
                _set("got", "number", {"ref": "n"}),
            ],
            [{"name": "n", "type": "number"}],
            [{"name": "got", "type": "number"}],
            automation_level="manual",
        )
        self.assertFalse(diagnose(doc))
        paused = run(doc, "caller", {})
        self.assertEqual(paused["status"], "waiting_choice")
        self.assertNotIn("External decision", paused.get("reason") or "")
        done = resume(paused, {"option": "proceed"})
        self.assertEqual(done["status"], "completed")
        self.assertEqual(done["outputs"]["got"], 7)
        helper = next(row["outputs"] for row in done["session"]["projection"] if row.get("outputs", {}).get("n") == 7)
        self.assertEqual(helper, {"n": 7})
