"""Scenario party fields each engine expects round-trip into the campaign entity."""
from __future__ import annotations

import os
import re
import unittest

from dmcore.scenario import Scenario
from dmcore.systems import PROFILES


EDITOR = os.path.join(
    os.path.dirname(__file__), "..", "dmcore", "web", "editor.html",
)


class TestSheetEditorCoverage(unittest.TestCase):
    def test_every_engine_profile_has_a_sheet_spec_in_the_editor(self) -> None:
        with open(EDITOR, encoding="utf-8") as fh:
            html = fh.read()
        # Spec entries: `  coc7: {` or `  "ember-lite": {` followed by `name:`.
        flat = set()
        for m in re.finditer(
            r'^\s+(?:"([a-z0-9-]+)"|([a-z0-9-]+)):\s*\{\s*\n\s*name:',
            html, re.M,
        ):
            flat.add(m.group(1) or m.group(2))
        for ruleset_id in PROFILES:
            self.assertIn(ruleset_id, flat, f"editor SHEET_SPECS missing {ruleset_id}")

    def test_party_sheet_fields_reach_the_entity(self) -> None:
        sc = Scenario.from_dict({
            "id": "sheet-fields",
            "ruleset": "fate",
            "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Be"}],
            "party": [{
                "id": "pc", "name": "Ace",
                "hp": 2, "fate_points": 3, "refresh": 3,
                "aspects": ["High Concept"],
                "stunts": ["Sharpshooter"],
                "skills": {"Shoot": 4},
                "heritage": "ignored-on-fate",
                "traits": ["unused"],
                "powers": ["Pattern"],
                "stuff": 1,
                "weapon_group": "ranged",
                "effort": {"Basic": 4},
                "trauma": 1,
                "fp": 5,
                "loot": ["Sword"],
                "consequences": {"mild": "Bruised ego"},
            }],
        })
        self.assertEqual(sc.validate(), [])
        ent = sc.build_campaign("c").entities["pc"].data
        self.assertEqual(ent["aspects"], ["High Concept"])
        self.assertEqual(ent["stunts"], ["Sharpshooter"])
        self.assertEqual(ent["skills"]["Shoot"], 4)
        self.assertEqual(ent["fate_points"], 3)
        self.assertEqual(ent["powers"], ["Pattern"])
        self.assertEqual(ent["stuff"], 1)
        self.assertEqual(ent["heritage"], "ignored-on-fate")
        self.assertEqual(ent["traits"], ["unused"])
        self.assertEqual(ent["weapon_group"], "ranged")
        self.assertEqual(ent["effort"]["Basic"], 4)
        self.assertEqual(ent["trauma"], 1)
        self.assertEqual(ent["fp"], 5)
        self.assertEqual(ent["loot"], ["Sword"])
        self.assertEqual(ent["consequences"]["mild"], "Bruised ego")

    def test_coc_investigator_fields_round_trip(self) -> None:
        sc = Scenario.from_dict({
            "id": "coc-sheet",
            "ruleset": "coc7",
            "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Look"}],
            "party": [{
                "id": "pc", "name": "Rita",
                "occupation": "Journalist", "age": 32, "sex": "F",
                "residence": "Arkham", "birthplace": "Boston",
                "hp": 11, "max_hp": 11, "sanity": 55, "max_sanity": 99,
                "luck": 45, "magic_points": 55, "max_magic_points": 55,
                "mov": 8, "build": 0, "damage_bonus": "0",
                "characteristics": {
                    "STR": 40, "CON": 60, "SIZ": 55, "DEX": 70,
                    "APP": 50, "INT": 80, "POW": 55, "EDU": 75,
                },
                "skills": {"Spot Hidden": 45, "Library Use": 50, "Dodge": 35},
                "occupation_skills": ["Library Use", "Spot Hidden"],
                "weapons": [{"name": ".38 Revolver", "skill": "Firearms (Handgun)",
                             "damage": "1d10", "range": "15 yards", "attacks": "1",
                             "ammo": "6", "malf": "100"}],
                "gear": ["Notebook", "Camera"],
                "spending_level": "Average", "cash": "$15", "assets": "$750",
                "backstory": {"personal": "Keen eyes", "traits": "Curious"},
            }],
        })
        self.assertEqual(sc.validate(), [])
        ent = sc.build_campaign("c").entities["pc"].data
        self.assertEqual(ent["occupation"], "Journalist")
        self.assertEqual(ent["characteristics"]["SIZ"], 55)
        self.assertEqual(ent["skills"]["Library Use"], 50)
        self.assertEqual(ent["occupation_skills"], ["Library Use", "Spot Hidden"])
        self.assertEqual(ent["weapons"][0]["name"], ".38 Revolver")
        self.assertEqual(ent["gear"], ["Notebook", "Camera"])
        self.assertEqual(ent["backstory"]["traits"], "Curious")
        self.assertEqual(ent["magic_points"], 55)
        self.assertEqual(ent["damage_bonus"], "0")

    def test_fitd_and_tiny_fixtures_carry_their_sheet_keys(self) -> None:
        from dmcore.scenario import load_scenario
        here = os.path.join(os.path.dirname(__file__), "..", "scenarios", "fixtures")
        for name, keys in (
            ("fitd_minimal.yaml", ("actions",)),
            ("tiny_minimal.yaml", ("traits", "heritage")),
            ("amber_minimal.yaml", ("ranks",)),
            ("gumshoe_minimal.yaml", ("investigative", "general")),
        ):
            path = os.path.join(here, name)
            if not os.path.isfile(path):
                self.skipTest(f"missing {name}")
            sc = load_scenario(path)
            self.assertEqual(sc.validate(), [], name)
            member = sc.party[0]
            ent = sc.build_campaign("t").entities[member.get("id", "pc")].data
            for key in keys:
                self.assertTrue(member.get(key) or ent.get(key), f"{name} missing {key}")


if __name__ == "__main__":
    unittest.main()
