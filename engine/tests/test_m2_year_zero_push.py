"""Push a Year Zero pool: take attribute damage, then count hits on a re-roll.

The catalog decision is recorded here before a procedures campaign plays it.
engines.pool.roll counts faces at or over success_on. The generated push adds
one attribute_damage and re-rolls. A miss still keeps that damage. Skill tests
and healing stay on the catalog. Year Zero stays an authored pool family.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import year_zero_push_document
from tests.host import (
    Engine, EngineError, FakeRoller, Roller, Scenario, StateStore, compile_profile, diagnose,
    execute_action, panel, replay_playthrough, run, systems,
)


# No sixes. One six meets need 1.
MISS = [1, 2, 3, 4]
HIT = [6, 2, 3, 4]
SUCCESS_ON = 6
NEED = 1
# Seed 7's first 4d6 is 3,2,4,6 (one hit). The next is 1,1,5,1 (no hit).
ADA_STR = 3
BO_STR = 2
ADA_FIGHT = 2
BO_FIGHT = 1
ADA_HP = 4
BO_HP = 5


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": ADA_HP, "max_hp": ADA_HP,
            "attributes": {"Strength": ADA_STR, "Agility": 2, "Wits": 3, "Empathy": 2},
            "skills": {"Fight": ADA_FIGHT, "Scout": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": BO_HP, "max_hp": BO_HP,
            "attributes": {"Strength": BO_STR, "Agility": 3, "Wits": 2, "Empathy": 1},
            "skills": {"Fight": BO_FIGHT, "Scout": 2},
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class WrittenYearZeroPush(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_costs_damage_then_counts_hits(self):
        doc = year_zero_push_document(
            dice=4, success_on=SUCCESS_ON, need=NEED,
        )
        self.assertEqual(diagnose(doc), [])
        push = next(row for row in doc["procedures"] if row["id"] == "push")
        self.assertEqual(push["steps"][0], {
            "op": "adjust", "resource": "attribute_damage", "amount": {"lit": 1},
        })
        self.assertEqual(push["steps"][1], {
            "op": "roll", "as": "die", "count": {"lit": 4}, "sides": 6, "mode": "sum",
        })
        self.assertEqual(push["steps"][2]["value"], {
            "read": "die", "reading": "count", "at": {"ref": "value.success_on"},
        })
        grant = next(
            step for step in push["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "year-zero-push", "name": "Year Zero push", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "push"
        )
        self.assertEqual(stored["steps"][0]["resource"], "attribute_damage")
        self.assertEqual(stored["steps"][1]["mode"], "sum")
        self.assertEqual(stored["steps"][1]["count"], {"lit": 4})
        self.assertEqual(stored["steps"][1]["sides"], 6)
        self.assertEqual(stored["steps"][2]["value"]["reading"], "count")

        missed = run(doc, "push", {}, force={"die": MISS}, actor="ada")
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["hits"], 0)
        self.assertEqual(missed["outputs"]["total"], 0)
        self.assertEqual(missed["outputs"]["mark"], 0)
        self.assertEqual(missed["outputs"]["attribute_damage"], 1)
        self.assertEqual(_kept(missed, "mark"), 0)
        self.assertEqual(_kept(missed, "attribute_damage"), 1)
        self.assertEqual(_kept(missed, "hp"), ADA_HP)

        made = run(doc, "push", {}, force={"die": HIT}, actor="ada")
        self.assertTrue(made["outputs"]["success"])
        self.assertEqual(made["outputs"]["hits"], 1)
        self.assertEqual(made["outputs"]["total"], 1)
        self.assertEqual(made["outputs"]["mark"], 1)
        self.assertEqual(made["outputs"]["attribute_damage"], 1)
        self.assertEqual(_kept(made, "mark"), 1)
        self.assertEqual(_kept(made, "attribute_damage"), 1)
        self.assertEqual(_kept(made, "hp"), ADA_HP)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "push")


class RustYearZeroPush(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = year_zero_push_document(dice=4, success_on=SUCCESS_ON, need=NEED)
        systems.save_profile({
            "id": "year-zero-push", "name": "Year Zero push", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Ridge", "ruleset": "year-zero-push",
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

    def test_a_new_campaign_costs_damage_on_miss_and_leaves_the_other_seat(self):
        engine = self._open("year-zero-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "attribute_damage"), 0)
        self.assertEqual(_current(engine, "bo", "attribute_damage"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
        self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
        self.assertEqual(engine._resolve("ada").hp, ADA_HP)
        self.assertEqual(engine._resolve("bo").hp, BO_HP)

        # Seed 7: 3,2,4,6 hits. 1,1,5,1 misses and still costs damage.
        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "push",
                 "target": "ada", "command_id": "push-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "attribute_damage"), 0)

        made = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "push",
             "command_id": "push-hit"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(_faces(engine), [3, 2, 4, 6])
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "attribute_damage"), 1)
        self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "attribute_damage"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
        self.assertEqual(engine._resolve("ada").data["skills"]["Fight"], ADA_FIGHT)
        self.assertEqual(engine._resolve("bo").data["skills"]["Fight"], BO_FIGHT)
        self.assertEqual(engine._resolve("bo").hp, BO_HP)

        missed = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "push",
             "command_id": "push-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(_faces(engine), [3, 2, 4, 6, 1, 1, 5, 1])
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "attribute_damage"), 1)
        self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "attribute_damage"), 1)
        self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
        self.assertEqual(engine._resolve("ada").hp, ADA_HP)
        self.assertEqual(engine._resolve("bo").hp, BO_HP)
        self.assertEqual(engine._resolve("bo").data["attributes"]["Strength"], BO_STR)
        self.assertEqual(engine._resolve("ada").data["attributes"]["Strength"], ADA_STR)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "attribute_damage"), 1)
        self.assertEqual(_current(restored, "bo", "attribute_damage"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), ADA_HP)
        self.assertEqual(_current(restored, "bo", "hp"), ADA_HP)
