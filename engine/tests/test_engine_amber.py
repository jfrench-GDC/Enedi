"""Amber Diceless: pure rank helpers and a live system_check path."""
from __future__ import annotations

import unittest
from pathlib import Path

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from tests._util import FakeRoller

FIX = Path(__file__).resolve().parent / "python_games" / "scenarios" / "fixtures" / "amber_minimal.yaml"


class TestAmberPure(unittest.TestCase):
    def test_compare_outrank(self):
        out = engines.amber.compare(1, 4, attribute="Warfare")
        self.assertTrue(out.success)
        self.assertEqual(out.level, "outrank")
        self.assertEqual(out.detail["winner"], "a")

    def test_compare_outranked(self):
        out = engines.amber.compare(5, 2, attribute="Strength")
        self.assertFalse(out.success)
        self.assertEqual(out.level, "outranked")
        self.assertEqual(out.detail["winner"], "b")

    def test_compare_tie_and_unranked(self):
        tie = engines.amber.compare(3, 3, attribute="Psyche")
        self.assertTrue(tie.success)
        self.assertEqual(tie.level, "tie")
        human = engines.amber.compare(0, 2, attribute="Warfare")
        self.assertFalse(human.success)
        self.assertEqual(human.detail["winner"], "b")

    def test_compare_footing_changed_flag(self):
        out = engines.amber.compare(9, 1, attribute="Warfare", footing_changed=True)
        self.assertTrue(out.success)
        self.assertEqual(out.level, "footing")
        self.assertEqual(out.detail["winner"], "a")

    def test_footing_recompare(self):
        out = engines.amber.footing(2, 5, attribute="Psyche", tactic="attribute")
        self.assertTrue(out.success)
        self.assertEqual(out.level, "footing")
        self.assertTrue(out.detail["footing_changed"])
        self.assertEqual(out.detail["tactic"], "attribute")

    def test_footing_leave(self):
        out = engines.amber.footing(8, 1, attribute="Warfare", tactic="leave")
        self.assertTrue(out.success)
        self.assertEqual(out.level, "leave")
        self.assertEqual(out.detail["winner"], "none")

    def test_endurance_duration(self):
        lasts = engines.amber.endurance_duration(1, 6)
        self.assertTrue(lasts.success)
        self.assertEqual(lasts.level, "lasts")
        self.assertEqual(lasts.detail["attribute"], "Endurance")
        falters = engines.amber.endurance_duration(7, 2)
        self.assertFalse(falters.success)
        self.assertEqual(falters.level, "falters")
        matched = engines.amber.endurance_duration(3, 3)
        self.assertEqual(matched.level, "matched")

    def test_stuff_note(self):
        good = engines.amber.stuff_note(3)
        self.assertTrue(good.success)
        self.assertEqual(good.level, "good")
        self.assertIn("Good stuff", good.detail["note"])
        bad = engines.amber.stuff_note(-2)
        self.assertEqual(bad.level, "bad")
        neutral = engines.amber.stuff_note(0)
        self.assertEqual(neutral.level, "neutral")


class TestAmberDispatch(unittest.TestCase):
    def test_fixture_validates_and_system_check(self):
        sc = load_scenario(str(FIX))
        issues = sc.validate()
        self.assertEqual(issues, [], issues)
        eng = Engine(sc.build_campaign("amber-test"))
        eng.roller = FakeRoller([])
        out = eng.system_check("corwin", "Warfare", target_rank=5)
        self.assertTrue(out.success)
        self.assertEqual(out.detail["winner"], "a")
        self.assertEqual(out.level, "outrank")

    def test_system_check_footing_and_endurance(self):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "amber", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "pc", "name": "Prince",
                "ranks": {"Warfare": 4, "Endurance": 1, "Psyche": 2},
            }],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller([])
        foot = eng.system_check(
            "pc", "Psyche", target_rank=6, footing_changed=True)
        self.assertTrue(foot.success)
        self.assertTrue(foot.detail.get("footing_changed"))
        dura = eng.system_check(
            "pc", "Endurance", target_rank=8, difficulty="duration")
        self.assertTrue(dura.success)
        self.assertEqual(dura.level, "lasts")


if __name__ == "__main__":
    unittest.main()
