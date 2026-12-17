"""Spend one pool point to strike the other seat.

The catalog decision is recorded here before a procedures campaign plays it.
A named point is spent, the wound is flat, and a natural 20 is not doubled.
React, the enemy blow, the dock clock, and hurt faces stay on the catalog engine.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import strike_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError, UnaffordableError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import TableRunner, panel
from dmcore.procedures import ProcedureError
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller, signature
from tests.test_dicebound import dock, townsman_here


class PythonStrike(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def _ready(self):
        _, engine, _ = dock()
        loc = engine.campaign.entities.get(engine.campaign.current_location)
        if loc is not None:
            loc.data["environment"] = "lit"
        engine._scene(engine._resolve("pc"), create=True)["threat"] = True
        townsman_here(engine)
        return engine

    def test_dicebound_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})

    def test_a_named_brawn_fist_costs_one_and_is_not_a_critical(self):
        engine = self._ready()
        pc = engine._resolve("pc")
        foe = engine._resolve("enemy-Red Townsman")
        pc.data["pool"] = {"Brawn": 2}
        pc.data["hurt_faces"] = [{"die": "glass", "index": 0}]
        dice = copy.deepcopy(pc.data["dice"])
        hurt = copy.deepcopy(pc.data["hurt_faces"])
        token = int(pc.data.get("round_token", 0) or 0)
        engine.roller = FakeRoller(faces=[15])
        result = engine.strike("pc", "red townsman", attribute="Brawn")
        self.assertTrue(result["hit"])
        self.assertFalse(result["critical"])
        self.assertEqual(result["damage"], int(engine._rules().get("fist_damage", 1)))
        self.assertEqual(result["attribute"], "Brawn")
        self.assertEqual(pc.data["pool"], {"Brawn": 1})
        self.assertEqual(pc.data["dice"], dice)
        self.assertEqual(pc.data["hurt_faces"], hurt)
        self.assertIsNone(pc.data.get("pending_attack"))
        self.assertEqual(int(pc.data.get("round_token", 0) or 0), token + 1)
        self.assertEqual(foe.hp, 6 - result["damage"])

    def test_a_natural_twenty_hits_and_is_not_doubled(self):
        engine = self._ready()
        engine._resolve("pc").data["pool"] = {"Brawn": 1}
        engine.roller = FakeRoller(faces=[20])
        result = engine.strike("pc", "red townsman", attribute="Brawn")
        self.assertTrue(result["hit"])
        self.assertFalse(result["critical"])
        self.assertEqual(result["d20"], 20)
        self.assertEqual(result["damage"], int(engine._rules().get("fist_damage", 1)))
        self.assertEqual(engine._resolve("pc").data["pool"], {})

    def test_an_omitted_attribute_takes_the_first_the_pool_can_pay(self):
        engine = self._ready()
        engine._resolve("pc").data["pool"] = {"Finesse": 1}
        engine.roller = FakeRoller(faces=[15])
        result = engine.strike("pc", "red townsman")
        self.assertEqual(result["attribute"], "Finesse")
        self.assertTrue(result["hit"])
        self.assertEqual(engine._resolve("pc").data["pool"], {})

    def test_a_missing_point_is_refused_and_the_world_stays(self):
        engine = self._ready()
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Vision": 1}
        before = signature(engine.campaign)
        with self.assertRaises(UnaffordableError) as refused:
            engine.strike("pc", "red townsman")
        self.assertEqual(
            refused.exception.player_message,
            "Your dice this round don't cover the Brawn x1 or Finesse x1 that needs. "
            "Roll the next round to try again.",
        )
        self.assertEqual(signature(engine.campaign), before)
        self.assertIsNone(pc.data.get("pending_attack"))

    def test_the_catalog_still_opens_the_enemy_blow_on_the_next_round(self):
        engine = self._ready()
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Brawn": 1}
        count = len(pc.data["dice"])
        engine.roller = FakeRoller(faces=[15] + [1] * count + [10])
        struck = engine.strike("pc", "red townsman", attribute="Brawn")
        self.assertIsNone(pc.data.get("pending_attack"))
        self.assertTrue(engine.in_combat("pc"))
        engine.roll_round("pc")
        pending = pc.data.get("pending_attack")
        self.assertIsNotNone(pending)
        self.assertEqual(pending["d20"], 10)
        self.assertEqual(pending["attacker_name"], "Red Townsman")
        self.assertEqual(struck["hit"], True)


def _pool(engine, actor):
    runner = TableRunner(engine)
    runner.ensure_actor(actor)
    return runner.pool.get(actor)


def _wounds(engine, actor):
    runner = TableRunner(engine)
    return int((runner.wounds or {}).get(actor) or 0)


def _offer(engine, actor, action):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustStrike(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc=None):
        if doc is None:
            doc = strike_document()
        systems.save_profile({
            "id": "strike", "name": "Strike", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Slipway", "ruleset": "strike",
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

    def test_a_stale_or_invented_target_is_refused_before_payment(self):
        with core_bridge.python_gameplay_disabled():
            engine = self._open("stale-target")
            targets = _offer(engine, "ada", "strike")["targets"]
            self.assertEqual([item["id"] for item in targets], ["bo"])
            for key, target in enumerate(["ghost", "bo"]):
                if target == "bo":
                    engine.campaign.entities["bo"].data["hidden"] = True
                    self.assertEqual(_offer(engine, "ada", "strike")["targets"], [])
                with self.assertRaisesRegex(EngineError, "No available target"):
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "strike",
                         "target": target, "command_id": f"deny-{key}"}, engine,
                    )
                self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
                self.assertEqual(len(engine.roller.history), 0)

    def test_authored_pool_key_survives_import_offers_and_live_payment(self):
        doc = strike_document()
        doc["pool"] = {"Tide": 1}
        doc["procedures"][0]["steps"][0]["attribute"] = "Tide"
        doc["procedures"][1]["steps"][0]["attribute"] = "Ebb"
        with core_bridge.python_gameplay_disabled():
            engine = self._open("tide", doc)
            self.assertFalse(_offer(engine, "ada", "strike")["blocked"])
            self.assertIn("Ebb x1", _offer(engine, "ada", "strike_bare")["blocked"])
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "strike",
                 "target": "bo", "command_id": "tide-bo"}, engine,
            )
            self.assertEqual(_pool(engine, "ada"), {})
            self.assertEqual(_pool(engine, "bo"), {"Tide": 1})
            self.assertEqual(_wounds(engine, "bo"), 1)

    def test_the_compiler_strikes_and_a_branch_cannot(self):
        doc = strike_document()
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "strike", "name": "Strike", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "strike"
        )
        self.assertEqual(
            steps[0]["effect"],
            {"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10},
        )
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        branched = strike_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10}],
        }]
        profile["procedures"] = branched
        with self.assertRaises(ProcedureError) as refused:
            core_bridge.import_checks(profile)
        self.assertIn("unsupported effect", str(refused.exception).lower())

    def test_a_new_campaign_wounds_the_other_seat_and_leaves_their_pool(self):
        engine = self._open("strike-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada", "strike")
                bare = _offer(engine, "ada", "strike_bare")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "other")
                self.assertFalse(offer["blocked"])
                self.assertEqual(bare["blocked"], procedures.unaffordable_pool("Finesse", 1, 0))
                self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
                self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "strike",
                         "target": "ada", "command_id": "strike-self"},
                        engine,
                    )
                self.assertIn("another actor", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                with self.assertRaises(EngineError) as missing:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "strike",
                         "command_id": "strike-none"},
                        engine,
                    )
                self.assertIn("no target", str(missing.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                with self.assertRaises(EngineError) as unpaid:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "strike_bare",
                         "target": "bo", "command_id": "strike-bare"},
                        engine,
                    )
                self.assertEqual(str(unpaid.exception), procedures.unaffordable_pool("Finesse", 1, 0))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
                self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})
                self.assertEqual(_wounds(engine, "bo"), 0)

                struck = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "strike",
                     "target": "bo", "command_id": "strike-bo"},
                    engine,
                )
                self.assertEqual(struck["outcome"]["id"], "resolved")
                natural = int(engine.roller.history[-1].dice[0])
                self.assertNotEqual(natural, 1)
                self.assertGreaterEqual(natural, 10)
                self.assertEqual(_pool(engine, "ada"), {})
                self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})
                self.assertEqual(_wounds(engine, "ada"), 0)
                self.assertEqual(_wounds(engine, "bo"), 1)
                self.assertEqual(engine.campaign.entities["ada"].hp, 10)
                self.assertEqual(engine.campaign.entities["bo"].hp, 10)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(faces=[1]),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_pool(restored, "ada"), {})
        self.assertEqual(_pool(restored, "bo"), {"Brawn": 1})
        self.assertEqual(_wounds(restored, "bo"), 1)
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("strike-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller(faces=[15])
        self.assertFalse(_offer(engine, "ada", "strike")["blocked"])
        self.assertEqual(_offer(engine, "ada", "strike")["target"], "other")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        struck = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "strike", "target": "bo"},
            engine,
        )
        self.assertEqual(struck["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_pool(engine, "ada"), {})
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})
        self.assertEqual(_wounds(engine, "bo"), 1)
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})
