"""Fate engine: pure procedures + live system_check + minimal fixture."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from dmcore.systems import profile_for
from tests._util import FakeRoller

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "python_games", "scenarios", "fixtures", "fate_minimal.yaml")


class TestFatePure(unittest.TestCase):
    def test_resolve_fail_tie_success_style(self):
        fail = engines.fate.resolve([0, 0, 0, 0], 0, 1)
        self.assertEqual(fail.level, "fail")
        self.assertFalse(fail.success)
        self.assertEqual(fail.detail["shifts"], -1)

        tie = engines.fate.resolve([0, 0, 0, 0], 2, 2)
        self.assertEqual(tie.level, "tie")
        self.assertTrue(tie.success)

        ok = engines.fate.resolve([1, 0, 0, 0], 2, 2)
        self.assertEqual(ok.level, "success")
        self.assertEqual(ok.detail["shifts"], 1)

        style = engines.fate.resolve([1, 1, 0, 0], 3, 2, invokes=1)
        self.assertEqual(style.level, "style")
        self.assertEqual(style.detail["shifts"], 5)
        self.assertEqual(style.detail["invokes"], 1)

    def test_invoke_plus2_and_reroll(self):
        plus = engines.fate.invoke([0, 0, 0, 0], 2, 2, mode="plus2")
        self.assertEqual(plus.level, "success")
        self.assertEqual(plus.detail["mode"], "plus2")
        self.assertEqual(plus.detail["fate_point_cost"], 1)
        self.assertEqual(plus.detail["invokes"], 1)

        reroll = engines.fate.invoke(
            [-1, -1, 0, 0], 2, 1, mode="reroll", new_dice=[1, 1, 0, 0])
        self.assertEqual(reroll.detail["mode"], "reroll")
        self.assertEqual(reroll.natural, 2)
        self.assertTrue(reroll.success)

    def test_absorb_stress(self):
        hit = engines.fate.absorb_stress(2, [1, 2])
        self.assertTrue(hit["ok"])
        self.assertEqual(hit["box"], 2)
        self.assertEqual(hit["open_boxes"], [1])

        miss = engines.fate.absorb_stress(3, [1, 2])
        self.assertFalse(miss["ok"])
        self.assertIsNone(miss["box"])

        clear = engines.fate.absorb_stress(0, [1, 2])
        self.assertTrue(clear["ok"])
        self.assertIsNone(clear["box"])

    def test_consequence_severities(self):
        mild = engines.fate.consequence("mild")
        self.assertEqual(mild["absorbs"], 2)
        self.assertTrue(mild["free_invoke"])
        self.assertEqual(engines.fate.consequence("moderate")["absorbs"], 4)
        self.assertEqual(engines.fate.consequence("severe")["absorbs"], 6)
        with self.assertRaises(ValueError):
            engines.fate.consequence("extreme")

    def test_absorb_hit_and_taken_out(self):
        light = engines.fate.absorb_hit(2, [1, 2])
        self.assertTrue(light["ok"])
        self.assertEqual(light["stress_box"], 2)
        self.assertFalse(light["taken_out"])
        self.assertEqual(light["consequences"], [])

        heavy = engines.fate.absorb_hit(5, [1, 2])
        self.assertTrue(heavy["ok"])
        self.assertEqual(heavy["stress_box"], 2)
        self.assertEqual(len(heavy["consequences"]), 2)  # mild + moderate
        self.assertEqual(heavy["remaining"], 0)

        out = engines.fate.absorb_hit(
            8, [1, 2], available=["mild"], use_stress=True)
        self.assertTrue(out["taken_out"])
        self.assertFalse(out["ok"])
        self.assertGreater(out["remaining"], 0)

        no_stress = engines.fate.absorb_hit(2, [1, 2], use_stress=False)
        self.assertTrue(no_stress["ok"])
        self.assertIsNone(no_stress["stress_box"])
        self.assertEqual(no_stress["consequences"][0]["severity"], "mild")

    def test_concede_and_taken_out_helpers(self):
        c = engines.fate.concede()
        self.assertEqual(c.level, "concede")
        self.assertEqual(c.detail["narrate"], "loser")
        self.assertFalse(c.detail["taken_out"])

        t = engines.fate.taken_out(3)
        self.assertEqual(t.level, "taken-out")
        self.assertEqual(t.detail["narrate"], "attacker")
        self.assertTrue(t.detail["taken_out"])

    def test_exchange_order(self):
        order = engines.fate.exchange_order({"a": 1, "b": 3, "c": 3, "d": 0})
        self.assertEqual(order[0], "b")  # first among tied highs keeps insertion
        self.assertEqual(order[1], "c")
        self.assertEqual(order[-1], "d")


class TestFateDispatch(unittest.TestCase):
    def test_profile_rhsp(self):
        p = profile_for("fate")
        self.assertEqual(p["family"], "fate")
        self.assertEqual(p["sheet"], "fudge")
        self.assertTrue(p["hands"])
        self.assertEqual(p["rail"]["hands"], "Fate points")
        self.assertEqual(p["rail"]["you"], "Aspects")
        self.assertEqual(p["labels"]["hands"], "Fate points")

    def test_system_check_invoke(self):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "fate", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "pc", "name": "Ace",
                "skills": {"Shoot": 3}, "hp": 2, "max_hp": 2,
                "fate_points": 3, "aspects": ["Ace Pilot"],
            }],
        })
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller([3, 3, 2, 2])  # +1 +1 0 0
        out = eng.system_check("pc", "Shoot", dc=2, invokes=1)
        self.assertTrue(out.success)
        self.assertEqual(out.detail["shifts"], 5)
        self.assertEqual(out.level, "style")

    def test_system_check_plain(self):
        sc = Scenario.from_dict({
            "id": "t", "ruleset": "fate", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "pc", "name": "Ace",
                "skills": {"Notice": 2}, "hp": 2, "max_hp": 2,
            }],
        })
        eng = Engine(sc.build_campaign("c"))
        eng.roller = FakeRoller([2, 2, 2, 2])  # 0 0 0 0
        out = eng.system_check("pc", "Notice", dc=0)
        self.assertEqual(out.level, "success")
        self.assertEqual(out.detail["shifts"], 2)


class TestFateFixture(unittest.TestCase):
    def test_minimal_validates_and_rolls(self):
        sc = load_scenario(FIXTURE)
        self.assertEqual(sc.ruleset, "fate")
        self.assertEqual(sc.validate(), [])
        eng = Engine(sc.build_campaign("fate-fix"))
        eng.roller = FakeRoller([3, 2, 2, 1])  # +1 0 0 -1 → 0
        out = eng.system_check("pc", "Fight", dc=1, invokes=1)
        self.assertTrue(out.success)
        self.assertIn(out.level, ("success", "style", "tie"))
        pc = eng.campaign.entities["pc"]
        self.assertEqual(pc.data.get("fate_points"), 3)
        self.assertIn("Hard-Boiled PI", pc.data.get("aspects") or [])


if __name__ == "__main__":
    unittest.main()
