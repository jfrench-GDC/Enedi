"""Mapped mechanics run as procedures and follow the ruleset's numbers."""

import unittest

from dmcore.engines import brp
from dmcore.procedure_sets import parts
from dmcore.procedures import construct, diagnose, document, run
from dmcore.systems import profile_for


def _set(doc, key, number):
    for row in doc["values"]:
        if row["id"] == key:
            row["initial"] = number
            return
    raise AssertionError(key)


class TestDiceboundMechanics(unittest.TestCase):
    def setUp(self):
        self.doc = profile_for("dicebound")["procedures"]

    def test_binding_uses_the_rulesets_budget(self):
        bound = run(self.doc, "bind", seed=1)
        self.assertEqual(bound["status"], "completed")
        self.assertTrue(bound["outputs"]["success"])
        self.assertEqual(bound["outputs"]["total"], 10)
        self.assertEqual(bound["outputs"]["margin"], 4)
        _set(self.doc, "point_budget", 100)
        over = run(self.doc, "bind", seed=1)
        self.assertFalse(over["outputs"]["success"])
        self.assertEqual(over["outputs"]["total"], 100)

    def test_the_pool_follows_the_dice_the_ruleset_declares(self):
        faces = {"die": [6, 6, 6, 6, 6, 6, 6, 6]}
        opened = run(self.doc, "pool", seed=1, force=faces)
        self.assertEqual(opened["outputs"]["total"], 24)
        self.assertEqual(opened["outputs"]["margin"], 4)
        _set(self.doc, "die_count", 2)
        smaller = run(self.doc, "pool", seed=1, force=faces)
        self.assertEqual(smaller["outputs"]["total"], 12)
        _set(self.doc, "die_sides", 8)
        wider = run(self.doc, "pool", seed=1, force=faces)
        self.assertEqual(wider["outputs"]["margin"], 8)

    def test_a_lit_room_heals_the_rulesets_amount(self):
        self.assertEqual(run(self.doc, "light", seed=1)["outputs"]["total"], 1)
        _set(self.doc, "lit_entry_heal", 4)
        self.assertEqual(run(self.doc, "light", seed=1)["outputs"]["total"], 4)

    def test_vitals_use_the_rulesets_split(self):
        split = {"hp": 1, "sanity_spent": 1}
        self.assertFalse(run(self.doc, "vitals", split, seed=1)["outputs"]["success"])
        self.assertEqual(run(self.doc, "vitals", split, seed=1)["outputs"]["total"], 25)
        _set(self.doc, "starting_vitals", 2)
        fitted = run(self.doc, "vitals", split, seed=1)
        self.assertTrue(fitted["outputs"]["success"])
        self.assertEqual(fitted["outputs"]["total"], 2)

    def test_a_round_with_no_reactions_cannot_react(self):
        inputs = {"dc": 1, "proficiency": 5}
        held = run(self.doc, "react", inputs, seed=1, force={"die": [20]})
        self.assertTrue(held["outputs"]["success"])
        _set(self.doc, "reactions_per_round", 0)
        spent = run(self.doc, "react", inputs, seed=1, force={"die": [20]})
        self.assertFalse(spent["outputs"]["success"])
        self.assertEqual(spent["outputs"]["margin"], 0)

    def test_the_original_checks_stay_on_their_ids(self):
        ids = [row["id"] for row in self.doc["procedures"]]
        for ident in ("open_pool", "check", "gate", "attack", "boss_attack", "sanity_toll", "counter"):
            self.assertIn(ident, ids)
        self.assertEqual(self.doc["revision"], "dicebound-full-1")
        situational = next(row for row in self.doc["procedures"] if row["id"] == "situational")
        self.assertEqual(situational["label"], "Resolve a situational check")
        self.assertEqual(situational["steps"][0]["call"], "gate")


class TestOtherFamilies(unittest.TestCase):
    def test_a_percentile_resolve_is_the_engines_resolve(self):
        doc = profile_for("coc7")["procedures"]
        result = run(doc, "resolve", {"roll": 40, "value": 50}, seed=1)
        success, total, margin, _level = parts(brp.resolve(40, 50, "regular"))
        self.assertEqual(result["status"], "completed")
        self.assertEqual(result["outputs"]["success"], success)
        self.assertEqual(result["outputs"]["total"], total)
        self.assertEqual(result["outputs"]["margin"], margin)

    def test_ember_does_not_gain_dicebound_procedures(self):
        doc = profile_for("ember-lite")["procedures"]
        labels = {row["label"] for row in doc["procedures"]}
        self.assertNotIn("Bind a character", labels)
        self.assertNotIn("bind", {row["id"] for row in doc["procedures"]})


class TestBlankAuthoring(unittest.TestCase):
    def test_a_blank_document_runs_from_the_values_it_declares(self):
        doc = document(
            [construct(
                "toll", "Toll",
                [
                    {"op": "adjust", "resource": "sanity",
                     "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "value.toll"}]}},
                    {"op": "set", "name": "success", "type": "boolean",
                     "value": {"calc": "gt", "of": [{"ref": "resource.sanity"}, {"lit": 0}]}},
                    {"op": "set", "name": "total", "type": "number",
                     "value": {"ref": "resource.sanity"}},
                    {"op": "set", "name": "margin", "type": "number",
                     "value": {"ref": "value.toll"}},
                ],
                outputs=[
                    {"name": "success", "type": "boolean"},
                    {"name": "total", "type": "number"},
                    {"name": "margin", "type": "number"},
                ],
            )],
            resources=[{
                "id": "sanity", "label": "Sanity", "min": 0, "max": 40,
                "initial": 10, "owner": "personal",
            }],
            values=[{"id": "toll", "type": "number", "initial": 1}],
        )
        self.assertEqual(diagnose(doc), [])
        cheap = run(doc, "toll", seed=1)
        doc["values"][0]["initial"] = 4
        dear = run(doc, "toll", seed=1)
        self.assertEqual(cheap["status"], "completed")
        self.assertEqual(cheap["outputs"]["margin"], 1)
        self.assertEqual(cheap["outputs"]["total"], 9)
        self.assertEqual(dear["outputs"]["margin"], 4)
        self.assertEqual(dear["outputs"]["total"], 6)


if __name__ == "__main__":
    unittest.main()
