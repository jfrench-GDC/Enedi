"""Explode a Vampire overlay d10 pool at the authored again threshold.

Faces at or over again draw another die. Ones do not cancel. Hunger dice stay
out of scope. Vampire: The Masquerade stays an authored storyteller overlay.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import (
    NATIVE_STILL, vampire_again_document, vampire_explode_document,
)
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

EXPLODE = [10, 9, 7]
ONES_KEEP = [1, 10, 8]
AGAIN = 10
DIFFICULTY = 8
SEATED_DIFFICULTY = 8


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "attributes": {"Dexterity": 3, "Stamina": 2, "Wits": 2},
            "skills": {"Athletics": 2, "Brawl": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "attributes": {"Dexterity": 2, "Stamina": 1, "Wits": 1},
            "skills": {"Athletics": 3, "Brawl": 0},
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class PythonVampireExplode(unittest.TestCase):
    def test_vampire_stays_an_authored_overlay(self):
        runtime = systems.resolve_runtime("vampire-masquerade")
        self.assertEqual(runtime["kind"], "authored")
        self.assertIn(
            "vampire overlay cancellation and exploding tens stay on the catalog",
            NATIVE_STILL,
        )
        exploded = engines.storyteller.roll(
            [10, 8, 9], difficulty=DIFFICULTY, again=AGAIN,
        )
        self.assertEqual(exploded.detail["exploded"], [10])

    def test_the_procedure_rolls_again_faces(self):
        doc = vampire_explode_document(difficulty=DIFFICULTY, again=AGAIN, dice=3)
        self.assertEqual(doc["revision"], "m2-vampire-explode")
        self.assertEqual(procedures.diagnose(doc), [])
        roll = next(row for row in doc["procedures"] if row["id"] == "explode")["steps"][0]
        self.assertNotIn("again", roll)
        self.assertNotIn("cancel_ones", roll)
        host = compile_profile({
            "id": "vampire-explode", "name": "Vampire explode", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))
        boom = run(
            doc, "explode", {},
            force={"die": EXPLODE, "extra": [8]}, actor="ada",
        )
        self.assertEqual(boom["captures"]["die"]["faces"], [10, 9, 7])
        self.assertEqual(boom["captures"]["extra"]["faces"], [8])
        self.assertEqual(boom["outputs"]["successes"], 2)
        self.assertEqual(boom["outputs"]["grown"], 3)
        self.assertEqual(_kept(boom, "exploded"), 1)
        kept = run(
            doc, "explode", {},
            force={"die": ONES_KEEP, "extra": [4]}, actor="ada",
        )
        self.assertEqual(kept["outputs"]["successes"], 2)
        self.assertEqual(kept["captures"]["extra"]["faces"], [4])

    def test_again_on_the_first_roll_appends_the_explode_face(self):
        doc = vampire_again_document(difficulty=DIFFICULTY, again=AGAIN, dice=3)
        roll = next(row for row in doc["procedures"] if row["id"] == "explode")["steps"][0]
        self.assertEqual(roll["again"], AGAIN)
        boom = run(
            doc, "explode", {},
            force={"die": EXPLODE, "die.explode": [8]}, actor="ada",
        )
        self.assertEqual(boom["captures"]["die"]["faces"], [10, 9, 7, 8])
        self.assertEqual(boom["outputs"]["successes"], 3)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustVampireExplode(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        catalog = Path(__file__).resolve().parents[1] / "rulesets" / "vampire-masquerade.json"
        root.joinpath("vampire-masquerade.json").write_text(
            catalog.read_text(encoding="utf-8"), encoding="utf-8",
        )
        overlay = patch.object(systems, "OVERLAY_DIR", root)
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, dice=3):
        doc = vampire_explode_document(
            difficulty=SEATED_DIFFICULTY, again=AGAIN, dice=dice,
        )
        systems.save_profile({
            "id": "vampire-explode", "name": "Vampire explode", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Yard", "ruleset": "vampire-explode",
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

    def test_a_new_campaign_rolls_the_extra_die_on_one_seat(self):
        engine = self._open("vampire-explode-rust", dice=9)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = next(
                    row for row in panel(engine, engine.campaign.entities["ada"])["actions"]
                    if row["id"] == "explode"
                )
                self.assertFalse(offer["blocked"])
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "explode",
                         "target": "ada", "command_id": "explode-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                made = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "explode",
                     "command_id": "explode-again"},
                    engine,
                )
                self.assertTrue(made["hit"])
                self.assertEqual(_faces(engine), [6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
                self.assertEqual(_current(engine, "ada", "exploded"), 1)
                self.assertEqual(_current(engine, "ada", "mark"), 3)
                self.assertEqual(_current(engine, "bo", "exploded"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(_current(restored, "ada", "exploded"), 1)
        self.assertEqual(_current(restored, "ada", "mark"), 3)
        self.assertEqual(systems.resolve_runtime("vampire-masquerade")["kind"], "authored")

    def test_a_grown_pool_marks_the_successes_including_the_extra_die(self):
        doc = vampire_again_document(
            difficulty=SEATED_DIFFICULTY, again=AGAIN, dice=9,
        )
        systems.save_profile({
            "id": "vampire-again", "name": "Vampire again", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": "vampire-again-rust", "title": "Yard", "ruleset": "vampire-again",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(),
        }
        built = Scenario.from_dict(scene).build_campaign("vampire-again-rust", seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            "vampire-again-rust", scene, source="play",
        )
        self.store.create_campaign(built)
        engine = Engine(built, store=self.store, roller=FakeRoller())
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                engine.roller = Roller(seed=7)
                made = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "explode",
                     "command_id": "explode-grown"},
                    engine,
                )
                self.assertTrue(made["hit"])
                self.assertEqual(_current(engine, "ada", "mark"), 2)
        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(_current(restored, "ada", "mark"), 2)

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("vampire-explode-python", dice=9)
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
        made = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "explode"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "exploded"), 1)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
