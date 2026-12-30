"""d20 System pure procedures and Engine.system_check dispatch."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from tests._util import FakeRoller

FIX = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "fixtures", "d20_minimal.yaml")


class TestD20Pure(unittest.TestCase):
    def test_check_pass_and_fail(self):
        ok = engines.d20sys.check(12, 5, 15)
        self.assertTrue(ok.success)
        self.assertEqual(ok.total, 17)
        self.assertEqual(ok.margin, 2)
        miss = engines.d20sys.check(8, 2, 15)
        self.assertFalse(miss.success)
        self.assertEqual(miss.level, "fail")

    def test_save(self):
        out = engines.d20sys.save(14, 3, 15)
        self.assertTrue(out.success)
        self.assertEqual(out.total, 17)

    def test_attack_hit_miss_fumble(self):
        hit = engines.d20sys.attack(12, 5, 16)
        self.assertTrue(hit.success)
        self.assertEqual(hit.level, "hit")
        miss = engines.d20sys.attack(5, 2, 16)
        self.assertFalse(miss.success)
        self.assertEqual(miss.level, "miss")
        fumble = engines.d20sys.attack(1, 10, 10)
        self.assertFalse(fumble.success)
        self.assertEqual(fumble.level, "fumble")

    def test_attack_threat_needs_confirm(self):
        threat = engines.d20sys.attack(20, 2, 18)
        self.assertTrue(threat.success)
        self.assertEqual(threat.level, "threat")
        self.assertTrue(threat.detail["threat"])
        self.assertFalse(threat.detail["critical"])

    def test_confirm_and_attack_with_confirm(self):
        yes = engines.d20sys.confirm(15, 3, 16)
        self.assertTrue(yes.success)
        self.assertEqual(yes.level, "critical")
        no = engines.d20sys.confirm(5, 3, 16)
        self.assertFalse(no.success)
        crit = engines.d20sys.attack(20, 3, 16, confirm=15)
        self.assertEqual(crit.level, "critical")
        self.assertTrue(crit.detail["critical"])
        soft = engines.d20sys.attack(20, 3, 16, confirm=5)
        self.assertEqual(soft.level, "hit")
        self.assertFalse(soft.detail["critical"])

    def test_take10_take20(self):
        t10 = engines.d20sys.take10(4, 14)
        self.assertTrue(t10.success)
        self.assertEqual(t10.natural, 10)
        self.assertEqual(t10.total, 14)
        t20 = engines.d20sys.take20(2, 15)
        self.assertTrue(t20.success)
        self.assertEqual(t20.natural, 20)
        self.assertEqual(engines.d20sys.take(10, 4, 14).total, 14)

    def test_damage_and_crit_multiply(self):
        base = engines.d20sys.damage(6, 2)
        self.assertEqual(base.total, 8)
        crit = engines.d20sys.damage(6, 2, multiply=2)
        self.assertEqual(crit.total, 14)

    def test_initiative(self):
        out = engines.d20sys.initiative(12, 3)
        self.assertEqual(out.total, 15)
        self.assertEqual(out.level, "initiative")

    def test_opportunity_helper(self):
        none = engines.d20sys.opportunity()
        self.assertFalse(none.success)
        self.assertEqual(none.level, "none")
        leave = engines.d20sys.opportunity(leaving_threatened=True)
        self.assertTrue(leave.success)
        self.assertEqual(leave.level, "attack-of-opportunity")
        cast = engines.d20sys.opportunity(casting_in_threatened=True)
        self.assertIn("casting-threatened", cast.detail["reasons"])

    def test_hit_points_track(self):
        self.assertEqual(engines.d20sys.hit_points(8).level, "up")
        self.assertEqual(engines.d20sys.hit_points(0).level, "disabled")
        self.assertEqual(engines.d20sys.hit_points(-3).level, "dying")
        self.assertEqual(engines.d20sys.hit_points(-10).level, "dead")

    def test_ability_mod(self):
        self.assertEqual(engines.d20sys.ability_mod(14), 2)
        self.assertEqual(engines.d20sys.ability_mod(9), -1)


class TestD20Dispatch(unittest.TestCase):
    def _eng(self, faces):
        sc = load_scenario(FIX)
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("d20-test"))
        eng.roller = FakeRoller(faces)
        return eng

    def test_system_check_skill(self):
        eng = self._eng([12])
        out = eng.system_check("pc", "Open Lock", dc=15)
        self.assertTrue(out.success)
        self.assertEqual(out.total, 19)  # 12 + 7
        self.assertEqual(out.level, "success")

    def test_system_check_save(self):
        eng = self._eng([11])
        out = eng.system_check("pc", "Reflex", difficulty="save", dc=15)
        self.assertTrue(out.success)
        self.assertEqual(out.total, 16)  # 11 + 5

    def test_system_check_take10(self):
        eng = self._eng([])
        out = eng.system_check("pc", "Open Lock", difficulty="take10", dc=15)
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 10)
        self.assertEqual(out.total, 17)

    def test_system_check_take20(self):
        eng = self._eng([])
        out = eng.system_check("pc", "Spot", difficulty="take20", dc=20)
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 20)
        self.assertEqual(out.total, 24)

    def test_system_check_attack(self):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "d20", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Fight"}],
            "party": [{
                "id": "pc", "name": "Fighter",
                "skills": {"Attack": 4}, "hp": 10, "max_hp": 10, "ac": 16,
            }],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("atk"))
        eng.roller = FakeRoller([18])
        out = eng.system_check("pc", "Attack", difficulty="attack", dc=16)
        self.assertTrue(out.success)
        self.assertEqual(out.level, "hit")
        self.assertEqual(out.total, 22)

    def test_fixture_loads(self):
        sc = load_scenario(FIX)
        self.assertEqual(sc.ruleset, "d20")
        self.assertEqual(sc.validate(), [])


if __name__ == "__main__":
    unittest.main()
