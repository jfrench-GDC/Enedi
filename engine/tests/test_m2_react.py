"""Spend a pool point and roll against a blow that is already on the table.

The catalog decision is recorded here before a procedures campaign plays it.
Meeting the standing face applies that reaction's defence, and the blow would
miss. An unaffordable cost spends nothing. No pending blow is refused.
Dicebound stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import react_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, Held, panel,
    replay_playthrough, Roller, Scenario, StateStore, systems,
)


def _pool(engine, actor):
    runner = Held(engine)
    runner.ensure_actor(actor)
    return runner.pool.get(actor)


def _blow(engine, actor):
    runner = Held(engine)
    runner.ensure_actor(actor)
    return (runner.blows.get(actor) or {}).get("incoming")


def _faces(engine, actor):
    runner = Held(engine)
    runner.ensure_actor(actor)
    die = next(row for row in runner.dice[actor] if row["id"] == "iron")
    return die["faces"]


def _offer(engine, actor, action):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


class RustReact(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc=None):
        if doc is None:
            doc = react_document()
        systems.save_profile({
            "id": "react", "name": "React", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Slipway", "ruleset": "react",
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
        return Engine(built, store=self.store, roller=Roller(seed=7))

    def test_the_compiler_reacts_to_the_blow_and_the_pin_keeps_a_branch(self):
        doc = react_document()
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "react", "name": "React", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "react"
        )
        self.assertEqual(steps[0]["effect"], {
            "op": "react", "die": "actor.die.iron", "blow": "incoming", "attribute": "Brawn", "cost": 1, "defence": 2,
        })
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        branched = react_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{"op": "react", "blow": "incoming", "attribute": "Brawn", "cost": 1, "defence": 2}],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "react")
        engine = self._open("react-branched", branched)
        met = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "react",
             "command_id": "react-branched"},
            engine,
        )
        self.assertEqual(met["outcome"]["id"], "resolved")
        self.assertEqual(_pool(engine, "ada"), {})
        self.assertEqual(_blow(engine, "ada")["defence"], 2)
        self.assertFalse(_blow(engine, "ada")["would_hit"])
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})

    def test_the_pin_keeps_a_branch_that_takes_its_first_arm(self):
        doc = react_document()
        profile = {
            "id": "react", "name": "React", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        branched = react_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{"op": "react", "blow": "incoming", "attribute": "Brawn", "cost": 1, "defence": 2}],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "react")
        engine = self._open("react-branched", branched)
        met = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "react",
             "command_id": "react-branched"},
            engine,
        )
        self.assertEqual(met["outcome"]["id"], "resolved")
        self.assertEqual(_pool(engine, "ada"), {})
        self.assertEqual(_blow(engine, "ada")["defence"], 2)
        self.assertFalse(_blow(engine, "ada")["would_hit"])
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})

    def test_the_selected_reaction_die_controls_the_draw_regardless_of_order(self):
        for index in (0, 1):
            doc = react_document()
            doc["dice"].insert(index, {"id": "glass", "cap": 1, "faces": [{} for _ in range(8)]})
            doc["procedures"][0]["steps"][0]["die"] = "glass"
            engine = self._open(f"reaction-glass-{index}", doc)
            engine.roller = FakeRoller()
            self.assertFalse(_offer(engine, "ada", "react")["blocked"])
            execute_action({"type": "kernel_action", "actor": "ada", "action": "react",
                            "command_id": "glass"}, engine)
            # The table held the ten that was set out to an eight-sided die.
            self.assertEqual([r.total for r in engine.roller.history], [8])
            self.assertEqual(_pool(engine, "ada"), {})
            self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})

    def test_a_new_campaign_meets_the_face_and_leaves_the_other_seat(self):
        engine = self._open("react-rust")
        offer = _offer(engine, "ada", "react")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})
        self.assertEqual(_blow(engine, "ada")["face"], 1)
        self.assertTrue(_blow(engine, "ada")["would_hit"])
        self.assertEqual(_blow(engine, "bo")["face"], 1)
        self.assertTrue(_blow(engine, "bo")["would_hit"])
        held = copy.deepcopy(_faces(engine, "ada"))
        self.assertIn("Brawn x1", _offer(engine, "ada", "react_short")["blocked"])
        self.assertIn(
            "You have no incoming attack",
            _offer(engine, "ada", "react_idle")["blocked"],
        )

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "react",
                 "target": "ada", "command_id": "react-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as short:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "react_short",
                 "command_id": "react-short"},
                engine,
            )
        self.assertIn("Brawn x1", str(short.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})
        self.assertEqual(_blow(engine, "ada")["face"], 1)
        self.assertTrue(_blow(engine, "ada")["would_hit"])
        self.assertEqual(_blow(engine, "bo")["face"], 1)

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as idle:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "react_idle",
                 "command_id": "react-idle"},
                engine,
            )
        self.assertIn("You have no incoming attack", str(idle.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
        self.assertEqual(_blow(engine, "ada")["face"], 1)
        self.assertTrue(_blow(engine, "ada")["would_hit"])
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})
        self.assertEqual(_faces(engine, "ada"), held)

        met = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "react",
             "command_id": "react-once"},
            engine,
        )
        self.assertEqual(met["outcome"]["id"], "resolved")
        rolled = int(engine.roller.history[-1].dice[0])
        self.assertGreaterEqual(rolled, _blow(engine, "ada")["face"])
        self.assertEqual(_pool(engine, "ada"), {})
        self.assertEqual(_blow(engine, "ada")["face"], 1)
        self.assertEqual(_blow(engine, "ada")["defence"], 2)
        self.assertFalse(_blow(engine, "ada")["would_hit"])
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})
        self.assertEqual(_blow(engine, "bo")["face"], 1)
        self.assertEqual(_blow(engine, "bo")["defence"], 0)
        self.assertTrue(_blow(engine, "bo")["would_hit"])
        self.assertEqual(_faces(engine, "ada"), held)
        self.assertEqual(_faces(engine, "bo"), held)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(faces=[1]),
        )
        self.assertEqual(_pool(restored, "ada"), {})
        self.assertEqual(_blow(restored, "ada")["face"], 1)
        self.assertEqual(_blow(restored, "ada")["defence"], 2)
        self.assertFalse(_blow(restored, "ada")["would_hit"])
        self.assertEqual(_pool(restored, "bo"), {"Brawn": 1})
        self.assertEqual(_blow(restored, "bo")["face"], 1)
        self.assertEqual(_blow(restored, "bo")["defence"], 0)
        self.assertTrue(_blow(restored, "bo")["would_hit"])
