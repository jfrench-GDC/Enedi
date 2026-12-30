"""Forged in the Dark pure procedures and Engine.system_check wiring."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from tests._util import FakeRoller

FITD = engines.fitd
FIXTURE = os.path.join(
    os.path.dirname(__file__), "python_games", "scenarios", "fixtures", "fitd_minimal.yaml",
)


class TestFitdPure(unittest.TestCase):
    def test_action_critical_partial_failure_zero_dice(self):
        crit = FITD.action_roll([6, 6, 2], rating=3)
        self.assertEqual(crit.level, "critical")
        self.assertEqual(crit.detail["clock_ticks"], 3)  # standard + critical bump

        partial = FITD.action_roll([4, 2], rating=2, position="risky", effect="limited")
        self.assertEqual(partial.level, "partial")
        self.assertEqual(partial.detail["clock_ticks"], 1)

        fail = FITD.action_roll([3, 1], rating=2)
        self.assertEqual(fail.level, "failure")
        self.assertFalse(fail.success)

        zero = FITD.action_roll([5, 2], rating=0)
        self.assertEqual(zero.natural, 2)  # keep lowest
        self.assertEqual(zero.level, "failure")
        self.assertTrue(zero.detail["zero_dice"])
        zero_ok = FITD.action_roll([5, 6], rating=0)
        self.assertEqual(zero_ok.natural, 5)
        self.assertEqual(zero_ok.level, "partial")

    def test_extra_dice_avoids_zero_pool(self):
        out = FITD.action_roll([6], rating=0, extra_dice=1)
        self.assertFalse(out.detail["zero_dice"])
        self.assertEqual(out.level, "success")

    def test_resistance_stress_and_critical_clear(self):
        resist = FITD.resistance_roll([4], rating=1)
        self.assertEqual(resist.detail["stress"], 2)
        self.assertEqual(resist.detail["clear"], 0)

        crit = FITD.resistance_roll([6, 6], rating=2)
        self.assertTrue(crit.detail["critical"])
        self.assertEqual(crit.detail["stress"], 0)
        self.assertEqual(crit.detail["clear"], 1)

    def test_fortune_roll(self):
        out = FITD.fortune_roll([6, 3, 1])
        self.assertEqual(out.difficulty, "fortune")
        self.assertEqual(out.level, "success")
        zero = FITD.fortune_roll([2, 5], zero_dice=True)
        self.assertEqual(zero.natural, 2)
        self.assertEqual(zero.level, "failure")

    def test_stress_cost_and_apply(self):
        self.assertEqual(FITD.stress_cost("push"), 2)
        self.assertEqual(FITD.stress_cost("assist"), 1)
        self.assertEqual(FITD.stress_cost("resist"), -1)

        filled = FITD.apply_stress(8, 2, trauma=0)
        self.assertEqual(filled["stress"], 0)
        self.assertEqual(filled["trauma"], 1)
        self.assertTrue(filled["taken_out"])

        cleared = FITD.apply_stress(3, -1)
        self.assertEqual(cleared["stress"], 2)
        self.assertEqual(cleared["cleared"], 1)

        retired = FITD.apply_stress(9, 1, trauma=3)
        self.assertTrue(retired["retired"])
        self.assertEqual(retired["trauma"], 4)

    def test_harm_levels(self):
        self.assertEqual(FITD.harm_level(1)["penalty"], "lessen_effect")
        self.assertEqual(FITD.harm_level(2)["penalty"], "minus_die")
        self.assertEqual(FITD.harm_level(3)["penalty"], "need_help")
        self.assertTrue(FITD.harm_level(4)["fatal"])

    def test_clock_ticks_and_progress(self):
        self.assertEqual(FITD.clock_ticks("limited"), 1)
        self.assertEqual(FITD.clock_ticks("standard"), 2)
        self.assertEqual(FITD.clock_ticks("great"), 3)
        self.assertEqual(FITD.clock_ticks("great", critical=True), 4)
        prog = FITD.tick_clock(4, 6, "standard")
        self.assertEqual(prog["filled"], 6)
        self.assertTrue(prog["full"])

    def test_attribute_from_actions(self):
        actions = {
            "Hunt": 1, "Study": 2, "Survey": 0, "Tinker": 1,  # Insight: 3
            "Prowl": 2, "Finesse": 0, "Skirmish": 1, "Wreck": 0,  # Prowess: 2
            "Sway": 1,  # Resolve: 1
        }
        self.assertEqual(FITD.attribute_from_actions(actions, "Insight"), 3)
        self.assertEqual(FITD.attribute_from_actions(actions, "Prowess"), 2)
        self.assertEqual(FITD.attribute_from_actions(actions, "Resolve"), 1)
        self.assertEqual(FITD.attribute_from_actions(actions, "insight"), 3)

    def test_bargain_xp_heat(self):
        bargain = FITD.devils_bargain()
        self.assertEqual(bargain["extra_dice"], 1)
        self.assertTrue(bargain["complication"])
        self.assertEqual(FITD.xp_mark(position="desperate"), 1)
        self.assertEqual(FITD.xp_mark(position="risky"), 0)
        self.assertEqual(FITD.xp_mark(position="risky", session_trigger=True), 1)
        heat = FITD.heat_track(8, 2)
        self.assertEqual(heat["wanted"], 1)
        self.assertEqual(heat["heat"], 1)


class TestFitdDispatch(unittest.TestCase):
    def _eng(self, party, roller):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "fitd", "starting_location": "alley",
            "locations": [{"id": "alley", "name": "Alley"}],
            "objectives": [{"name": "Cut in"}],
            "party": [party],
        })
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller(roller)
        return eng

    def test_system_check_action_roll(self):
        eng = self._eng({
            "id": "pc", "name": "Scout",
            "actions": {"Prowl": 2}, "hp": 9, "max_hp": 9,
        }, [6, 4])
        out = eng.system_check("pc", "Prowl")
        self.assertTrue(out.success)
        self.assertEqual(out.level, "success")
        self.assertEqual(out.detail["position"], "risky")

    def test_system_check_resist_from_attribute(self):
        eng = self._eng({
            "id": "pc", "name": "Scout",
            "actions": {"Prowl": 2, "Finesse": 1, "Skirmish": 0, "Wreck": 0},
            "hp": 9, "max_hp": 9, "stress": 2, "max_stress": 9,
        }, [5, 3])  # Prowess = 2
        out = eng.system_check("pc", "Prowess", difficulty="resist")
        self.assertEqual(out.detail["rating"], 2)
        self.assertEqual(out.detail["stress"], 1)  # 6 - 5

    def test_system_check_fortune_and_bargain_bonus(self):
        eng = self._eng({
            "id": "pc", "name": "Scout",
            "actions": {"Prowl": 1}, "hp": 9, "max_hp": 9,
        }, [6, 4])
        fortune = eng.system_check("pc", "Prowl", difficulty="fortune", pool=2)
        self.assertEqual(fortune.difficulty, "fortune")
        self.assertEqual(fortune.level, "success")

        eng.roller = FakeRoller([6, 6])
        bargained = eng.system_check(
            "pc", "Prowl", bonus=1, position="desperate", effect="great")
        self.assertEqual(bargained.detail["extra_dice"], 1)
        self.assertEqual(bargained.detail["xp"], 1)
        self.assertEqual(bargained.level, "critical")
        self.assertEqual(bargained.detail["clock_ticks"], 4)  # great + critical


class TestFitdFixture(unittest.TestCase):
    def test_minimal_fixture_validates_and_rolls(self):
        sc = load_scenario(FIXTURE)
        self.assertEqual(sc.validate(), [], sc.validate())
        self.assertEqual(sc.ruleset, "fitd")
        eng = Engine(sc.build_campaign("fitd-min"))
        eng.roller = FakeRoller([6, 5])
        out = eng.system_check("pc", "Prowl", position="risky", effect="standard")
        self.assertTrue(out.success)
        self.assertEqual(out.level, "success")


if __name__ == "__main__":
    unittest.main()
