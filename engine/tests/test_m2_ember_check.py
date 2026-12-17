"""Add the acting seat's sheet modifier to a d20 check.

The catalog decision is recorded here before a procedures campaign plays it.
The die is summed, then that character's own modifier is added, and a tie
meets the difficulty. One point under leaves the sheet and the other character
alone. Ember stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import NATIVE_STILL, ability_check_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import Entity, StateStore

from tests._util import FakeRoller, make_campaign


class PythonEmberCheck(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_ember_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("ember-lite"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})
        self.assertIn("catalog ember resolves as a built-in engine", NATIVE_STILL)
        self.assertIn("Engine.ability_check still reads the sheet modifier", NATIVE_STILL)

    def test_a_tie_hits_and_one_point_under_changes_nothing_else(self):
        _, engine, _ = make_campaign()
        pc = engine._resolve("pc")
        pc.data["modifiers"] = {"STR": 4, "WIS": 3}
        pc.data["proficiency"] = {}
        bo = Entity(
            id="bo", kind="pc", name="Bo",
            data={"hp": 9, "max_hp": 9, "modifiers": {"STR": 1, "WIS": 9},
                  "proficiency": {"WIS": 8}, "inventory": ["ring"]},
        )
        engine.campaign.entities["bo"] = bo
        held = {
            "hp": pc.hp,
            "modifiers": copy.deepcopy(pc.data["modifiers"]),
            "proficiency": copy.deepcopy(pc.data["proficiency"]),
            "inventory": list(pc.inventory),
            "bo": copy.deepcopy(bo.data),
            "events": len(engine.campaign.event_log),
        }

        engine.roller = FakeRoller(faces=[12, 12])
        tied = engine.system_check("pc", "WIS", dc=15)
        direct = engine.ability_check("pc", "WIS", 15)
        self.assertEqual(tied.natural, 12)
        self.assertEqual(tied.modifier, 3)
        self.assertEqual(tied.total, 15)
        self.assertTrue(tied.success)
        self.assertEqual(direct.natural, 12)
        self.assertEqual(direct.modifier, 3)
        self.assertTrue(direct.success)
        self.assertEqual(pc.hp, held["hp"])
        self.assertEqual(pc.data["modifiers"], held["modifiers"])
        self.assertEqual(bo.data, held["bo"])

        engine.roller = FakeRoller(faces=[13])
        over = engine.system_check("pc", "WIS", dc=15)
        self.assertEqual(over.total, 16)
        self.assertTrue(over.success)
        self.assertEqual(over.modifier, 3)

        engine.roller = FakeRoller(faces=[11])
        missed = engine.system_check("pc", "WIS", dc=15)
        self.assertEqual(missed.natural, 11)
        self.assertEqual(missed.modifier, 3)
        self.assertEqual(missed.total, 14)
        self.assertEqual(missed.margin, -1)
        self.assertFalse(missed.success)
        self.assertEqual(pc.hp, held["hp"])
        self.assertEqual(pc.data["modifiers"], held["modifiers"])
        self.assertEqual(pc.data["proficiency"], held["proficiency"])
        self.assertEqual(list(pc.inventory), held["inventory"])
        self.assertEqual(list(pc.data.get("conditions") or []), [])
        self.assertEqual(bo.data, held["bo"])
        self.assertEqual(engine._resolve("bo").hp, 9)
        self.assertEqual(len(engine.campaign.event_log), held["events"])
        self.assertTrue(any(record.purpose and "WIS" in record.purpose
                            for record in engine.campaign.roll_log))

    def test_a_zero_modifier_uses_proficiency_and_not_the_other_score(self):
        _, engine, _ = make_campaign()
        pc = engine._resolve("pc")
        pc.data["modifiers"] = {"STR": 5, "WIS": 0}
        pc.data["proficiency"] = {"WIS": 2}
        before = copy.deepcopy(pc.data)
        engine.roller = FakeRoller(faces=[10])
        tied = engine.system_check("pc", "WIS", dc=12)
        self.assertEqual(tied.modifier, 2)
        self.assertEqual(tied.total, 12)
        self.assertTrue(tied.success)
        self.assertEqual(pc.data["modifiers"], before["modifiers"])
        self.assertEqual(pc.data["proficiency"], before["proficiency"])
        self.assertEqual(pc.hp, before["hp"])

        engine.roller = FakeRoller(faces=[9])
        missed = engine.ability_check("pc", "WIS", 12)
        self.assertEqual(missed.modifier, 2)
        self.assertEqual(missed.total, 11)
        self.assertEqual(missed.margin, -1)
        self.assertFalse(missed.success)
        self.assertEqual(pc.hp, before["hp"])
        self.assertEqual(pc.data["modifiers"]["STR"], 5)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "check")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustEmberCheck(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = ability_check_document()
        systems.save_profile({
            "id": "ember-check", "name": "Ability check", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Hollow", "ruleset": "ember-check",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10, "abilities": {"STR": 4, "WIS": 0}},
                {"id": "bo", "name": "Bo", "hp": 10, "abilities": {"STR": 1, "WIS": 7}},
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

    def test_the_compiler_adds_the_modifier_after_the_die(self):
        doc = ability_check_document()
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "ember-check", "name": "Ability check", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "check"
        )
        self.assertEqual(steps[0]["op"], "sum")
        self.assertEqual(steps[1]["right"], {"read": "actor.resource.modifier"})
        self.assertEqual(steps[2]["right"], {"read": "settings.value.target"})
        self.assertEqual(steps[3]["op"], "pass")
        self.assertEqual(steps[4]["pass"], [{
            "op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1},
        }])
        self.assertEqual(steps[4]["fail"], [])
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "check"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.modifier"})

    def test_a_new_campaign_uses_one_seats_modifier_and_leaves_the_other(self):
        engine = self._open("ember-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "modifier"), 0)
                self.assertEqual(_current(engine, "bo", "modifier"), 7)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 10)

                # Seed 7's first two d20s are 11 then 5. Replay starts that stream over.
                engine.roller = Roller(seed=7)
                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "check",
                     "command_id": "check-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(missed["roll"], 11)
                self.assertEqual(_current(engine, "ada", "modifier"), 0)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "modifier"), 7)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], 7)
                self.assertEqual(engine._resolve("ada").data["modifiers"]["STR"], 4)

                rolled = list(engine.roller.history)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "check",
                         "target": "ada", "command_id": "check-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, rolled)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "modifier"), 7)

                tied = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "check",
                     "command_id": "check-tie"},
                    engine,
                )
                self.assertTrue(tied["hit"])
                self.assertEqual(tied["roll"], 5)
                self.assertEqual(_current(engine, "bo", "modifier"), 7)
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "modifier"), 0)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").data["modifiers"]["STR"], 1)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "modifier"), 0)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "modifier"), 7)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(systems.resolve_runtime("ember-lite"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("ember-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller(faces=[11, 5])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "modifier"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), 7)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "check"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 11)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), 7)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        tied = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "check"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertEqual(tied["roll"], 5)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "modifier"), 7)
        self.assertEqual(systems.resolve_runtime("ember-lite"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})
