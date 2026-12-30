"""GURPS engine: pure procedures and Engine.system_check dispatch."""
from __future__ import annotations

import unittest
from pathlib import Path

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from tests._util import FakeRoller

FIXTURE = Path(__file__).resolve().parent / "python_games" / "scenarios" / "fixtures" / "gurps_minimal.yaml"


class TestGurpsPure(unittest.TestCase):
    def test_success_roll_and_margin(self):
        out = engines.gurps.success_roll([2, 3, 4], 12)
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 9)
        self.assertEqual(out.margin, 3)
        self.assertEqual(out.level, "success")
        self.assertEqual(engines.gurps.margin(12, 9), 3)

    def test_critical_table(self):
        self.assertEqual(engines.gurps.grade(3, 12), "critical")
        self.assertEqual(engines.gurps.grade(4, 12), "critical")
        self.assertEqual(engines.gurps.critical(5, 15), "critical")
        self.assertEqual(engines.gurps.critical(6, 16), "critical")
        self.assertEqual(engines.gurps.grade(6, 14), "success")
        self.assertEqual(engines.gurps.grade(18, 18), "critical-fail")
        self.assertEqual(engines.gurps.grade(17, 15), "critical-fail")
        self.assertEqual(engines.gurps.grade(17, 16), "fail")
        self.assertEqual(engines.gurps.grade(16, 6), "critical-fail")

    def test_contest_by_margin(self):
        out = engines.gurps.contest([3, 3, 3], 14, [4, 4, 4], 12)
        self.assertTrue(out.success)
        self.assertEqual(out.level, "a")
        self.assertEqual(out.detail["winner"], "a")

    def test_contest_tie(self):
        out = engines.gurps.contest([2, 2, 2], 10, [3, 3, 3], 13)
        self.assertEqual(out.level, "tie")
        self.assertFalse(out.success)

    def test_active_defense(self):
        hit = engines.gurps.defense([2, 2, 2], 8, kind="dodge")
        self.assertTrue(hit.success)
        self.assertEqual(hit.detail["defense"], "dodge")
        miss = engines.gurps.defense([6, 6, 6], 8, kind="parry")
        self.assertFalse(miss.success)
        self.assertEqual(miss.level, "critical-fail")

    def test_damage_after_dr_and_wound(self):
        stopped = engines.gurps.damage_after_dr(4, dr=4, wound="cut")
        self.assertEqual(stopped.total, 0)
        self.assertEqual(stopped.level, "stopped")

        cut = engines.gurps.damage_after_dr(5, dr=2, wound="cutting")
        self.assertEqual(cut.detail["penetrating"], 3)
        self.assertEqual(cut.total, 4)

        tiny = engines.gurps.damage_after_dr(3, dr=2, wound="pi-")
        self.assertEqual(tiny.total, 1)

        imp = engines.gurps.damage_after_dr(8, dr=2, wound="imp")
        self.assertEqual(imp.total, 12)

    def test_hp_effects_and_fp(self):
        mid = engines.gurps.hp_effects(10, 10)
        self.assertFalse(mid["half_move_dodge"])
        low = engines.gurps.hp_effects(2, 10)
        self.assertTrue(low["half_move_dodge"])
        zero = engines.gurps.hp_effects(0, 10)
        self.assertTrue(zero["consciousness_check"])
        death = engines.gurps.hp_effects(-10, 10)
        self.assertTrue(death["death_check"])
        dead = engines.gurps.hp_effects(-50, 10)
        self.assertTrue(dead["dead"])

        spent = engines.gurps.spend_fp(8, 3)
        self.assertEqual(spent["fp"], 5)
        self.assertEqual(spent["spent"], 3)

    def test_turn_order_by_basic_speed(self):
        order = engines.gurps.turn_order([
            {"id": "slow", "basic_speed": 4.0},
            {"id": "fast", "basic_speed": 6.25},
            {"id": "mid", "speed": 5.5},
        ])
        self.assertEqual([row["id"] for row in order], ["fast", "mid", "slow"])


class TestGurpsDispatch(unittest.TestCase):
    def _eng(self, roller):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "gurps", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "pc", "name": "Agent",
                "skills": {"Guns": 14, "Dodge": 8},
                "attributes": {"DX": 12},
                "hp": 10, "max_hp": 10,
            }],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller(roller)
        return eng

    def test_system_check_success(self):
        eng = self._eng([3, 3, 3])
        out = eng.system_check("pc", "Guns")
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 9)
        self.assertEqual(out.margin, 5)

    def test_system_check_defense(self):
        eng = self._eng([2, 2, 2])
        out = eng.system_check("pc", "Dodge", difficulty="dodge")
        self.assertTrue(out.success)
        self.assertEqual(out.detail["defense"], "dodge")

    def test_system_check_contest(self):
        eng = self._eng([3, 3, 3, 5, 5, 5])
        out = eng.system_check("pc", "Guns", difficulty="contest", dc=12)
        self.assertTrue(out.success)
        self.assertEqual(out.detail["winner"], "a")

    def test_fixture_validates_and_rolls(self):
        sc = load_scenario(str(FIXTURE))
        self.assertEqual(sc.ruleset, "gurps")
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("fixture"))
        eng.roller = FakeRoller([4, 4, 4])
        out = eng.system_check("pc", "Guns")
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 12)


if __name__ == "__main__":
    unittest.main()
