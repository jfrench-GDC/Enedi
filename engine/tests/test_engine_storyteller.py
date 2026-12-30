"""Storyteller engine: pure procedures + live system_check dispatch."""
from __future__ import annotations

import unittest
from unittest.mock import patch
from pathlib import Path

from dmcore import engines
from dmcore.engine import Engine, EngineError
from dmcore.scenario import Scenario, load_scenario
from tests._util import FakeRoller

FIXTURE = Path(__file__).resolve().parent / "python_games" / "scenarios" / "fixtures" / "storyteller_minimal.yaml"


class TestStorytellerPure(unittest.TestCase):
    def test_roll_marginal_and_complete(self):
        marginal = engines.storyteller.roll([6, 2, 3], difficulty=6)
        self.assertTrue(marginal.success)
        self.assertEqual(marginal.level, "marginal")
        self.assertEqual(marginal.total, 1)

        complete = engines.storyteller.roll([6, 7, 8, 2], difficulty=6)
        self.assertEqual(complete.level, "complete")
        self.assertEqual(complete.total, 3)

    def test_roll_exceptional(self):
        out = engines.storyteller.roll([6, 7, 8, 9, 10], difficulty=6)
        self.assertEqual(out.level, "exceptional")
        self.assertEqual(out.total, 5)

    def test_ones_cancel_successes(self):
        out = engines.storyteller.roll([1, 6, 7], difficulty=6)
        self.assertTrue(out.success)
        self.assertEqual(out.total, 1)
        self.assertEqual(out.detail["ones"], 1)

    def test_botch_helper_and_cancelled_to_zero(self):
        self.assertTrue(engines.storyteller.botch([1, 1, 2], difficulty=6))
        self.assertEqual(engines.storyteller.roll([1, 1, 2], difficulty=6).level, "botch")
        # Successes cancelled entirely by 1s → botch
        self.assertTrue(engines.storyteller.botch([1, 1, 6], difficulty=6))
        self.assertFalse(engines.storyteller.botch([6, 7], difficulty=6))
        self.assertFalse(engines.storyteller.botch([2, 3, 4], difficulty=6))

    def test_cod_again_no_botch_on_ones(self):
        out = engines.storyteller.roll([1, 1, 2], difficulty=8, again=10)
        self.assertFalse(out.success)
        self.assertEqual(out.level, "fail")
        # Pre-expanded 10-again faces all count
        exploded = engines.storyteller.roll([10, 8, 9], difficulty=8, again=10)
        self.assertEqual(exploded.total, 3)
        self.assertEqual(exploded.detail["exploded"], [10])

    def test_soak(self):
        out = engines.storyteller.soak([6, 7, 2], difficulty=6)
        self.assertTrue(out.success)
        self.assertEqual(out.total, 2)

    def test_willpower_success(self):
        out = engines.storyteller.willpower_success(1, spent=1)
        self.assertEqual(out.total, 2)
        self.assertEqual(out.level, "marginal")
        applied = engines.storyteller.apply_willpower(
            engines.storyteller.roll([2, 3], difficulty=6), spent=1)
        self.assertTrue(applied.success)
        self.assertEqual(applied.total, 1)
        self.assertEqual(applied.detail["willpower_spent"], 1)

    def test_health_penalty(self):
        self.assertEqual(engines.storyteller.health_penalty(0), 0)
        self.assertEqual(engines.storyteller.health_penalty(1), 0)
        self.assertEqual(engines.storyteller.health_penalty(2), -1)
        self.assertEqual(engines.storyteller.health_penalty(4), -2)
        self.assertEqual(engines.storyteller.health_penalty(6), -5)
        self.assertIsNone(engines.storyteller.health_penalty(7))
        self.assertEqual(engines.storyteller.health_level_name(5), "mauled")

    def test_pool_size_and_initiative(self):
        self.assertEqual(engines.storyteller.pool_size(3, 2), 5)
        self.assertEqual(engines.storyteller.initiative(7, 2, 3), 12)

    def test_authored_health_table_and_explicit_ones(self):
        table = [[1, 0, "Bruised", 0], [2, -3, "Hurt", 0], [3, -99, "Incapacitated", 0]]
        self.assertEqual(engines.storyteller.health_penalty(2, table), -3)
        self.assertIsNone(engines.storyteller.health_penalty(3, table))
        # Exploding tens still cancel when the engine says ones cancel.
        out = engines.storyteller.roll(
            [1, 10, 8], difficulty=6, again=10, ones_cancel=True, botch_on_ones=True)
        self.assertEqual(out.total, 1)
        self.assertNotEqual(out.level, "botch")


