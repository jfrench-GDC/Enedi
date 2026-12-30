"""Index Card RPG engine: room target, effort, hearts, timers, distance."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from tests._util import FakeRoller

FIX = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "fixtures", "icrpg_minimal.yaml")


class TestAttempt(unittest.TestCase):
    def test_meets_room_target(self):
        out = engines.icrpg.attempt(10, 3, 12)
        self.assertTrue(out.success)
        self.assertEqual(out.total, 13)
        self.assertEqual(out.difficulty, 12)
        self.assertEqual(out.level, "success")

    def test_easy_and_hard_shift_target_by_three(self):
        easy = engines.icrpg.attempt(8, 2, 12, easy=True)
        self.assertTrue(easy.success)
        self.assertEqual(easy.difficulty, 9)
        hard = engines.icrpg.attempt(10, 2, 12, hard=True)
        self.assertFalse(hard.success)
        self.assertEqual(hard.difficulty, 15)

    def test_natural_20_is_critical_and_flags_ultimate(self):
        out = engines.icrpg.attempt(20, 0, 18)
        self.assertTrue(out.success)
        self.assertEqual(out.level, "critical")
        self.assertTrue(out.detail["ultimate"])


class TestEffort(unittest.TestCase):
    def test_effort_sums_die_and_bonus(self):
        out = engines.icrpg.effort(5, 2)
        self.assertEqual(out.total, 7)
        self.assertEqual(out.level, "effort")
        self.assertEqual(out.detail["effort"], 7)

    def test_ultimate_adds_second_die(self):
        out = engines.icrpg.effort(4, 1, ultimate=True, ultimate_die=9)
        self.assertEqual(out.total, 14)
        self.assertEqual(out.level, "ultimate")
        self.assertTrue(out.detail["ultimate"])


class TestHearts(unittest.TestCase):
    def test_heart_is_ten_hp(self):
        self.assertEqual(engines.icrpg.hearts_to_hp(2), 20)
        self.assertEqual(engines.icrpg.hp_to_hearts(10), 1)
        self.assertEqual(engines.icrpg.hp_to_hearts(11), 2)

    def test_wear_reduces_hp_and_marks_dying_at_zero(self):
        hurt = engines.icrpg.wear(10, 4)
        self.assertTrue(hurt.success)
        self.assertEqual(hurt.total, 6)
        self.assertEqual(hurt.level, "hurt")
        dead = engines.icrpg.wear(3, 5)
        self.assertFalse(dead.success)
        self.assertEqual(dead.level, "dying")
        self.assertTrue(dead.detail["dying"])

    def test_dying_rounds_from_d6(self):
        out = engines.icrpg.dying(4)
        self.assertEqual(out.detail["rounds"], 4)
        self.assertEqual(out.level, "dying")


class TestTimer(unittest.TestCase):
    def test_timer_sets_remaining_from_d4(self):
        out = engines.icrpg.timer(3)
        self.assertEqual(out.detail["remaining"], 3)
        self.assertFalse(out.detail["happens"])

    def test_tick_counts_down_and_fires_at_zero(self):
        mid = engines.icrpg.tick(2)
        self.assertEqual(mid.detail["remaining"], 1)
        self.assertEqual(mid.level, "tick")
        done = engines.icrpg.tick(1)
        self.assertTrue(done.detail["happens"])
        self.assertEqual(done.level, "happens")


class TestDistanceAndTurn(unittest.TestCase):
    def test_distance_bands(self):
        self.assertEqual(engines.icrpg.distance("Close").level, "close")
        self.assertEqual(engines.icrpg.distance("FAR").level, "far")
        self.assertEqual(engines.icrpg.distance("weird").level, "near")

    def test_turn_near_and_act_or_far_only(self):
        near = engines.icrpg.turn_move("near", act=True)
        self.assertTrue(near.success)
        self.assertTrue(near.detail["act"])
        far_act = engines.icrpg.turn_move("far", act=True)
        self.assertFalse(far_act.success)
        self.assertFalse(far_act.detail["act"])
        far = engines.icrpg.turn_move("far", act=False)
        self.assertTrue(far.success)


class TestSystemCheck(unittest.TestCase):
    def _eng(self, roller):
        sc = load_scenario(FIX)
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("icrpg-c"))
        eng.roller = FakeRoller(roller)
        return eng

    def test_attempt_against_room_target(self):
        eng = self._eng([14])
        out = eng.system_check("pc", "DEX", dc=12)
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 14)
        self.assertEqual(out.total, 17)

    def test_easy_hard_and_effort_paths(self):
        eng = self._eng([10])
        easy = eng.system_check("pc", "STR", dc=12, difficulty="easy")
        self.assertTrue(easy.success)
        self.assertEqual(easy.difficulty, 9)

        eng = self._eng([5])
        hard = eng.system_check("pc", "STR", dc=12, difficulty="hard")
        self.assertFalse(hard.success)
        self.assertEqual(hard.difficulty, 15)

        eng = self._eng([4])
        effort = eng.system_check("pc", "Weapons", difficulty="effort")
        self.assertEqual(effort.level, "effort")
        self.assertEqual(effort.total, 4)

        eng = self._eng([3, 11])
        ult = eng.system_check("pc", "Basic", difficulty="ultimate")
        self.assertEqual(ult.level, "ultimate")
        self.assertEqual(ult.total, 14)


class TestFixture(unittest.TestCase):
    def test_minimal_fixture_validates_and_builds(self):
        sc = load_scenario(FIX)
        self.assertEqual(sc.ruleset, "icrpg")
        self.assertEqual(sc.validate(), [])
        camp = sc.build_campaign("c")
        pc = camp.entities["pc"]
        self.assertEqual(pc.data["stats"]["DEX"], 3)
        self.assertEqual(pc.data["effort"]["Weapons"], 6)


if __name__ == "__main__":
    unittest.main()
