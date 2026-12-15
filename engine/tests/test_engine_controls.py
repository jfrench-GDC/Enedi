"""The Engine page publishes only a procedure the author actually named."""

import unittest

from dmcore.contract import compile_profile, offered_actions


def _ruleset(steps):
    return {
        "id": "field-book",
        "procedures": {
            "version": 1,
            "revision": "engine-1",
            "procedures": [
                {
                    "id": "search",
                    "label": "Search",
                    "outputs": [{"name": "found", "type": "number"}],
                    "steps": steps,
                },
                {
                    "id": "helper",
                    "label": "Helper",
                    "available": {"after": "search"},
                    "inputs": [{"name": "room", "type": "number"}],
                    "outputs": [{"name": "found", "type": "number"}],
                    "steps": [{"op": "set", "name": "found", "type": "number", "value": {"lit": 1}}],
                },
            ],
        },
    }


class TestEngineControls(unittest.TestCase):
    def test_a_call_names_its_procedure_and_maps_each_input(self):
        unnamed = compile_profile(_ruleset([
            {"op": "call", "procedure": "", "max_depth": 4},
        ]))
        self.assertFalse(unnamed["ok"])
        self.assertTrue(any("name the procedure" in row["message"] for row in unnamed["diagnostics"]))

        unmapped = compile_profile(_ruleset([
            {"op": "call", "procedure": "helper", "inputs": {}, "max_depth": 4},
        ]))
        self.assertFalse(unmapped["ok"])
        self.assertTrue(any("map the input room" in row["message"] for row in unmapped["diagnostics"]))

        named = compile_profile(_ruleset([
            {"op": "call", "procedure": "helper", "inputs": {"room": {"lit": 1}}, "max_depth": 4},
        ]))
        self.assertTrue(named["ok"], named.get("diagnostics"))
        self.assertEqual(offered_actions(named), ["search"])
