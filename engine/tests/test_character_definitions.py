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
    def test_explicit_book_keeps_unrelated_matching_ids_independent(self):
        book = profile(nerve=4)
        book["procedures"] = {**PROCEDURES, "binding_version": 2}
        compiled = compile_profile(book)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        doc = compiled["plan"]["document"]
        nerve = next(r for r in doc["resources"] if r["id"] == "nerve")
        self.assertEqual(nerve["initial"], 0)
        harm = next(r for r in doc["tracks"] if r["id"] == "harm")
        self.assertFalse(harm.get("thresholds"))
        self.assertFalse(doc.get("events"))
        self.assertEqual([r["id"] for r in doc["resources"]], ["nerve"])
        self.assertEqual(run(doc, "search")["outputs"]["total"], 1)

    def test_removing_a_selected_track_refuses_save_without_changing_the_book(self):
        book = profile()
        resource = {**PROCEDURES["resources"][0], "sheet": {"track": "harm"}}
        book["procedures"] = {**PROCEDURES, "binding_version": 2, "resources": [resource]}
        with TemporaryDirectory() as root, patch.object(systems, "OVERLAY_DIR", Path(root)):
            saved = systems.save_profile(book)
            original = (Path(root) / "field-book.json").read_bytes()
            for broken in ([], [{"id": "harm", "owner": "shared"}], [{"id": "harm", "type": "text"}]):
                with self.assertRaisesRegex(ValueError, "harm in tracks"):
                    systems.save_profile({**book, "character": {**SHEET, "tracks": broken}})
                self.assertEqual((Path(root) / "field-book.json").read_bytes(), original)
            self.assertEqual(saved["procedures"]["resources"][0]["sheet"], {"track": "harm"})

    def test_a_sheet_compiles_and_a_procedure_changes_the_owner(self):
        compiled = compile_profile(profile(nerve=1))
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        document = compiled["plan"]["document"]
        nerve = next(row for row in document["resources"] if row["id"] == "nerve")
        self.assertEqual(len([row for row in document["resources"] if row["id"] == "nerve"]), 1)
        self.assertEqual(nerve["owner"], "personal")
        self.assertEqual(nerve["initial"], 1)
        self.assertEqual(nerve["min"], 0)
        self.assertEqual(nerve["max"], 6)
        harm = next(row for row in document["tracks"] if row["id"] == "harm")
        self.assertEqual(harm["max"], 3)
        self.assertEqual(harm["thresholds"], [{"at": 3, "event": "down"}])
        self.assertNotIn("budget", compiled["document"]["definitions"])
        self.assertNotIn("loadout", compiled["document"]["definitions"])
        self.assertEqual(profile()["character"]["budget"], 4)
        self.assertEqual(profile()["character"]["loadout"], 2)
        played = run(document, "search")
        self.assertEqual(played["outputs"]["total"], 2)
        self.assertIn("down", [event["id"] for event in played["events"]])

        changed = profile(nerve=4)
        changed["character"] = {
            **SHEET,
            "fields": [{**SHEET["fields"][0], "initial": 4}],
        }
        again = compile_profile(changed)
        self.assertTrue(again["ok"], again.get("diagnostics"))
        self.assertEqual(run(again["plan"]["document"], "search")["outputs"]["total"], 5)

    def test_two_owners_do_not_collapse_onto_one_resource(self):
        body = profile(nerve=2)
        body["characters"].append({"id": "bea", "name": "Bea", "nerve": 5, "harm": 0})
        body["procedures"] = {
            **body["procedures"],
            "procedures": body["procedures"]["procedures"] + [
                {
                    "id": "read-ada", "label": "Read Ada",
                    "outputs": [{"name": "total", "type": "number"}],
                    "steps": [{"op": "set", "name": "total", "type": "number", "value": {"ref": "resource.ada.nerve"}}],
                },
                {
                    "id": "read-bea", "label": "Read Bea",
                    "outputs": [{"name": "total", "type": "number"}],
                    "steps": [{"op": "set", "name": "total", "type": "number", "value": {"ref": "resource.bea.nerve"}}],
                },
            ],
        }
        compiled = compile_profile(body)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        resources = compiled["plan"]["document"]["resources"]
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "ada.nerve"), 2)
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "bea.nerve"), 5)
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "nerve"), 0)
        document = compiled["plan"]["document"]
        self.assertEqual(run(document, "read-ada")["outputs"]["total"], 2)
        self.assertEqual(run(document, "read-bea")["outputs"]["total"], 5)

        solo = profile(nerve=2)
        solo["procedures"] = {
            **solo["procedures"],
            "procedures": solo["procedures"]["procedures"] + [{
                "id": "read-ada", "label": "Read Ada",
                "outputs": [{"name": "total", "type": "number"}],
                "steps": [{"op": "set", "name": "total", "type": "number", "value": {"ref": "resource.ada.nerve"}}],
            }],
        }
        compiled = compile_profile(solo)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        resources = compiled["plan"]["document"]["resources"]
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "ada.nerve"), 2)
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "nerve"), 0)
        self.assertEqual(run(compiled["plan"]["document"], "read-ada")["outputs"]["total"], 2)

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

                draft["characters"] = [profile(nerve=1)["characters"][0]]
                saved = save_studio_book(draft, {})
                self.assertEqual(saved["character"]["budget"], 4)
                live = systems.profile_for(saved["id"], book=True)
                compiled = compile_profile(live)
                self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
                resources = compiled["plan"]["document"]["resources"]
                self.assertTrue(any(
                    row["id"] == "fog.severity" and row["initial"] == 1 for row in resources
                ))
                bare = dict(live)
                bare["world"] = {}
                compiled = compile_profile(bare)
                self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
                self.assertEqual(run(compiled["plan"]["document"], "search")["outputs"]["total"], 2)
