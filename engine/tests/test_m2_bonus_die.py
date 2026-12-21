"""Roll under a rating with one bonus die.

The catalog decision is recorded here before a procedures campaign plays it.
A bonus die rolls two tens dice and keeps the lower digit. A d10 face of 10
is that digit's zero. A miss does not succeed, and the other investigator's
sheet is not read. Call of Cthulhu and BRP stay Python builtins.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import bonus_die_document
from dmcore.coc import choose_tens, percentile
from dmcore.contract import compile_profile
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import construct, document, run
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

# The seated rating. Seed 7's first bonus is 37, so this misses. The other
# seat's sheet is 15 or 95, which would decide the same rolls differently.
SPOT = 25
ADA_SHEET = 15
BO_SHEET = 95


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


def _digit(face: int) -> int:
    face = int(face)
    return 0 if face >= 10 else face


class PythonBonusDie(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_call_of_cthulhu_and_brp_stay_python_builtins(self):
        self.assertEqual(systems.resolve_runtime("coc7"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("brp"), {"kind": "builtin"})

    def test_a_bonus_die_keeps_the_lower_tens_digit_including_the_zero_face(self):
        engine = _investigators()
        engine.roller = FakeRoller([10, 4, 6])
        outcome = engine.coc_check("ada", "Spot Hidden", bonus=1)
        self.assertEqual(outcome.tens, (0, 4))
        self.assertEqual(outcome.units, 6)
        self.assertEqual(outcome.roll, percentile(choose_tens([0, 4], bonus=1), 6))
        self.assertEqual(outcome.roll, 6)
        self.assertTrue(outcome.success)
        self.assertEqual(engine.campaign.entities["ada"].data["skills"]["Spot Hidden"], ADA_SHEET)
        self.assertEqual(engine.campaign.entities["bo"].data["skills"]["Spot Hidden"], BO_SHEET)

    def test_a_miss_does_not_succeed_and_the_other_sheet_is_not_read(self):
        engine = _investigators()
        engine.roller = FakeRoller([5, 8, 10])
        missed = engine.coc_check("ada", "Spot Hidden", bonus=1)
        self.assertEqual(missed.roll, 50)
        self.assertFalse(missed.success)
        self.assertEqual(engine.campaign.entities["ada"].data["skills"]["Spot Hidden"], ADA_SHEET)
        self.assertEqual(engine.campaign.entities["bo"].data["skills"]["Spot Hidden"], BO_SHEET)
        engine.roller = FakeRoller([5, 8, 10])
        made = engine.coc_check("bo", "Spot Hidden", bonus=1)
        self.assertEqual(made.roll, 50)
        self.assertTrue(made.success)
        self.assertEqual(engine.campaign.entities["ada"].data["skills"]["Spot Hidden"], ADA_SHEET)
        self.assertEqual(engine.campaign.entities["bo"].data["skills"]["Spot Hidden"], BO_SHEET)

    def test_a_penalty_keeps_the_higher_tens_digit(self):
        engine = _investigators()
        engine.roller = FakeRoller([2, 8, 1])
        outcome = engine.coc_check("ada", "Spot Hidden", penalty=1)
        self.assertEqual(outcome.roll, percentile(choose_tens([2, 8], penalty=1), 1))
        self.assertEqual(outcome.roll, 81)
        self.assertFalse(outcome.success)
        self.assertEqual(engine.campaign.entities["bo"].data["skills"]["Spot Hidden"], BO_SHEET)

    def test_the_procedure_reuses_roll_keep_and_a_branch_only_grants(self):
        doc = bonus_die_document(spot=SPOT)
        self.assertEqual(procedures.diagnose(doc), [])
        bonus = next(row for row in doc["procedures"] if row["id"] == "bonus_die")
        penalty = next(row for row in doc["procedures"] if row["id"] == "penalty_die")
        self.assertEqual(bonus["steps"][0]["keep"], "lowest")
        self.assertEqual(bonus["steps"][0]["count"], {"lit": 2})
        self.assertEqual(bonus["steps"][0]["zero"], 10)
        self.assertEqual(bonus["steps"][1]["as"], "units")
        self.assertEqual(penalty["steps"][0]["keep"], "highest")
        self.assertEqual(penalty["steps"][0]["zero"], 10)
        grant = next(
            step for step in bonus["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual([step["op"] for step in grant["then"]], ["adjust"])
        profile = {
            "id": "bonus-die", "name": "Bonus die", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "bonus_die"
        )
        self.assertEqual(stored["steps"][0]["op"], "roll")
        self.assertEqual(stored["steps"][0]["keep"], "lowest")

    def test_keep_without_a_zero_face_still_treats_ten_as_ten(self):
        plain = document([construct(
            "play", "Play",
            [
                {"op": "roll", "as": "die", "count": {"lit": 2}, "sides": 10,
                 "keep": "lowest", "mode": "sum"},
                {"op": "set", "name": "total", "type": "number",
                 "value": {"read": "die", "reading": "sum"}},
            ],
            outputs=[{"name": "total", "type": "number"}],
        )])
        kept = run(plain, "play", {}, force={"die": [10, 4]})
        self.assertEqual(kept["outputs"]["total"], 4)

    def test_the_zero_face_is_kept_when_it_helps_and_a_hundred_misses(self):
        doc = bonus_die_document(spot=SPOT)
        helped = run(doc, "bonus_die", {}, force={"tens": [10, 4], "units": [6]}, actor="ada")
        self.assertEqual(helped["outputs"]["total"], 6)
        self.assertTrue(helped["outputs"]["success"])
        self.assertEqual(helped["outputs"]["found"], 1)
        blank = run(doc, "bonus_die", {}, force={"tens": [10, 10], "units": [10]}, actor="ada")
        self.assertEqual(blank["outputs"]["total"], 100)
        self.assertFalse(blank["outputs"]["success"])
        self.assertEqual(blank["outputs"]["found"], 0)
        hurt = run(doc, "penalty_die", {}, force={"tens": [10, 4], "units": [6]}, actor="ada")
        self.assertEqual(hurt["outputs"]["total"], 46)
        self.assertFalse(hurt["outputs"]["success"])
        self.assertEqual(hurt["outputs"]["found"], 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor, action):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


def _skill(engine, actor):
    return engine.campaign.entities[actor].data["skills"]["Spot Hidden"]


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustBonusDie(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = bonus_die_document(spot=SPOT)
        systems.save_profile({
            "id": "bonus-die", "name": "Bonus die", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Cellar", "ruleset": "bonus-die",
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

    def test_a_new_campaign_keeps_the_helpful_tens_digit_and_leaves_the_other_seat(self):
        engine = self._open("bonus-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada", "bonus_die")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "spot"), SPOT)
                self.assertEqual(_current(engine, "bo", "spot"), SPOT)
                self.assertEqual(_current(engine, "ada", "found"), 0)
                self.assertEqual(_current(engine, "bo", "found"), 0)
                self.assertEqual(_skill(engine, "ada"), ADA_SHEET)
                self.assertEqual(_skill(engine, "bo"), BO_SHEET)

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "bonus_die",
                         "target": "ada", "command_id": "bonus-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])

                # Seed 7: 6, 3, 7 keeps 3. 37 is over 25 and under Bo's sheet of 95.
                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "bonus_die",
                     "command_id": "bonus-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual([roll.dice[0] for roll in engine.roller.history], [6, 3, 7])
                self.assertEqual(_current(engine, "ada", "shown"), 37)
                self.assertEqual(_current(engine, "ada", "found"), 0)
                self.assertEqual(_current(engine, "ada", "spot"), SPOT)
                self.assertEqual(_current(engine, "bo", "shown"), 0)
                self.assertEqual(_current(engine, "bo", "found"), 0)
                self.assertEqual(_skill(engine, "ada"), ADA_SHEET)
                self.assertEqual(_skill(engine, "bo"), BO_SHEET)

                # 1 and 2, units 9. The higher tens digit is 29, still a miss.
                # The lower digit would have been 19 and would have granted.
                hurt = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "penalty_die",
                     "command_id": "penalty-miss"},
                    engine,
                )
                self.assertFalse(hurt["hit"])
                self.assertEqual(_current(engine, "bo", "shown"), 29)
                self.assertEqual(_current(engine, "bo", "found"), 0)
                self.assertEqual(_current(engine, "bo", "spot"), SPOT)
                self.assertEqual(_current(engine, "ada", "shown"), 37)
                self.assertEqual(_current(engine, "ada", "found"), 0)
                self.assertEqual(_skill(engine, "bo"), BO_SHEET)

                # 2 and 6, units 10. The zero face makes 20, which Ada's sheet of
                # 15 would refuse and this seat's rating of 25 grants.
                helped = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "bonus_die",
                     "command_id": "bonus-hit"},
                    engine,
                )
                self.assertTrue(helped["hit"])
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history[6:]],
                    [2, 6, 10],
                )
                self.assertEqual(_current(engine, "ada", "shown"), 20)
                self.assertEqual(_current(engine, "ada", "found"), 1)
                self.assertEqual(_current(engine, "ada", "spot"), SPOT)
                self.assertEqual(_current(engine, "bo", "shown"), 29)
                self.assertEqual(_current(engine, "bo", "found"), 0)
                self.assertEqual(_current(engine, "bo", "spot"), SPOT)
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
        self.assertEqual(_current(restored, "ada", "shown"), 20)
        self.assertEqual(_current(restored, "ada", "found"), 1)
        self.assertEqual(_current(restored, "bo", "shown"), 29)
        self.assertEqual(_current(restored, "bo", "found"), 0)
        self.assertEqual(_skill(restored, "ada"), ADA_SHEET)
        self.assertEqual(_skill(restored, "bo"), BO_SHEET)
        self.assertEqual(systems.resolve_runtime("coc7"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("brp"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("bonus-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([9, 8, 5, 10, 4, 6])
        self.assertFalse(_offer(engine, "ada", "bonus_die")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "bonus_die"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "shown"), 85)
        self.assertEqual(_current(engine, "ada", "found"), 0)
        self.assertEqual(_current(engine, "bo", "shown"), 0)
        self.assertEqual(_current(engine, "bo", "found"), 0)
        helped = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "bonus_die"},
            engine,
        )
        self.assertTrue(helped["hit"])
        self.assertEqual(_current(engine, "ada", "shown"), 6)
        self.assertEqual(_current(engine, "ada", "found"), 1)
        self.assertEqual(_current(engine, "bo", "found"), 0)
        self.assertEqual(_skill(engine, "ada"), ADA_SHEET)
        self.assertEqual(_skill(engine, "bo"), BO_SHEET)
        self.assertEqual(systems.resolve_runtime("coc7"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("brp"), {"kind": "builtin"})
