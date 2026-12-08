"""Authored dice-pool rulesets: sheet → pool formula → reading, without a builtin fork."""

from __future__ import annotations

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import mock

from dmcore.engines import pool as pool_eng
from dmcore.engines import family_for
from dmcore import systems
from dmcore.engine import Engine, EngineError
from dmcore.state import Campaign, Entity


class TestPoolEngine(unittest.TestCase):
    def test_count_hits_on_six(self):
        out = pool_eng.roll([1, 6, 6, 4], sides=6, success_on=6, need=1, read="count")
        self.assertTrue(out.success)
        self.assertEqual(out.total, 2)
        self.assertEqual(out.detail["hits"], [6, 6])

    def test_need_two_hits(self):
        out = pool_eng.roll([6, 2, 3], sides=6, success_on=6, need=2, read="count")
        self.assertFalse(out.success)
        out = pool_eng.roll([6, 6, 3], sides=6, success_on=6, need=2, read="count")
        self.assertTrue(out.success)

    def test_highest_read(self):
        out = pool_eng.roll([2, 5, 3], sides=6, success_on=5, read="highest")
        self.assertTrue(out.success)
        self.assertEqual(out.total, 5)

    def test_pool_size(self):
        self.assertEqual(pool_eng.pool_size(3, 2), 5)
        self.assertEqual(pool_eng.pool_size(0, 0), 0)


