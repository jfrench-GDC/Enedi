"""TinyD6 engine: pure procedures and a live system_check path."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from tests._util import FakeRoller

FIX = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "fixtures", "tiny_minimal.yaml")


class TestTinyPure(unittest.TestCase):
    def test_dice_count_adv_dis(self):
        self.assertEqual(engines.tiny.dice_count(), 2)
        self.assertEqual(engines.tiny.dice_count(advantage=True), 3)
        self.assertEqual(engines.tiny.dice_count(disadvantage=True), 1)
        self.assertEqual(engines.tiny.dice_count(advantage=True, disadvantage=True), 1)

    def test_plain_test(self):
        ok = engines.tiny.test([5, 1])
        self.assertTrue(ok.success)
        self.assertEqual(ok.difficulty, 5)
        self.assertEqual(ok.detail["kind"], "test")
        miss = engines.tiny.test([4, 3])
        self.assertFalse(miss.success)
        self.assertEqual(miss.level, "fail")

    def test_focus(self):
        out = engines.tiny.focus([4, 2])
        self.assertTrue(out.success)
        self.assertEqual(out.difficulty, 4)
        self.assertEqual(out.detail["kind"], "focus")
        self.assertFalse(engines.tiny.test([4, 2], focus=False).success)

    def test_advantage(self):
        out = engines.tiny.advantage([2, 3, 6])
        self.assertTrue(out.success)
        self.assertTrue(out.detail["advantage"])
        self.assertEqual(out.detail["kind"], "advantage")
        self.assertEqual(len(out.detail["dice"]), 3)

    def test_disadvantage(self):
        out = engines.tiny.disadvantage([6, 1, 1])
        self.assertTrue(out.success)
        self.assertEqual(out.detail["dice"], [6])
        self.assertTrue(out.detail["disadvantage"])
        miss = engines.tiny.disadvantage([4], focus=False)
        self.assertFalse(miss.success)
        focused = engines.tiny.disadvantage([4], focus=True)
        self.assertTrue(focused.success)

    def test_evade(self):
        out = engines.tiny.evade([5, 2])
        self.assertTrue(out.success)
        self.assertEqual(out.detail["kind"], "evade")
        self.assertFalse(engines.tiny.evade([3, 2]).success)


class TestTinyDispatch(unittest.TestCase):
    def _eng(self, faces):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "tiny", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "pc", "name": "Hero",
                "hp": 6, "max_hp": 6,
                "heritage": "Human",
                "traits": ["Brave", "Quick", "Strong"],
                "weapon_group": "light melee",
            }],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller(faces)
        return eng

    def test_system_check_plain(self):
        eng = self._eng([5, 1])
        out = eng.system_check("pc", "Brave")
        self.assertTrue(out.success)
        self.assertEqual(out.detail["kind"], "test")

    def test_system_check_advantage(self):
        eng = self._eng([1, 2, 6])
        out = eng.system_check("pc", "Quick", bonus=1)
        self.assertTrue(out.success)
        self.assertEqual(out.detail["kind"], "advantage")
        self.assertEqual(len(out.detail["dice"]), 3)

    def test_system_check_disadvantage_overrides(self):
        eng = self._eng([6])
        out = eng.system_check("pc", "Strong", bonus=1, penalty=1)
        self.assertTrue(out.success)
        self.assertEqual(out.detail["kind"], "disadvantage")
        self.assertEqual(out.detail["dice"], [6])

    def test_system_check_focus_flag(self):
        eng = self._eng([4, 1])
        out = eng.system_check("pc", "Attack", focus=True)
        self.assertTrue(out.success)
        self.assertTrue(out.detail["focus"])

    def test_system_check_focus_kind(self):
        eng = self._eng([4, 2])
        out = eng.system_check("pc", "Attack", difficulty="focus")
        self.assertTrue(out.success)
        self.assertEqual(out.detail["kind"], "focus")

    def test_system_check_evade(self):
        eng = self._eng([5, 3])
        out = eng.system_check("pc", "Evade", difficulty="evade")
        self.assertTrue(out.success)
        self.assertEqual(out.detail["kind"], "evade")


class TestTinyFixture(unittest.TestCase):
    def test_minimal_fixture_loads_and_checks(self):
        sc = load_scenario(FIX)
        self.assertEqual(sc.ruleset, "tiny")
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("tiny-fix"))
        eng.roller = FakeRoller([6, 2])
        out = eng.system_check("mira", "Brave")
        self.assertTrue(out.success)


if __name__ == "__main__":
    unittest.main()
