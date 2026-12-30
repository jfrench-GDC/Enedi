"""Add the acting seat's sheet modifier to a d20 check.

The catalog decision is recorded here before a procedures campaign plays it.
The die is summed, then that character's own modifier is added, and a tie
meets the difficulty. One point under leaves the sheet and the other character
alone. Ember stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import ability_check_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, Roller, Scenario, StateStore, systems,
)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "check")


class RustEmberCheck(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = ability_check_document()
        systems.save_profile({
            "id": "ember-check", "name": "Ability check", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Hollow", "ruleset": "ember-check",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10, "abilities": {"STR": 4, "WIS": 0}},
                {"id": "bo", "name": "Bo", "hp": 10, "abilities": {"STR": 1, "WIS": 7}},
            ],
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

    def test_the_compiler_adds_the_modifier_after_the_die(self):
        doc = ability_check_document()
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "ember-check", "name": "Ability check", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "check"
        )
        self.assertEqual(steps[0]["op"], "sum")
        self.assertEqual(steps[1]["right"], {"read": "actor.resource.modifier"})
        self.assertEqual(steps[2]["right"], {"read": "settings.value.target"})
        self.assertEqual(steps[3]["op"], "pass")
        self.assertEqual(steps[4]["pass"], [{
            "op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1},
        }])
        self.assertEqual(steps[4]["fail"], [])
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "check"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.modifier"})

    def test_a_new_campaign_uses_one_seats_modifier_and_leaves_the_other(self):
        engine = self._open("ember-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "modifier"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), 7)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 10)

        # Seed 7's first two d20s are 11 then 5. Replay starts that stream over.
        engine.roller = Roller(seed=7)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "check",
             "command_id": "check-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 11)
        self.assertEqual(_current(engine, "ada", "modifier"), 0)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "modifier"), 7)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").data["abilities"]["WIS"], 7)
        self.assertEqual(engine._resolve("ada").data["abilities"]["STR"], 4)

        rolled = list(engine.roller.history)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "check",
                 "target": "ada", "command_id": "check-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, rolled)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), 7)

        tied = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "check",
             "command_id": "check-tie"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertEqual(tied["roll"], 5)
        self.assertEqual(_current(engine, "bo", "modifier"), 7)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "modifier"), 0)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").data["abilities"]["STR"], 1)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "modifier"), 0)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "modifier"), 7)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
