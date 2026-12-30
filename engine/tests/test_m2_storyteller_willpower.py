"""Spend one Willpower for one automatic success. No die.

The catalog decision is recorded here before a procedures campaign plays it.
engines.storyteller.willpower_success adds one automatic success per point
spent. apply_willpower boosts an existing roll. The seated route spends from
personal willpower and raises personal successes. Willpower of zero is refused
before the spend. Exploding tens, initiative, and health penalties stay on the
catalog. Storyteller stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import storyteller_willpower_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, run, Runner, Scenario, StateStore, systems,
)


ADA_DEX = 3
BO_DEX = 2
ADA_ATHLETICS = 2
BO_ATHLETICS = 3
ADA_WILL = 0
BO_WILL = 1


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "attributes": {"Dexterity": ADA_DEX, "Stamina": 2, "Wits": 2},
            "skills": {"Athletics": ADA_ATHLETICS, "Brawl": 1},
            "willpower": ADA_WILL,
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "attributes": {"Dexterity": BO_DEX, "Stamina": 1, "Wits": 1},
            "skills": {"Athletics": BO_ATHLETICS, "Brawl": 0},
            "willpower": BO_WILL,
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "willpower")


class WrittenStorytellerWillpower(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_spends_willpower_and_raises_successes(self):
        doc = storyteller_willpower_document(willpower=1, successes=0)
        self.assertEqual(diagnose(doc), [])
        spend = next(row for row in doc["procedures"] if row["id"] == "willpower")
        self.assertEqual(spend["cost"], [{"resource": "willpower", "amount": 1}])
        self.assertEqual(spend["available"], {
            "calc": "gte", "of": [{"ref": "resource.willpower"}, {"lit": 1}],
        })
        self.assertEqual(spend["steps"][0], {
            "op": "adjust", "resource": "successes", "amount": {"lit": 1},
        })
        self.assertNotIn("roll", {step["op"] for step in spend["steps"]})
        profile = {
            "id": "storyteller-willpower", "name": "Storyteller willpower",
            "family": "blank", "sheet": "written", "runtime_status": "procedures",
            "built_in": False, "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "willpower"
        )
        self.assertEqual(stored["cost"], [{"resource": "willpower", "amount": 1}])
        self.assertEqual(stored["available"], spend["available"])
        self.assertEqual(stored["steps"][0]["resource"], "successes")

        refused = run(
            storyteller_willpower_document(willpower=0, successes=0),
            "willpower", {}, actor="ada",
        )
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(refused.get("reason"), "unavailable")

        made = run(doc, "willpower", {}, actor="ada")
        self.assertEqual(made["status"], "completed")
        self.assertEqual(_kept(made, "successes"), 1)
        self.assertEqual(_kept(made, "willpower"), 0)
        self.assertEqual(_kept(made, "hp"), 10)

        runner = Runner(storyteller_willpower_document(willpower=1, successes=0))
        first = runner.start("willpower", {}, actor="ada")
        self.assertEqual(first["status"], "completed")
        self.assertEqual(runner.values[("ada", "willpower")], 0)
        self.assertEqual(runner.values[("ada", "successes")], 1)
        again = runner.start("willpower", {}, actor="ada")
        self.assertEqual(again["status"], "refused")
        self.assertEqual(again.get("reason"), "unavailable")
        self.assertEqual(runner.values[("ada", "willpower")], 0)
        self.assertEqual(runner.values[("ada", "successes")], 1)
        other = runner.start("willpower", {}, actor="bo")
        self.assertEqual(other["status"], "completed")
        self.assertEqual(runner.values[("bo", "willpower")], 0)
        self.assertEqual(runner.values[("bo", "successes")], 1)
        self.assertEqual(runner.values[("ada", "willpower")], 0)
        self.assertEqual(runner.values[("ada", "successes")], 1)


class RustStorytellerWillpower(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, willpower=1, successes=0):
        doc = storyteller_willpower_document(
            willpower=willpower, successes=successes,
        )
        systems.save_profile({
            "id": "storyteller-willpower", "name": "Storyteller willpower",
            "family": "blank", "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Yard", "ruleset": "storyteller-willpower",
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

    def test_the_compiler_spends_willpower_and_raises_successes(self):
        doc = storyteller_willpower_document(willpower=1, successes=0)
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "storyteller-willpower", "name": "Storyteller willpower",
            "family": "blank", "sheet": "written", "runtime_status": "procedures",
            "built_in": False, "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "willpower"
        )
        self.assertEqual(steps[0], {
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.successes",
                "delta": {"literal": 1},
            },
        })
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["costs"], [{
            "account": "actor.resource.willpower", "amount": {"literal": 1},
        }])
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["available"], {
            "kind": "compare",
            "op": "gte",
            "left": {"read": "actor.resource.willpower"},
            "right": {"literal": 1},
        })
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "willpower"
        )
        self.assertEqual(stored["steps"][0]["resource"], "successes")
        self.assertEqual(stored["cost"], [{"resource": "willpower", "amount": 1}])

    def test_a_new_campaign_spends_one_seat_and_refuses_empty_willpower(self):
        engine = self._open("storyteller-willpower-rust", willpower=1)
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertEqual(offer["cost"], {"willpower": 1})
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "willpower"), 1)
        self.assertEqual(_current(engine, "bo", "willpower"), 1)
        self.assertEqual(_current(engine, "ada", "successes"), 0)
        self.assertEqual(_current(engine, "bo", "successes"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "willpower",
                 "target": "ada", "command_id": "will-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "willpower"), 1)
        self.assertEqual(_current(engine, "bo", "willpower"), 1)

        spent = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "willpower",
             "command_id": "will-ada-ok"},
            engine,
        )
        self.assertEqual(spent["outcome"]["id"], "resolved")
        self.assertIsNone(spent.get("roll"))
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "willpower"), 0)
        self.assertEqual(_current(engine, "ada", "successes"), 1)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "willpower"), 1)
        self.assertEqual(_current(engine, "bo", "successes"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)
        self.assertEqual(
            engine._resolve("ada").data["attributes"]["Dexterity"], ADA_DEX,
        )
        self.assertEqual(
            engine._resolve("bo").data["attributes"]["Dexterity"], BO_DEX,
        )
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        self.assertFalse(_offer(engine, "bo")["blocked"])

        with self.assertRaises(EngineError) as empty:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "willpower",
                 "command_id": "will-ada-again"},
                engine,
            )
        self.assertIn("Requirement not met", str(empty.exception))
        self.assertEqual(_current(engine, "ada", "willpower"), 0)
        self.assertEqual(_current(engine, "ada", "successes"), 1)
        self.assertEqual(_current(engine, "bo", "willpower"), 1)
        self.assertEqual(_current(engine, "bo", "successes"), 0)

        other = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "willpower",
             "command_id": "will-bo"},
            engine,
        )
        self.assertEqual(other["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "bo", "willpower"), 0)
        self.assertEqual(_current(engine, "bo", "successes"), 1)
        self.assertEqual(_current(engine, "ada", "willpower"), 0)
        self.assertEqual(_current(engine, "ada", "successes"), 1)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "willpower"), 0)
        self.assertEqual(_current(restored, "bo", "willpower"), 0)
        self.assertEqual(_current(restored, "ada", "successes"), 1)
        self.assertEqual(_current(restored, "bo", "successes"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)

    def test_an_empty_willpower_campaign_refuses_before_the_spend(self):
        engine = self._open("storyteller-willpower-empty", willpower=0)
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as empty:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "willpower",
                 "command_id": "will-empty"},
                engine,
            )
        self.assertIn("Requirement not met", str(empty.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "willpower"), 0)
        self.assertEqual(_current(engine, "ada", "successes"), 0)
        self.assertEqual(_current(engine, "bo", "willpower"), 0)
        self.assertEqual(_current(engine, "bo", "successes"), 0)
