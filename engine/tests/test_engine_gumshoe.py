"""Gumshoe engine: clues, spends, contests, damage, Health/Stability ladders."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from dmcore.systems import profile_for
from tests._util import FakeRoller

FIXTURE = os.path.join(
    os.path.dirname(__file__), "python_games", "scenarios", "fixtures", "gumshoe_minimal.yaml",
)


class TestGumshoePure(unittest.TestCase):
    def test_clue_core_and_extra(self):
        core = engines.gumshoe.clue(2)
        self.assertTrue(core.success)
        self.assertEqual(core.level, "core")
        extra = engines.gumshoe.clue(1, spend=2)
        self.assertTrue(extra.success)
        self.assertEqual(extra.level, "extra")
        self.assertTrue(extra.detail["extra"])
        self.assertFalse(engines.gumshoe.clue(0).success)

    def test_general_test(self):
        self.assertTrue(engines.gumshoe.test(3, 1, 4).success)
        self.assertFalse(engines.gumshoe.test(2, 1, 4).success)
        self.assertEqual(engines.gumshoe.test(6, 0, 4).margin, 2)

    def test_difficulty_clamped(self):
        out = engines.gumshoe.test(6, 0, 99)
        self.assertEqual(out.difficulty, 8)
        self.assertEqual(engines.gumshoe.clamp_difficulty(1), 2)

    def test_contest_first_fail_loses(self):
        # A succeeds (5+0≥4), B fails (2+0<4) → A wins
        out = engines.gumshoe.contest([(5, 0)], [(2, 0)], difficulty=4)
        self.assertEqual(out.level, "a")
        self.assertTrue(out.success)
        self.assertEqual(out.detail["loser"], "b")
        # A fails first → B wins
        lost = engines.gumshoe.contest([(1, 0)], [(6, 0)], difficulty=4)
        self.assertEqual(lost.level, "b")
        self.assertFalse(lost.success)

    def test_contest_continue_when_both_hold(self):
        out = engines.gumshoe.contest([(5, 0)], [(4, 0)], difficulty=4)
        self.assertEqual(out.level, "continue")
        self.assertEqual(out.detail["loser"], None)

    def test_damage(self):
        fist = engines.gumshoe.damage(4, -2)
        self.assertEqual(fist.detail["damage"], 2)
        gun = engines.gumshoe.damage(5, 1)
        self.assertEqual(gun.total, 6)

    def test_health_ladder(self):
        self.assertEqual(engines.gumshoe.health_ladder(8).level, "ok")
        hurt = engines.gumshoe.health_ladder(-2)
        self.assertEqual(hurt.level, "hurt")
        self.assertEqual(hurt.detail["difficulty_mod"], 1)
        self.assertEqual(engines.gumshoe.health_ladder(-7).level, "seriously_wounded")
        self.assertEqual(engines.gumshoe.health_ladder(-12).level, "dead")

    def test_stability_ladder(self):
        self.assertEqual(engines.gumshoe.stability_ladder(5).level, "ok")
        self.assertEqual(engines.gumshoe.stability_ladder(0).level, "shaken")
        self.assertEqual(engines.gumshoe.stability_ladder(-8).level, "blasted")
        self.assertEqual(engines.gumshoe.stability_ladder(-12).level, "gone")

    def test_fight_order(self):
        self.assertEqual(engines.gumshoe.fight_order([2, 5, 5, 1]), [1, 2, 0, 3])


class TestGumshoeDispatch(unittest.TestCase):
    def _eng(self, party, roller):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "gumshoe", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Find the truth"}],
            "party": [party],
        })
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller(roller)
        return eng

    def test_system_check_clue(self):
        eng = self._eng({
            "id": "pc", "name": "Detective",
            "investigative": {"Evidence Collection": 2},
            "general": {"Athletics": 4, "Health": 8, "Stability": 8},
            "hp": 8, "max_hp": 8,
        }, [])
        out = eng.system_check("pc", "Evidence Collection", difficulty="clue")
        self.assertTrue(out.success)
        self.assertEqual(out.level, "core")

    def test_system_check_test(self):
        eng = self._eng({
            "id": "pc", "name": "Detective",
            "general": {"Athletics": 6, "Health": 8, "Stability": 8},
            "hp": 8, "max_hp": 8,
        }, [5])
        out = eng.system_check("pc", "Athletics", spend=0, dc=4)
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 5)

    def test_system_check_contest(self):
        eng = self._eng({
            "id": "pc", "name": "Detective",
            "general": {"Scuffling": 5, "Health": 8, "Stability": 8},
            "hp": 8, "max_hp": 8,
        }, [5, 2])
        out = eng.system_check("pc", "Scuffling", difficulty="contest", spend=0, pool=0)
        self.assertEqual(out.level, "a")
        self.assertTrue(out.success)

    def test_system_check_damage(self):
        eng = self._eng({
            "id": "pc", "name": "Detective",
            "general": {"Shooting": 4, "Health": 8, "Stability": 8},
            "hp": 8, "max_hp": 8,
        }, [4])
        out = eng.system_check("pc", "Shooting", difficulty="damage", bonus=1)
        self.assertEqual(out.detail["damage"], 5)


class TestGumshoeFixture(unittest.TestCase):
    def test_minimal_fixture_validates_and_rolls(self):
        sc = load_scenario(FIXTURE)
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("gumshoe-min"))
        eng.roller = FakeRoller([4])
        out = eng.system_check("pc", "Athletics", spend=1)
        self.assertTrue(out.success)

    def test_rhsp_pools_and_case(self):
        profile = profile_for("gumshoe")
        self.assertEqual(profile["rail"]["hands"], "Pools")
        self.assertEqual(profile["rail"]["journal"], "Case")
        self.assertEqual(profile["rail"]["you"], "Investigator")
        self.assertTrue(profile["hands"])
        self.assertTrue(profile["sanity"])


if __name__ == "__main__":
    unittest.main()
