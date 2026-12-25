"""Spend one investigative pool point to buy an extra Gumshoe clue.

The catalog decision is recorded here before a procedures campaign plays it.
A pool of one or more pays the spend and grants the extra fact. A pool of
zero is refused. The core clue stays on its own document. Gumshoe stays a
Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import (
    CLUE_ABILITY, CLUE_EXTRA_FACT, NATIVE_STILL, gumshoe_spend_document,
)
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

ADA_RATING = 0
BO_RATING = 2
EXTRA_TEXT = "The peeled blotter names a second dockside locker under the same case number."


def _party(*, ada_rating=ADA_RATING, bo_rating=BO_RATING):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 8, "max_hp": 8,
            "investigative": {CLUE_ABILITY: ada_rating, "Streetwise": 1},
            "general": {"Athletics": 4, "Health": 8, "Stability": 8},
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "investigative": {CLUE_ABILITY: bo_rating, "Streetwise": 3},
            "general": {"Athletics": 5, "Health": 9, "Stability": 9},
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class PythonGumshoeSpend(unittest.TestCase):
    def test_gumshoe_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("gumshoe"), {"kind": "builtin"})
        self.assertIn("Gumshoe clue-pool spends stay on the catalog", NATIVE_STILL)
        extra = engines.gumshoe.clue(2, spend=1)
        self.assertTrue(extra.success)
        self.assertTrue(extra.detail["extra"])

    def test_the_procedure_spends_the_pool_and_grants_the_extra_fact(self):
        doc = gumshoe_spend_document()
        self.assertEqual(procedures.diagnose(doc), [])
        spend = next(row for row in doc["procedures"] if row["id"] == "spend")
        self.assertEqual(spend["cost"], [{"resource": "rating", "amount": 1}])
        host = compile_profile({
            "id": "gumshoe-spend", "name": "Spend for an extra clue", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))

        refused = run(gumshoe_spend_document(rating=0), "spend", {}, actor="ada")
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(_kept(refused, "rating"), 0)

        made = run(gumshoe_spend_document(rating=2), "spend", {}, actor="bo")
        self.assertEqual(made["status"], "completed")
        self.assertEqual(made["events"][0]["payload"]["fact"], CLUE_EXTRA_FACT)
        self.assertEqual(_kept(made, "rating", "bo"), 1)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "spend")


def _knows(engine, actor):
    return engine._knows_fact(engine.campaign.entities[actor], CLUE_EXTRA_FACT)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustGumshoeSpend(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = gumshoe_spend_document()
        systems.save_profile({
            "id": "gumshoe-spend", "name": "Spend for an extra clue", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Foyer", "ruleset": "gumshoe-spend",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(),
            "facts": [{"id": CLUE_EXTRA_FACT, "text": EXTRA_TEXT, "known_by": []}],
            "journal": [{
                "id": CLUE_EXTRA_FACT, "title": "The Second Locker",
                "text": EXTRA_TEXT, "unlock": {"on": "learn", "fact": CLUE_EXTRA_FACT},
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

    def test_a_new_campaign_spends_one_seat_and_refuses_the_empty_pool(self):
        engine = self._open("gumshoe-spend-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertFalse(_offer(engine, "bo")["blocked"])
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(_current(engine, "ada", "rating"), ADA_RATING)
                self.assertEqual(_current(engine, "bo", "rating"), BO_RATING)
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError):
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "spend",
                         "command_id": "spend-empty"},
                        engine,
                    )
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertFalse(_knows(engine, "ada"))

                found = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "spend",
                     "command_id": "spend-extra"},
                    engine,
                )
                self.assertEqual(found["outcome"]["id"], "resolved")
                self.assertTrue(_knows(engine, "bo"))
                self.assertFalse(_knows(engine, "ada"))
                self.assertEqual(_current(engine, "bo", "rating"), BO_RATING - 1)
                self.assertEqual(_current(engine, "ada", "rating"), ADA_RATING)
                self.assertEqual(
                    engine._resolve("bo").data["investigative"][CLUE_ABILITY], BO_RATING,
                )

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertTrue(_knows(restored, "bo"))
        self.assertEqual(_current(restored, "bo", "rating"), BO_RATING - 1)
        self.assertEqual(systems.resolve_runtime("gumshoe"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("gumshoe-spend-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        found = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "spend"},
            engine,
        )
        self.assertEqual(found["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertTrue(_knows(engine, "bo"))
        self.assertEqual(_current(engine, "bo", "rating"), BO_RATING - 1)
