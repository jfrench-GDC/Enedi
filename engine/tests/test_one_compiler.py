"""One compiler reads the saved ruleset. The book is text that the plan writes."""

import unittest

from dmcore.book_plan import reading
from dmcore.contract import compile_document, compile_profile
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
        resources = compiled["plan"]["document"]["resources"]
        self.assertTrue(any(row["id"] == "lamp.light" and row["initial"] == 2 for row in resources))
        self.assertTrue(any(row["id"] == "fog.severity" and row["initial"] == 1 for row in resources))
        self.assertNotIn("lamp", compiled["sources"])
        self.assertNotIn("fog", compiled["sources"])
        self.assertEqual(compiled["sources"]["lamp.light"], "kit.items.lamp.light")
        self.assertEqual(compiled["sources"]["fog.severity"], "world.climates.fog.severity")

        plain = {key: value for key, value in profile.items() if key not in ("kit", "world")}
        compiled = compile_profile(plain)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        document = compiled["document"]
        self.assertEqual(document["version"], 2)
        self.assertEqual(document["definitions"]["templates"], [])
        self.assertEqual(document["definitions"]["places"], [])
        self.assertEqual(document["values"], [{"id": "target", "type": "number", "initial": 4}])
        self.assertEqual(document["behaviour"]["procedures"][0]["automation_level"], "automated")
        self.assertEqual(compiled["plan"]["document"]["procedures"][0]["automation_level"], "automated")
        self.assertEqual(document["seats"]["player"]["hero"], ["actions"])
        self.assertEqual(compiled["plan"]["document"]["resources"][0]["initial"], 0)
        self.assertNotIn("ada", compiled["sources"])
        prose = reading(compiled)
        self.assertIn("Search", prose["reading"][0]["text"])
        again = compile_profile({**plain, "book": {"reading": [{"id": "note", "text": "Different advice."}]}})
        self.assertEqual(again["digest"], compiled["digest"])

    def test_an_executed_definition_is_on_the_plan_and_a_dropped_one_is_refused(self):
        from dmcore.procedures import run

        profile = {
            "id": "field-book",
            "procedures": {
                "version": 1,
                "revision": "one",
                "tracks": [{"id": "tide", "label": "Tide", "min": 0, "max": 9, "initial": 0}],
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "outputs": [{"name": "total", "type": "number"}],
                    "steps": [{
                        "op": "set", "name": "total", "type": "number",
                        "value": {"ref": "track.tide"},
                    }],
                }],
            },
            "world": {"clocks": {"tide": {"label": "Tide", "max": 4, "initial": 1}}},
        }
        compiled = compile_profile(profile)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        track = next(row for row in compiled["plan"]["document"]["tracks"] if row["id"] == "tide")
        self.assertEqual(track["initial"], 1)
        self.assertEqual(run(compiled["plan"]["document"], "search")["outputs"]["total"], 1)
        profile["world"]["clocks"]["tide"]["initial"] = 4
        moved = compile_profile(profile)
        self.assertEqual(run(moved["plan"]["document"], "search")["outputs"]["total"], 4)

        document = compiled["document"]
        document["definitions"]["facts"] = ["map"]
        document["behaviour"]["procedures"][0]["available"] = {"fact": "map"}
        held = compile_document(document)
        self.assertTrue(held["ok"], held.get("diagnostics"))
        self.assertEqual(held["plan"]["document"]["facts"], ["map"])
        self.assertEqual(run(held["plan"]["document"], "search")["status"], "completed")
        document["definitions"]["facts"] = []
        missing = compile_document(document)
        self.assertEqual(run(missing["plan"]["document"], "search")["status"], "refused")

        document["definitions"]["templates"] = [{"id": "lamp", "kind": "items", "light": 2}]
        dropped = compile_document(document)
        self.assertFalse(dropped["ok"])
        self.assertIsNone(dropped.get("plan"))
        self.assertTrue(any(
            row["path"] == "definitions.templates.lamp" and row["code"] == "NOT_EXECUTABLE"
            for row in dropped["diagnostics"]
        ))

    def test_stored_executable_definitions_stay_and_unexecuted_ones_are_refused(self):
        from dmcore.procedures import run

        compiled = compile_profile({
            "id": "kept",
            "procedures": {
                "version": 1,
                "revision": "kept",
                "zones": [{"id": "draw"}, {"id": "hand"}],
                "tracks": [{"id": "tide", "min": 0, "max": 4, "initial": 2}],
                "facts": ["map"],
                "values": [{"id": "target", "type": "number", "initial": 4}],
                "cards": [{"id": "spark"}],
                "instruments": [{"id": "omen", "faces": [{"value": {"number": 1}, "weight": 1}]}],
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "outputs": [{"name": "total", "type": "number"}],
                    "steps": [{
                        "op": "set", "name": "total", "type": "number",
                        "value": {"ref": "track.tide"},
                    }],
                }],
            },
        })
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        document = compiled["plan"]["document"]
        self.assertEqual([row["id"] for row in document["zones"]], ["draw", "hand"])
        self.assertEqual(next(row["initial"] for row in document["tracks"] if row["id"] == "tide"), 2)
        self.assertEqual(document["facts"], ["map"])
        self.assertEqual(document["values"], [{"id": "target", "type": "number", "initial": 4}])
        self.assertEqual(document["cards"], [{"id": "spark"}])
        self.assertEqual([row["id"] for row in document["instruments"]], ["omen"])
        self.assertEqual(run(document, "search")["outputs"]["total"], 2)

        refused = compile_profile({
            "id": "kept",
            "procedures": {
                "version": 1,
                "revision": "kept",
                "templates": [{"id": "omen"}],
                "abilities": [{"id": "shine"}],
                "fields": [{"id": "hope"}],
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "steps": [{"op": "set", "name": "total", "type": "number", "value": {"lit": 1}}],
                }],
            },
        })
        self.assertFalse(refused["ok"])
        self.assertIsNone(refused.get("plan"))
        paths = [row["path"] for row in refused["diagnostics"]]
        self.assertIn("definitions.templates.omen", paths)
        self.assertIn("behaviour.abilities.shine", paths)
        self.assertIn("definitions.fields.hope", paths)
        self.assertTrue(all(row["code"] == "NOT_EXECUTABLE" for row in refused["diagnostics"]))

        dropped = compile_profile({
            "id": "kept",
            "procedures": {
                "version": 1,
                "revision": "kept",
                "places": [{"id": "room"}],
                "tables": [{"id": "omen"}],
                "templates": [{"id": "lamp"}],
                "conditions": [{"id": "wet", "modifier": 1}],
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "steps": [{"op": "set", "name": "total", "type": "number", "value": {"lit": 1}}],
                }],
            },
        })
        self.assertFalse(dropped["ok"])
        self.assertIsNone(dropped.get("plan"))
        dropped_paths = [row["path"] for row in dropped["diagnostics"]]
        for path in (
            "definitions.places.room",
            "definitions.tables.omen",
            "definitions.templates.lamp",
            "definitions.conditions.wet.modifier",
        ):
            self.assertIn(path, dropped_paths)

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
