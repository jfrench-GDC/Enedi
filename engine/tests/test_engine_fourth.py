"""4th-edition line: pure procedures + live system_check dispatch."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario
from dmcore.systems import profile_for
from tests._util import FakeRoller

FIX = os.path.join(
    os.path.dirname(__file__), "python_games", "scenarios", "fixtures", "fourth_minimal.yaml",
)


class TestFourthPure(unittest.TestCase):
    def test_attack_bonus_adds_half_level(self):
        self.assertEqual(engines.fourth.half_level(5), 2)
        self.assertEqual(engines.fourth.attack_bonus(4, level=5), 6)

    def test_attack_hit_miss_critical(self):
        hit = engines.fourth.attack(12, 5, 15)
        self.assertTrue(hit.success)
        self.assertEqual(hit.level, "hit")
        miss = engines.fourth.attack(8, 5, 15)
        self.assertFalse(miss.success)
        self.assertEqual(miss.level, "miss")
        fumble = engines.fourth.attack(1, 20, 10)
        self.assertFalse(fumble.success)
        self.assertEqual(fumble.level, "miss")
        crit = engines.fourth.attack(20, 0, 15)
        self.assertTrue(crit.success)
        self.assertEqual(crit.level, "critical")

    def test_skill_vs_dc(self):
        ok = engines.fourth.skill(14, 3, 15)
        self.assertTrue(ok.success)
        self.assertEqual(ok.level, "success")
        no = engines.fourth.skill(10, 2, 15)
        self.assertFalse(no.success)

    def test_degrees_ladder(self):
        self.assertEqual(engines.fourth.degree(10), "critical")
        self.assertEqual(engines.fourth.degree(0), "success")
        self.assertEqual(engines.fourth.degree(-1), "fail")
        self.assertEqual(engines.fourth.degree(-10), "critical-fail")
        out = engines.fourth.skill(18, 5, 15, degrees=True)  # margin 8
        self.assertEqual(out.level, "success")
        crit = engines.fourth.attack(18, 7, 15, degrees=True)  # margin 10
        self.assertEqual(crit.level, "critical")

    def test_hit_miss_effect(self):
        landed = engines.fourth.hit_miss_effect(
            "hit", hit="3d8 damage", miss="half damage", effect="slide 1")
        self.assertTrue(landed["hit"])
        self.assertIn("slide 1", landed["lines"])
        self.assertIn("3d8 damage", landed["lines"])
        whiff = engines.fourth.hit_miss_effect(
            "miss", hit="3d8 damage", miss="half damage", effect="slide 1")
        self.assertTrue(whiff["miss"])
        self.assertIn("half damage", whiff["lines"])

    def test_draw_steel_and_trespasser(self):
        low = engines.fourth.draw_steel(9)
        self.assertEqual(low.level, "low")
        mid = engines.fourth.draw_steel(14)
        self.assertEqual(mid.level, "mid")
        high = engines.fourth.draw_steel(17)
        self.assertEqual(high.level, "high")
        spark = engines.fourth.trespasser(12)
        self.assertEqual(spark.detail["sparks"], 2)
        shadow = engines.fourth.trespasser(-7)
        self.assertEqual(shadow.detail["shadows"], 1)

    def test_surge_and_bloodied(self):
        self.assertTrue(engines.fourth.bloodied(12, 24))
        self.assertFalse(engines.fourth.bloodied(13, 24))
        self.assertEqual(engines.fourth.surge_heal(24), 6)
        spent = engines.fourth.spend_surge(10, 24, 2)
        self.assertTrue(spent.success)
        self.assertEqual(spent.detail["hp"], 16)
        self.assertEqual(spent.detail["surges"], 1)
        empty = engines.fourth.spend_surge(10, 24, 0)
        self.assertFalse(empty.success)

    def test_turn_and_skill_challenge(self):
        budget = engines.fourth.turn_budget("4e")
        self.assertIn("standard", budget["actions"])
        pf = engines.fourth.turn_budget("pf2e")
        self.assertEqual(len(pf["actions"]), 3)
        clock = engines.fourth.skill_challenge(4, 1, need=4)
        self.assertEqual(clock.level, "complete")
        failed = engines.fourth.skill_challenge(2, 3, need=6)
        self.assertEqual(failed.level, "failed")


class TestFourthDispatch(unittest.TestCase):
    def test_profile_rhsp(self):
        p = profile_for("fourth")
        self.assertTrue(p["engine"])
        self.assertTrue(p["hands"])
        self.assertEqual(p["rail"]["play"], "Powers")
        self.assertEqual(p["rail"]["hands"], "Surges")

    def test_system_check_skill(self):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "fourth", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "pc", "name": "Hero",
                "skills": {"Athletics": 5}, "hp": 24, "max_hp": 24,
            }],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller([14])
        out = eng.system_check("pc", "Athletics", dc=15)
        self.assertTrue(out.success)
        self.assertEqual(out.total, 19)

    def test_system_check_attack_and_degrees(self):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "fourth", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "pc", "name": "Hero",
                "skills": {"Melee": 6}, "hp": 24, "max_hp": 24,
            }],
        })
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller([12])
        hit = eng.system_check("pc", "Melee", difficulty="attack", dc=16)
        self.assertTrue(hit.success)
        self.assertEqual(hit.level, "hit")
        eng.roller = FakeRoller([19])
        # 19+6=25 vs 15 → margin 10 → critical success under PF2e degrees
        deg = eng.system_check("pc", "Melee", difficulty="degrees", dc=15)
        self.assertEqual(deg.level, "critical")
        self.assertTrue(deg.success)


class TestFourthFixture(unittest.TestCase):
    def test_minimal_fixture(self):
        from dmcore.scenario import load_scenario
        sc = load_scenario(FIX)
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller([15])
        out = eng.system_check("pc", "Athletics", dc=15)
        self.assertTrue(out.success)


if __name__ == "__main__":
    unittest.main()
