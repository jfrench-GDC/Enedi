"""One compiler reads the saved ruleset. The book is text that the plan writes."""

import unittest

from dmcore.book_plan import reading
from dmcore.contract import compile_profile
from dmcore.systems import profile_for


def _search():
    return {
        "version": 1,
        "revision": "one",
        "resources": [
            {"id": "ada", "label": "Ada", "min": 0, "max": 6, "initial": 0, "owner": "personal"},
        ],
        "procedures": [{
            "id": "search",
            "label": "Search",
            "outputs": [{"name": "total", "type": "number"}],
            "steps": [{
                "op": "set", "name": "total", "type": "number",
                "value": {"ref": "resource.ada"},
            }],
        }],
    }


class TestOneCompiler(unittest.TestCase):
    def test_the_profile_compiles_to_one_version_two_plan(self):
        profile = {
            "id": "field-book",
            "runtime_status": "procedures",
            "procedures": _search(),
            "characters": [{"id": "ada", "name": "Ada", "traits": ["keen"]}],
            "kit": {"items": {"lamp": {"id": "lamp", "name": "Lamp", "light": 2}}},
            "world": {"climates": {"fog": {"label": "Fog", "severity": 1}}},
            "rules": {"target": 4},
            "layout": {"player": {"hero": ["actions"]}, "gm": {"scene": ["actions"]}},
            "book": {"reading": [{"id": "note", "text": "This sentence is not a rule."}]},
        }
        compiled = compile_profile(profile)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        document = compiled["document"]
        self.assertEqual(document["version"], 2)
        self.assertEqual(document["definitions"]["templates"][0]["id"], "lamp")
        self.assertEqual(document["definitions"]["places"][0]["id"], "fog")
        self.assertEqual(document["values"], [{"id": "target", "type": "number", "initial": 4}])
        self.assertEqual(document["behaviour"]["procedures"][0]["automation_level"], "Manual")
        self.assertEqual(document["seats"]["player"]["hero"], ["actions"])
        self.assertEqual(compiled["plan"]["document"]["resources"][0]["initial"], 1)
        prose = reading(compiled)
        self.assertIn("Search", prose["reading"][0]["text"])
        again = compile_profile({**profile, "book": {"reading": [{"id": "note", "text": "Different advice."}]}})
        self.assertEqual(again["digest"], compiled["digest"])

    def test_a_table_gap_and_a_prose_cost_are_refused_on_their_pages(self):
        gap = compile_profile({
            "id": "gap",
            "procedures": _search(),
            "world": {"tables": [{
                "id": "omen",
                "min": 1,
                "max": 6,
                "rows": [
                    {"name": "low", "min": 1, "max": 3, "consumer": "search"},
                    {"name": "high", "min": 5, "max": 6, "consumer": "search"},
                ],
            }]},
        })
        self.assertFalse(gap["ok"])
        self.assertTrue(any("missing coverage" in row["message"] for row in gap["diagnostics"]))
        prose = compile_profile({
            "id": "prose",
            "procedures": _search(),
            "kit": {"items": {"lamp": {
                "id": "lamp", "name": "Lamp",
                "plays": [{"name": "Shine", "cost": "one light"}],
            }}},
        })
        self.assertFalse(prose["ok"])
        self.assertTrue(any("prose cost" in row["message"] for row in prose["diagnostics"]))

    def test_a_built_in_ruleset_is_not_replaced_by_the_procedure_plan(self):
        compiled = compile_profile(profile_for("dicebound"))
        self.assertTrue(compiled["builtin"])
        self.assertIsNone(compiled["plan"])
