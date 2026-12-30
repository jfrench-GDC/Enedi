"""Compare two percentile degrees.

The catalog decision is recorded here before a procedures campaign plays it.
Each seat rolls a percentile. The better degree wins. The same degree is a tie
and grants no win. A miss is not a success. The other investigator's sheet is
read only as the opposition. Call of Cthulhu and BRP stay Python builtins.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import opposed_document
from tests.host import (
    Engine, EngineError, Roller, Scenario, StateStore, compile_profile, diagnose, execute_action,
    panel, replay_playthrough, systems,
)


# Seed 7's opposed pairs are 63 against 71, then 29 against 26, then 1 against 94.
# Ada at 40 fails 63 and succeeds a 1. Bo at 55 fails 71 and fails 94.
# 29 and 26 are both regular, so that pair is a tie even though the ratings differ.
ADA_SHEET = 40
BO_SHEET = 55
class WrittenOpposed(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_reuses_roll_compare_and_a_branch_only_grants(self):
        doc = opposed_document()
        self.assertEqual(diagnose(doc), [])
        opposed_row = next(row for row in doc["procedures"] if row["id"] == "opposed")
        rolls = [step for step in opposed_row["steps"] if step["op"] == "roll"]
        self.assertEqual([step["as"] for step in rolls], [
            "ours_tens", "ours_units", "theirs_tens", "theirs_units",
        ])
        self.assertTrue(all(step.get("zero") == 10 for step in rolls))
        compared = next(step for step in opposed_row["steps"] if step["op"] == "compare")
        self.assertEqual(compared["left"], {"ref": "ours_degree"})
        self.assertEqual(compared["right"], {"ref": "theirs_degree"})
        grant = next(
            step for step in opposed_row["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [
            {"op": "adjust", "resource": "won", "amount": {"lit": 1}},
        ])
        profile = {
            "id": "opposed", "name": "Opposed", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "opposed"
        )
        self.assertEqual(stored["steps"][0]["op"], "roll")
        self.assertEqual(stored["steps"][0]["zero"], 10)

def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "opposed")


def _skill(engine, actor):
    return engine.campaign.entities[actor].data["skills"]["Spot Hidden"]


class RustOpposed(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = opposed_document()
        systems.save_profile({
            "id": "opposed", "name": "Opposed", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Cellar", "ruleset": "opposed",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10, "skills": {"Spot Hidden": ADA_SHEET}},
                {"id": "bo", "name": "Bo", "hp": 10, "skills": {"Spot Hidden": BO_SHEET}},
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

    def test_a_new_campaign_compares_degrees_and_leaves_the_other_sheet(self):
        engine = self._open("opposed-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "other")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "spot"), ADA_SHEET)
        self.assertEqual(_current(engine, "bo", "spot"), BO_SHEET)
        self.assertEqual(_current(engine, "ada", "won"), 0)
        self.assertEqual(_current(engine, "bo", "won"), 0)
        self.assertEqual(_skill(engine, "ada"), ADA_SHEET)
        self.assertEqual(_skill(engine, "bo"), BO_SHEET)

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "opposed",
                 "target": "ada", "command_id": "opposed-self"},
                engine,
            )
        self.assertIn("another actor", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])

        with self.assertRaises(EngineError) as missing:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "opposed",
                 "command_id": "opposed-none"},
                engine,
            )
        self.assertIn("no target", str(missing.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])

        # 63 fails 40. 71 fails 55. The same degree grants nothing.
        tied = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "opposed",
             "target": "bo", "command_id": "opposed-tie"},
            engine,
        )
        self.assertFalse(tied["hit"])
        self.assertEqual([roll.dice[0] for roll in engine.roller.history], [6, 3, 7, 1])
        self.assertEqual(_current(engine, "ada", "shown"), 63)
        self.assertEqual(_current(engine, "ada", "won"), 0)
        self.assertEqual(_current(engine, "ada", "spot"), ADA_SHEET)
        self.assertEqual(_current(engine, "bo", "shown"), 0)
        self.assertEqual(_current(engine, "bo", "won"), 0)
        self.assertEqual(_current(engine, "bo", "spot"), BO_SHEET)
        self.assertEqual(_skill(engine, "ada"), ADA_SHEET)
        self.assertEqual(_skill(engine, "bo"), BO_SHEET)

        # Bo rolls 29, regular at 55. Ada's 26 is regular at 40.
        # The degrees match, so Bo's higher rating grants nothing.
        again = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "opposed",
             "target": "ada", "command_id": "opposed-again"},
            engine,
        )
        self.assertFalse(again["hit"])
        self.assertEqual(_current(engine, "bo", "shown"), 29)
        self.assertEqual(_current(engine, "bo", "won"), 0)
        self.assertEqual(_current(engine, "bo", "spot"), BO_SHEET)
        self.assertEqual(_current(engine, "ada", "shown"), 63)
        self.assertEqual(_current(engine, "ada", "won"), 0)
        self.assertEqual(_current(engine, "ada", "spot"), ADA_SHEET)
        self.assertEqual(_skill(engine, "ada"), ADA_SHEET)
        self.assertEqual(_skill(engine, "bo"), BO_SHEET)

        # 1 is a critical. 94 fails 55. The better degree wins.
        won = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "opposed",
             "target": "bo", "command_id": "opposed-win"},
            engine,
        )
        self.assertTrue(won["hit"])
        self.assertEqual(
            [roll.dice[0] for roll in engine.roller.history[8:]],
            [10, 1, 9, 4],
        )
        self.assertEqual(_current(engine, "ada", "shown"), 1)
        self.assertEqual(_current(engine, "ada", "won"), 1)
        self.assertEqual(_current(engine, "ada", "spot"), ADA_SHEET)
        self.assertEqual(_current(engine, "bo", "shown"), 29)
        self.assertEqual(_current(engine, "bo", "won"), 0)
        self.assertEqual(_current(engine, "bo", "spot"), BO_SHEET)
        self.assertEqual(_skill(engine, "ada"), ADA_SHEET)
        self.assertEqual(_skill(engine, "bo"), BO_SHEET)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "shown"), 1)
        self.assertEqual(_current(restored, "ada", "won"), 1)
        self.assertEqual(_current(restored, "bo", "shown"), 29)
        self.assertEqual(_current(restored, "bo", "won"), 0)
        self.assertEqual(_current(restored, "ada", "spot"), ADA_SHEET)
        self.assertEqual(_current(restored, "bo", "spot"), BO_SHEET)
        self.assertEqual(_skill(restored, "ada"), ADA_SHEET)
        self.assertEqual(_skill(restored, "bo"), BO_SHEET)
