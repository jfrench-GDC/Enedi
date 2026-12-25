"""Every ruleset family has a runnable resolution engine and a profile."""
from __future__ import annotations

import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import SUPPORTED_RULESETS, Scenario
from dmcore.systems import PROFILES, profile_for
from tests._util import FakeRoller

FAMILIES = [
    "ore", "fitd", "gumshoe", "osr", "tiny", "icrpg", "gurps",
    "d20", "fourth", "fifth", "fate", "storyteller", "amber", "brp",
]


class TestProfilesAreEngines(unittest.TestCase):
    def test_every_family_profile_is_engine_true(self):
        for ruleset_id in FAMILIES + ["dicebound", "coc7", "ember-lite"]:
            profile = profile_for(ruleset_id)
            self.assertTrue(profile["engine"], ruleset_id)
            self.assertIn(ruleset_id, PROFILES)
            self.assertIn(ruleset_id, SUPPORTED_RULESETS)
            self.assertIn("rail", profile)
            self.assertEqual(set(profile["rail"]), {"play", "you", "pack", "journal", "hands"})

    def test_rhsp_hides_hands_unless_capped(self):
        coc = profile_for("coc7")
        self.assertFalse(coc["hands"])
        self.assertIsNone(coc["rail"]["hands"])
        fate = profile_for("fate")
        self.assertTrue(fate["hands"])
        self.assertEqual(fate["rail"]["hands"], "Fate points")
        gumshoe = profile_for("gumshoe")
        self.assertEqual(gumshoe["rail"]["journal"], "Case")
        self.assertEqual(gumshoe["rail"]["hands"], "Pools")


class TestPureEngines(unittest.TestCase):
    def test_ore_reads_width_and_height(self):
        out = engines.ore.resolve([7, 7, 7, 2, 9], difficulty=5)
        self.assertTrue(out.success)
        self.assertEqual(out.detail["width"], 3)
        self.assertEqual(out.detail["height"], 7)

    def test_fitd_critical_and_partial(self):
        crit = engines.fitd.action_roll([6, 6, 2], rating=3)
        self.assertEqual(crit.level, "critical")
        partial = engines.fitd.action_roll([4, 2], rating=2)
        self.assertEqual(partial.level, "partial")
        resist = engines.fitd.resistance_roll([4], rating=1)
        self.assertEqual(resist.detail["stress"], 2)

    def test_gumshoe_clue_and_test(self):
        self.assertTrue(engines.gumshoe.clue(1).success)
        self.assertFalse(engines.gumshoe.clue(0).success)
        self.assertTrue(engines.gumshoe.test(3, 2, 4).success)
        self.assertFalse(engines.gumshoe.test(2, 1, 4).success)

    def test_tiny_focus(self):
        self.assertTrue(engines.tiny.test([4, 2], focus=True).success)
        self.assertFalse(engines.tiny.test([4, 2], focus=False).success)

    def test_gurps_criticals(self):
        self.assertEqual(engines.gurps.grade(3, 12), "critical")
        self.assertEqual(engines.gurps.grade(18, 18), "critical-fail")
        out = engines.gurps.success_roll([2, 3, 4], 12)
        self.assertTrue(out.success)
        self.assertEqual(out.margin, 3)

    def test_fate_shifts(self):
        out = engines.fate.resolve([1, 1, 0, 0], 3, 2, invokes=1)
        self.assertEqual(out.level, "style")
        self.assertEqual(out.detail["shifts"], 5)

    def test_storyteller_botch(self):
        out = engines.storyteller.roll([1, 1, 2], difficulty=6)
        self.assertEqual(out.level, "botch")

    def test_amber_rank(self):
        out = engines.amber.compare(1, 4, attribute="Warfare")
        self.assertTrue(out.success)
        self.assertEqual(out.detail["winner"], "a")

    def test_fifth_advantage(self):
        out = engines.fifth.check(8, 3, 15, advantage=True, other=17)
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 17)


class TestEngineDispatch(unittest.TestCase):
    def _eng(self, ruleset, party, roller):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": ruleset, "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [party],
        })
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller(roller)
        return eng

    def test_fitd_action_roll(self):
        eng = self._eng("fitd", {
            "id": "pc", "name": "Scout",
            "actions": {"Prowl": 2}, "hp": 9, "max_hp": 9,
        }, [6, 4])
        out = eng.system_check("pc", "Prowl")
        self.assertTrue(out.success)
        self.assertEqual(out.level, "success")

    def test_gurps_success(self):
        eng = self._eng("gurps", {
            "id": "pc", "name": "Agent",
            "skills": {"Guns": 14}, "hp": 10, "max_hp": 10,
        }, [3, 3, 3])
        out = eng.system_check("pc", "Guns")
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 9)

    def test_fate_invoke(self):
        eng = self._eng("fate", {
            "id": "pc", "name": "Ace",
            "skills": {"Shoot": 3}, "hp": 2, "max_hp": 2, "fate_points": 3,
        }, [3, 3, 2, 2])  # +1 +1 0 0
        out = eng.system_check("pc", "Shoot", dc=2, invokes=1)
        self.assertTrue(out.success)
        self.assertIn(out.level, ("success", "style", "tie"))

    def test_amber_compare(self):
        eng = self._eng("amber", {
            "id": "pc", "name": "Prince",
            "ranks": {"Warfare": 2}, "hp": 1, "max_hp": 1,
        }, [])
        out = eng.system_check("pc", "Warfare", target_rank=5)
        self.assertTrue(out.success)

    def test_coc_still_works_through_system_check(self):
        eng = self._eng("coc7", {
            "id": "pc", "name": "Investigator",
            "skills": {"Spot Hidden": 55},
            "characteristics": {"STR": 60},
        }, [2, 4])
        out = eng.system_check("pc", "Spot Hidden", difficulty="regular")
        self.assertEqual(out.roll, 24)
        self.assertEqual(out.level, "hard")


if __name__ == "__main__":
    unittest.main()
