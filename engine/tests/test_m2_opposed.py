"""Compare two percentile degrees.

The catalog decision is recorded here before a procedures campaign plays it.
Each seat rolls a percentile. The better degree wins. The same degree is a tie
and grants no win. A miss is not a success. The other investigator's sheet is
read only as the opposition. Call of Cthulhu and BRP stay Python builtins.
"""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import NATIVE_STILL, opposed_document
from dmcore.coc import LEVELS, grade, opposed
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

# Seed 7's opposed pairs are 63 against 71, then 29 against 26, then 1 against 94.
# Ada at 40 fails 63 and succeeds a 1. Bo at 55 fails 71 and fails 94.
# 29 and 26 are both regular, so that pair is a tie even though the ratings differ.
ADA_SHEET = 40
BO_SHEET = 55
_RANK = {name: index for index, name in enumerate(LEVELS)}


def _investigators():
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "coc7", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Look"}],
        "party": [
            {"id": "ada", "name": "Ada", "skills": {"Spot Hidden": ADA_SHEET}},
            {"id": "bo", "name": "Bo", "skills": {"Spot Hidden": BO_SHEET}},
        ],
    })
    return Engine(scene.build_campaign("c"))


def _faces(roll: int) -> tuple[int, int]:
    """The d10 faces that read as this percentile. A zero digit is face 10."""
    roll = int(roll)
    if roll == 100:
        return 10, 10
    tens, units = divmod(roll, 10)
    return (10 if tens == 0 else tens), (10 if units == 0 else units)


def _play(actor, aim, spots, rolls):
    doc = opposed_document()
    ours = _faces(rolls[0])
    theirs = _faces(rolls[1])
    runner = Runner(doc, force={
        "ours_tens": [ours[0]], "ours_units": [ours[1]],
        "theirs_tens": [theirs[0]], "theirs_units": [theirs[1]],
    })
    for who, rating in spots.items():
        runner.values[(who, "spot")] = rating
    runner.aim = aim
    return runner.start("opposed", {}, actor=actor)


