"""Spend one Willpower for one automatic success. No die.

The catalog decision is recorded here before a procedures campaign plays it.
engines.storyteller.willpower_success adds one automatic success per point
spent. apply_willpower boosts an existing roll. The seated route spends from
personal willpower and raises personal successes. Willpower of zero is refused
before the spend. Exploding tens, initiative, and health penalties stay on the
catalog. Storyteller stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, storyteller_willpower_document
from dmcore.contract import compile_profile
from dmcore.dice import roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import Runner, run
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

DIFFICULTY = 6
ADA_DEX = 3
BO_DEX = 2
ADA_ATHLETICS = 2
BO_ATHLETICS = 3
ADA_WILL = 0
BO_WILL = 1


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "attributes": {"Dexterity": ADA_DEX, "Stamina": 2, "Wits": 2},
            "skills": {"Athletics": ADA_ATHLETICS, "Brawl": 1},
            "willpower": ADA_WILL,
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "attributes": {"Dexterity": BO_DEX, "Stamina": 1, "Wits": 1},
            "skills": {"Athletics": BO_ATHLETICS, "Brawl": 0},
            "willpower": BO_WILL,
        },
    ]


def _engine(faces=None):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "storyteller", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(),
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces or [])
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "attributes": copy.deepcopy(data.get("attributes")),
        "skills": copy.deepcopy(data.get("skills")),
        "conditions": list(data.get("conditions") or []),
        "health_marked": data.get("health_marked"),
        "willpower": data.get("willpower"),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "willpower")


class PythonStorytellerWillpower(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_storyteller_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("storyteller"), {"kind": "builtin"})
        self.assertIn("catalog storyteller resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still grades a classic d10 pool from the catalog",
            NATIVE_STILL,
        )
        self.assertIn("willpower spend is seated separately", NATIVE_STILL)
        self.assertIn("exploding tens are seated separately", NATIVE_STILL)
        self.assertIn(
            "live recursive explode dice for builtin campaigns stay on the Storyteller catalog",
            NATIVE_STILL,
        )
        self.assertIn(
            "initiative and health penalties stay on the Storyteller catalog",
            NATIVE_STILL,
        )

    def test_catalog_willpower_adds_an_automatic_success_and_leaves_sheets(self):
        engine = _engine([2, 3, 4, 5, 2, 6, 7, 2, 3, 4])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        bare = engines.storyteller.willpower_success(0, spent=1)
        self.assertTrue(bare.success)
        self.assertEqual(bare.total, 1)
        self.assertEqual(bare.modifier, 1)
        self.assertEqual(bare.detail["willpower_spent"], 1)
        self.assertEqual(bare.detail["prior"], 0)

        boosted = engines.storyteller.willpower_success(2, spent=1)
        self.assertTrue(boosted.success)
        self.assertEqual(boosted.total, 3)
        self.assertEqual(boosted.detail["prior"], 2)

        applied = engines.storyteller.apply_willpower(
            engines.storyteller.roll([6, 7, 2], difficulty=DIFFICULTY), spent=1,
        )
        self.assertTrue(applied.success)
        self.assertEqual(applied.total, 3)
        self.assertEqual(applied.detail["willpower_spent"], 1)
        self.assertEqual(applied.detail["prior_successes"], 2)

        check = engine.system_check("ada", "Dexterity+Athletics", dc=DIFFICULTY)
        self.assertFalse(check.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        hit = engine.system_check("ada", "Dexterity+Athletics", dc=DIFFICULTY)
        self.assertTrue(hit.success)
        self.assertEqual(hit.total, 2)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)
        self.assertEqual(
            engine._resolve("ada").data["skills"]["Athletics"], ADA_ATHLETICS,
        )
        self.assertEqual(
            engine._resolve("bo").data["skills"]["Athletics"], BO_ATHLETICS,
        )
        soak = engines.storyteller.soak([6, 7, 2], difficulty=DIFFICULTY)
        self.assertTrue(soak.success)
        self.assertEqual(soak.total, 2)
        exploded = engines.storyteller.roll([10, 8, 9], difficulty=8, again=10)
        self.assertEqual(exploded.total, 3)
        self.assertEqual(engines.storyteller.health_penalty(2), -1)
        self.assertEqual(
            engines.storyteller.initiative(7, ADA_DEX, 2), 7 + ADA_DEX + 2,
        )

    def test_the_procedure_spends_willpower_and_raises_successes(self):
        doc = storyteller_willpower_document(willpower=1, successes=0)
        self.assertEqual(procedures.diagnose(doc), [])
        spend = next(row for row in doc["procedures"] if row["id"] == "willpower")
        self.assertEqual(spend["cost"], [{"resource": "willpower", "amount": 1}])
        self.assertEqual(spend["available"], {
            "calc": "gte", "of": [{"ref": "resource.willpower"}, {"lit": 1}],
        })
        self.assertEqual(spend["steps"][0], {
            "op": "adjust", "resource": "successes", "amount": {"lit": 1},
        })
        self.assertNotIn("roll", {step["op"] for step in spend["steps"]})
        profile = {
            "id": "storyteller-willpower", "name": "Storyteller willpower",
            "family": "blank", "sheet": "written", "runtime_status": "procedures",
            "built_in": False, "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "willpower"
        )
        self.assertEqual(stored["cost"], [{"resource": "willpower", "amount": 1}])
        self.assertEqual(stored["available"], spend["available"])
        self.assertEqual(stored["steps"][0]["resource"], "successes")

        refused = run(
            storyteller_willpower_document(willpower=0, successes=0),
            "willpower", {}, actor="ada",
        )
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(refused.get("reason"), "unavailable")

        made = run(doc, "willpower", {}, actor="ada")
        self.assertEqual(made["status"], "completed")
        self.assertEqual(_kept(made, "successes"), 1)
        self.assertEqual(_kept(made, "willpower"), 0)
        self.assertEqual(_kept(made, "hp"), 10)

        runner = Runner(storyteller_willpower_document(willpower=1, successes=0))
        first = runner.start("willpower", {}, actor="ada")
        self.assertEqual(first["status"], "completed")
        self.assertEqual(runner.values[("ada", "willpower")], 0)
        self.assertEqual(runner.values[("ada", "successes")], 1)
        again = runner.start("willpower", {}, actor="ada")
        self.assertEqual(again["status"], "refused")
        self.assertEqual(again.get("reason"), "unavailable")
        self.assertEqual(runner.values[("ada", "willpower")], 0)
        self.assertEqual(runner.values[("ada", "successes")], 1)
        other = runner.start("willpower", {}, actor="bo")
        self.assertEqual(other["status"], "completed")
        self.assertEqual(runner.values[("bo", "willpower")], 0)
        self.assertEqual(runner.values[("bo", "successes")], 1)
        self.assertEqual(runner.values[("ada", "willpower")], 0)
        self.assertEqual(runner.values[("ada", "successes")], 1)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustStorytellerWillpower(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, willpower=1, successes=0):
        doc = storyteller_willpower_document(
            willpower=willpower, successes=successes,
        )
        systems.save_profile({
            "id": "storyteller-willpower", "name": "Storyteller willpower",
            "family": "blank", "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Yard", "ruleset": "storyteller-willpower",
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

    def test_the_compiler_spends_willpower_and_raises_successes(self):
        doc = storyteller_willpower_document(willpower=1, successes=0)
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "storyteller-willpower", "name": "Storyteller willpower",
            "family": "blank", "sheet": "written", "runtime_status": "procedures",
            "built_in": False, "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "willpower"
        )
        self.assertEqual(steps[0], {
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.successes",
                "delta": {"literal": 1},
            },
        })
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["costs"], [{
            "account": "actor.resource.willpower", "amount": {"literal": 1},
        }])
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["available"], {
            "kind": "compare",
            "op": "gte",
            "left": {"read": "actor.resource.willpower"},
            "right": {"literal": 1},
        })
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "willpower"
        )
        self.assertEqual(stored["steps"][0]["resource"], "successes")
        self.assertEqual(stored["cost"], [{"resource": "willpower", "amount": 1}])

    def test_a_new_campaign_spends_one_seat_and_refuses_empty_willpower(self):
        engine = self._open("storyteller-willpower-rust", willpower=1)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertEqual(offer["cost"], {"willpower": 1})
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "willpower"), 1)
                self.assertEqual(_current(engine, "bo", "willpower"), 1)
                self.assertEqual(_current(engine, "ada", "successes"), 0)
                self.assertEqual(_current(engine, "bo", "successes"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 9)

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "willpower",
                         "target": "ada", "command_id": "will-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "willpower"), 1)
                self.assertEqual(_current(engine, "bo", "willpower"), 1)

                spent = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "willpower",
                     "command_id": "will-ada-ok"},
                    engine,
                )
                self.assertEqual(spent["outcome"]["id"], "resolved")
                self.assertIsNone(spent.get("roll"))
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "willpower"), 0)
                self.assertEqual(_current(engine, "ada", "successes"), 1)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "willpower"), 1)
                self.assertEqual(_current(engine, "bo", "successes"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 9)
                self.assertEqual(
                    engine._resolve("ada").data["attributes"]["Dexterity"], ADA_DEX,
                )
                self.assertEqual(
                    engine._resolve("bo").data["attributes"]["Dexterity"], BO_DEX,
                )
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                self.assertFalse(_offer(engine, "bo")["blocked"])

                with self.assertRaises(EngineError) as empty:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "willpower",
                         "command_id": "will-ada-again"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(empty.exception))
                self.assertEqual(_current(engine, "ada", "willpower"), 0)
                self.assertEqual(_current(engine, "ada", "successes"), 1)
                self.assertEqual(_current(engine, "bo", "willpower"), 1)
                self.assertEqual(_current(engine, "bo", "successes"), 0)

                other = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "willpower",
                     "command_id": "will-bo"},
                    engine,
                )
                self.assertEqual(other["outcome"]["id"], "resolved")
                self.assertEqual(_current(engine, "bo", "willpower"), 0)
                self.assertEqual(_current(engine, "bo", "successes"), 1)
                self.assertEqual(_current(engine, "ada", "willpower"), 0)
                self.assertEqual(_current(engine, "ada", "successes"), 1)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "willpower"), 0)
        self.assertEqual(_current(restored, "bo", "willpower"), 0)
        self.assertEqual(_current(restored, "ada", "successes"), 1)
        self.assertEqual(_current(restored, "bo", "successes"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
        self.assertEqual(systems.resolve_runtime("storyteller"), {"kind": "builtin"})

    def test_an_empty_willpower_campaign_refuses_before_the_spend(self):
        engine = self._open("storyteller-willpower-empty", willpower=0)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as empty:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "willpower",
                         "command_id": "will-empty"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(empty.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "willpower"), 0)
                self.assertEqual(_current(engine, "ada", "successes"), 0)
                self.assertEqual(_current(engine, "bo", "willpower"), 0)
                self.assertEqual(_current(engine, "bo", "successes"), 0)

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("storyteller-willpower-python", willpower=1)
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        spent = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "willpower"},
            engine,
        )
        self.assertEqual(spent["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "willpower"), 0)
        self.assertEqual(_current(engine, "ada", "successes"), 1)
        self.assertEqual(_current(engine, "bo", "willpower"), 1)
        self.assertEqual(_current(engine, "bo", "successes"), 0)
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        self.assertFalse(_offer(engine, "bo")["blocked"])
        other = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "willpower"},
            engine,
        )
        self.assertEqual(other["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "bo", "willpower"), 0)
        self.assertEqual(_current(engine, "bo", "successes"), 1)
        self.assertEqual(_current(engine, "ada", "willpower"), 0)
        self.assertEqual(_current(engine, "ada", "successes"), 1)
        self.assertEqual(engine._resolve("bo").hp, 9)
        self.assertEqual(
            engine._resolve("ada").data["attributes"]["Dexterity"], ADA_DEX,
        )
        self.assertEqual(
            engine._resolve("bo").data["attributes"]["Dexterity"], BO_DEX,
        )
        self.assertEqual(systems.resolve_runtime("storyteller"), {"kind": "builtin"})
