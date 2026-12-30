"""Treat the natural as 10, then add this seat's own sheet modifier.

The catalog decision is recorded here before a procedures campaign plays it.
No die is rolled. A tie meets the difficulty. One point under leaves the sheet
and the other character alone. Attack, save, take 20, damage, initiative, and
opportunity stay on the catalog. d20 stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import take10_document
from tests.host import (
    compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, Roller, run, Runner, Scenario, StateStore, systems,
)


TARGET = 15
ADA_WIS = 4
BO_WIS = 5
ADA_STR = 9
BO_STR = 8


def _party(*, ada_wis=ADA_WIS, bo_wis=BO_WIS, ada_str=ADA_STR, bo_str=BO_STR):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "abilities": {"STR": ada_str, "WIS": ada_wis},
            "inventory": ["lantern"],
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "abilities": {"STR": bo_str, "WIS": bo_wis},
            "inventory": ["ring"],
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class WrittenD20Take10(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_uses_lit_ten_and_not_a_die(self):
        doc = take10_document()
        self.assertEqual(diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "take10")
        self.assertEqual(steps[0], {
            "op": "set", "name": "natural", "type": "number", "value": {"lit": 10},
        })
        self.assertNotIn("roll", [step["op"] for step in steps])
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["value"]["of"][0], {"ref": "natural"})
        self.assertEqual(steps[1]["value"]["of"][1], {"ref": "resource.modifier"})
        self.assertEqual(steps[2]["op"], "compare")
        self.assertEqual(steps[2]["right"], {"ref": "value.target"})
        grant = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "d20-take10", "name": "Take 10", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "take10"
        )
        self.assertEqual(stored["steps"][0]["value"], {"lit": 10})
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.modifier"})

    def test_one_under_leaves_the_mark_and_a_tie_marks_the_pass(self):
        over = run(
            take10_document(target=15), "take10", {},
            actor="ada",
        )
        # Document initial modifier is 0, so 10 vs 15 misses.
        self.assertEqual(over["outputs"]["total"], 10)
        self.assertEqual(over["outputs"]["success"], False)
        self.assertEqual(over["outputs"]["mark"], 0)
        self.assertEqual(_kept(over, "modifier"), 0)
        self.assertEqual(_kept(over, "hp"), 10)
        self.assertEqual(_kept(over, "mark"), 0)

        runner = Runner(take10_document(target=15))
        runner.values[("ada", "modifier")] = ADA_WIS
        missed = runner.start("take10", {}, actor="ada")
        self.assertEqual(missed["outputs"]["total"], 14)
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["mark"], 0)
        self.assertEqual(_kept(missed, "hp"), 10)
        self.assertEqual(_kept(missed, "modifier"), ADA_WIS)

        runner = Runner(take10_document(target=15))
        runner.values[("bo", "modifier")] = BO_WIS
        tied = runner.start("take10", {}, actor="bo")
        self.assertEqual(tied["outputs"]["total"], 15)
        self.assertTrue(tied["outputs"]["success"])
        self.assertEqual(tied["outputs"]["mark"], 1)
        self.assertEqual(_kept(tied, "hp", "bo"), 10)
        self.assertEqual(_kept(tied, "modifier", "bo"), BO_WIS)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "take10")


class RustD20Take10(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = take10_document(target=TARGET)
        systems.save_profile({
            "id": "d20-take10", "name": "Take 10", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Hall", "ruleset": "d20-take10",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(),
        }
        built = Scenario.from_dict(scene).build_campaign(campaign, seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, scene, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=FakeRoller())

    def test_a_new_campaign_uses_one_seats_modifier_and_leaves_the_other(self):
        engine = self._open("take10-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)

        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "take10",
                 "target": "ada", "command_id": "take10-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)

        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "take10",
             "command_id": "take10-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertIsNone(missed["roll"])
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").data["abilities"]["WIS"], BO_WIS)
        self.assertEqual(engine._resolve("ada").data["abilities"]["STR"], ADA_STR)

        tied = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "take10",
             "command_id": "take10-tie"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertIsNone(tied["roll"])
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").data["abilities"]["STR"], BO_STR)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "modifier"), ADA_WIS)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "modifier"), BO_WIS)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
