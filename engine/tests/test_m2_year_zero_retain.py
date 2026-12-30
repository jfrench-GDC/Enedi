"""Keep Year Zero hits, then push by re-rolling only the rest.

The catalog generated push re-rolls the whole pool. This seat stores hits from
the skill test and re-rolls ``dice - kept``. A push before the test is refused.
Year Zero stays an authored pool family.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, year_zero_retain_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import Runner
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

SUCCESS_ON = 6
NEED = 1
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


class PythonYearZeroRetain(unittest.TestCase):
    def test_year_zero_stays_an_authored_pool_family(self):
        runtime = systems.resolve_runtime("year-zero")
        self.assertEqual(runtime["kind"], "authored")
        self.assertEqual(runtime["family"], "pool")
        self.assertIn("Year Zero retained push results stay on the catalog", NATIVE_STILL)
        missed = engines.pool.roll([1, 2, 3, 4], sides=6, success_on=SUCCESS_ON, need=NEED)
        self.assertFalse(missed.success)

    def test_the_procedure_keeps_hits_and_rerolls_the_rest(self):
        doc = year_zero_retain_document(dice=4, success_on=SUCCESS_ON, need=2)
        self.assertEqual(procedures.diagnose(doc), [])
        host = compile_profile({
            "id": "year-zero-retain", "name": "Year Zero retain", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))

        runner = Runner(doc, seed=1, force={"die": [3, 2, 4, 6]})
        refused = runner.start("push", {}, actor="ada")
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(_kept(refused, "kept"), 0)
        self.assertEqual(_kept(refused, "attribute_damage"), 0)

        tested = runner.start("test", {}, actor="ada")
        self.assertEqual(tested["outputs"]["hits"], 1)
        self.assertFalse(tested["outputs"]["success"])
        self.assertEqual(_kept(tested, "kept"), 1)
        self.assertEqual(_kept(tested, "rolled"), 1)

        runner.force = {"die": [6, 1, 5]}
        pushed = runner.start("push", {}, actor="ada")
        self.assertEqual(pushed["status"], "completed")
        self.assertEqual(pushed["captures"]["die"]["faces"], [6, 1, 5])
        self.assertEqual(pushed["outputs"]["fresh"], 1)
        self.assertEqual(pushed["outputs"]["kept"], 2)
        self.assertTrue(pushed["outputs"]["success"])
        self.assertEqual(_kept(pushed, "attribute_damage"), 1)

        again = runner.start("push", {}, actor="ada")
        self.assertEqual(again["status"], "refused")
        self.assertEqual(runner.values[("ada", "kept")], 2)
        self.assertEqual(runner.values[("ada", "attribute_damage")], 1)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor, action):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustYearZeroRetain(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        catalog = Path(__file__).resolve().parents[1] / "rulesets" / "year-zero.json"
        if catalog.is_file():
            root.joinpath("year-zero.json").write_text(
                catalog.read_text(encoding="utf-8"), encoding="utf-8",
            )
        overlay = patch.object(systems, "OVERLAY_DIR", root)
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, dice=3, need=NEED):
        doc = year_zero_retain_document(
            dice=dice, success_on=SUCCESS_ON, need=need,
        )
        systems.save_profile({
            "id": "year-zero-retain", "name": "Year Zero retain", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Ridge", "ruleset": "year-zero-retain",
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

    def test_a_new_campaign_keeps_hits_and_rerolls_only_the_rest(self):
        engine = self._open("year-zero-retain-rust", dice=3, need=1)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertFalse(_offer(engine, "ada", "test")["blocked"])
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(_offer(engine, "ada", "push")["blocked"], "Requirement not met")
                engine.roller = Roller(seed=7)

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError):
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "push",
                         "command_id": "push-early"},
                        engine,
                    )
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_current(engine, "ada", "attribute_damage"), 0)

                # Seed 7: 3,2,4 misses. Push re-rolls three dice: 6,1,1.
                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "test",
                     "command_id": "test-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(_faces(engine), [3, 2, 4])
                self.assertEqual(_current(engine, "ada", "kept"), 0)
                self.assertEqual(_current(engine, "ada", "rolled"), 1)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertFalse(_offer(engine, "ada", "push")["blocked"])

                pushed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "push",
                     "command_id": "push-keep"},
                    engine,
                )
                self.assertTrue(pushed["hit"])
                self.assertEqual(_faces(engine), [3, 2, 4, 6, 1, 1])
                self.assertEqual(_current(engine, "ada", "kept"), 1)
                self.assertEqual(_current(engine, "ada", "attribute_damage"), 1)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "kept"), 0)
                self.assertEqual(_current(engine, "bo", "attribute_damage"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(engine._resolve("ada").data["skills"]["Fight"], ADA_FIGHT)
                self.assertEqual(engine._resolve("bo").data["skills"]["Fight"], BO_FIGHT)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(_current(restored, "ada", "kept"), 1)
        self.assertEqual(_current(restored, "ada", "attribute_damage"), 1)
        self.assertEqual(_current(restored, "bo", "kept"), 0)
        runtime = systems.resolve_runtime("year-zero")
        self.assertEqual(runtime["kind"], "procedures")

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("year-zero-retain-python", dice=3, need=1)
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([3, 2, 4, 6, 1, 1])
        self.assertFalse(_offer(engine, "ada", "test")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "test"},
            engine,
        )
        self.assertFalse(missed["hit"])
        pushed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "push"},
            engine,
        )
        self.assertTrue(pushed["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "kept"), 1)
        self.assertEqual(_current(engine, "ada", "attribute_damage"), 1)
        self.assertEqual(_current(engine, "bo", "kept"), 0)