class TestAuthoredRuntime(unittest.TestCase):
    def test_year_zero_overlay_runs(self):
        path = Path(__file__).resolve().parents[1] / "rulesets" / "year-zero.json"
        if not path.is_file():
            self.skipTest("year-zero overlay not present")
        profile = systems.profile_for("year-zero", book=True)
        self.assertEqual(profile["runtime_status"], "authored")
        self.assertTrue(profile["engine"])
        self.assertEqual(profile["family"], "pool")
        self.assertEqual(profile["sheet"], "pool")
        runtime = systems.resolve_runtime("year-zero")
        self.assertEqual(runtime["kind"], "authored")
        self.assertEqual(family_for("year-zero"), "pool")

    def test_blank_written_stays_book_only(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            with mock.patch.object(systems, "OVERLAY_DIR", root):
                systems.save_profile({
                    "name": "Scratch",
                    "family": "blank",
                })
                profile = systems.profile_for("scratch", book=True)
                self.assertEqual(profile["runtime_status"], "book_only")
                self.assertFalse(profile["engine"])
                with self.assertRaisesRegex(ValueError, "runnable engine"):
                    systems.resolve_runtime("scratch")

    def test_promote_blank_to_pool(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            with mock.patch.object(systems, "OVERLAY_DIR", root):
                systems.save_profile({"name": "Custom Hits", "family": "blank"})
                systems.save_profile({
                    "id": "custom-hits",
                    "name": "Custom Hits",
                    "family": "pool",
                    "attributes": ["Strength", "Agility"],
                    "rules": {"success_on": 6, "die_sides": 6, "need": 1, "read": "count"},
                })
                profile = systems.profile_for("custom-hits", book=True)
                self.assertEqual(profile["sheet"], "pool")
                self.assertEqual(profile["runtime_status"], "authored")
                self.assertTrue(profile["engine"])

    def test_authored_storyteller_overlay_runs(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            with mock.patch.object(systems, "OVERLAY_DIR", root):
                systems.save_profile({
                    "name": "Vampire Smoke",
                    "family": "storyteller",
                    "attributes": [
                        "Strength", "Dexterity", "Stamina", "Charisma", "Manipulation",
                        "Appearance", "Perception", "Intelligence", "Wits",
                    ],
                    "credit": {
                        "designer": "Mark Rein·Hagen",
                        "publisher": "White Wolf",
                        "developer": "Enedi",
                    },
                })
                profile = systems.profile_for("vampire-smoke", book=True)
                self.assertEqual(profile["sheet"], "storyteller")
                self.assertEqual(profile["family"], "storyteller")
                self.assertEqual(profile["runtime_status"], "authored")
                self.assertTrue(profile["engine"])
                runtime = systems.resolve_runtime("vampire-smoke")
                self.assertEqual(runtime["kind"], "authored")
                self.assertEqual(family_for("vampire-smoke"), "storyteller")


class TestSystemCheckPool(unittest.TestCase):
    def test_attribute_plus_skill_rolls(self):
        campaign = Campaign(id="c1", scenario_id="s1", ruleset="year-zero")
        hero = Entity(
            id="pc1",
            name="Danna",
            kind="pc",
            data={"attributes": {"Strength": 3}, "skills": {"Fight": 2}},
        )
        campaign.entities[hero.id] = hero
        engine = Engine(campaign)
        faces = iter([6, 1, 6, 2, 3])

        class Fixed:
            def roll(self, formula):
                return type("T", (), {"dice": [next(faces)]})()

        engine.roller = Fixed()
        engine.system_check("pc1", "Strength+Fight")
        check = engine._results[-1]
        self.assertEqual(check["kind"], "check")
        self.assertTrue(check["result"]["success"])
        self.assertEqual(check["result"]["total"], 2)
        self.assertEqual(check["result"]["family"], "pool")

    def test_empty_pool_errors(self):
        campaign = Campaign(id="c1", scenario_id="s1", ruleset="year-zero")
        hero = Entity(
            id="pc1",
            name="Danna",
            kind="pc",
            data={"attributes": {"Strength": 0}, "skills": {"Fight": 0}},
        )
        campaign.entities[hero.id] = hero
        engine = Engine(campaign)
        with self.assertRaises(EngineError):
            engine.system_check("pc1", "Strength+Fight")


class TestVampireMasquerade(unittest.TestCase):
    def test_overlay_is_authored_storyteller(self):
        path = Path(__file__).resolve().parents[1] / "rulesets" / "vampire-masquerade.json"
        if not path.is_file():
            self.skipTest("vampire-masquerade overlay not present")
        profile = systems.profile_for("vampire-masquerade", book=True)
        self.assertEqual(profile["runtime_status"], "authored")
        self.assertTrue(profile["engine"])
        self.assertEqual(profile["family"], "storyteller")
        self.assertEqual(profile["sheet"], "storyteller")
        self.assertNotIn("vampire-masquerade", systems.PROFILES)
        self.assertEqual(profile["credit"]["designer"], "Mark Rein·Hagen")
        self.assertEqual(profile["credit"]["publisher"], "White Wolf")
        self.assertEqual(family_for("vampire-masquerade"), "storyteller")
        kit = profile.get("kit") or {}
        self.assertIn("potence", kit.get("tokens") or {})

    def test_attribute_plus_ability_rolls(self):
        path = Path(__file__).resolve().parents[1] / "rulesets" / "vampire-masquerade.json"
        if not path.is_file():
            self.skipTest("vampire-masquerade overlay not present")
        campaign = Campaign(id="c1", scenario_id="s1", ruleset="vampire-masquerade")
        hero = Entity(
            id="pc1",
            name="Alex",
            kind="pc",
            data={
                "attributes": {"Strength": 3},
                "skills": {"Athletics": 2},
                "pools": {"willpower": 5, "blood": 10},
            },
        )
        campaign.entities[hero.id] = hero
        engine = Engine(campaign)
        faces = iter([8, 6, 2, 9, 1])

        class Fixed:
            def roll(self, formula):
                return type("T", (), {"dice": [next(faces)]})()

        engine.roller = Fixed()
        engine.system_check("pc1", "Strength+Athletics")
        check = engine._results[-1]
        self.assertEqual(check["kind"], "check")
        self.assertTrue(check["result"]["success"])
        self.assertEqual(check["result"]["family"], "storyteller")


if __name__ == "__main__":
    unittest.main()