class TestStorytellerDispatch(unittest.TestCase):
    def _eng(self, party=None, roller=None, *, health_marked=None):
        raw = {
            "id": "t", "ruleset": "storyteller", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [party or {
                "id": "pc", "name": "Alex",
                "attributes": {"Dexterity": 3, "Stamina": 2, "Wits": 2},
                "skills": {"Athletics": 2, "Brawl": 1},
                "hp": 7, "max_hp": 7,
            }],
        }
        if health_marked is not None:
            raw["party"][0]["health_marked"] = health_marked
        sc = Scenario.from_dict(raw)
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("c"))
        # health_marked is not a build_campaign field — stamp after build if needed
        if health_marked is not None:
            eng.campaign.entities["pc"].data["health_marked"] = health_marked
        eng.roller = FakeRoller(roller or [])
        return eng

    def test_system_check_attr_plus_ability(self):
        # Dexterity 3 + Athletics 2 = 5 dice; faces all succeed at diff 6
        eng = self._eng(roller=[6, 7, 8, 9, 5])
        out = eng.system_check("pc", "Dexterity+Athletics")
        self.assertTrue(out.success)
        self.assertEqual(out.total, 4)
        self.assertEqual(len(out.detail["dice"]), 5)

    def test_system_check_single_skill_pool(self):
        eng = self._eng(party={
            "id": "pc", "name": "Alex",
            "skills": {"Athletics": 3}, "hp": 7, "max_hp": 7,
        }, roller=[6, 7, 2])
        out = eng.system_check("pc", "Athletics")
        self.assertEqual(out.total, 2)

    def test_system_check_willpower_spend(self):
        eng = self._eng(party={
            "id": "pc", "name": "Alex",
            "skills": {"Athletics": 2}, "hp": 7, "max_hp": 7,
        }, roller=[2, 3])  # zero successes
        out = eng.system_check("pc", "Athletics", spend=1)
        self.assertTrue(out.success)
        self.assertEqual(out.total, 1)

    def test_system_check_cod_again_via_tuned_rules(self):
        overlay = {"rules": {"difficulty": 8, "again": 10}}
        with patch("dmcore.systems._read_overlay", return_value=overlay):
            eng = self._eng(party={
                "id": "pc", "name": "Alex",
                "skills": {"Athletics": 2}, "hp": 7, "max_hp": 7,
            }, roller=[10, 8, 9])  # first die explodes, then 8; second die 9
        # The campaign must retain those settings after the overlay is gone.
        out = eng.system_check("pc", "Athletics")
        self.assertEqual(out.detail["again"], 10)
        self.assertEqual(len(out.detail["dice"]), 3)
        self.assertEqual(out.total, 3)

    def test_system_check_health_penalty(self):
        eng = self._eng(
            party={
                "id": "pc", "name": "Alex",
                "skills": {"Athletics": 4}, "hp": 7, "max_hp": 7,
            },
            roller=[6, 7, 8],  # 4 − 1 hurt = 3 dice
            health_marked=2,
        )
        out = eng.system_check("pc", "Athletics")
        self.assertEqual(len(out.detail["dice"]), 3)

    def test_incapacitated_blocks_check(self):
        eng = self._eng(
            party={
                "id": "pc", "name": "Alex",
                "skills": {"Athletics": 4}, "hp": 7, "max_hp": 7,
            },
            health_marked=7,
        )
        with self.assertRaises(EngineError):
            eng.system_check("pc", "Athletics")

    def test_fixture_validates_and_rolls(self):
        sc = load_scenario(str(FIXTURE))
        self.assertEqual(sc.validate(), [])
        self.assertEqual(sc.ruleset, "storyteller")
        eng = Engine(sc.build_campaign("st-min"))
        eng.roller = FakeRoller([8, 9, 6, 7, 2])  # Str3+Athletics2
        out = eng.system_check("pc", "Strength+Athletics")
        self.assertTrue(out.success)
        self.assertGreaterEqual(out.total, 1)

    def test_initiative_adds_authored_ratings(self):
        eng = self._eng(roller=[4])
        out = eng.system_check("pc", "initiative")
        # d10 4 + Dexterity 3 + Wits 2
        self.assertEqual(out.total, 9)
        self.assertEqual(out.level, "initiative")

    def test_attack_is_pool_versus_soak(self):
        raw = {
            "id": "t", "ruleset": "storyteller", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "pc", "name": "Alex",
                "attributes": {"Strength": 3, "Dexterity": 2, "Stamina": 2, "Wits": 1},
                "skills": {"Brawl": 2},
                "hp": 7, "max_hp": 7,
            }],
            "encounters": [{
                "id": "fight", "name": "Fight", "location": "room",
                "enemies": [{"id": "hunter", "name": "Hunter", "hp": 10, "pool": 3, "soak": 2}],
            }],
        }
        sc = Scenario.from_dict(raw)
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("c"))
        # Five attack dice (4 successes), two soak dice (1 success) → 3 damage.
        # The hunter answers with three 1s (a botch) and Alex soaks two blanks.
        eng.roller = FakeRoller([8, 8, 8, 8, 2, 6, 2, 1, 1, 1, 2, 3])
        before = eng._resolve("hunter").hp
        out = eng.attack("pc", "hunter")
        self.assertTrue(out.hit)
        self.assertEqual(out.damage, 3)
        self.assertEqual(out.ac, 1)
        self.assertEqual(eng._resolve("hunter").hp, before - 3)
        self.assertEqual(eng._resolve("hunter").data["health_marked"], 3)
        self.assertFalse(any(
            row.get("kind") == "attack" and row.get("attacker") == "pc" and row["result"].get("fumble")
            for row in eng._results
        ))
