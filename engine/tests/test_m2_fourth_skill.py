"""Roll 1d20, add this seat's own bonus, and meet the DC.

The catalog decision is recorded here before a procedures campaign plays it.
With degrees on, the margin labels critical (≥10), success (≥0), fail, and
critical-fail (≤-10). Success levels are critical and success. A seated miss
leaves the mark and hit points alone. The other seat's bonus is not read.
Attack without degrees stays on the catalog. Fourth stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, fourth_skill_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import run
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

# Seed 7's first two d20s are 11 then 5. Ada's bonus 0 misses 12. Bo's bonus 7 ties.
TARGET = 12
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


def _engine(ada_bonus, bo_bonus, faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "fourth", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(ada_bonus, bo_bonus),
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces)
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "modifiers": copy.deepcopy(data.get("modifiers")),
        "skills": copy.deepcopy(data.get("skills")),
        "conditions": list(data.get("conditions") or []),
        "inventory": list(entity.inventory),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class PythonFourthSkill(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_fourth_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("fourth"), {"kind": "builtin"})
        self.assertIn("catalog fourth resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still grades a skill check by degrees of success",
            NATIVE_STILL,
        )

    def test_degrees_label_the_margin_and_a_miss_changes_nothing(self):
        engine = _engine(3, 2, [9, 8, 19])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        tied = engine.system_check("ada", CHECK_SKILL, difficulty="degrees", dc=TARGET)
        self.assertEqual(tied.natural, 9)
        self.assertEqual(tied.modifier, 3)
        self.assertEqual(tied.total, TARGET)
        self.assertEqual(tied.margin, 0)
        self.assertEqual(tied.level, "success")
        self.assertTrue(tied.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        missed = engine.system_check("ada", CHECK_SKILL, difficulty="degrees", dc=TARGET)
        self.assertEqual(missed.natural, 8)
        self.assertEqual(missed.modifier, 3)
        self.assertEqual(missed.total, 11)
        self.assertEqual(missed.margin, -1)
        self.assertEqual(missed.level, "fail")
        self.assertFalse(missed.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)

        crit = engine.system_check("ada", CHECK_SKILL, difficulty="degrees", dc=TARGET)
        self.assertEqual(crit.natural, 19)
        self.assertEqual(crit.modifier, 3)
        self.assertEqual(crit.total, 22)
        self.assertEqual(crit.margin, 10)
        self.assertEqual(crit.level, "critical")
        self.assertTrue(crit.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        catalog = engines.fourth.skill(9, 3, TARGET, degrees=True)
        self.assertTrue(catalog.success)
        self.assertEqual(catalog.level, "success")
        self.assertEqual(engines.fourth.degree(10), "critical")
        self.assertEqual(engines.fourth.degree(0), "success")
        self.assertEqual(engines.fourth.degree(-1), "fail")
        self.assertEqual(engines.fourth.degree(-10), "critical-fail")
        hard_fail = engines.fourth.skill(1, 1, TARGET, degrees=True)
        self.assertFalse(hard_fail.success)
        self.assertEqual(hard_fail.level, "critical-fail")
        # Attack without degrees stays on the catalog path.
        hit = engines.fourth.attack(12, 5, 15)
        self.assertTrue(hit.success)
        self.assertEqual(hit.level, "hit")

    def test_the_acting_bonus_is_read_and_the_other_seat_is_not(self):
        engine = _engine(ADA_BONUS, 16, [11])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        missed = engine.system_check("ada", CHECK_SKILL, difficulty="degrees", dc=TARGET)
        self.assertEqual(missed.natural, 11)
        self.assertEqual(missed.modifier, ADA_BONUS)
        self.assertEqual(missed.total, 11)
        self.assertFalse(missed.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        engine.roller = FakeRoller([5])
        made = engine.system_check("bo", CHECK_SKILL, difficulty="degrees", dc=TARGET)
        self.assertEqual(made.natural, 5)
        self.assertEqual(made.modifier, 16)
        self.assertEqual(made.total, 21)
        self.assertTrue(made.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(engine._resolve("bo").data["modifiers"]["STR"], BO_STR)
        self.assertEqual(engine._resolve("ada").data["skills"][CHECK_SKILL], ADA_BONUS)
        self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], ADA_STR)

    def test_the_procedure_reuses_roll_sum_compare_and_a_success_branch(self):
        doc = fourth_skill_document()
        self.assertEqual(procedures.diagnose(doc), [])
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


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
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
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "modifier"), ADA_BONUS)
                self.assertEqual(_current(engine, "bo", "modifier"), BO_BONUS)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").data["modifiers"]["WIS"], ADA_BONUS)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], BO_BONUS)
                self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], ADA_STR)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["STR"], BO_STR)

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
                self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], ADA_STR)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], BO_BONUS)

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
                self.assertEqual(engine._resolve("bo").data["modifiers"]["STR"], BO_STR)
                self.assertEqual(engine._resolve("ada").data["modifiers"]["WIS"], ADA_BONUS)
                self.assertEqual(engine._resolve("bo").hp, 11)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "modifier"), ADA_BONUS)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "modifier"), BO_BONUS)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
        self.assertEqual(systems.resolve_runtime("fourth"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("fourth-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([11, 5])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_BONUS)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_BONUS)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "skill"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 11)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_BONUS)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        tied = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "skill"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertEqual(tied["roll"], 5)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_BONUS)
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_BONUS)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], ADA_STR)
        self.assertEqual(engine._resolve("bo").data["modifiers"]["STR"], BO_STR)
        self.assertEqual(systems.resolve_runtime("fourth"), {"kind": "builtin"})
