"""Basic Roleplaying / Call of Cthulhu engine completeness."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.coc import (
    act_order,
    damage_bonus,
    defence,
    grade,
    indefinite_insanity,
    meets,
    opposed,
    skill_tick_check,
    skill_tick_gain,
    temporary_insanity,
    threshold,
)
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from tests._util import FakeRoller


class TestPureProcedures(unittest.TestCase):
    def test_levels_and_thresholds(self):
        self.assertEqual(grade(50, 50), "regular")
        self.assertEqual(grade(25, 50), "hard")
        self.assertEqual(grade(10, 50), "extreme")
        self.assertEqual(grade(1, 50), "critical")
        self.assertEqual(threshold(55, "hard"), 27)
        self.assertTrue(meets("hard", "regular"))
        out = engines.brp.resolve(24, 55, difficulty="regular", tens=(2,), units=4)
        self.assertEqual(out.level, "hard")
        self.assertTrue(out.success)

    def test_opposed(self):
        self.assertEqual(opposed("hard", 40, 20, "regular", 70, 10), "a")
        self.assertEqual(opposed("regular", 65, 51, "regular", 55, 21), "a")
        self.assertEqual(opposed("regular", 50, 40, "regular", 50, 20), "b")
        self.assertEqual(opposed("regular", 50, 40, "regular", 50, 40), "tie")

    def test_damage_bonus(self):
        self.assertEqual(damage_bonus(60, 70), ("1d4", 1))
        self.assertEqual(damage_bonus(40, 50), ("0", 0))
        self.assertEqual(damage_bonus(20, 40), ("-2", -2))

    def test_sanity_loss_thresholds(self):
        self.assertFalse(temporary_insanity(4))
        self.assertTrue(temporary_insanity(5))
        self.assertTrue(temporary_insanity(12))
        # One fifth of 60 is 12; 12*5 == 60.
        self.assertFalse(indefinite_insanity(11, 60))
        self.assertTrue(indefinite_insanity(12, 60))
        self.assertTrue(indefinite_insanity(1, 0))

    def test_skill_tick(self):
        self.assertFalse(skill_tick_check(45, 45))
        self.assertTrue(skill_tick_check(46, 45))
        self.assertEqual(skill_tick_gain(7), 7)
        self.assertEqual(skill_tick_gain(0), 1)
        self.assertEqual(skill_tick_gain(99), 10)

    def test_dodge_and_fight_back(self):
        self.assertEqual(
            defence("regular", 50, 40, "hard", 40, 15, mode="dodge"),
            "defender",
        )
        self.assertEqual(
            defence("hard", 50, 20, "regular", 60, 30, mode="fight_back"),
            "attacker",
        )
        self.assertEqual(act_order([("a", 40), ("b", 70), ("c", 70)]), ["b", "c", "a"])


class TestEnginePaths(unittest.TestCase):
    def _eng(self, ruleset: str, faces):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": ruleset, "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Look"}],
            "party": [{
                "id": "pc", "name": "Investigator",
                "hp": 10, "max_hp": 10, "sanity": 60, "luck": 50,
                "skills": {"Spot Hidden": 55},
                "characteristics": {"STR": 50, "SIZ": 55, "DEX": 60, "INT": 65},
            }],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller(faces)
        return eng

    def test_system_check_coc7(self):
        eng = self._eng("coc7", [2, 4])  # tens 2, units 4 → 24 hard
        out = eng.system_check("pc", "Spot Hidden", difficulty="regular")
        self.assertEqual(out.roll, 24)
        self.assertEqual(out.level, "hard")
        self.assertTrue(out.success)

    def test_system_check_brp(self):
        eng = self._eng("brp", [5, 0])  # tens 5, units 0 → 50 regular
        out = eng.system_check("pc", "Spot Hidden")
        self.assertEqual(out.roll, 50)
        self.assertEqual(out.level, "regular")
        self.assertTrue(out.success)

    def test_fixture_validates_and_rolls(self):
        path = os.path.join(
            os.path.dirname(__file__), "python_games", "scenarios", "fixtures", "brp_minimal.yaml",
        )
        sc = load_scenario(path)
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("fix"))
        eng.roller = FakeRoller([2, 4])
        out = eng.system_check("pc", "Spot Hidden")
        self.assertTrue(out.success)
        self.assertEqual(out.level, "hard")


if __name__ == "__main__":
    unittest.main()
