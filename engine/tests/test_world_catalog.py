"""The ruleset world catalog: what the builder's World editor offers and saves."""

from __future__ import annotations

import unittest

from dmcore import world


class TestWorldCatalog(unittest.TestCase):
    def test_a_new_world_has_every_section(self):
        full = world.normalize_world(None)
        for key in ("climates", "surfaces", "statuses", "damage_tags", "unlock_triggers", "npc_line_keys",
                    "trigger_kinds", "clock_types", "clock_ops"):
            self.assertTrue(full[key], key)

    def test_damage_tags_are_lowercased_and_deduplicated(self):
        out = world.normalize_world({"damage_tags": ["Cut", "cut", " Holy Fire ", ""]})
        self.assertEqual(out["damage_tags"], ["cut", "holy_fire"])
        self.assertIn("pierce", world.normalize_world({"damage_tags": []})["damage_tags"])

    def test_statuses_are_trimmed_and_deduplicated_without_regard_to_case(self):
        out = world.normalize_world({"statuses": ["Poisoned", "poisoned", " Burning ", ""]})
        self.assertEqual(out["statuses"], ["Poisoned", "Burning"])

    def test_an_empty_status_list_restores_the_defaults(self):
        out = world.normalize_world({"statuses": []})
        self.assertIn("Bleeding", out["statuses"])

    def test_a_climate_row_round_trips_as_numbers(self):
        out = world.normalize_world({"climates": {"smoke": {"label": "Smoke", "severity": "2",
                                                              "vision": 1, "sanity": -1,
                                                              "entry_heal": -4, "weather": True}}})
        self.assertEqual(out["climates"]["smoke"], {
            "label": "Smoke", "severity": 2, "vision": 1, "sanity": -1, "entry_heal": 0,
            "weather": True,
        })

    def test_the_built_in_trigger_kinds_cannot_be_removed(self):
        out = world.normalize_world({"trigger_kinds": {"flood": {"label": "Flood", "params": ["level"]}}})
        self.assertIn("flood", out["trigger_kinds"])
        self.assertIn("place_round", out["trigger_kinds"])


if __name__ == "__main__":
    unittest.main()
