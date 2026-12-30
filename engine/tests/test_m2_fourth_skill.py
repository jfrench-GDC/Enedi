"""Roll 1d20, add this seat's own bonus, and meet the DC.

The catalog decision is recorded here before a procedures campaign plays it.
With degrees on, the margin labels critical (≥10), success (≥0), fail, and
critical-fail (≤-10). Success levels are critical and success. A seated miss
leaves the mark and hit points alone. The other seat's bonus is not read.
Attack without degrees stays on the catalog. Fourth stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import fourth_skill_document
from tests.host import (
    Engine, EngineError, FakeRoller, Roller, Scenario, StateStore, compile_profile, diagnose,
    execute_action, panel, replay_playthrough, run, systems,
)


ADA_BONUS = 0
BO_BONUS = 7
ADA_STR = 4
BO_STR = 1
CHECK_SKILL = "Athletics"
OTHER_SKILL = "Melee"


def _party(ada_bonus, bo_bonus, *, ada_str=ADA_STR, bo_str=BO_STR):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "abilities": {"STR": ada_str, "WIS": ada_bonus},
            "skills": {CHECK_SKILL: ada_bonus, OTHER_SKILL: 6},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "max_hp": 11,
            "abilities": {"STR": bo_str, "WIS": bo_bonus},
            "skills": {CHECK_SKILL: bo_bonus, OTHER_SKILL: 2},
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class WrittenFourthSkill(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_reuses_roll_sum_compare_and_a_success_branch(self):
        doc = fourth_skill_document()
        self.assertEqual(diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "skill")
        self.assertEqual(steps[0], {
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum",
        })
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["name"], "total")
        self.assertEqual(steps[1]["value"]["of"][0], {"read": "die", "reading": "sum"})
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
        self.assertEqual(
            [step.get("resource") for step in steps if step.get("op") == "adjust"],
            [],
        )
        profile = {
            "id": "fourth-skill", "name": "Skill check", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "skill"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["count"], {"lit": 1})
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.modifier"})

    def test_a_miss_leaves_the_mark_and_a_tie_marks(self):
        under = run(
            fourth_skill_document(target=12), "skill", {},
            force={"die": [11]}, actor="ada",
        )
        self.assertEqual(under["outputs"]["total"], 11)
        self.assertEqual(under["outputs"]["margin"], -1)
        self.assertFalse(under["outputs"]["success"])
        self.assertEqual(under["outputs"]["mark"], 0)
        self.assertEqual(_kept(under, "modifier"), 0)
        self.assertEqual(_kept(under, "hp"), 10)
        self.assertEqual(_kept(under, "mark"), 0)

        met = run(
            fourth_skill_document(target=12), "skill", {},
            force={"die": [12]}, actor="ada",
        )
        # Document default modifier is 0, so 12 vs 12 ties.
        self.assertEqual(met["outputs"]["total"], 12)
        self.assertEqual(met["outputs"]["margin"], 0)
        self.assertTrue(met["outputs"]["success"])
        self.assertEqual(met["outputs"]["mark"], 1)
        self.assertEqual(_kept(met, "modifier"), 0)
        self.assertEqual(_kept(met, "hp"), 10)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "skill")


class RustFourthSkill(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = fourth_skill_document()
        systems.save_profile({
            "id": "fourth-skill", "name": "Skill check", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Chamber", "ruleset": "fourth-skill",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(ADA_BONUS, BO_BONUS),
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

    def test_a_new_campaign_uses_one_seats_bonus_and_leaves_the_other(self):
        engine = self._open("fourth-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_BONUS)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_BONUS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").data["abilities"]["WIS"], ADA_BONUS)
        self.assertEqual(engine._resolve("bo").data["abilities"]["WIS"], BO_BONUS)
        self.assertEqual(engine._resolve("ada").data["abilities"]["STR"], ADA_STR)
        self.assertEqual(engine._resolve("bo").data["abilities"]["STR"], BO_STR)

        # Seed 7's first two d20s are 11 then 5.
        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "skill",
                 "target": "ada", "command_id": "skill-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_BONUS)

        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "skill",
             "command_id": "skill-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 11)
        self.assertEqual(
            [roll.dice[0] for roll in engine.roller.history],
            [11],
        )
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_BONUS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_BONUS)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 11)
        self.assertEqual(engine._resolve("ada").data["abilities"]["STR"], ADA_STR)
        self.assertEqual(engine._resolve("bo").data["abilities"]["WIS"], BO_BONUS)

        tied = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "skill",
             "command_id": "skill-tie"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertEqual(tied["roll"], 5)
        self.assertEqual(
            [roll.dice[0] for roll in engine.roller.history],
            [11, 5],
        )
        self.assertEqual(_current(engine, "bo", "modifier"), BO_BONUS)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_BONUS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("bo").data["abilities"]["STR"], BO_STR)
        self.assertEqual(engine._resolve("ada").data["abilities"]["WIS"], ADA_BONUS)
        self.assertEqual(engine._resolve("bo").hp, 11)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "modifier"), ADA_BONUS)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "modifier"), BO_BONUS)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
