"""Roll the dice into one seat's pool.

The catalog decision is recorded here before a procedures campaign plays it.
The shown faces replace the pool. A blank face adds nothing, and the dice
themselves stay. Opening an enemy blow stays on the catalog engine.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import open_pool_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import TableRunner, panel
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller
from tests.test_dicebound import dock, townsman_here


class PythonOpenPool(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_dicebound_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})

    def test_a_round_builds_the_pool_and_a_blank_adds_nothing(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        before = copy.deepcopy(pc.data["dice"])
        count = len(before)
        engine.roller = FakeRoller(faces=[1] * count)
        pool = engine.roll_round("pc")
        self.assertEqual(pool, {"Brawn": 2, "Finesse": 1, "Insight": 1})
        self.assertEqual(pc.data["pool"], pool)
        self.assertEqual(pc.data["dice"], before)
        engine.roller = FakeRoller(faces=[1, 4, 3, 3])
        self.assertEqual(engine.roll_round("pc"), {"Brawn": 1})
        self.assertEqual(pc.data["dice"], before)
        self.assertIsNone(engine._scene(pc).get("examined"))

    def test_a_fight_still_opens_the_enemy_blow_on_the_catalog(self):
        _, engine, _ = dock()
        loc = engine.campaign.entities.get(engine.campaign.current_location)
        if loc is not None:
            loc.data["environment"] = "lit"
        townsman_here(engine)
        engine._ensure_fight(engine._resolve("pc"))
        count = len(engine._resolve("pc").data["dice"])
        engine.roller = FakeRoller(faces=[1] * count + [10])
        engine.roll_round("pc")
        pending = engine._resolve("pc").data.get("pending_attack")
        self.assertIsNotNone(pending)
        self.assertEqual(pending["d20"], 10)
        self.assertEqual(pending["attacker_name"], "Red Townsman")
        self.assertEqual(engine._resolve("pc").hp, 15)


def _pool(engine, actor):
    runner = TableRunner(engine)
    runner.ensure_actor(actor)
    return runner.pool.get(actor)


def _faces(engine, actor):
    runner = TableRunner(engine)
    runner.ensure_actor(actor)
    die = next(row for row in runner.dice[actor] if row["id"] == "iron")
    return die["faces"]


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "open_pool")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustOpenPool(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc=None):
        doc = open_pool_document() if doc is None else doc
        systems.save_profile({
            "id": "open-pool", "name": "Open the pool", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Slipway", "ruleset": "open-pool",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10},
                {"id": "bo", "name": "Bo", "hp": 10},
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
        return Engine(built, store=self.store, roller=Roller(seed=7))

    def test_the_compiler_opens_the_pool_and_the_pin_keeps_a_branch(self):
        doc = open_pool_document()
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "open-pool", "name": "Open the pool", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "open_pool"
        )
        self.assertEqual(steps[0]["effect"], {"op": "pool"})
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        branched = open_pool_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{"op": "pool"}],
        }]
        profile["procedures"] = branched
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "pool")
        engine = self._open("pool-branched", branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                opened = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "open_pool",
                     "command_id": "pool-branched"},
                    engine,
                )
                self.assertEqual(opened["outcome"]["id"], "resolved")
                faces = [{"Brawn": 1}, {}, {"Finesse": 1}, {"Insight": 1}]
                first = faces[int(engine.roller.history[-1].dice[0]) - 1]
                self.assertEqual(_pool(engine, "ada"), first)
                self.assertIsNone(_pool(engine, "bo"))

    def test_the_pin_keeps_a_branch_that_takes_its_first_arm(self):
        doc = open_pool_document()
        profile = {
            "id": "open-pool", "name": "Open the pool", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        branched = open_pool_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{"op": "pool"}],
        }]
        profile["procedures"] = branched
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "pool")
        engine = self._open("pool-branched", branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                opened = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "open_pool",
                     "command_id": "pool-branched"},
                    engine,
                )
                self.assertEqual(opened["outcome"]["id"], "resolved")
                faces = [{"Brawn": 1}, {}, {"Finesse": 1}, {"Insight": 1}]
                first = faces[int(engine.roller.history[-1].dice[0]) - 1]
                self.assertEqual(_pool(engine, "ada"), first)
                self.assertIsNone(_pool(engine, "bo"))

    def test_a_new_campaign_replaces_one_pool_and_leaves_the_other_seat(self):
        engine = self._open("pool-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertFalse(offer["blocked"])
                self.assertIsNone(_pool(engine, "ada"))
                self.assertIsNone(_pool(engine, "bo"))
                held = copy.deepcopy(_faces(engine, "ada"))
                faces = [{"Brawn": 1}, {}, {"Finesse": 1}, {"Insight": 1}]

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "open_pool",
                         "target": "ada", "command_id": "pool-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                opened = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "open_pool",
                     "command_id": "pool-once"},
                    engine,
                )
                self.assertEqual(opened["outcome"]["id"], "resolved")
                first = faces[int(engine.roller.history[-1].dice[0]) - 1]
                self.assertEqual(_pool(engine, "ada"), first)
                self.assertNotEqual(first, faces[1])
                self.assertIsNone(_pool(engine, "bo"))
                self.assertEqual(_faces(engine, "ada"), held)
                self.assertEqual(_faces(engine, "bo"), held)

                blank = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "open_pool",
                     "command_id": "pool-blank"},
                    engine,
                )
                self.assertEqual(blank["outcome"]["id"], "resolved")
                second = faces[int(engine.roller.history[-1].dice[0]) - 1]
                self.assertNotEqual(second, first)
                self.assertEqual(_pool(engine, "ada"), second)
                self.assertIsNone(_pool(engine, "bo"))
                self.assertEqual(_faces(engine, "ada"), held)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(faces=[1]),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_pool(restored, "ada"), second)
        self.assertIsNone(_pool(restored, "bo"))
        self.assertEqual(_faces(restored, "ada"), held)
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("pool-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller(faces=[4])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        opened = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "open_pool"},
            engine,
        )
        self.assertEqual(opened["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_pool(engine, "ada"), {"Insight": 1})
        self.assertIsNone(_pool(engine, "bo"))
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})
