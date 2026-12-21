"""Treat the natural as 10, then add this seat's own sheet modifier.

The catalog decision is recorded here before a procedures campaign plays it.
No die is rolled. A tie meets the difficulty. One point under leaves the sheet
and the other character alone. Attack, save, take 20, damage, initiative, and
opportunity stay on the catalog. d20 stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import CHECK_ABILITY, NATIVE_STILL, take10_document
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

TARGET = 15
ADA_WIS = 4
BO_WIS = 5
ADA_STR = 9
BO_STR = 8


def _party(*, ada_wis=ADA_WIS, bo_wis=BO_WIS, ada_str=ADA_STR, bo_str=BO_STR):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "abilities": {"STR": ada_str, "WIS": ada_wis},
            "inventory": ["lantern"],
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "abilities": {"STR": bo_str, "WIS": bo_wis},
            "inventory": ["ring"],
        },
    ]


def _table(*, ada_wis=ADA_WIS, bo_wis=BO_WIS):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "d20", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(ada_wis=ada_wis, bo_wis=bo_wis),
    })
    return Engine(scene.build_campaign("d20-take10"))


def _sheet(engine, actor):
    entity = engine.campaign.entities[actor]
    data = entity.data
    return {
        "hp": entity.hp,
        "modifiers": copy.deepcopy(data.get("modifiers")),
        "proficiency": copy.deepcopy(data.get("proficiency")),
        "inventory": list(entity.inventory),
        "conditions": list(data.get("conditions") or []),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class PythonD20Take10(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_d20_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("d20"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("ember-lite"), {"kind": "builtin"})
        self.assertIn("catalog d20 resolves as a built-in engine", NATIVE_STILL)
        self.assertIn("Engine.system_check still takes 10 on the catalog", NATIVE_STILL)

    def test_a_tie_hits_and_one_point_under_changes_nothing_else(self):
        engine = _table(ada_wis=5, bo_wis=9)
        ada = engine._resolve("ada")
        bo = engine._resolve("bo")
        held = {
            "ada": _sheet(engine, "ada"),
            "bo": _sheet(engine, "bo"),
            "events": len(engine.campaign.event_log),
        }

        engine.roller = FakeRoller(faces=[])
        tied = engine.system_check("ada", CHECK_ABILITY, difficulty="take10", dc=15)
        direct = engines.d20sys.take10(5, 15)
        self.assertEqual(tied.natural, 10)
        self.assertEqual(tied.modifier, 5)
        self.assertEqual(tied.total, 15)
        self.assertTrue(tied.success)
        self.assertEqual(direct.natural, 10)
        self.assertEqual(direct.modifier, 5)
        self.assertTrue(direct.success)
        self.assertEqual(_sheet(engine, "ada"), held["ada"])
        self.assertEqual(_sheet(engine, "bo"), held["bo"])
        self.assertEqual(engine.roller.history, [])

        engine.roller = FakeRoller(faces=[])
        over = engine.system_check("ada", CHECK_ABILITY, difficulty="take10", dc=14)
        self.assertEqual(over.natural, 10)
        self.assertEqual(over.total, 15)
        self.assertTrue(over.success)
        self.assertEqual(over.modifier, 5)

        engine.roller = FakeRoller(faces=[])
        missed = engine.system_check("ada", CHECK_ABILITY, difficulty="take10", dc=16)
        self.assertEqual(missed.natural, 10)
        self.assertEqual(missed.modifier, 5)
        self.assertEqual(missed.total, 15)
        self.assertEqual(missed.margin, -1)
        self.assertFalse(missed.success)
        self.assertEqual(ada.hp, held["ada"]["hp"])
        self.assertEqual(_sheet(engine, "ada"), held["ada"])
        self.assertEqual(_sheet(engine, "bo"), held["bo"])
        self.assertEqual(bo.hp, 9)
        self.assertEqual(len(engine.campaign.event_log), held["events"])
        self.assertEqual(engine.roller.history, [])

    def test_the_acting_modifier_is_read_and_the_other_seat_is_not(self):
        engine = _table()
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        engine.roller = FakeRoller(faces=[])
        missed = engine.system_check("ada", CHECK_ABILITY, difficulty="take10", dc=TARGET)
        self.assertEqual(missed.natural, 10)
        self.assertEqual(missed.modifier, ADA_WIS)
        self.assertEqual(missed.total, 14)
        self.assertEqual(missed.margin, -1)
        self.assertFalse(missed.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(engine.roller.history, [])

        engine.roller = FakeRoller(faces=[])
        made = engine.system_check("bo", CHECK_ABILITY, difficulty="take10", dc=TARGET)
        self.assertEqual(made.natural, 10)
        self.assertEqual(made.modifier, BO_WIS)
        self.assertEqual(made.total, TARGET)
        self.assertTrue(made.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(engine._resolve("bo").data["modifiers"]["STR"], BO_STR)
        self.assertEqual(engine._resolve("ada").data["modifiers"]["WIS"], ADA_WIS)
        self.assertEqual(engine.roller.history, [])

    def test_attack_save_and_take20_stay_on_the_catalog(self):
        engine = _table()
        engine.roller = FakeRoller(faces=[12, 11, 20])
        attack = engine.system_check("ada", "STR", difficulty="attack", dc=14)
        self.assertEqual(attack.natural, 12)
        save = engine.system_check("ada", CHECK_ABILITY, difficulty="save", dc=14)
        self.assertEqual(save.natural, 11)
        take20 = engine.system_check("ada", CHECK_ABILITY, difficulty="take20", dc=20)
        self.assertEqual(take20.natural, 20)
        self.assertEqual(take20.total, 20 + ADA_WIS)
        self.assertTrue(take20.success)
        self.assertEqual(
            engines.d20sys.damage(6, 2).total,
            8,
        )
        self.assertEqual(engines.d20sys.initiative(12, 3).total, 15)
        self.assertFalse(engines.d20sys.opportunity().success)

    def test_the_procedure_uses_lit_ten_and_not_a_die(self):
        doc = take10_document()
        self.assertEqual(procedures.diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "take10")
        self.assertEqual(steps[0], {
            "op": "set", "name": "natural", "type": "number", "value": {"lit": 10},
        })
        self.assertNotIn("roll", [step["op"] for step in steps])
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["value"]["of"][0], {"ref": "natural"})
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
        profile = {
            "id": "d20-take10", "name": "Take 10", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "take10"
        )
        self.assertEqual(stored["steps"][0]["value"], {"lit": 10})
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.modifier"})

    def test_one_under_leaves_the_mark_and_a_tie_marks_the_pass(self):
        over = run(
            take10_document(target=15), "take10", {},
            actor="ada",
        )
        # Document initial modifier is 0, so 10 vs 15 misses.
        self.assertEqual(over["outputs"]["total"], 10)
        self.assertEqual(over["outputs"]["success"], False)
        self.assertEqual(over["outputs"]["mark"], 0)
        self.assertEqual(_kept(over, "modifier"), 0)
        self.assertEqual(_kept(over, "hp"), 10)
        self.assertEqual(_kept(over, "mark"), 0)

        from dmcore.procedures import Runner
        runner = Runner(take10_document(target=15))
        runner.values[("ada", "modifier")] = ADA_WIS
        missed = runner.start("take10", {}, actor="ada")
        self.assertEqual(missed["outputs"]["total"], 14)
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["mark"], 0)
        self.assertEqual(_kept(missed, "hp"), 10)
        self.assertEqual(_kept(missed, "modifier"), ADA_WIS)

        runner = Runner(take10_document(target=15))
        runner.values[("bo", "modifier")] = BO_WIS
        tied = runner.start("take10", {}, actor="bo")
        self.assertEqual(tied["outputs"]["total"], 15)
        self.assertTrue(tied["outputs"]["success"])
        self.assertEqual(tied["outputs"]["mark"], 1)
        self.assertEqual(_kept(tied, "hp", "bo"), 10)
        self.assertEqual(_kept(tied, "modifier", "bo"), BO_WIS)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "take10")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustD20Take10(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = take10_document(target=TARGET)
        systems.save_profile({
            "id": "d20-take10", "name": "Take 10", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Hall", "ruleset": "d20-take10",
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

    def test_a_new_campaign_uses_one_seats_modifier_and_leaves_the_other(self):
        engine = self._open("take10-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 9)

                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "take10",
                         "target": "ada", "command_id": "take10-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "take10",
                     "command_id": "take10-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertIsNone(missed["roll"])
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], BO_WIS)
                self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], ADA_STR)

                tied = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "take10",
                     "command_id": "take10-tie"},
                    engine,
                )
                self.assertTrue(tied["hit"])
                self.assertIsNone(tied["roll"])
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["STR"], BO_STR)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "modifier"), ADA_WIS)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "modifier"), BO_WIS)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(systems.resolve_runtime("d20"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("take10-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller(faces=[])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "modifier"), ADA_WIS)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "take10"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertIsNone(missed["roll"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        tied = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "take10"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertIsNone(tied["roll"])
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), BO_WIS)
        self.assertEqual(systems.resolve_runtime("d20"), {"kind": "builtin"})
