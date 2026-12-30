"""5th edition engine: pure procedures + live system_check path."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from tests._util import FakeRoller

HERE = os.path.dirname(__file__)
FIXTURE = os.path.join(HERE, "python_games", "scenarios", "fixtures", "fifth_minimal.yaml")


class TestFifthPure(unittest.TestCase):
    def test_ability_mod(self):
        self.assertEqual(engines.fifth.ability_mod(10), 0)
        self.assertEqual(engines.fifth.ability_mod(16), 3)
        self.assertEqual(engines.fifth.ability_mod(8), -1)

    def test_proficiency_bonus(self):
        self.assertEqual(engines.fifth.proficiency_bonus(1), 2)
        self.assertEqual(engines.fifth.proficiency_bonus(5), 3)
        self.assertEqual(engines.fifth.proficiency_bonus(17), 6)

    def test_check_vs_dc(self):
        ok = engines.fifth.check(12, 3, 15)
        self.assertTrue(ok.success)
        self.assertEqual(ok.total, 15)
        miss = engines.fifth.check(10, 2, 15)
        self.assertFalse(miss.success)

    def test_advantage_and_disadvantage(self):
        adv = engines.fifth.check(8, 3, 15, advantage=True, other=17)
        self.assertTrue(adv.success)
        self.assertEqual(adv.natural, 17)
        dis = engines.fifth.check(18, 3, 15, disadvantage=True, other=5)
        self.assertFalse(dis.success)
        self.assertEqual(dis.natural, 5)
        cancel = engines.fifth.check(8, 3, 15, advantage=True, disadvantage=True, other=17)
        self.assertFalse(cancel.success)
        self.assertEqual(cancel.natural, 8)

    def test_attack_crit_and_fumble(self):
        crit = engines.fifth.attack(20, 0, 25)
        self.assertTrue(crit.success)
        self.assertEqual(crit.level, "critical")
        self.assertTrue(crit.detail["critical"])
        fumble = engines.fifth.attack(1, 10, 10)
        self.assertFalse(fumble.success)
        self.assertEqual(fumble.level, "fumble")
        hit = engines.fifth.attack(14, 5, 18)
        self.assertTrue(hit.success)
        self.assertEqual(hit.level, "hit")

    def test_damage_critical_doubles_dice(self):
        normal = engines.fifth.damage(6, modifier=3)
        self.assertEqual(normal.total, 9)
        crit = engines.fifth.damage(6, modifier=3, critical=True)
        self.assertEqual(crit.total, 15)
        self.assertEqual(crit.level, "critical")

    def test_death_save(self):
        self.assertEqual(engines.fifth.death_save(20).level, "revive")
        self.assertEqual(engines.fifth.death_save(10).level, "success")
        self.assertEqual(engines.fifth.death_save(9).level, "fail")
        self.assertEqual(engines.fifth.death_save(1).level, "critical-fail")
        self.assertEqual(engines.fifth.death_save(1).detail["failures"], 2)

    def test_concentration(self):
        # 22 damage → DC 11; 8+3=11 holds
        hold = engines.fifth.concentration(8, 3, 22)
        self.assertTrue(hold.success)
        self.assertEqual(hold.level, "hold")
        self.assertEqual(hold.difficulty, 11)
        # floor DC 10 on light hits
        light = engines.fifth.concentration(9, 0, 4)
        self.assertEqual(light.difficulty, 10)
        broken = engines.fifth.concentration(5, 0, 30)
        self.assertFalse(broken.success)
        self.assertEqual(broken.level, "break")
        self.assertEqual(broken.difficulty, 15)


class TestFifthDispatch(unittest.TestCase):
    def _eng(self, roller):
        sc = load_scenario(FIXTURE)
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("fifth-test"))
        eng.roller = FakeRoller(roller)
        return eng

    def test_fixture_validates_and_check(self):
        eng = self._eng([14])  # 14 + Perception 5 = 19 vs DC 15
        out = eng.system_check("pc", "Perception", dc=15)
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 14)
        self.assertEqual(out.total, 19)

    def test_advantage_via_bonus(self):
        eng = self._eng([8, 17])  # keep 17 + 5 = 22
        out = eng.system_check("pc", "Perception", dc=15, bonus=1)
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 17)

    def test_named_difficulty(self):
        eng = self._eng([10])  # 10 + 5 = 15 vs medium 15
        out = eng.system_check("pc", "Perception", difficulty="medium")
        self.assertTrue(out.success)
        self.assertEqual(out.difficulty, 15)

    def test_attack_path(self):
        eng = self._eng([20])
        out = eng.system_check("pc", "Attack", difficulty="attack", dc=18)
        self.assertTrue(out.success)
        self.assertEqual(out.level, "critical")

    def test_death_save_path(self):
        eng = self._eng([1])
        out = eng.system_check("pc", "CON", difficulty="death")
        self.assertEqual(out.level, "critical-fail")

    def test_concentration_path(self):
        eng = self._eng([8])  # 8 + CON 3 = 11 vs DC max(10, 22//2)=11
        out = eng.system_check("pc", "CON", difficulty="concentration", dc=22)
        self.assertTrue(out.success)
        self.assertEqual(out.level, "hold")

    def test_inline_scenario_party(self):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "fifth", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "pc", "name": "Hero",
                "skills": {"Athletics": 4}, "hp": 8, "max_hp": 8,
            }],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller([15])
        out = eng.system_check("pc", "Athletics", dc=12)
        self.assertTrue(out.success)


if __name__ == "__main__":
    unittest.main()
