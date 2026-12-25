"""Spend FitD stress for push yourself or assist. No die.

The catalog decision is recorded here before a procedures campaign plays it.
Push costs 2 stress. Assist costs 1. A spend that would pass the track max is
refused and leaves stress unchanged. Trauma fill and the extra die stay on
the catalog. FitD stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, fitd_stress_document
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

ADA_STRESS = 1
BO_STRESS = 2
ADA_PROWL = 2
BO_PROWL = 3


def _party(*, ada_stress=ADA_STRESS, bo_stress=BO_STRESS):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 9, "max_hp": 9,
            "stress": ada_stress, "max_stress": 9, "trauma": 0,
            "actions": {"Prowl": ADA_PROWL, "Hunt": 1, "Skirmish": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 8, "max_hp": 8,
            "stress": bo_stress, "max_stress": 9, "trauma": 0,
            "actions": {"Prowl": BO_PROWL, "Hunt": 0, "Skirmish": 2},
        },
    ]


def _engine():
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "fitd", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Cut"}],
        "party": _party(),
    })
    return Engine(scene.build_campaign("c"))


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "stress": data.get("stress"),
        "trauma": data.get("trauma"),
        "actions": copy.deepcopy(data.get("actions")),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class PythonFitdStress(unittest.TestCase):
    def test_fitd_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("fitd"), {"kind": "builtin"})
        self.assertIn("catalog fitd resolves as a built-in engine", NATIVE_STILL)
        self.assertIn("FitD push and assist stress costs stay on the catalog", NATIVE_STILL)
        self.assertEqual(engines.fitd.stress_cost("push"), 2)
        self.assertEqual(engines.fitd.stress_cost("assist"), 1)

    def test_catalog_push_and_assist_raise_stress(self):
        engine = _engine()
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        pushed = engines.fitd.apply_stress(ADA_STRESS, engines.fitd.stress_cost("push"))
        self.assertEqual(pushed["stress"], ADA_STRESS + 2)
        assisted = engines.fitd.apply_stress(BO_STRESS, engines.fitd.stress_cost("assist"))
        self.assertEqual(assisted["stress"], BO_STRESS + 1)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

    def test_the_procedure_raises_stress_and_refuses_a_full_track(self):
        doc = fitd_stress_document()
        self.assertEqual(procedures.diagnose(doc), [])
        push = next(row for row in doc["procedures"] if row["id"] == "push")
        self.assertEqual(push["steps"][0], {
            "op": "adjust", "resource": "stress", "amount": {"ref": "value.push"},
        })
        self.assertNotIn("roll", [step["op"] for step in push["steps"]])
        host = compile_profile({
            "id": "fitd-stress", "name": "FitD stress", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))

        made = run(fitd_stress_document(stress=1), "push", {}, actor="ada")
        self.assertEqual(made["status"], "completed")
        self.assertEqual(made["outputs"]["stress"], 3)
        self.assertEqual(_kept(made, "stress"), 3)
        self.assertEqual(_kept(made, "mark"), 1)

        assist = run(fitd_stress_document(stress=1), "assist", {}, actor="ada")
        self.assertEqual(assist["outputs"]["stress"], 2)

        refused = run(fitd_stress_document(stress=8), "push", {}, actor="ada")
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(refused.get("reason"), "unavailable")
        self.assertEqual(_kept(refused, "stress"), 8)
        self.assertEqual(_kept(refused, "mark"), 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor, action="push"):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustFitdStress(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, ada_stress=ADA_STRESS, bo_stress=BO_STRESS):
        doc = fitd_stress_document()
        systems.save_profile({
            "id": "fitd-stress", "name": "FitD stress", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Alley", "ruleset": "fitd-stress",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(ada_stress=ada_stress, bo_stress=bo_stress),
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

    def test_a_new_campaign_raises_one_seats_stress_and_leaves_the_other(self):
        engine = self._open("fitd-stress-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertFalse(_offer(engine, "ada")["blocked"])
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
                self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "push",
                         "target": "ada", "command_id": "push-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                pushed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "push",
                     "command_id": "push-cost"},
                    engine,
                )
                self.assertTrue(pushed["hit"])
                self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS + 2)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)

                assisted = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "assist",
                     "command_id": "assist-cost"},
                    engine,
                )
                self.assertTrue(assisted["hit"])
                self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS + 1)
                self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS + 2)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(_current(restored, "ada", "stress"), ADA_STRESS + 2)
        self.assertEqual(_current(restored, "bo", "stress"), BO_STRESS + 1)
        self.assertEqual(systems.resolve_runtime("fitd"), {"kind": "builtin"})

    def test_a_full_track_refuses_and_leaves_stress(self):
        engine = self._open("fitd-stress-full", ada_stress=8)
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "push",
                     "command_id": "push-full"},
                    engine,
                )
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(_current(engine, "ada", "stress"), 8)
            self.assertEqual(_current(engine, "ada", "mark"), 0)

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("fitd-stress-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        pushed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "push"},
            engine,
        )
        self.assertTrue(pushed["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS + 2)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
