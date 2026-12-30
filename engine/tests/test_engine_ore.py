"""One-Roll Engine: pure procedures and Engine.system_check dispatch."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from dmcore.systems import profile_for
from tests._util import FakeRoller


class TestOrePure(unittest.TestCase):
    def test_sets_from_width_then_height(self):
        sets = engines.ore.sets_from([7, 7, 7, 2, 2, 9])
        self.assertEqual(sets[0], (3, 7))
        self.assertEqual(sets[1], (2, 2))

    def test_resolve_difficulty_filters_height(self):
        ok = engines.ore.resolve([7, 7, 7, 2, 9], difficulty=5)
        self.assertTrue(ok.success)
        self.assertEqual(ok.detail["width"], 3)
        self.assertEqual(ok.detail["height"], 7)
        self.assertEqual(ok.detail["location"], "Torso")
        miss = engines.ore.resolve([2, 2, 2, 9], difficulty=5)
        self.assertFalse(miss.success)

    def test_pool_size_and_penalty(self):
        self.assertEqual(engines.ore.pool_size(3, 2), 5)
        self.assertEqual(engines.ore.pool_size(5, 5, penalty=2), 8)
        self.assertEqual(engines.ore.pool_size(5, 5), 10)
        self.assertEqual(engines.ore.apply_penalty(6, 2), 4)
        self.assertEqual(engines.ore.apply_penalty(2, 5), 0)

    def test_hit_location_table(self):
        self.assertEqual(engines.ore.hit_location(1), "Left leg")
        self.assertEqual(engines.ore.hit_location(4), "Left arm")
        self.assertEqual(engines.ore.hit_location(10), "Head")

    def test_strike_reads_damage_and_location(self):
        hit = engines.ore.strike([10, 10, 3], difficulty=0)
        self.assertTrue(hit.success)
        self.assertEqual(hit.level, "hit")
        self.assertEqual(hit.detail["damage"], 2)
        self.assertEqual(hit.detail["location"], "Head")
        miss = engines.ore.strike([1, 2, 3])
        self.assertEqual(miss.level, "miss")

    def test_shock_fills_then_overflows_to_killing(self):
        locs = engines.ore.empty_locations({"Head": 2})
        locs = engines.ore.apply_shock(locs, "Head", 2)
        self.assertEqual(locs["Head"]["shock"], 2)
        self.assertEqual(locs["Head"]["killing"], 0)
        self.assertTrue(engines.ore.location_full(locs["Head"]))
        locs = engines.ore.apply_shock(locs, "Head", 1)
        self.assertEqual(locs["Head"]["shock"], 1)
        self.assertEqual(locs["Head"]["killing"], 1)

    def test_killing_upgrades_shock(self):
        locs = engines.ore.empty_locations({"Torso": 4})
        locs = engines.ore.apply_shock(locs, "Torso", 2)
        locs = engines.ore.apply_killing(locs, "Torso", 1)
        self.assertEqual(locs["Torso"]["shock"], 1)
        self.assertEqual(locs["Torso"]["killing"], 1)

    def test_declare_order_lowest_sense_first(self):
        actors = [
            {"id": "a", "sense": 3},
            {"id": "b", "Sense": 1},
            {"id": "c", "stats": {"Sense": 2}},
        ]
        order = engines.ore.declare_order(actors)
        self.assertEqual([a["id"] for a in order], ["b", "c", "a"])

    def test_resolve_order_and_knock_die(self):
        sets = [(2, 9), (3, 4), (2, 10)]
        ordered = engines.ore.resolve_order(sets)
        self.assertEqual(ordered[0], (3, 4))
        self.assertEqual(ordered[1], (2, 10))
        after = engines.ore.knock_die(ordered, 4, count=1)
        self.assertEqual(after[0], (2, 10))
        self.assertNotIn((3, 4), after)
        self.assertIn((2, 4), after)  # width 3 → 2


class TestOreDispatch(unittest.TestCase):
    def _eng(self, party, roller):
        sc = Scenario.from_dict({
            "id": "ore-t", "ruleset": "ore", "starting_location": "yard",
            "locations": [{"id": "yard", "name": "Yard"}],
            "objectives": [{"name": "Prove the set"}],
            "party": [party],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller(roller)
        return eng

    def test_system_check_reads_set(self):
        eng = self._eng({
            "id": "pc", "name": "Soldier",
            "stats": {"Body": 2, "Sense": 2},
            "skills": {"Fight": 5},
            "hp": 10, "max_hp": 10,
        }, [7, 7, 7, 2, 9])
        out = eng.system_check("pc", "Fight", difficulty=5)
        self.assertTrue(out.success)
        self.assertEqual(out.detail["width"], 3)
        self.assertEqual(out.detail["height"], 7)
        self.assertEqual(out.detail["location"], "Torso")

    def test_system_check_penalty_shrinks_pool(self):
        eng = self._eng({
            "id": "pc", "name": "Soldier",
            "skills": {"Fight": 4},
            "hp": 10, "max_hp": 10,
        }, [8, 8])
        out = eng.system_check("pc", "Fight", penalty=2)
        self.assertTrue(out.success)
        self.assertEqual(len(out.detail["dice"]), 2)

    def test_system_check_strike_purpose(self):
        eng = self._eng({
            "id": "pc", "name": "Soldier",
            "skills": {"Fight": 3},
            "hp": 10, "max_hp": 10,
        }, [10, 10, 4])
        out = eng.system_check("pc", "Fight", purpose="strike")
        self.assertEqual(out.level, "hit")
        self.assertEqual(out.detail["location"], "Head")

    def test_profile_rail(self):
        profile = profile_for("ore")
        self.assertEqual(profile["family"], "ore")
        self.assertEqual(profile["rail"]["play"], "Declare")
        self.assertEqual(profile["labels"]["strike"], "Strike")


class TestOreFixture(unittest.TestCase):
    def test_minimal_fixture_validates_and_rolls(self):
        here = os.path.dirname(__file__)
        path = os.path.join(here, "python_games", "scenarios", "fixtures", "ore_minimal.yaml")
        sc = load_scenario(path)
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("ore-fix"))
        eng.roller = FakeRoller([6, 6, 6, 1, 2])
        out = eng.system_check("pc", "Fight", difficulty=0)
        self.assertTrue(out.success)
        self.assertEqual(out.detail["width"], 3)


if __name__ == "__main__":
    unittest.main()
