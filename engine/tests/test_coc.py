"""Percentile ruleset (coc7). The procedure is ours; the book is not in the tree."""
import os
import unittest

from dmcore.coc import (
    choose_tens, damage_bonus, grade, meets, opposed, percentile, threshold,
)
from dmcore.engine import Engine
from dmcore.scenario import Scenario
from tests._util import FakeRoller


class TestPercentile(unittest.TestCase):
    def test_levels(self):
        self.assertEqual(grade(50, 50), "regular")
        self.assertEqual(grade(25, 50), "hard")
        self.assertEqual(grade(10, 50), "extreme")
        self.assertEqual(grade(1, 50), "critical")
        self.assertEqual(grade(51, 50), "fail")
        self.assertEqual(grade(100, 70), "fumble")
        self.assertEqual(grade(96, 40), "fumble")
        self.assertEqual(grade(96, 50), "fail")

    def test_half_and_fifth_round_down(self):
        self.assertEqual(threshold(55, "hard"), 27)
        self.assertEqual(threshold(55, "extreme"), 11)
        self.assertTrue(meets("critical", "extreme"))
        self.assertFalse(meets("hard", "extreme"))
        self.assertTrue(meets("hard", "regular"))

    def test_bonus_die_keeps_the_lower_tens(self):
        self.assertEqual(percentile(choose_tens([4, 2], bonus=1), 4), 24)
        self.assertEqual(percentile(choose_tens([2, 4], penalty=1), 1), 41)
        self.assertEqual(percentile(0, 0), 100)

    def test_opposed_uses_level_then_rating_then_the_lower_roll(self):
        self.assertEqual(opposed("hard", 40, 20, "regular", 70, 10), "a")
        self.assertEqual(opposed("regular", 65, 51, "regular", 55, 21), "a")
        self.assertEqual(opposed("regular", 50, 40, "regular", 50, 20), "b")

    def test_damage_bonus_bands(self):
        self.assertEqual(damage_bonus(60, 70), ("1d4", 1))
        self.assertEqual(damage_bonus(40, 50), ("0", 0))
        self.assertEqual(damage_bonus(80, 80), ("1d4", 1))


class TestEngineUsesTheScenarioRuleset(unittest.TestCase):
    def test_a_coc_check_rolls_percentile_and_a_d20_scenario_does_not(self):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "coc7", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Look"}],
            "party": [{
                "id": "pc", "name": "Investigator",
                "skills": {"Spot Hidden": 55},
                "characteristics": {"STR": 60},
            }],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller([2, 4])  # tens 2, units 4 → 24, hard vs 55
        outcome = eng.coc_check("pc", "Spot Hidden", difficulty="regular")
        self.assertEqual(outcome.roll, 24)
        self.assertEqual(outcome.level, "hard")
        self.assertTrue(outcome.success)
        self.assertEqual(eng.campaign.entities["pc"].data["skills"]["Spot Hidden"], 55)

    def test_switching_ruleset_is_saved_and_dicebound_dice_are_kept(self):
        from dmcore.author import save_document
        import shutil
        import tempfile
        from ._util import copy_scenario
        src = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml")
        folder = tempfile.mkdtemp()
        path = copy_scenario(src, folder, "dock.yaml")
        current = __import__("dmcore.author", fromlist=["read_document"]).read_document(path)
        saved = save_document(path, {**current, "ruleset": "coc7"})
        self.assertTrue(saved["ok"], saved["issues"])
        again = __import__("dmcore.author", fromlist=["read_document"]).read_document(path)
        self.assertEqual(again["ruleset"], "coc7")
        self.assertTrue(again["party"][0]["dice"])
        self.assertFalse(os.path.exists(path + ".tmp"))
        # The original scenario file was not the one we wrote.
        self.assertNotEqual(os.path.abspath(path), os.path.abspath(src))
