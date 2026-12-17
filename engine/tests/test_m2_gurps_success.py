"""Roll 3d6 at or under the acting seat's own skill.

The catalog decision is recorded here before a procedures campaign plays it.
A total at or under that skill succeeds. One point over misses and changes
nothing a miss must leave alone. A total of 18 misses even when the skill
is 18 or higher. A 17 that is still at or under the skill succeeds. The
other seat's skill is not read. GURPS stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import CHECK_SKILL, NATIVE_STILL, success_roll_document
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

# Seed 7's first two 3d6 totals are 9 then 8. Ada meets 9. Bo is one over 7.
ADA_SKILL = 9
BO_SKILL = 7
ADA_OTHER = 20
BO_OTHER = 4


def _party(ada_skill, bo_skill, *, ada_other=ADA_OTHER, bo_other=BO_OTHER):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "fp": 10,
            "skills": {CHECK_SKILL: ada_skill, "Stealth": ada_other},
            "attributes": {"DX": 16, "ST": 10},
            "stats": {"FP": 10, "Dodge": 8},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "fp": 7,
            "skills": {CHECK_SKILL: bo_skill, "Stealth": bo_other},
            "attributes": {"DX": 6, "ST": 12},
            "stats": {"FP": 7, "Dodge": 9},
        },
    ]


def _engine(ada_skill, bo_skill, faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "gurps", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(ada_skill, bo_skill),
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces)
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "fp": data.get("fp"),
        "skills": copy.deepcopy(data.get("skills")),
        "attributes": copy.deepcopy(data.get("attributes")),
        "stats": copy.deepcopy(data.get("stats")),
        "conditions": list(data.get("conditions") or []),
        "inventory": list(entity.inventory),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class PythonGurpsSuccess(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_gurps_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("gurps"), {"kind": "builtin"})
        self.assertIn("catalog gurps resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still rolls 3d6 under that actor's own skill",
            NATIVE_STILL,
        )

    def test_at_or_under_succeeds_and_one_point_over_changes_nothing(self):
        engine = _engine(14, 16, [4, 5, 5, 5, 5, 5])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        tied = engine.system_check("ada", CHECK_SKILL)
        self.assertEqual(tied.natural, 14)
        self.assertEqual(tied.modifier, 14)
        self.assertEqual(tied.margin, 0)
        self.assertEqual(tied.level, "success")
        self.assertTrue(tied.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        missed = engine.system_check("ada", CHECK_SKILL)
        self.assertEqual(missed.natural, 15)
        self.assertEqual(missed.modifier, 14)
        self.assertEqual(missed.margin, -1)
        self.assertEqual(missed.level, "fail")
        self.assertFalse(missed.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)
        self.assertTrue(any(
            record.purpose and CHECK_SKILL in record.purpose
            for record in engine.campaign.roll_log
        ))

    def test_the_acting_skill_is_read_and_the_other_seat_is_not(self):
        engine = _engine(ADA_SKILL, 16, [3, 3, 3])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        # 9 is over Ada's 9? 3+3+3 is 9, which meets 9. Use 3,3,4 = 10, one over 9.
        engine.roller = FakeRoller([3, 3, 4])
        missed = engine.system_check("ada", CHECK_SKILL)
        self.assertEqual(missed.natural, 10)
        self.assertEqual(missed.modifier, ADA_SKILL)
        self.assertEqual(missed.margin, -1)
        self.assertFalse(missed.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        engine.roller = FakeRoller([3, 3, 4])
        made = engine.system_check("bo", CHECK_SKILL)
        self.assertEqual(made.natural, 10)
        self.assertEqual(made.modifier, 16)
        self.assertTrue(made.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(engine._resolve("bo").data["skills"]["Stealth"], BO_OTHER)
        self.assertEqual(engine._resolve("ada").data["skills"][CHECK_SKILL], ADA_SKILL)

    def test_eighteen_fails_and_seventeen_at_the_skill_succeeds(self):
        engine = _engine(18, 17, [6, 6, 6])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)
        crashed = engine.system_check("ada", CHECK_SKILL)
        self.assertEqual(crashed.natural, 18)
        self.assertEqual(crashed.modifier, 18)
        self.assertEqual(crashed.margin, 0)
        self.assertEqual(crashed.level, "critical-fail")
        self.assertFalse(crashed.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)

        engine.roller = FakeRoller([6, 6, 5])
        held = _sheet(engine, "bo")
        made = engine.system_check("bo", CHECK_SKILL)
        self.assertEqual(made.natural, 17)
        self.assertEqual(made.modifier, 17)
        self.assertEqual(made.margin, 0)
        self.assertEqual(made.level, "success")
        self.assertTrue(made.success)
        self.assertEqual(_sheet(engine, "bo"), held)
        self.assertEqual(_sheet(engine, "ada"), ada)

    def test_the_procedure_reuses_roll_sum_and_compare(self):
        doc = success_roll_document()
        self.assertEqual(procedures.diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "success")
        self.assertEqual(steps[0], {
            "op": "roll", "as": "die", "count": {"lit": 3}, "sides": 6, "mode": "sum",
        })
        self.assertEqual(steps[2]["op"], "compare")
        self.assertTrue(steps[2]["lower_wins"])
        self.assertEqual(steps[2]["right"], {"ref": "resource.skill"})
        eighteen = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "eighteen"}
        )
        self.assertEqual([step["op"] for step in eighteen["then"]], ["set"])
        self.assertNotIn("adjust", [step["op"] for step in eighteen["then"]])
        grant = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        adjusted = [
            step.get("resource")
            for step in steps
            if step.get("op") == "adjust"
        ]
        self.assertEqual(adjusted, [])
        profile = {
            "id": "gurps-success", "name": "Success roll", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "success"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["count"], {"lit": 3})
        self.assertTrue(stored["steps"][2]["lower_wins"])

    def test_one_over_leaves_the_mark_and_eighteen_still_misses(self):
        over = run(
            success_roll_document(skill=14), "success", {},
            force={"die": [5, 5, 5]}, actor="ada",
        )
        self.assertEqual(over["outputs"]["total"], 15)
        self.assertEqual(over["outputs"]["margin"], -1)
        self.assertFalse(over["outputs"]["success"])
        self.assertEqual(over["outputs"]["mark"], 0)
        self.assertEqual(_kept(over, "skill"), 14)
        self.assertEqual(_kept(over, "hp"), 10)
        self.assertEqual(_kept(over, "fp"), 10)
        self.assertEqual(_kept(over, "mark"), 0)

        met = run(
            success_roll_document(skill=14), "success", {},
            force={"die": [4, 5, 5]}, actor="ada",
        )
        self.assertEqual(met["outputs"]["total"], 14)
        self.assertEqual(met["outputs"]["margin"], 0)
        self.assertTrue(met["outputs"]["success"])
        self.assertEqual(met["outputs"]["mark"], 1)
        self.assertEqual(_kept(met, "hp"), 10)
        self.assertEqual(_kept(met, "fp"), 10)
        self.assertEqual(_kept(met, "skill"), 14)

        crashed = run(
            success_roll_document(skill=18), "success", {},
            force={"die": [6, 6, 6]}, actor="ada",
        )
        self.assertEqual(crashed["outputs"]["total"], 18)
        self.assertEqual(crashed["outputs"]["margin"], 0)
        self.assertFalse(crashed["outputs"]["success"])
        self.assertEqual(crashed["outputs"]["mark"], 0)
        self.assertEqual(_kept(crashed, "skill"), 18)
        self.assertEqual(_kept(crashed, "hp"), 10)
        self.assertEqual(_kept(crashed, "fp"), 10)

        still = run(
            success_roll_document(skill=17), "success", {},
            force={"die": [6, 6, 5]}, actor="ada",
        )
        self.assertEqual(still["outputs"]["total"], 17)
        self.assertEqual(still["outputs"]["margin"], 0)
        self.assertTrue(still["outputs"]["success"])
        self.assertEqual(still["outputs"]["mark"], 1)
        self.assertEqual(_kept(still, "hp"), 10)
        self.assertEqual(_kept(still, "fp"), 10)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "success")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustGurpsSuccess(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = success_roll_document()
        systems.save_profile({
            "id": "gurps-success", "name": "Success roll", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Range", "ruleset": "gurps-success",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(ADA_SKILL, BO_SKILL),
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

    def test_a_new_campaign_uses_one_seats_skill_and_leaves_the_other(self):
        engine = self._open("gurps-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "skill"), ADA_SKILL)
                self.assertEqual(_current(engine, "bo", "skill"), BO_SKILL)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "fp"), 10)
                self.assertEqual(_current(engine, "bo", "fp"), 10)
                self.assertEqual(engine._resolve("ada").data["skills"][CHECK_SKILL], ADA_SKILL)
                self.assertEqual(engine._resolve("bo").data["skills"][CHECK_SKILL], BO_SKILL)
                self.assertEqual(engine._resolve("ada").data["skills"]["Stealth"], ADA_OTHER)
                self.assertEqual(engine._resolve("bo").data["skills"]["Stealth"], BO_OTHER)

                # Seed 7's first two 3d6 totals are 9 then 8.
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "success",
                         "target": "ada", "command_id": "success-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "skill"), BO_SKILL)

                met = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "success",
                     "command_id": "success-met"},
                    engine,
                )
                self.assertTrue(met["hit"])
                self.assertEqual(met["roll"], 9)
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history],
                    [3, 2, 4],
                )
                self.assertEqual(_current(engine, "ada", "skill"), ADA_SKILL)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "fp"), 10)
                self.assertEqual(_current(engine, "bo", "skill"), BO_SKILL)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "fp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 11)
                self.assertEqual(engine._resolve("ada").data["fp"], 10)
                self.assertEqual(engine._resolve("bo").data["fp"], 7)
                self.assertEqual(engine._resolve("ada").data["skills"]["Stealth"], ADA_OTHER)
                self.assertEqual(engine._resolve("bo").data["skills"][CHECK_SKILL], BO_SKILL)
                self.assertEqual(engine._resolve("ada").data["attributes"]["DX"], 16)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "success",
                     "command_id": "success-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(missed["roll"], 8)
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history],
                    [3, 2, 4, 6, 1, 1],
                )
                self.assertEqual(_current(engine, "bo", "skill"), BO_SKILL)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "fp"), 10)
                self.assertEqual(_current(engine, "ada", "skill"), ADA_SKILL)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "fp"), 10)
                self.assertEqual(engine._resolve("bo").data["skills"]["Stealth"], BO_OTHER)
                self.assertEqual(engine._resolve("ada").data["skills"][CHECK_SKILL], ADA_SKILL)
                self.assertEqual(engine._resolve("bo").hp, 11)
                self.assertEqual(engine._resolve("bo").data["fp"], 7)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "ada", "skill"), ADA_SKILL)
        self.assertEqual(_current(restored, "bo", "mark"), 0)
        self.assertEqual(_current(restored, "bo", "skill"), BO_SKILL)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
        self.assertEqual(_current(restored, "ada", "fp"), 10)
        self.assertEqual(_current(restored, "bo", "fp"), 10)
        self.assertEqual(systems.resolve_runtime("gurps"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("gurps-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([3, 2, 4, 6, 1, 1])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "skill"), ADA_SKILL)
        self.assertEqual(_current(engine, "bo", "skill"), BO_SKILL)
        met = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "success"},
            engine,
        )
        self.assertTrue(met["hit"])
        self.assertEqual(met["roll"], 9)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "skill"), BO_SKILL)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        missed = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "success"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 8)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "skill"), BO_SKILL)
        self.assertEqual(_current(engine, "ada", "skill"), ADA_SKILL)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "fp"), 10)
        self.assertEqual(engine._resolve("ada").data["skills"]["Stealth"], ADA_OTHER)
        self.assertEqual(engine._resolve("bo").data["skills"]["Stealth"], BO_OTHER)
        self.assertEqual(systems.resolve_runtime("gurps"), {"kind": "builtin"})
