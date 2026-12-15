"""A character sheet's fields, tracks, budget, and loadout are the rules."""

import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

STUDIO = Path(__file__).resolve().parents[2] / "studio"
if str(STUDIO) not in sys.path:
    sys.path.insert(0, str(STUDIO))

from build_catalog import project, save_studio_book  # noqa: E402

from dmcore import systems  # noqa: E402
from dmcore.contract import compile_profile  # noqa: E402
from dmcore.creation import check  # noqa: E402
from dmcore.procedures import run  # noqa: E402


SHEET = {
    "fields": [{
        "id": "nerve", "type": "number", "owner": "personal",
        "min": 0, "max": 6, "initial": 1,
    }],
    "tracks": [{
        "id": "harm", "owner": "personal", "min": 0, "max": 3, "initial": 0,
        "thresholds": [{"at": 3, "event": "down"}],
    }],
    "budget": 4,
    "loadout": 2,
}

PROCEDURES = {
    "version": 1,
    "revision": "sheet-1",
    "resources": [{
        "id": "nerve", "label": "Nerve", "min": 0, "max": 6, "initial": 0, "owner": "personal",
    }],
    "tracks": [{
        "id": "harm", "label": "Harm", "min": 0, "max": 3, "initial": 0,
    }],
    "procedures": [{
        "id": "search",
        "label": "Search",
        "outputs": [{"name": "total", "type": "number"}],
        "steps": [
            {"op": "adjust", "resource": "nerve", "amount": {"lit": 1}},
            {"op": "set", "name": "total", "type": "number", "value": {"ref": "resource.nerve"}},
            {"op": "adjust", "track": "harm", "amount": {"lit": 3}},
        ],
    }],
}


def profile(nerve=2, gear=None):
    return {
        "id": "field-book",
        "name": "Field Book",
        "family": "blank",
        "sheet": "written",
        "character": SHEET,
        "characters": [{
            "id": "ada",
            "name": "Ada",
            "traits": ["keen"],
            "nerve": nerve,
            "harm": 0,
            "gear": ["lamp"] if gear is None else gear,
        }],
        "procedures": PROCEDURES,
        "procedures_intent": "replace",
    }


class TestCharacterDefinitions(unittest.TestCase):
    def test_a_sheet_compiles_and_a_procedure_changes_the_owner(self):
        compiled = compile_profile(profile())
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        definitions = compiled["document"]["definitions"]
        nerve = next(row for row in definitions["fields"] if row["id"] == "nerve")
        self.assertEqual(nerve["owner"], "personal")
        self.assertEqual(nerve["min"], 0)
        self.assertEqual(nerve["max"], 6)
        harm = next(row for row in definitions["tracks"] if row["id"] == "harm")
        self.assertEqual(harm["max"], 3)
        self.assertEqual(harm["thresholds"], [{"at": 3, "event": "down"}])
        self.assertEqual(definitions["budget"], 4)
        self.assertEqual(definitions["loadout"], 2)
        played = run(compiled["plan"]["document"], "search")
        self.assertEqual(played["outputs"]["total"], 3)
        self.assertIn("down", [event["id"] for event in played["events"]])

        changed = profile(nerve=4)
        again = compile_profile(changed)
        self.assertEqual(run(again["plan"]["document"], "search")["outputs"]["total"], 5)

    def test_a_character_outside_the_sheet_is_refused(self):
        legal = check("field-book", profile()["characters"][0], profile=profile())
        self.assertTrue(legal["ok"], legal["issues"])
        over = check("field-book", profile(nerve=9)["characters"][0], profile=profile(nerve=9))
        self.assertFalse(over["ok"])
        self.assertIn("nerve is outside 0–6.", over["issues"])
        heavy = check(
            "field-book",
            profile(gear=["lamp", "rope", "map"])["characters"][0],
            profile=profile(gear=["lamp", "rope", "map"]),
        )
        self.assertIn("Loadout: 3 carried of 2.", heavy["issues"])
        rich = check("field-book", profile(nerve=5)["characters"][0], profile=profile(nerve=5))
        self.assertIn("Creation budget: 5 spent of 4.", rich["issues"])

    def test_saving_keeps_the_sheet_and_refuses_a_character_past_it(self):
        with TemporaryDirectory() as directory:
            with patch.object(systems, "OVERLAY_DIR", Path(directory)):
                made = systems.save_profile({"name": "Field Book", "family": "blank"})
                draft = project(made, {})
                draft["character"] = SHEET
                draft["world"] = {"climates": {"fog": {"label": "Fog", "severity": 1, "vision": 0, "sanity": 0}}}
                draft["characters"] = [profile(nerve=9)["characters"][0]]
                draft["mechanics"] = {**draft["mechanics"], "procedures": PROCEDURES}
                draft["procedures_intent"] = "replace"
                with self.assertRaises(ValueError) as caught:
                    save_studio_book(draft, {})
                self.assertIn("nerve is outside 0–6.", str(caught.exception))

                draft["characters"] = [profile()["characters"][0]]
                saved = save_studio_book(draft, {})
                self.assertEqual(saved["character"]["budget"], 4)
                live = systems.profile_for(saved["id"], book=True)
                compiled = compile_profile(live)
                self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
                self.assertEqual(run(compiled["plan"]["document"], "search")["outputs"]["total"], 3)
