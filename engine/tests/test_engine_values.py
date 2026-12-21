"""Engine values are typed, and a procedure reads one by naming it."""

import unittest

from dmcore.contract import compile_profile
from dmcore.procedures import run
from dmcore.rulings import merge_rules


def _profile():
    return {
        "id": "field-book",
        "rules": {
            "target": 4,
            "quiet": False,
            "names": ["ada"],
            "check": "1d20",
            "bands": {"low": 1, "high": 3},
            "reactions_per_round": 1,
        },
        "procedures": {
            "version": 1,
            "revision": "values-1",
            "resources": [
                {"id": "reaction", "label": "Reaction", "min": 0, "max": 9, "initial": 1, "owner": "personal"},
            ],
            "procedures": [
                {
                    "id": "search",
                    "label": "Search",
                    "outputs": [
                        {"name": "total", "type": "number"},
                        {"name": "on", "type": "boolean"},
                    ],
                    "steps": [
                        {"op": "set", "name": "total", "type": "number", "value": {"ref": "value.target"}},
                        {"op": "set", "name": "on", "type": "boolean", "value": {"ref": "value.quiet"}},
                    ],
                },
                {
                    "id": "decoy",
                    "label": "target",
                    "steps": [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
                },
                {
                    "id": "guard",
                    "label": "Guard",
                    "available": {"calc": "gte", "of": [{"ref": "value.reactions_per_round"}, {"lit": 1}]},
                    "steps": [{"op": "adjust", "resource": "reaction", "amount": {"lit": -1}}],
                },
            ],
        },
    }


class TestEngineValues(unittest.TestCase):
    def test_a_procedure_reads_a_typed_value_and_a_label_does_not(self):
        compiled = compile_profile(_profile())
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        kinds = {row["id"]: row["type"] for row in compiled["document"]["values"]}
        self.assertEqual(kinds["target"], "number")
        self.assertEqual(kinds["quiet"], "switch")
        self.assertEqual(kinds["names"], "list")
        self.assertEqual(kinds["check"], "dice")
        self.assertEqual(kinds["bands"], "table")
        played = run(compiled["plan"]["document"], "search")
        self.assertEqual(played["outputs"]["total"], 4)
        self.assertIs(played["outputs"]["on"], False)
        self.assertEqual(compiled["readers"]["target"], ["search"])
        self.assertNotIn("decoy", compiled["readers"]["target"])
        self.assertEqual(compiled["readers"]["reactions_per_round"], ["guard"])

        changed = _profile()
        changed["rules"]["target"] = 9
        again = compile_profile(changed)
        self.assertEqual(run(again["plan"]["document"], "search")["outputs"]["total"], 9)

    def test_an_unrelated_resource_called_reaction_does_not_bind_a_setting(self):
        profile = _profile()
        guard = profile["procedures"]["procedures"][-1]
        del guard["available"]
        compiled = compile_profile(profile)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        self.assertEqual(compiled["readers"]["reactions_per_round"], [])
        profile["rules"]["reactions_per_round"] = 0
        guard["available"] = {"calc": "gte", "of": [{"ref": "value.reactions_per_round"}, {"lit": 1}]}
        compiled = compile_profile(profile)
        self.assertEqual(compiled["readers"]["reactions_per_round"], ["guard"])
        self.assertEqual(run(compiled["plan"]["document"], "guard")["status"], "refused")

    def test_a_new_ruleset_keeps_an_author_value_and_a_family_sheet_does_not(self):
        written = merge_rules("written", {"target": 4, "quiet": False})
        self.assertEqual(written["target"], 4)
        self.assertIs(written["quiet"], False)
        self.assertNotIn("target", merge_rules("dice", {"target": 4}))
