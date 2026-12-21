"""Push a Year Zero pool: take attribute damage, then count hits on a re-roll.

The catalog decision is recorded here before a procedures campaign plays it.
engines.pool.roll counts faces at or over success_on. The generated push adds
one attribute_damage and re-rolls. A miss still keeps that damage. Skill tests
and healing stay on the catalog. Year Zero stays an authored pool family.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, year_zero_push_document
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

# No sixes. One six meets need 1.
MISS = [1, 2, 3, 4]
HIT = [6, 2, 3, 4]
SUCCESS_ON = 6
NEED = 1
# Seed 7's first 4d6 is 3,2,4,6 (one hit). The next is 1,1,5,1 (no hit).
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


def _engine(faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "year-zero", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(),
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces)
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "attributes": copy.deepcopy(data.get("attributes")),
        "skills": copy.deepcopy(data.get("skills")),
        "conditions": list(data.get("conditions") or []),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class PythonYearZeroPush(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_year_zero_stays_an_authored_pool_family(self):
        runtime = systems.resolve_runtime("year-zero")
        self.assertEqual(runtime["kind"], "authored")
        self.assertEqual(runtime["family"], "pool")
        self.assertEqual(runtime["sheet"], "pool")
        self.assertIn("catalog year-zero resolves as an authored pool engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still rolls a Year Zero pool from the catalog",
            NATIVE_STILL,
        )
        self.assertIn(
            "generated pool push attribute damage stays on the Year Zero catalog",
            NATIVE_STILL,
        )

    def test_pool_hits_succeed_and_a_miss_changes_nothing_else(self):
        engine = _engine(MISS + HIT + [6, 1])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        missed = engines.pool.roll(MISS, sides=6, success_on=SUCCESS_ON, need=NEED)
        self.assertFalse(missed.success)
        self.assertEqual(missed.total, 0)
        self.assertEqual(missed.detail["hits"], [])
        self.assertEqual(missed.level, "fail")

        catalog_miss = engine.system_check("ada", "Strength+Fight", pool=4)
        self.assertEqual(catalog_miss.detail["dice"], MISS)
        self.assertFalse(catalog_miss.success)
        self.assertEqual(catalog_miss.total, 0)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        catalog_hit = engine.system_check("ada", "Strength+Fight", pool=4)
        self.assertEqual(catalog_hit.detail["dice"], HIT)
        self.assertTrue(catalog_hit.success)
        self.assertEqual(catalog_hit.total, 1)
        self.assertEqual(catalog_hit.detail["hits"], [6])
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)
        self.assertEqual(engine._resolve("ada").data["skills"]["Fight"], ADA_FIGHT)
        self.assertEqual(engine._resolve("bo").data["skills"]["Fight"], BO_FIGHT)
        self.assertEqual(engine._resolve("bo").data["attributes"]["Strength"], BO_STR)

        pure = engines.pool.roll(HIT, sides=6, success_on=SUCCESS_ON, need=NEED)
        self.assertTrue(pure.success)
        self.assertEqual(pure.total, 1)
        self.assertEqual(pure.detail["hits"], [6])

    def test_the_procedure_costs_damage_then_counts_hits(self):
        doc = year_zero_push_document(
            dice=4, success_on=SUCCESS_ON, need=NEED,
        )
        self.assertEqual(procedures.diagnose(doc), [])
        push = next(row for row in doc["procedures"] if row["id"] == "push")
        self.assertEqual(push["steps"][0], {
            "op": "adjust", "resource": "attribute_damage", "amount": {"lit": 1},
        })
        self.assertEqual(push["steps"][1], {
            "op": "roll", "as": "die", "count": {"lit": 4}, "sides": 6, "mode": "sum",
        })
        self.assertEqual(push["steps"][2]["value"], {
            "read": "die", "reading": "count", "at": {"ref": "value.success_on"},
        })
        grant = next(
            step for step in push["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "year-zero-push", "name": "Year Zero push", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "push"
        )
        self.assertEqual(stored["steps"][0]["resource"], "attribute_damage")
        self.assertEqual(stored["steps"][1]["mode"], "sum")
        self.assertEqual(stored["steps"][1]["count"], {"lit": 4})
        self.assertEqual(stored["steps"][1]["sides"], 6)
        self.assertEqual(stored["steps"][2]["value"]["reading"], "count")

        missed = run(doc, "push", {}, force={"die": MISS}, actor="ada")
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["hits"], 0)
        self.assertEqual(missed["outputs"]["total"], 0)
        self.assertEqual(missed["outputs"]["mark"], 0)
        self.assertEqual(missed["outputs"]["attribute_damage"], 1)
        self.assertEqual(_kept(missed, "mark"), 0)
        self.assertEqual(_kept(missed, "attribute_damage"), 1)
        self.assertEqual(_kept(missed, "hp"), ADA_HP)

        made = run(doc, "push", {}, force={"die": HIT}, actor="ada")
        self.assertTrue(made["outputs"]["success"])
        self.assertEqual(made["outputs"]["hits"], 1)
        self.assertEqual(made["outputs"]["total"], 1)
        self.assertEqual(made["outputs"]["mark"], 1)
        self.assertEqual(made["outputs"]["attribute_damage"], 1)
        self.assertEqual(_kept(made, "mark"), 1)
        self.assertEqual(_kept(made, "attribute_damage"), 1)
        self.assertEqual(_kept(made, "hp"), ADA_HP)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "push")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustYearZeroPush(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = year_zero_push_document(dice=4, success_on=SUCCESS_ON, need=NEED)
        systems.save_profile({
            "id": "year-zero-push", "name": "Year Zero push", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Ridge", "ruleset": "year-zero-push",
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

    def test_a_new_campaign_costs_damage_on_miss_and_leaves_the_other_seat(self):
        engine = self._open("year-zero-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "attribute_damage"), 0)
                self.assertEqual(_current(engine, "bo", "attribute_damage"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
                self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
                self.assertEqual(engine._resolve("ada").hp, ADA_HP)
                self.assertEqual(engine._resolve("bo").hp, BO_HP)

                # Seed 7: 3,2,4,6 hits. 1,1,5,1 misses and still costs damage.
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "push",
                         "target": "ada", "command_id": "push-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "attribute_damage"), 0)

                made = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "push",
                     "command_id": "push-hit"},
                    engine,
                )
                self.assertTrue(made["hit"])
                self.assertEqual(_faces(engine), [3, 2, 4, 6])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "attribute_damage"), 1)
                self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "attribute_damage"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
                self.assertEqual(engine._resolve("ada").data["skills"]["Fight"], ADA_FIGHT)
                self.assertEqual(engine._resolve("bo").data["skills"]["Fight"], BO_FIGHT)
                self.assertEqual(engine._resolve("bo").hp, BO_HP)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "push",
                     "command_id": "push-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(_faces(engine), [3, 2, 4, 6, 1, 1, 5, 1])
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "attribute_damage"), 1)
                self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "attribute_damage"), 1)
                self.assertEqual(_current(engine, "ada", "hp"), ADA_HP)
                self.assertEqual(engine._resolve("ada").hp, ADA_HP)
                self.assertEqual(engine._resolve("bo").hp, BO_HP)
                self.assertEqual(engine._resolve("bo").data["attributes"]["Strength"], BO_STR)
                self.assertEqual(engine._resolve("ada").data["attributes"]["Strength"], ADA_STR)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "attribute_damage"), 1)
        self.assertEqual(_current(restored, "bo", "attribute_damage"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), ADA_HP)
        self.assertEqual(_current(restored, "bo", "hp"), ADA_HP)

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("year-zero-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([3, 2, 4, 6, 1, 1, 5, 1])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        made = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "push"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "attribute_damage"), 1)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "attribute_damage"), 0)
        missed = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "push"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "attribute_damage"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "attribute_damage"), 1)
        self.assertEqual(_current(engine, "bo", "hp"), ADA_HP)
        self.assertEqual(engine._resolve("bo").hp, BO_HP)
        self.assertEqual(engine._resolve("ada").data["skills"]["Fight"], ADA_FIGHT)
        self.assertEqual(engine._resolve("bo").data["skills"]["Fight"], BO_FIGHT)
