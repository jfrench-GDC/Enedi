"""Roll a d10 pool and succeed on net successes at the difficulty.

The catalog decision is recorded here before a procedures campaign plays it.
Each face at or over the difficulty is a success. Ones cancel one success each.
Zero net with any ones is a botch and leaves the mark alone. A plain miss with
no ones also leaves the mark alone. Exploding tens, willpower, initiative, and
health penalties stay on the catalog. Soak is a separate seated decision.
Storyteller stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import storyteller_roll_document
from tests.host import (
    Engine, EngineError, FakeRoller, Roller, Scenario, StateStore, compile_profile, diagnose,
    execute_action, panel, replay_playthrough, run, systems,
)


# Faces with no successes and no ones miss. Ones with nothing left botch.
# Two successes with no ones mark. One success after a cancel still marks.
MISS = [2, 3, 4, 5, 2]
BOTCH = [1, 1, 2, 3, 4]
HIT = [6, 7, 2, 3, 4]
CANCEL_HIT = [1, 6, 7, 2, 3]
FULL_CANCEL = [1, 1, 6, 2, 3]
DIFFICULTY = 6
# Seed 7's first 5d10 is 6,3,7,1,2 — at difficulty 7 that is a botch.
# The next five are 9,2,6,10,1 — one net success after the cancel.
SEATED_DIFFICULTY = 7
ADA_DEX = 3
BO_DEX = 2
ADA_ATHLETICS = 2
BO_ATHLETICS = 3


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "attributes": {"Dexterity": ADA_DEX, "Stamina": 2, "Wits": 2},
            "skills": {"Athletics": ADA_ATHLETICS, "Brawl": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "attributes": {"Dexterity": BO_DEX, "Stamina": 1, "Wits": 1},
            "skills": {"Athletics": BO_ATHLETICS, "Brawl": 0},
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class WrittenStorytellerRoll(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_cancels_ones_and_leaves_a_botch_unmarked(self):
        doc = storyteller_roll_document(difficulty=DIFFICULTY, dice=5)
        self.assertEqual(diagnose(doc), [])
        pool = next(row for row in doc["procedures"] if row["id"] == "roll")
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
        self.assertEqual(pool["steps"][2]["value"], {
            "calc": "sub", "of": [
                {"read": "die", "reading": "count", "at": {"lit": 1}},
                {"read": "die", "reading": "count", "at": {"lit": 2}},
            ],
        })
        grant = next(
            step for step in pool["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "storyteller-roll", "name": "Storyteller roll", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "roll"
        )
        self.assertEqual(stored["steps"][0]["mode"], "successes")
        self.assertTrue(stored["steps"][0]["cancel_ones"])
        self.assertEqual(stored["steps"][0]["count"], {"lit": 5})
        self.assertNotIn("instrument", stored["steps"][0])

        missed = run(doc, "roll", {}, force={"die": MISS}, actor="ada")
        self.assertFalse(missed["outputs"]["success"])
        self.assertFalse(missed["outputs"]["botch"])
        self.assertEqual(missed["outputs"]["successes"], 0)
        self.assertEqual(missed["outputs"]["ones"], 0)
        self.assertEqual(missed["outputs"]["mark"], 0)
        self.assertEqual(_kept(missed, "hp"), 10)
        self.assertEqual(_kept(missed, "mark"), 0)

        botched = run(doc, "roll", {}, force={"die": BOTCH}, actor="ada")
        self.assertFalse(botched["outputs"]["success"])
        self.assertTrue(botched["outputs"]["botch"])
        self.assertEqual(botched["outputs"]["successes"], 0)
        self.assertEqual(botched["outputs"]["ones"], 2)
        self.assertEqual(botched["outputs"]["mark"], 0)
        self.assertEqual(_kept(botched, "mark"), 0)

        made = run(doc, "roll", {}, force={"die": HIT}, actor="ada")
        self.assertTrue(made["outputs"]["success"])
        self.assertFalse(made["outputs"]["botch"])
        self.assertEqual(made["outputs"]["successes"], 2)
        self.assertEqual(made["outputs"]["ones"], 0)
        self.assertEqual(made["outputs"]["mark"], 1)
        self.assertEqual(_kept(made, "hp"), 10)
        self.assertEqual(_kept(made, "mark"), 1)

        cancelled = run(doc, "roll", {}, force={"die": CANCEL_HIT}, actor="ada")
        self.assertTrue(cancelled["outputs"]["success"])
        self.assertEqual(cancelled["outputs"]["successes"], 1)
        self.assertEqual(cancelled["outputs"]["ones"], 1)
        self.assertEqual(cancelled["outputs"]["mark"], 1)

        full = run(doc, "roll", {}, force={"die": FULL_CANCEL}, actor="ada")
        self.assertFalse(full["outputs"]["success"])
        self.assertTrue(full["outputs"]["botch"])
        self.assertEqual(full["outputs"]["successes"], 0)
        self.assertEqual(full["outputs"]["ones"], 2)
        self.assertEqual(full["outputs"]["mark"], 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "roll")


class RustStorytellerRoll(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, difficulty=SEATED_DIFFICULTY):
        doc = storyteller_roll_document(difficulty=difficulty, dice=5)
        systems.save_profile({
            "id": "storyteller-roll", "name": "Storyteller roll", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Yard", "ruleset": "storyteller-roll",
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

    def test_a_new_campaign_marks_one_seat_and_leaves_the_other(self):
        engine = self._open("storyteller-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)

        # Seed 7: 6,3,7,1,2 botches at difficulty 7. 9,2,6,10,1 nets one.
        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "roll",
                 "target": "ada", "command_id": "roll-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)

        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "roll",
             "command_id": "roll-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 19)
        self.assertEqual(_faces(engine), [6, 3, 7, 1, 2])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(
            engine._resolve("ada").data["skills"]["Athletics"], ADA_ATHLETICS,
        )
        self.assertEqual(
            engine._resolve("bo").data["skills"]["Athletics"], BO_ATHLETICS,
        )
        self.assertEqual(engine._resolve("bo").hp, 9)

        made = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "roll",
             "command_id": "roll-hit"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(made["roll"], 28)
        self.assertEqual(_faces(engine), [6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)
        self.assertEqual(
            engine._resolve("bo").data["attributes"]["Dexterity"], BO_DEX,
        )
        self.assertEqual(
            engine._resolve("ada").data["attributes"]["Dexterity"], ADA_DEX,
        )

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