class PythonOpposed(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_call_of_cthulhu_and_brp_stay_python_builtins(self):
        self.assertEqual(systems.resolve_runtime("coc7"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("brp"), {"kind": "builtin"})
        self.assertIn("catalog coc7 resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.coc_check still decides insanity, skill ticks, and the chase",
            NATIVE_STILL,
        )

    def test_a_miss_is_not_a_success_and_the_other_sheet_stays(self):
        engine = _investigators()
        engine.roller = FakeRoller([6, 3])
        missed = engine.coc_check("ada", "Spot Hidden")
        self.assertEqual(missed.roll, 63)
        self.assertEqual(missed.level, "fail")
        self.assertFalse(missed.success)
        self.assertEqual(engine.campaign.entities["ada"].data["skills"]["Spot Hidden"], ADA_SHEET)
        self.assertEqual(engine.campaign.entities["bo"].data["skills"]["Spot Hidden"], BO_SHEET)
        engine.roller = FakeRoller([2, 0])
        made = engine.coc_check("bo", "Spot Hidden")
        self.assertEqual(made.roll, 20)
        self.assertEqual(made.level, "hard")
        self.assertTrue(made.success)
        self.assertEqual(engine.campaign.entities["ada"].data["skills"]["Spot Hidden"], ADA_SHEET)
        self.assertEqual(engine.campaign.entities["bo"].data["skills"]["Spot Hidden"], BO_SHEET)

    def test_the_catalog_uses_degree_then_rating_then_the_lower_roll(self):
        self.assertEqual(opposed("hard", 40, 20, "regular", 70, 40), "a")
        self.assertEqual(opposed("regular", 65, 51, "regular", 55, 40), "a")
        self.assertEqual(opposed("regular", 50, 40, "regular", 50, 20), "b")
        self.assertEqual(opposed("regular", 50, 40, "regular", 50, 40), "tie")
        self.assertEqual(opposed("fail", 40, 50, "fumble", 40, 96), "a")

    def test_the_procedure_reuses_roll_compare_and_a_branch_only_grants(self):
        doc = opposed_document()
        self.assertEqual(procedures.diagnose(doc), [])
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

    def test_the_better_degree_wins_and_a_tie_or_a_miss_does_not(self):
        spots = {"ada": 65, "bo": 55}
        won = _play("ada", "bo", spots, (20, 40))
        self.assertEqual(won["outputs"]["total"], 20)
        self.assertEqual(won["outputs"]["degree"], _RANK[grade(20, 65)])
        self.assertEqual(won["outputs"]["opposition"], _RANK[grade(40, 55)])
        self.assertEqual(won["outputs"]["degree"], _RANK["hard"])
        self.assertEqual(won["outputs"]["opposition"], _RANK["regular"])
        self.assertTrue(won["outputs"]["success"])
        self.assertEqual(won["outputs"]["won"], 1)
        self.assertEqual(won["values"][json.dumps(["bo", "spot"])], 55)
        self.assertEqual(won["values"][json.dumps(["bo", "won"])], 0)
        self.assertEqual(won["values"][json.dumps(["bo", "shown"])], 0)

        # Same degree. The catalog would give Ada the higher rating. This does not.
        self.assertEqual(opposed("regular", 65, 51, "regular", 55, 40), "a")
        tied = _play("ada", "bo", spots, (51, 40))
        self.assertEqual(tied["outputs"]["degree"], _RANK["regular"])
        self.assertEqual(tied["outputs"]["opposition"], _RANK["regular"])
        self.assertFalse(tied["outputs"]["success"])
        self.assertEqual(tied["outputs"]["won"], 0)
        self.assertEqual(tied["values"][json.dumps(["bo", "won"])], 0)
        self.assertEqual(tied["values"][json.dumps(["bo", "spot"])], 55)

        # A fail beats a fumble in the catalog. A miss still grants no win.
        self.assertEqual(opposed("fail", 40, 50, "fumble", 40, 96), "a")
        missed = _play("ada", "bo", {"ada": 40, "bo": 40}, (50, 96))
        self.assertEqual(missed["outputs"]["degree"], _RANK["fail"])
        self.assertEqual(missed["outputs"]["opposition"], _RANK["fumble"])
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["won"], 0)
        self.assertEqual(missed["values"][json.dumps(["bo", "spot"])], 40)
        self.assertEqual(missed["values"][json.dumps(["bo", "won"])], 0)

        blank = _play("ada", "bo", {"ada": 70, "bo": 70}, (100, 40))
        self.assertEqual(blank["outputs"]["total"], 100)
        self.assertEqual(blank["outputs"]["degree"], _RANK["fumble"])
        self.assertFalse(blank["outputs"]["success"])
        self.assertEqual(blank["outputs"]["won"], 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "opposed")


def _skill(engine, actor):
    return engine.campaign.entities[actor].data["skills"]["Spot Hidden"]


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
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
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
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
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "shown"), 1)
        self.assertEqual(_current(restored, "ada", "won"), 1)
        self.assertEqual(_current(restored, "bo", "shown"), 29)
        self.assertEqual(_current(restored, "bo", "won"), 0)
        self.assertEqual(_current(restored, "ada", "spot"), ADA_SHEET)
        self.assertEqual(_current(restored, "bo", "spot"), BO_SHEET)
        self.assertEqual(_skill(restored, "ada"), ADA_SHEET)
        self.assertEqual(_skill(restored, "bo"), BO_SHEET)
        self.assertEqual(systems.resolve_runtime("coc7"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("brp"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("opposed-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([6, 3, 7, 1, 2, 0, 4, 0])
        self.assertEqual(_offer(engine, "ada")["target"], "other")
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "opposed", "target": "bo"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "shown"), 63)
        self.assertEqual(_current(engine, "ada", "won"), 0)
        self.assertEqual(_current(engine, "bo", "shown"), 0)
        self.assertEqual(_current(engine, "bo", "won"), 0)
        self.assertEqual(_skill(engine, "ada"), ADA_SHEET)
        self.assertEqual(_skill(engine, "bo"), BO_SHEET)
        # 20 is hard at 40. 40 is regular at 55. The better degree wins.
        won = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "opposed", "target": "bo"},
            engine,
        )
        self.assertTrue(won["hit"])
        self.assertEqual(_current(engine, "ada", "shown"), 20)
        self.assertEqual(_current(engine, "ada", "won"), 1)
        self.assertEqual(_current(engine, "bo", "shown"), 0)
        self.assertEqual(_current(engine, "bo", "won"), 0)
        self.assertEqual(_current(engine, "bo", "spot"), BO_SHEET)
        self.assertEqual(_skill(engine, "ada"), ADA_SHEET)
        self.assertEqual(_skill(engine, "bo"), BO_SHEET)
        self.assertEqual(systems.resolve_runtime("coc7"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("brp"), {"kind": "builtin"})
