"""Old school (OSR): pure procedures and live system_check paths."""
from __future__ import annotations

import unittest
from pathlib import Path

import yaml

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario
from tests._util import FakeRoller

FIX = Path(__file__).resolve().parent / "python_games" / "scenarios" / "fixtures" / "osr_minimal.yaml"


class TestOsrPure(unittest.TestCase):
    def test_attack_hit_miss_and_natural_bounds(self):
        hit = engines.osr.attack(15, 1, 14)
        self.assertTrue(hit.success)
        self.assertEqual(hit.level, "hit")
        miss = engines.osr.attack(10, 0, 14)
        self.assertFalse(miss.success)
        self.assertEqual(miss.level, "miss")
        nat20 = engines.osr.attack(20, -5, 30)
        self.assertTrue(nat20.success)
        fumble = engines.osr.attack(1, 20, 2)
        self.assertFalse(fumble.success)

    def test_save(self):
        ok = engines.osr.save(15, 12)
        self.assertTrue(ok.success)
        self.assertEqual(ok.margin, 3)
        fail = engines.osr.save(11, 12)
        self.assertFalse(fail.success)

    def test_chance_and_thief(self):
        self.assertTrue(engines.osr.chance(1).success)
        self.assertFalse(engines.osr.chance(2).success)
        self.assertTrue(engines.osr.chance(2, succeed_on=2).success)
        self.assertTrue(engines.osr.thief(15, 20).success)
        self.assertFalse(engines.osr.thief(21, 20).success)

    def test_reaction_table(self):
        self.assertEqual(engines.osr.reaction_label(2), "attacks")
        self.assertEqual(engines.osr.reaction_label(4), "hostile")
        self.assertEqual(engines.osr.reaction_label(7), "uncertain")
        self.assertEqual(engines.osr.reaction_label(10), "indifferent")
        self.assertEqual(engines.osr.reaction_label(12), "friendly")
        hostile = engines.osr.reaction(3)
        self.assertFalse(hostile.success)
        self.assertEqual(hostile.level, "hostile")
        friendly = engines.osr.reaction(12)
        self.assertTrue(friendly.success)
        self.assertEqual(friendly.level, "friendly")

    def test_morale(self):
        stand = engines.osr.morale(7, 8)
        self.assertTrue(stand.success)
        self.assertEqual(stand.level, "stand")
        flee = engines.osr.morale(9, 8)
        self.assertFalse(flee.success)
        self.assertEqual(flee.level, "flee")

    def test_initiative_and_exploration_turn(self):
        a = engines.osr.initiative(5, 2)
        self.assertEqual(a.level, "side_a")
        b = engines.osr.initiative(1, 6)
        self.assertEqual(b.level, "side_b")
        tie = engines.osr.initiative(3, 3)
        self.assertEqual(tie.level, "tie")
        explore = engines.osr.exploration_turn(3)
        self.assertEqual(explore.level, "explore")
        rest = engines.osr.exploration_turn(6)
        self.assertEqual(rest.level, "rest")
        self.assertTrue(rest.detail["rest_due"])

    def test_torch_and_wandering_clocks(self):
        lit = engines.osr.torch_clock(2)
        self.assertTrue(lit.success)
        self.assertEqual(lit.level, "lit")
        self.assertEqual(lit.detail["remaining"], 4)
        out = engines.osr.torch_clock(6)
        self.assertFalse(out.success)
        self.assertEqual(out.level, "out")
        lantern = engines.osr.torch_clock(10, capacity=engines.osr.LANTERN_TURNS)
        self.assertTrue(lantern.success)
        self.assertTrue(engines.osr.wandering_due(2))
        self.assertFalse(engines.osr.wandering_due(1))
        appear = engines.osr.wandering(1, turn=2)
        self.assertTrue(appear.success)
        self.assertEqual(appear.level, "appear")
        quiet = engines.osr.wandering(3, turn=2)
        self.assertEqual(quiet.level, "quiet")
        skip = engines.osr.wandering(1, turn=1)
        self.assertEqual(skip.level, "skip")


class TestOsrDispatch(unittest.TestCase):
    def _eng(self, party, roller):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "osr", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [party],
        })
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller(roller)
        return eng

    def test_fixture_validates_and_save(self):
        data = yaml.safe_load(FIX.read_text())
        sc = Scenario.from_dict(data)
        self.assertEqual(sc.validate(), [], sc.validate())
        eng = Engine(sc.build_campaign("osr-test"))
        eng.roller = FakeRoller([16])
        out = eng.system_check("pc", "Breath", difficulty="save", dc=15)
        self.assertTrue(out.success)
        self.assertEqual(out.natural, 16)

    def test_system_check_chance_thief_attack(self):
        party = {
            "id": "pc", "name": "Thief", "hp": 4, "max_hp": 4,
            "skills": {"Attack": 1, "Open Locks": 25},
            "stats": {"Death": 13},
        }
        eng = self._eng(party, [1, 15, 18])
        chance = eng.system_check("pc", "Death", difficulty="search")
        self.assertTrue(chance.success)
        thief = eng.system_check("pc", "Open Locks", difficulty="thief")
        self.assertTrue(thief.success)
        atk = eng.system_check("pc", "Attack", difficulty="attack", dc=14)
        self.assertTrue(atk.success)
        self.assertEqual(atk.level, "hit")

    def test_system_check_reaction_morale_wandering(self):
        party = {
            "id": "pc", "name": "Fighter", "hp": 8, "max_hp": 8,
            "skills": {"Morale": 7},
            "stats": {"Death": 12},
        }
        eng = self._eng(party, [6, 6, 5, 4, 1])
        react = eng.system_check("pc", "Death", difficulty="reaction")
        self.assertTrue(react.success)
        self.assertEqual(react.level, "friendly")
        morale = eng.system_check("pc", "Morale", difficulty="morale", dc=7)
        self.assertFalse(morale.success)
        self.assertEqual(morale.level, "flee")
        wander = eng.system_check("pc", "Death", difficulty="wandering", dc=2)
        self.assertTrue(wander.success)
        self.assertEqual(wander.level, "appear")


if __name__ == "__main__":
    unittest.main()
