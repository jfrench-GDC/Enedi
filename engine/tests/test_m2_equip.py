"""Ready an item from the pack into a hand.

The catalog decision is recorded here before a procedures campaign plays it.
Equipping holds the item at once and makes it active one round later. The
lantern is the dock's own tool. Dicebound stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import equip_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, Scenario, StateStore, systems,
)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "equip")


def _zones(engine):
    return engine.campaign.procedure_state.get("zones") or {}


class RustEquip(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc=None):
        doc = equip_document() if doc is None else doc
        systems.save_profile({
            "id": "ready-lantern", "name": "Equip", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Slipway", "ruleset": "ready-lantern",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10},
                {"id": "bo", "name": "Bo", "hp": 10},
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

    def test_the_compiler_moves_the_placed_lantern_and_the_pin_keeps_a_branch(self):
        doc = equip_document()
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "ready-lantern", "name": "Equip", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "equip"
        )
        self.assertEqual(steps[0]["effect"], {
            "op": "move", "card": "lantern",
            "from": "actor.zone.pack", "to": "actor.zone.hand",
        })
        self.assertEqual(steps[1]["effect"]["account"], "actor.resource.delay")
        self.assertEqual(steps[1]["effect"]["delta"], {"literal": 1})
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["steps"][0]["op"], "move")
        self.assertEqual(stored["steps"][0]["card"], "lantern")
        self.assertEqual(stored["steps"][1]["resource"], "delay")
        branched = equip_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{"op": "move", "card": "lantern", "from": "pack", "to": "hand"}],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "move")
        engine = self._open("equip-branched", branched)
        held = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "equip",
             "command_id": "equip-branched"},
            engine,
        )
        self.assertEqual(held["outcome"]["id"], "resolved")
        self.assertEqual(_zones(engine).get("hand"), ["lantern"])
        self.assertEqual(_zones(engine).get("pack"), [])

    def test_the_pin_keeps_a_branch_that_takes_its_first_arm(self):
        doc = equip_document()
        profile = {
            "id": "ready-lantern", "name": "Equip", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        branched = equip_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{"op": "move", "card": "lantern", "from": "pack", "to": "hand"}],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "move")
        engine = self._open("equip-branched", branched)
        held = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "equip",
             "command_id": "equip-branched"},
            engine,
        )
        self.assertEqual(held["outcome"]["id"], "resolved")
        self.assertEqual(_zones(engine).get("hand"), ["lantern"])
        self.assertEqual(_zones(engine).get("pack"), [])

    def test_a_new_campaign_readies_the_lantern_and_a_second_equip_moves_nothing(self):
        engine = self._open("equip-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "delay"), 0)
        self.assertEqual(_current(engine, "bo", "delay"), 0)
        counts = {
            row["id"]: row["count"]
            for row in panel(engine, engine.campaign.entities["ada"])["zones"]
        }
        self.assertEqual(counts.get("pack"), 1)
        self.assertEqual(counts.get("hand"), 0)

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "equip",
                 "target": "ada", "command_id": "equip-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_current(engine, "bo", "delay"), 0)
        self.assertEqual(_current(engine, "ada", "delay"), 0)

        held = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "equip",
             "command_id": "equip-once"},
            engine,
        )
        self.assertEqual(held["outcome"]["id"], "resolved")
        self.assertEqual(_zones(engine).get("hand"), ["lantern"])
        self.assertEqual(_zones(engine).get("pack"), [])
        self.assertEqual(_current(engine, "ada", "delay"), 1)
        self.assertEqual(_current(engine, "bo", "delay"), 0)
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        self.assertEqual(
            _offer(engine, "bo")["blocked"],
            "Check the action bindings in Studio",
        )
        with self.assertRaises(EngineError) as other:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "equip",
                 "command_id": "equip-bo"},
                engine,
            )
        self.assertIn("Check the action bindings", str(other.exception))
        self.assertEqual(_current(engine, "bo", "delay"), 0)
        self.assertEqual(_zones(engine).get("hand"), ["lantern"])

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "equip",
                 "command_id": "equip-again"},
                engine,
            )
        self.assertIn("Requirement not met", str(refused.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_zones(engine).get("hand"), ["lantern"])
        self.assertEqual(_current(engine, "ada", "delay"), 1)
        self.assertEqual(_current(engine, "bo", "delay"), 0)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(),
        )
        self.assertEqual(_zones(restored).get("hand"), ["lantern"])
        self.assertEqual(_zones(restored).get("pack"), [])
        self.assertEqual(_current(restored, "ada", "delay"), 1)
        self.assertEqual(_current(restored, "bo", "delay"), 0)
        self.assertEqual(_offer(restored, "ada")["blocked"], "Requirement not met")
