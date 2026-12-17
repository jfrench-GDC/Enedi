"""Roll 2d6 and succeed when any face meets the Tiny success number.

The catalog decision is recorded here before a procedures campaign plays it.
Any face at or over 5 succeeds. Focus succeeds on 4+. Traits are fiction
tags and are not read as a rating. A miss leaves hit points and the other
seat alone. Tiny stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import NATIVE_STILL, tiny_test_document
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

# Seed 7's first two 2d6 pairs are 3 then 2, and 4 then 6.
# 3 and 2 miss a test. 4 and 6 succeed. Focus would pass on that first 4.
ADA_HP = 6
BO_HP = 8
ADA_TRAITS = ["Brave", "Quick"]
BO_TRAITS = ["Keen"]


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": ADA_HP, "max_hp": ADA_HP,
            "heritage": "Human", "traits": list(ADA_TRAITS),
            "weapon_group": "light melee",
        },
        {
            "id": "bo", "name": "Bo", "hp": BO_HP, "max_hp": BO_HP,
            "heritage": "Fey", "traits": list(BO_TRAITS),
            "weapon_group": "ranged",
        },
    ]


def _engine(faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "tiny", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(),
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces)
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "max_hp": data.get("max_hp"),
        "heritage": data.get("heritage"),
        "traits": copy.deepcopy(data.get("traits")),
        "weapon_group": data.get("weapon_group"),
        "conditions": list(data.get("conditions") or []),
        "inventory": list(entity.inventory),
    }


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class PythonTinyTest(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_tiny_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("tiny"), {"kind": "builtin"})
        self.assertIn("catalog tiny resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still rolls a Tiny test from the catalog",
            NATIVE_STILL,
        )

    def test_any_face_at_five_succeeds_and_a_miss_changes_nothing_else(self):
        engine = _engine([5, 1, 4, 2, 4, 2, 3, 3])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        made = engine.system_check("ada", "Brave")
        self.assertEqual(made.detail["dice"], [5, 1])
        self.assertEqual(made.natural, 5)
        self.assertEqual(made.total, 1)
        self.assertEqual(made.difficulty, 5)
        self.assertEqual(made.modifier, 0)
        self.assertFalse(made.detail["focus"])
        self.assertTrue(made.success)
        self.assertEqual(made.level, "success")
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        missed = engine.system_check("ada", "Brave")
        self.assertEqual(missed.detail["dice"], [4, 2])
        self.assertEqual(missed.natural, 4)
        self.assertEqual(missed.total, 0)
        self.assertEqual(missed.difficulty, 5)
        self.assertFalse(missed.success)
        self.assertEqual(missed.level, "fail")
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)

        focused = engine.system_check("bo", "Keen", focus=True)
        self.assertEqual(focused.detail["dice"], [4, 2])
        self.assertEqual(focused.natural, 4)
        self.assertEqual(focused.total, 1)
        self.assertEqual(focused.difficulty, 4)
        self.assertTrue(focused.detail["focus"])
        self.assertTrue(focused.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        still = engine.system_check("bo", "Keen", difficulty="focus")
        self.assertEqual(still.detail["dice"], [3, 3])
        self.assertEqual(still.natural, 3)
        self.assertEqual(still.total, 0)
        self.assertEqual(still.difficulty, 4)
        self.assertFalse(still.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(engine._resolve("ada").data["traits"], ADA_TRAITS)
        self.assertEqual(engine._resolve("bo").data["traits"], BO_TRAITS)

    def test_the_procedure_reuses_roll_sum_and_the_highest_face(self):
        doc = tiny_test_document()
        self.assertEqual(procedures.diagnose(doc), [])
        test = next(row for row in doc["procedures"] if row["id"] == "test")
        focus = next(row for row in doc["procedures"] if row["id"] == "focus")
        self.assertEqual(test["steps"][0], {
            "op": "roll", "as": "die", "count": {"lit": 2}, "sides": 6, "mode": "sum",
        })
        self.assertEqual(test["steps"][1]["value"], {"read": "die", "reading": "highest"})
        self.assertEqual(test["steps"][2]["right"], {"lit": 5})
        self.assertEqual(focus["steps"][2]["right"], {"lit": 4})
        grant = next(
            step for step in test["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "tiny-test", "name": "Tiny test", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "test"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["count"], {"lit": 2})
        self.assertEqual(stored["steps"][0]["sides"], 6)
        self.assertEqual(stored["steps"][1]["value"]["reading"], "highest")

        missed = run(doc, "test", {}, force={"die": [4, 2]}, actor="ada")
        self.assertEqual(missed["outputs"]["total"], 4)
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["mark"], 0)
        made = run(doc, "test", {}, force={"die": [5, 1]}, actor="ada")
        self.assertEqual(made["outputs"]["total"], 5)
        self.assertTrue(made["outputs"]["success"])
        self.assertEqual(made["outputs"]["mark"], 1)
        focused = run(doc, "focus", {}, force={"die": [4, 2]}, actor="ada")
        self.assertEqual(focused["outputs"]["total"], 4)
        self.assertTrue(focused["outputs"]["success"])
        self.assertEqual(focused["outputs"]["mark"], 1)
        low = run(doc, "focus", {}, force={"die": [3, 2]}, actor="ada")
        self.assertEqual(low["outputs"]["total"], 3)
        self.assertFalse(low["outputs"]["success"])
        self.assertEqual(low["outputs"]["mark"], 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor, action="test"):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustTinyTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = tiny_test_document()
        systems.save_profile({
            "id": "tiny-test", "name": "Tiny test", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Corridor", "ruleset": "tiny-test",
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

    def test_a_new_campaign_marks_a_pass_and_leaves_the_other_seat(self):
        engine = self._open("tiny-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertFalse(_offer(engine, "ada", "focus")["blocked"])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
                self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
                self.assertEqual(engine._resolve("ada").hp, ADA_HP)
                self.assertEqual(engine._resolve("bo").hp, BO_HP)
                self.assertEqual(engine._resolve("ada").data["traits"], ADA_TRAITS)
                self.assertEqual(engine._resolve("bo").data["traits"], BO_TRAITS)

                # Seed 7's first two d6s are 3 then 2. Both miss a test.
                engine.roller = Roller(seed=7)
                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "test",
                     "command_id": "test-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(missed["roll"], 5)
                self.assertEqual(_faces(engine), [3, 2])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
                self.assertEqual(engine._resolve("ada").data["traits"], ADA_TRAITS)
                self.assertEqual(engine._resolve("bo").data["traits"], BO_TRAITS)
                self.assertEqual(engine._resolve("bo").hp, BO_HP)

                rolled = list(engine.roller.history)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "test",
                         "target": "ada", "command_id": "test-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, rolled)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)

                # The next pair is 4 then 6. Focus succeeds on that 4.
                focused = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "focus",
                     "command_id": "focus-hit"},
                    engine,
                )
                self.assertTrue(focused["hit"])
                self.assertEqual(focused["roll"], 10)
                self.assertEqual(_faces(engine), [3, 2, 4, 6])
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
                self.assertEqual(engine._resolve("ada").hp, ADA_HP)
                self.assertEqual(engine._resolve("bo").hp, BO_HP)
                self.assertEqual(engine._resolve("bo").data["traits"], BO_TRAITS)
                self.assertEqual(engine._resolve("ada").data["heritage"], "Human")

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), ADA_HP)
        self.assertEqual(_current(restored, "bo", "hp"), ADA_HP)
        self.assertEqual(restored._resolve("bo").hp, BO_HP)
        self.assertEqual(systems.resolve_runtime("tiny"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("tiny-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([3, 2, 4, 6])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "test"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 5)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
        focused = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "focus"},
            engine,
        )
        self.assertTrue(focused["hit"])
        self.assertEqual(focused["roll"], 10)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
        self.assertEqual(engine._resolve("bo").hp, BO_HP)
        self.assertEqual(engine._resolve("ada").data["traits"], ADA_TRAITS)
        self.assertEqual(engine._resolve("bo").data["traits"], BO_TRAITS)
        self.assertEqual(systems.resolve_runtime("tiny"), {"kind": "builtin"})
