"""Roll 2d6 and succeed when any face meets the Tiny success number.

The catalog decision is recorded here before a procedures campaign plays it.
Any face at or over 5 succeeds. Focus succeeds on 4+. Traits are fiction
tags and are not read as a rating. A miss leaves hit points and the other
seat alone. Tiny stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import tiny_test_document
from tests.host import (
    Engine, EngineError, FakeRoller, Roller, Scenario, StateStore, compile_profile, diagnose,
    execute_action, panel, replay_playthrough, run, systems,
)


# Seed 7's first two 2d6 pairs are 3 then 2, and 4 then 6.
# 3 and 2 miss a test. 4 and 6 succeed. Focus would pass on that first 4.
ADA_HP = 6
BO_HP = 8
ADA_TRAITS = ["Brave", "Quick"]
BO_TRAITS = ["Keen"]


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": ADA_HP, "max_hp": ADA_HP,
            "heritage": "Human", "traits": list(ADA_TRAITS),
            "weapon_group": "light melee",
        },
        {
            "id": "bo", "name": "Bo", "hp": BO_HP, "max_hp": BO_HP,
            "heritage": "Fey", "traits": list(BO_TRAITS),
            "weapon_group": "ranged",
        },
    ]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class WrittenTinyTest(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_reuses_roll_sum_and_the_highest_face(self):
        doc = tiny_test_document()
        self.assertEqual(diagnose(doc), [])
        test = next(row for row in doc["procedures"] if row["id"] == "test")
        focus = next(row for row in doc["procedures"] if row["id"] == "focus")
        self.assertEqual(test["steps"][0], {
            "op": "roll", "as": "die", "count": {"lit": 2}, "sides": 6, "mode": "sum",
        })
        self.assertEqual(test["steps"][1]["value"], {"read": "die", "reading": "highest"})
        self.assertEqual(test["steps"][2]["right"], {"lit": 5})
        self.assertEqual(focus["steps"][2]["right"], {"lit": 4})
        grant = next(
            step for step in test["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "tiny-test", "name": "Tiny test", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "test"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["count"], {"lit": 2})
        self.assertEqual(stored["steps"][0]["sides"], 6)
        self.assertEqual(stored["steps"][1]["value"]["reading"], "highest")

        missed = run(doc, "test", {}, force={"die": [4, 2]}, actor="ada")
        self.assertEqual(missed["outputs"]["total"], 4)
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["mark"], 0)
        made = run(doc, "test", {}, force={"die": [5, 1]}, actor="ada")
        self.assertEqual(made["outputs"]["total"], 5)
        self.assertTrue(made["outputs"]["success"])
        self.assertEqual(made["outputs"]["mark"], 1)
        focused = run(doc, "focus", {}, force={"die": [4, 2]}, actor="ada")
        self.assertEqual(focused["outputs"]["total"], 4)
        self.assertTrue(focused["outputs"]["success"])
        self.assertEqual(focused["outputs"]["mark"], 1)
        low = run(doc, "focus", {}, force={"die": [3, 2]}, actor="ada")
        self.assertEqual(low["outputs"]["total"], 3)
        self.assertFalse(low["outputs"]["success"])
        self.assertEqual(low["outputs"]["mark"], 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor, action="test"):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


class RustTinyTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = tiny_test_document()
        systems.save_profile({
            "id": "tiny-test", "name": "Tiny test", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Corridor", "ruleset": "tiny-test",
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

    def test_a_new_campaign_marks_a_pass_and_leaves_the_other_seat(self):
        engine = self._open("tiny-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertFalse(_offer(engine, "ada", "focus")["blocked"])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
        self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
        self.assertEqual(engine._resolve("ada").hp, ADA_HP)
        self.assertEqual(engine._resolve("bo").hp, BO_HP)
        self.assertEqual(engine._resolve("ada").data["traits"], ADA_TRAITS)
        self.assertEqual(engine._resolve("bo").data["traits"], BO_TRAITS)

        # Seed 7's first two d6s are 3 then 2. Both miss a test.
        engine.roller = Roller(seed=7)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "test",
             "command_id": "test-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 5)
        self.assertEqual(_faces(engine), [3, 2])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
        self.assertEqual(engine._resolve("ada").data["traits"], ADA_TRAITS)
        self.assertEqual(engine._resolve("bo").data["traits"], BO_TRAITS)
        self.assertEqual(engine._resolve("bo").hp, BO_HP)

        rolled = list(engine.roller.history)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "test",
                 "target": "ada", "command_id": "test-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, rolled)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)

        # The next pair is 4 then 6. Focus succeeds on that 4.
        focused = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "focus",
             "command_id": "focus-hit"},
            engine,
        )
        self.assertTrue(focused["hit"])
        self.assertEqual(focused["roll"], 10)
        self.assertEqual(_faces(engine), [3, 2, 4, 6])
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
        self.assertEqual(engine._resolve("ada").hp, ADA_HP)
        self.assertEqual(engine._resolve("bo").hp, BO_HP)
        self.assertEqual(engine._resolve("bo").data["traits"], BO_TRAITS)
        self.assertEqual(engine._resolve("ada").data["heritage"], "Human")

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), ADA_HP)
        self.assertEqual(_current(restored, "bo", "hp"), ADA_HP)
        self.assertEqual(restored._resolve("bo").hp, BO_HP)
