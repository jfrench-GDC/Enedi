"""Roll two d20s and keep one before adding this seat's modifier.

The catalog decision is recorded here before a procedures campaign plays it.
Advantage keeps the higher die. Disadvantage keeps the lower one. A tie meets
the difficulty. One point under leaves the sheet and the other character
alone. Fifth stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import NATIVE_STILL, advantage_document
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

# Seed 7's first advantage is 11 and 5. Wisdom 4 ties 15. The other seat's
# Wisdom is 1, which would miss that same roll. The next advantage is 13 and
# 2, so Wisdom 1 is one under 15 and Wisdom 4 would pass.
TARGET = 15
ADA_WIS = 4
BO_WIS = 1
ADA_STR = 9
BO_STR = 8


def _table():
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "fifth", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Look"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "skills": {"Perception": ADA_WIS, "Athletics": ADA_STR},
             "abilities": {"STR": ADA_STR, "WIS": ADA_WIS},
             "inventory": ["lantern"]},
            {"id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
             "skills": {"Perception": BO_WIS, "Athletics": BO_STR},
             "abilities": {"STR": BO_STR, "WIS": BO_WIS},
             "inventory": ["ring"]},
        ],
    })
    return Engine(scene.build_campaign("fifth-advantage"))


def _sheet(engine, actor):
    data = engine.campaign.entities[actor].data
    return {
        "hp": engine.campaign.entities[actor].hp,
        "skills": copy.deepcopy(data.get("skills")),
        "modifiers": copy.deepcopy(data.get("modifiers")),
        "inventory": list(engine.campaign.entities[actor].inventory),
        "conditions": list(data.get("conditions") or []),
    }


class PythonAdvantage(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_fifth_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("fifth"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("fourth"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("d20"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("ember-lite"), {"kind": "builtin"})
        self.assertIn("catalog fifth resolves as a built-in engine", NATIVE_STILL)
        self.assertIn("Engine.system_check still rolls the second d20", NATIVE_STILL)

    def test_a_tie_keeps_the_higher_die_and_one_point_under_changes_nothing_else(self):
        engine = _table()
        ada = engine._resolve("ada")
        bo = engine._resolve("bo")
        held = {
            "ada": _sheet(engine, "ada"),
            "bo": _sheet(engine, "bo"),
            "events": len(engine.campaign.event_log),
        }

        engine.roller = FakeRoller(faces=[11, 5])
        tied = engine.system_check("ada", "Perception", dc=TARGET, bonus=1)
        self.assertEqual(tied.natural, 11)
        self.assertEqual(tied.modifier, ADA_WIS)
        self.assertEqual(tied.total, TARGET)
        self.assertEqual(tied.margin, 0)
        self.assertTrue(tied.success)
        self.assertEqual(tied.detail["dice"], [11, 5])
        self.assertTrue(tied.detail["advantage"])
        self.assertFalse(tied.detail["disadvantage"])
        self.assertEqual(_sheet(engine, "ada"), held["ada"])
        self.assertEqual(_sheet(engine, "bo"), held["bo"])

        engine.roller = FakeRoller(faces=[13, 2])
        missed = engine.system_check("bo", "Perception", dc=TARGET, bonus=1)
        self.assertEqual(missed.natural, 13)
        self.assertEqual(missed.modifier, BO_WIS)
        self.assertEqual(missed.total, 14)
        self.assertEqual(missed.margin, -1)
        self.assertFalse(missed.success)
        self.assertEqual(missed.detail["dice"], [13, 2])
        self.assertEqual(ada.hp, held["ada"]["hp"])
        self.assertEqual(bo.hp, 9)
        self.assertEqual(_sheet(engine, "ada"), held["ada"])
        self.assertEqual(_sheet(engine, "bo"), held["bo"])
        self.assertEqual(len(engine.campaign.event_log), held["events"])
        self.assertTrue(any(
            record.purpose and "Perception" in record.purpose and record.dice == [13, 2]
            for record in engine.campaign.roll_log
        ))

        engine.roller = FakeRoller(faces=[12, 4])
        over = engine.system_check("ada", "Perception", dc=TARGET, bonus=1)
        self.assertEqual(over.natural, 12)
        self.assertEqual(over.modifier, ADA_WIS)
        self.assertEqual(over.total, 16)
        self.assertTrue(over.success)
        self.assertEqual(_sheet(engine, "bo"), held["bo"])

    def test_disadvantage_keeps_the_lower_die_on_the_same_engine(self):
        engine = _table()
        held = {"ada": _sheet(engine, "ada"), "bo": _sheet(engine, "bo")}
        engine.roller = FakeRoller(faces=[18, 3])
        low = engine.system_check("ada", "Perception", dc=TARGET, penalty=1)
        self.assertEqual(low.natural, 3)
        self.assertEqual(low.modifier, ADA_WIS)
        self.assertEqual(low.total, 7)
        self.assertFalse(low.success)
        self.assertEqual(low.detail["dice"], [18, 3])
        self.assertTrue(low.detail["disadvantage"])
        self.assertFalse(low.detail["advantage"])
        self.assertEqual(_sheet(engine, "ada"), held["ada"])
        self.assertEqual(_sheet(engine, "bo"), held["bo"])

        engine.roller = FakeRoller(faces=[8])
        cancelled = engine.system_check("ada", "Perception", dc=TARGET, bonus=1, penalty=1)
        self.assertEqual(cancelled.natural, 8)
        self.assertEqual(cancelled.modifier, ADA_WIS)
        self.assertEqual(cancelled.total, 12)
        self.assertFalse(cancelled.success)
        self.assertEqual(cancelled.detail["dice"], [8])
        self.assertFalse(cancelled.detail["advantage"])
        self.assertFalse(cancelled.detail["disadvantage"])
        self.assertEqual(len(engine.roller.history), 1)
        self.assertEqual(_sheet(engine, "ada"), held["ada"])
        self.assertEqual(_sheet(engine, "bo"), held["bo"])

    def test_the_procedure_reuses_the_check_and_keep(self):
        doc = advantage_document(target=TARGET)
        self.assertEqual(procedures.diagnose(doc), [])
        advantage = next(row for row in doc["procedures"] if row["id"] == "advantage")
        disadvantage = next(row for row in doc["procedures"] if row["id"] == "disadvantage")
        self.assertEqual(advantage["steps"][0]["keep"], "highest")
        self.assertEqual(advantage["steps"][0]["count"], {"lit": 2})
        self.assertEqual(advantage["steps"][0]["sides"], 20)
        self.assertEqual(advantage["steps"][0]["mode"], "sum")
        self.assertEqual(disadvantage["steps"][0]["keep"], "lowest")
        self.assertEqual(disadvantage["steps"][0]["keep_n"], 1)
        grant = next(
            step for step in advantage["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual([step["op"] for step in grant["then"]], ["adjust"])
        self.assertNotIn("else", grant)
        profile = {
            "id": "advantage", "name": "Advantage", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "advantage"
        )
        self.assertEqual(stored["steps"][0]["op"], "roll")
        self.assertEqual(stored["steps"][0]["keep"], "highest")
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.modifier"})

        plain = advantage_document(target=12)
        tied = run(plain, "advantage", {}, force={"die": [12, 3]}, actor="ada")
        self.assertEqual(tied["outputs"]["total"], 12)
        self.assertTrue(tied["outputs"]["success"])
        self.assertEqual(tied["outputs"]["mark"], 1)
        missed = run(plain, "advantage", {}, force={"die": [11, 5]}, actor="ada")
        self.assertEqual(missed["outputs"]["total"], 11)
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["mark"], 0)
        low = run(plain, "disadvantage", {}, force={"die": [18, 5]}, actor="ada")
        self.assertEqual(low["outputs"]["total"], 5)
        self.assertFalse(low["outputs"]["success"])
        self.assertEqual(low["outputs"]["mark"], 0)
        over = run(plain, "advantage", {}, force={"die": [4, 13]}, actor="ada")
        self.assertEqual(over["outputs"]["total"], 13)
        self.assertTrue(over["outputs"]["success"])


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor, action):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustAdvantage(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = advantage_document(target=TARGET)
        systems.save_profile({
            "id": "advantage", "name": "Advantage", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Hall", "ruleset": "advantage",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10,
                 "abilities": {"STR": ADA_STR, "WIS": ADA_WIS}},
                {"id": "bo", "name": "Bo", "hp": 10,
                 "abilities": {"STR": BO_STR, "WIS": BO_WIS}},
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
        return Engine(built, store=self.store, roller=FakeRoller())

    def test_a_new_campaign_keeps_the_higher_die_and_leaves_the_other_seat(self):
        engine = self._open("advantage-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada", "advantage")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertFalse(_offer(engine, "ada", "disadvantage")["blocked"])
                self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], ADA_STR)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], BO_WIS)

                # Seed 7's first eight d20s are 11, 5, 13, 2, 3, 18, 4, 12.
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "advantage",
                         "target": "ada", "command_id": "advantage-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)

                # 11 and 5 keep 11. 11 + 4 ties 15. Bo's 1 would miss, and 5 would miss.
                tied = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "advantage",
                     "command_id": "advantage-tie"},
                    engine,
                )
                self.assertTrue(tied["hit"])
                self.assertEqual(_faces(engine), [11, 5])
                self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], ADA_STR)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["STR"], BO_STR)

                # 13 and 2 keep 13. 13 + 1 is one under 15. Adding both dice, or
                # Ada's 4, would pass. The miss leaves the mark and the hit points.
                missed = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "advantage",
                     "command_id": "advantage-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(_faces(engine), [11, 5, 13, 2])
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], BO_WIS)
                self.assertEqual(engine._resolve("ada").hp, 10)

                # 3 and 18 keep 3. 3 + 4 misses. Keeping 18 would mark another pass.
                low = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "disadvantage",
                     "command_id": "disadvantage-miss"},
                    engine,
                )
                self.assertFalse(low["hit"])
                self.assertEqual(_faces(engine), [11, 5, 13, 2, 3, 18])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)

                # 4 and 12 keep 12. 12 + 4 is over 15. Keeping 4 would miss.
                over = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "advantage",
                     "command_id": "advantage-over"},
                    engine,
                )
                self.assertTrue(over["hit"])
                self.assertEqual(_faces(engine), [11, 5, 13, 2, 3, 18, 4, 12])
                self.assertEqual(_current(engine, "ada", "mark"), 2)
                self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], BO_WIS)
                self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], ADA_STR)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 2)
        self.assertEqual(_current(restored, "ada", "modifier"), ADA_WIS)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "mark"), 0)
        self.assertEqual(_current(restored, "bo", "modifier"), BO_WIS)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
        self.assertEqual(restored._resolve("ada").data["modifiers"]["STR"], ADA_STR)
        self.assertEqual(restored._resolve("bo").data["modifiers"]["WIS"], BO_WIS)
        self.assertEqual(systems.resolve_runtime("fifth"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("fourth"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("d20"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("advantage-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller(faces=[11, 5, 13, 2, 3, 18, 4, 12])
        self.assertFalse(_offer(engine, "ada", "advantage")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
        tied = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "advantage"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        missed = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "advantage"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        low = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "disadvantage"},
            engine,
        )
        self.assertFalse(low["hit"])
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
        over = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "advantage"},
            engine,
        )
        self.assertTrue(over["hit"])
        self.assertEqual(_current(engine, "ada", "mark"), 2)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], ADA_STR)
        self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], BO_WIS)
        self.assertEqual(systems.resolve_runtime("fifth"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("fourth"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("d20"), {"kind": "builtin"})
