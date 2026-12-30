"""Soak a d10 pool and raise soaked by net successes at the difficulty.

The catalog decision is recorded here before a procedures campaign plays it.
Each face at or over the difficulty is a success. Ones cancel one success each.
Net successes raise personal soaked by that count. Zero net (miss or botch)
leaves soaked at zero. Exploding tens, willpower, initiative, and health
penalties stay on the catalog. Storyteller stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import storyteller_soak_document
from tests.host import (
    Engine, EngineError, FakeRoller, Roller, Scenario, StateStore, compile_profile, diagnose,
    execute_action, panel, replay_playthrough, run, systems,
)


# Faces with no successes and no ones miss. Ones with nothing left botch.
# Two successes with no ones soak by two. One success after a cancel soaks by one.
MISS = [2, 3, 4, 5, 2]
BOTCH = [1, 1, 2, 3, 4]
HIT = [6, 7, 2, 3, 4]
CANCEL_HIT = [1, 6, 7, 2, 3]
FULL_CANCEL = [1, 1, 6, 2, 3]
DIFFICULTY = 6
# Seed 7's first 5d10 is 6,3,7,1,2 — at difficulty 7 that is a botch.
# The next five are 9,2,6,10,1 — one net success after the cancel.
SEATED_DIFFICULTY = 7
ADA_STA = 3
BO_STA = 2
ADA_ATHLETICS = 2
BO_ATHLETICS = 3


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "attributes": {"Dexterity": 2, "Stamina": ADA_STA, "Wits": 2},
            "skills": {"Athletics": ADA_ATHLETICS, "Brawl": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "attributes": {"Dexterity": 1, "Stamina": BO_STA, "Wits": 1},
            "skills": {"Athletics": BO_ATHLETICS, "Brawl": 0},
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class WrittenStorytellerSoak(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_raises_soaked_by_net_successes(self):
        doc = storyteller_soak_document(difficulty=DIFFICULTY, dice=5)
        self.assertEqual(diagnose(doc), [])
        pool = next(row for row in doc["procedures"] if row["id"] == "soak")
        roll = pool["steps"][0]
        self.assertEqual(roll, {
            "op": "roll", "as": "die", "count": {"lit": 5}, "sides": 10,
            "mode": "successes", "success_at": {"ref": "value.difficulty"},
            "cancel_ones": True,
        })
        self.assertNotIn("instrument", roll)
        self.assertEqual(pool["steps"][1]["value"], {
            "read": "die", "reading": "successes",
        })
        grant = next(
            step for step in pool["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "soaked", "amount": {"ref": "successes"},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "storyteller-soak", "name": "Storyteller soak", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "soak"
        )
        self.assertEqual(stored["steps"][0]["mode"], "successes")
        self.assertTrue(stored["steps"][0]["cancel_ones"])
        self.assertEqual(stored["steps"][0]["count"], {"lit": 5})
        self.assertNotIn("instrument", stored["steps"][0])

        missed = run(doc, "soak", {}, force={"die": MISS}, actor="ada")
        self.assertFalse(missed["outputs"]["success"])
        self.assertFalse(missed["outputs"]["botch"])
        self.assertEqual(missed["outputs"]["successes"], 0)
        self.assertEqual(missed["outputs"]["ones"], 0)
        self.assertEqual(missed["outputs"]["soaked"], 0)
        self.assertEqual(_kept(missed, "hp"), 10)
        self.assertEqual(_kept(missed, "soaked"), 0)

        botched = run(doc, "soak", {}, force={"die": BOTCH}, actor="ada")
        self.assertFalse(botched["outputs"]["success"])
        self.assertTrue(botched["outputs"]["botch"])
        self.assertEqual(botched["outputs"]["successes"], 0)
        self.assertEqual(botched["outputs"]["ones"], 2)
        self.assertEqual(botched["outputs"]["soaked"], 0)
        self.assertEqual(_kept(botched, "soaked"), 0)

        made = run(doc, "soak", {}, force={"die": HIT}, actor="ada")
        self.assertTrue(made["outputs"]["success"])
        self.assertFalse(made["outputs"]["botch"])
        self.assertEqual(made["outputs"]["successes"], 2)
        self.assertEqual(made["outputs"]["ones"], 0)
        self.assertEqual(made["outputs"]["soaked"], 2)
        self.assertEqual(_kept(made, "hp"), 10)
        self.assertEqual(_kept(made, "soaked"), 2)

        cancelled = run(doc, "soak", {}, force={"die": CANCEL_HIT}, actor="ada")
        self.assertTrue(cancelled["outputs"]["success"])
        self.assertEqual(cancelled["outputs"]["successes"], 1)
        self.assertEqual(cancelled["outputs"]["ones"], 1)
        self.assertEqual(cancelled["outputs"]["soaked"], 1)

        full = run(doc, "soak", {}, force={"die": FULL_CANCEL}, actor="ada")
        self.assertFalse(full["outputs"]["success"])
        self.assertTrue(full["outputs"]["botch"])
        self.assertEqual(full["outputs"]["successes"], 0)
        self.assertEqual(full["outputs"]["ones"], 2)
        self.assertEqual(full["outputs"]["soaked"], 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "soak")


class RustStorytellerSoak(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, difficulty=SEATED_DIFFICULTY):
        doc = storyteller_soak_document(difficulty=difficulty, dice=5)
        systems.save_profile({
            "id": "storyteller-soak", "name": "Storyteller soak", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Yard", "ruleset": "storyteller-soak",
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

    def test_a_new_campaign_soaks_one_seat_and_leaves_the_other(self):
        engine = self._open("storyteller-soak-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "soaked"), 0)
        self.assertEqual(_current(engine, "bo", "soaked"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)

        # Seed 7: 6,3,7,1,2 botches at difficulty 7. 9,2,6,10,1 nets one.
        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "soak",
                 "target": "ada", "command_id": "soak-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "soaked"), 0)
        self.assertEqual(_current(engine, "bo", "soaked"), 0)

        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "soak",
             "command_id": "soak-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 19)
        self.assertEqual(_faces(engine), [6, 3, 7, 1, 2])
        self.assertEqual(_current(engine, "ada", "soaked"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "soaked"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(
            engine._resolve("ada").data["attributes"]["Stamina"], ADA_STA,
        )
        self.assertEqual(
            engine._resolve("bo").data["attributes"]["Stamina"], BO_STA,
        )
        self.assertEqual(engine._resolve("bo").hp, 9)

        made = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "soak",
             "command_id": "soak-hit"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(made["roll"], 28)
        self.assertEqual(_faces(engine), [6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
        self.assertEqual(_current(engine, "bo", "soaked"), 1)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "soaked"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)
        self.assertEqual(
            engine._resolve("bo").data["attributes"]["Stamina"], BO_STA,
        )
        self.assertEqual(
            engine._resolve("ada").data["attributes"]["Stamina"], ADA_STA,
        )

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "soaked"), 0)
        self.assertEqual(_current(restored, "bo", "soaked"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
