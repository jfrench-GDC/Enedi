"""Use an authored Amber power flag. No die, and no behaviour from the name.

The catalog leaves powers as fiction. This seat reads ``resource.power``.
A flag of one or more grants the declared fact. A flag of zero is refused.
Amber stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, POWER_FACT, amber_power_document
from dmcore.contract import compile_profile
from dmcore.dice import roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import run
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

POWER_TEXT = "The declared working opens a path that rank alone does not settle."


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "ranks": {"Warfare": 4, "Strength": 3, "Psyche": 6, "Endurance": 4},
            "powers": ["Pattern Imprint"], "stuff": 1,
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "ranks": {"Warfare": 2, "Strength": 5, "Psyche": 1, "Endurance": 3},
            "powers": [], "stuff": 0,
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class PythonAmberPower(unittest.TestCase):
    def test_amber_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("amber"), {"kind": "builtin"})
        self.assertIn("Amber power use stays on the catalog", NATIVE_STILL)
        self.assertTrue(engines.amber.compare(2, 4).success)

    def test_the_procedure_reads_the_flag_and_not_the_power_name(self):
        doc = amber_power_document()
        self.assertEqual(procedures.diagnose(doc), [])
        power = next(row for row in doc["procedures"] if row["id"] == "power")
        self.assertNotIn("roll", [step["op"] for step in power["steps"]])
        self.assertEqual(power["available"], {
            "calc": "gte", "of": [{"ref": "resource.power"}, {"lit": 1}],
        })
        self.assertNotIn("Pattern", str(doc))
        host = compile_profile({
            "id": "amber-power", "name": "Declared power", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))

        refused = run(amber_power_document(power=0), "power", {}, actor="ada")
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(_kept(refused, "mark"), 0)

        made = run(amber_power_document(power=1), "power", {}, actor="bo")
        self.assertEqual(made["status"], "completed")
        self.assertEqual(made["events"][0]["payload"]["fact"], POWER_FACT)
        self.assertEqual(_kept(made, "mark", "bo"), 1)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "power")


def _knows(engine, actor):
    return engine._knows_fact(engine.campaign.entities[actor], POWER_FACT)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustAmberPower(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, power=1):
        doc = amber_power_document(power=power)
        systems.save_profile({
            "id": "amber-power", "name": "Declared power", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Hall", "ruleset": "amber-power",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(),
            "facts": [{"id": POWER_FACT, "text": POWER_TEXT, "known_by": []}],
            "journal": [{
                "id": POWER_FACT, "title": "The Declared Working",
                "text": POWER_TEXT, "unlock": {"on": "learn", "fact": POWER_FACT},
            }],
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

    def test_a_new_campaign_grants_one_seat_and_leaves_the_other(self):
        engine = self._open("amber-power-rust", power=1)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertFalse(_offer(engine, "ada")["blocked"])
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "power",
                         "target": "ada", "command_id": "power-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                used = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "power",
                     "command_id": "power-ada-self"},
                    engine,
                )
                self.assertEqual(used["outcome"]["id"], "success")
                self.assertTrue(_knows(engine, "ada"))
                self.assertFalse(_knows(engine, "bo"))
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(engine._resolve("ada").data["powers"], ["Pattern Imprint"])
                self.assertEqual(engine._resolve("bo").data.get("powers") or [], [])

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertTrue(_knows(restored, "ada"))
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(systems.resolve_runtime("amber"), {"kind": "builtin"})

    def test_a_zero_flag_is_refused_on_the_seated_route(self):
        engine = self._open("amber-power-none", power=0)
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "power",
                     "command_id": "power-none"},
                    engine,
                )
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertFalse(_knows(engine, "ada"))

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("amber-power-python", power=1)
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        used = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "power"},
            engine,
        )
        self.assertEqual(used["outcome"]["id"], "success")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertTrue(_knows(engine, "ada"))
