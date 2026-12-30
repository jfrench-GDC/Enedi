"""Explode a d10 pool: faces at the again threshold draw another die.

The catalog decision is recorded here before a procedures campaign plays it.
When again is set, faces at or over that threshold explode and ones do not
cancel. This seat rolls the extra dice on the procedure path. Catalog builtin
campaigns still expand explode dice in Python. Initiative and health stay
catalog. Storyteller stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import storyteller_again_document, storyteller_explode_document
from tests.host import (
    Engine, EngineError, FakeRoller, Roller, Scenario, StateStore, compile_profile, diagnose,
    execute_action, panel, replay_playthrough, run, systems,
)


# Procedure pool is three dice. Catalog system_check uses Dex+Athletics (5).
MISS = [2, 3, 4]
HIT = [9, 8, 7]
EXPLODE = [10, 9, 7]
ONES_KEEP = [1, 10, 8]
DIFFICULTY = 8
AGAIN = 10
# Seed 7's first 3d10 is 6,3,7 — miss at difficulty 8.
# The next three are 1,2,9 — one success, no explode face.
SEATED_DIFFICULTY = 8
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


class WrittenStorytellerExplode(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_counts_again_faces_as_extra_successes(self):
        doc = storyteller_explode_document(
            difficulty=DIFFICULTY, again=AGAIN, dice=3,
        )
        self.assertEqual(diagnose(doc), [])
        pool = next(row for row in doc["procedures"] if row["id"] == "explode")
        roll = pool["steps"][0]
        self.assertEqual(roll, {
            "op": "roll", "as": "die", "count": {"lit": 3}, "sides": 10,
            "mode": "successes", "success_at": {"ref": "value.difficulty"},
        })
        self.assertNotIn("cancel_ones", roll)
        self.assertNotIn("again", roll)
        self.assertNotIn("explode", roll)
        self.assertNotIn("instrument", roll)
        self.assertEqual(pool["steps"][1]["value"], {
            "read": "die", "reading": "successes",
        })
        self.assertEqual(pool["steps"][2]["value"], {
            "read": "die", "reading": "count", "at": {"ref": "value.again"},
        })
        self.assertEqual(pool["steps"][3]["value"], {
            "calc": "add", "of": [{"ref": "successes"}, {"ref": "exploded"}],
        })
        self.assertEqual(pool["steps"][4], {
            "op": "adjust", "resource": "exploded", "amount": {"ref": "exploded"},
        })
        grant = next(
            step for step in pool["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"ref": "total"},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "storyteller-explode", "name": "Storyteller explode",
            "family": "blank", "sheet": "written", "runtime_status": "procedures",
            "built_in": False, "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "explode"
        )
        self.assertEqual(stored["steps"][0]["mode"], "successes")
        self.assertNotIn("cancel_ones", stored["steps"][0])
        self.assertEqual(stored["steps"][0]["count"], {"lit": 3})
        self.assertNotIn("instrument", stored["steps"][0])

        missed = run(doc, "explode", {}, force={"die": MISS}, actor="ada")
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["successes"], 0)
        self.assertEqual(missed["outputs"]["exploded"], 0)
        self.assertEqual(missed["outputs"]["total"], 0)
        self.assertEqual(missed["outputs"]["mark"], 0)
        self.assertEqual(_kept(missed, "hp"), 10)
        self.assertEqual(_kept(missed, "mark"), 0)
        self.assertEqual(_kept(missed, "exploded"), 0)

        made = run(doc, "explode", {}, force={"die": HIT}, actor="ada")
        self.assertTrue(made["outputs"]["success"])
        self.assertEqual(made["outputs"]["successes"], 2)
        self.assertEqual(made["outputs"]["exploded"], 0)
        self.assertEqual(made["outputs"]["total"], 2)
        self.assertEqual(made["outputs"]["mark"], 2)
        self.assertEqual(_kept(made, "mark"), 2)
        self.assertEqual(_kept(made, "exploded"), 0)
        self.assertEqual(_kept(made, "hp"), 10)

        boom = run(doc, "explode", {}, force={"die": EXPLODE}, actor="ada")
        self.assertTrue(boom["outputs"]["success"])
        self.assertEqual(boom["outputs"]["successes"], 2)
        self.assertEqual(boom["outputs"]["exploded"], 1)
        self.assertEqual(boom["outputs"]["total"], 3)
        self.assertEqual(boom["outputs"]["mark"], 3)
        self.assertEqual(_kept(boom, "mark"), 3)
        self.assertEqual(_kept(boom, "exploded"), 1)

        kept = run(doc, "explode", {}, force={"die": ONES_KEEP}, actor="ada")
        self.assertTrue(kept["outputs"]["success"])
        # Without cancel_ones, the 10 and 8 both count; the 1 does not cancel.
        self.assertEqual(kept["outputs"]["successes"], 2)
        self.assertEqual(kept["outputs"]["exploded"], 1)
        self.assertEqual(kept["outputs"]["total"], 3)
        self.assertEqual(kept["outputs"]["mark"], 3)
        self.assertEqual(_kept(kept, "mark"), 3)
        self.assertEqual(_kept(kept, "exploded"), 1)

    def test_an_exploded_face_draws_another_die(self):
        doc = storyteller_explode_document(
            difficulty=DIFFICULTY, again=AGAIN, dice=3,
        )
        extra = next(
            step for step in next(
                row for row in doc["procedures"] if row["id"] == "explode"
            )["steps"]
            if step["op"] == "branch" and "then" in step
            and any(row.get("as") == "extra" for row in step["then"])
        )
        self.assertEqual(extra["then"][0]["again"], AGAIN)
        boom = run(
            doc, "explode", {},
            force={"die": EXPLODE, "extra": [8]}, actor="ada",
        )
        self.assertEqual(boom["captures"]["die"]["faces"], [10, 9, 7])
        self.assertEqual(boom["captures"]["extra"]["faces"], [8])
        self.assertEqual(boom["outputs"]["grown"], 3)
        kept = run(
            doc, "explode", {},
            force={"die": ONES_KEEP, "extra": [4]}, actor="ada",
        )
        self.assertEqual(kept["captures"]["die"]["faces"], [1, 10, 8])
        self.assertEqual(kept["captures"]["extra"]["faces"], [4])
        self.assertEqual(kept["outputs"]["grown"], 2)
        self.assertEqual(kept["outputs"]["successes"], 2)

    def test_again_on_the_first_roll_appends_the_explode_face(self):
        doc = storyteller_again_document(
            difficulty=DIFFICULTY, again=AGAIN, dice=3,
        )
        self.assertEqual(diagnose(doc), [])
        pool = next(row for row in doc["procedures"] if row["id"] == "explode")
        self.assertEqual(pool["steps"][3], {
            "op": "adjust", "resource": "exploded", "amount": {"ref": "exploded"},
        })
        host = compile_profile({
            "id": "storyteller-again", "name": "Storyteller again",
            "family": "blank", "sheet": "written", "runtime_status": "procedures",
            "built_in": False, "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "explode"
        )
        self.assertEqual(stored["steps"][0]["again"], AGAIN)
        boom = run(
            doc, "explode", {},
            force={"die": EXPLODE, "die.explode": [8]}, actor="ada",
        )
        self.assertEqual(boom["captures"]["die"]["faces"], [10, 9, 7, 8])
        self.assertEqual(boom["outputs"]["successes"], 3)
        kept = run(
            doc, "explode", {},
            force={"die": ONES_KEEP, "die.explode": [4]}, actor="ada",
        )
        self.assertEqual(kept["captures"]["die"]["faces"], [1, 10, 8, 4])
        self.assertEqual(kept["outputs"]["mark"], 2)
        self.assertEqual(_kept(kept, "mark"), 2)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "explode")


class RustStorytellerExplode(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, difficulty=SEATED_DIFFICULTY, again=AGAIN, dice=3):
        doc = storyteller_explode_document(
            difficulty=difficulty, again=again, dice=dice,
        )
        systems.save_profile({
            "id": "storyteller-explode", "name": "Storyteller explode",
            "family": "blank", "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Yard", "ruleset": "storyteller-explode",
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
        engine = self._open("storyteller-explode-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "exploded"), 0)
        self.assertEqual(_current(engine, "bo", "exploded"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)

        # Seed 7: 6,3,7 misses at difficulty 8. 1,2,9 nets one with no ten.
        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "explode",
                 "target": "ada", "command_id": "explode-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)

        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "explode",
             "command_id": "explode-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 16)
        self.assertEqual(_faces(engine), [6, 3, 7])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "exploded"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "exploded"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(
            engine._resolve("ada").data["skills"]["Athletics"], ADA_ATHLETICS,
        )
        self.assertEqual(
            engine._resolve("bo").data["skills"]["Athletics"], BO_ATHLETICS,
        )
        self.assertEqual(engine._resolve("bo").hp, 9)

        made = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "explode",
             "command_id": "explode-hit"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(made["roll"], 12)
        self.assertEqual(_faces(engine), [6, 3, 7, 1, 2, 9])
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "exploded"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "exploded"), 0)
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
        self.assertEqual(_current(restored, "ada", "exploded"), 0)
        self.assertEqual(_current(restored, "bo", "exploded"), 0)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)

    def test_a_new_campaign_rolls_the_extra_die(self):
        engine = self._open("storyteller-explode-again", dice=9)
        self.assertFalse(_offer(engine, "ada")["blocked"])
        engine.roller = Roller(seed=7)
        made = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "explode",
             "command_id": "explode-again"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(_faces(engine), [6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
        self.assertEqual(_current(engine, "ada", "exploded"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 3)
        self.assertEqual(_current(engine, "bo", "exploded"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "exploded"), 1)
        self.assertEqual(_current(restored, "ada", "mark"), 3)

    def test_a_grown_pool_marks_the_successes_including_the_extra_die(self):
        doc = storyteller_again_document(
            difficulty=SEATED_DIFFICULTY, again=AGAIN, dice=9,
        )
        systems.save_profile({
            "id": "storyteller-again", "name": "Storyteller again",
            "family": "blank", "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": "storyteller-again-rust", "title": "Yard",
            "ruleset": "storyteller-again",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(),
        }
        built = Scenario.from_dict(scene).build_campaign(
            "storyteller-again-rust", seed=7,
        )
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            "storyteller-again-rust", scene, source="play",
        )
        self.store.create_campaign(built)
        engine = Engine(built, store=self.store, roller=FakeRoller())
        engine.roller = Roller(seed=7)
        made = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "explode",
             "command_id": "explode-grown"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(_faces(engine), [6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
        self.assertEqual(_current(engine, "ada", "mark"), 2)
        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 2)
