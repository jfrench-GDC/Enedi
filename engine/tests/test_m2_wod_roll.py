"""Cancel ones on a World of Darkness overlay d10 pool.

The catalog overlay decision is recorded here before a procedures campaign
plays it. Each face at or over the difficulty is a success. Ones cancel one
success each. World of Darkness stays an authored storyteller overlay.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, wod_roll_document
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

MISS = [2, 3, 4, 5, 2]
CANCEL_HIT = [1, 6, 7, 2, 3]
DIFFICULTY = 6
SEATED_DIFFICULTY = 7
ADA_DEX = 3
BO_DEX = 2
ADA_ATHLETICS = 2
BO_ATHLETICS = 3


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "attributes": {"Dexterity": ADA_DEX, "Stamina": 2, "Wits": 2},
            "skills": {"Athletics": ADA_ATHLETICS, "Brawl": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "attributes": {"Dexterity": BO_DEX, "Stamina": 1, "Wits": 1},
            "skills": {"Athletics": BO_ATHLETICS, "Brawl": 0},
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class PythonWodRoll(unittest.TestCase):
    def test_world_of_darkness_stays_an_authored_overlay(self):
        runtime = systems.resolve_runtime("world-of-darkness")
        self.assertEqual(runtime["kind"], "authored")
        self.assertEqual(runtime["family"], "storyteller")
        self.assertIn(
            "world-of-darkness overlay cancellation and exploding tens stay on the catalog",
            NATIVE_STILL,
        )
        cancelled = engines.storyteller.roll(CANCEL_HIT, difficulty=DIFFICULTY)
        self.assertEqual(cancelled.total, 1)

    def test_the_procedure_cancels_ones(self):
        doc = wod_roll_document(difficulty=DIFFICULTY, dice=5)
        self.assertEqual(doc["revision"], "m2-wod-roll")
        self.assertEqual(procedures.diagnose(doc), [])
        host = compile_profile({
            "id": "wod-roll", "name": "World of Darkness roll", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))
        missed = run(doc, "roll", {}, force={"die": MISS}, actor="ada")
        self.assertFalse(missed["outputs"]["success"])
        cancelled = run(doc, "roll", {}, force={"die": CANCEL_HIT}, actor="ada")
        self.assertTrue(cancelled["outputs"]["success"])
        self.assertEqual(cancelled["outputs"]["successes"], 1)
        self.assertEqual(_kept(cancelled, "mark"), 1)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustWodRoll(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        catalog = Path(__file__).resolve().parents[1] / "rulesets" / "world-of-darkness.json"
        root.joinpath("world-of-darkness.json").write_text(
            catalog.read_text(encoding="utf-8"), encoding="utf-8",
        )
        overlay = patch.object(systems, "OVERLAY_DIR", root)
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, difficulty=SEATED_DIFFICULTY):
        doc = wod_roll_document(difficulty=difficulty, dice=5)
        systems.save_profile({
            "id": "wod-roll", "name": "World of Darkness roll", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Yard", "ruleset": "wod-roll",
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

    def test_a_new_campaign_cancels_ones_on_one_seat(self):
        engine = self._open("wod-roll-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                from dmcore.procedure_play import panel
                offer = next(
                    row for row in panel(engine, engine.campaign.entities["ada"])["actions"]
                    if row["id"] == "roll"
                )
                self.assertFalse(offer["blocked"])
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "roll",
                         "target": "ada", "command_id": "roll-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "roll",
                     "command_id": "roll-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(_faces(engine), [6, 3, 7, 1, 2])
                self.assertEqual(_current(engine, "ada", "mark"), 0)

                made = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "roll",
                     "command_id": "roll-hit"},
                    engine,
                )
                self.assertTrue(made["hit"])
                self.assertEqual(_faces(engine), [6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "mark"), 0)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        runtime = systems.resolve_runtime("world-of-darkness")
        self.assertEqual(runtime["kind"], "authored")

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("wod-roll-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "roll"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        made = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "roll"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(_current(engine, "bo", "mark"), 1)
