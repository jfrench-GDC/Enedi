"""Every saved field is presentation, or the plan reads it and play changes."""

import json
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
from dmcore.procedures import run  # noqa: E402


PROCEDURES = {
    "version": 1,
    "revision": "fields-1",
    "resources": [
        {"id": "ada", "label": "Ada", "min": 0, "max": 6, "initial": 0, "owner": "personal"},
        {"id": "lamp", "label": "Lamp", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
        {"id": "fog", "label": "Fog", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
    ],
    "procedures": [{
        "id": "search",
        "label": "Search",
        "outputs": [{"name": "total", "type": "number"}],
        "steps": [{
            "op": "set",
            "name": "total",
            "type": "number",
            "value": {"calc": "add", "of": [
                {"ref": "resource.ada"},
                {"ref": "resource.lamp"},
                {"ref": "resource.fog"},
            ]},
        }],
    }],
}


def _draft(directory: str) -> dict:
    with patch.object(systems, "OVERLAY_DIR", Path(directory)):
        made = systems.save_profile({"name": "Field Book", "family": "blank"})
        draft = project(made, {})
        draft["art"] = "cover"
        draft["characters"] = [{"id": "ada", "name": "Ada", "traits": ["keen"]}]
        draft["kit"] = {"items": {"lamp": {"id": "lamp", "name": "Lamp", "light": 2}}}
        draft["world"] = {"climates": {"fog": {"label": "Fog", "severity": 1, "vision": 0, "sanity": 0}}}
        draft["mechanics"] = {**draft["mechanics"], "procedures": PROCEDURES}
        draft["procedures_intent"] = "replace"
        return save_studio_book(draft, {})


def _search(resource="nerve"):
    return {
        "version": 1,
        "revision": "fields-1",
        "procedures": [{
            "id": "search",
            "label": "Search",
            "outputs": [{"name": "total", "type": "number"}],
            "steps": [{
                "op": "set", "name": "total", "type": "number",
                "value": {"ref": f"resource.{resource}"},
            }],
        }],
    }


class TestNoFakeFields(unittest.TestCase):
    def test_owned_values_stay_owned_and_a_shared_field_changes_play(self):
        refused = compile_profile({
            "id": "field-book",
            "procedures": PROCEDURES,
            "characters": [
                {"id": "ada", "name": "Ada", "traits": ["keen"]},
                {"id": "bea", "name": "Bea", "traits": ["keen", "steady"]},
            ],
            "kit": {"items": {"lamp": {"id": "lamp", "name": "Lamp", "light": 2}}},
            "world": {"climates": {"fog": {"label": "Fog", "severity": 1, "vision": 0, "sanity": 0}}},
        })
        self.assertTrue(refused["ok"], refused.get("diagnostics"))
        resources = refused["plan"]["document"]["resources"]
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "lamp.light"), 2)
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "fog.severity"), 1)
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "fog.vision"), 0)
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "fog.sanity"), 0)
        for ident in ("ada", "lamp", "fog"):
            self.assertEqual(next(row["initial"] for row in resources if row["id"] == ident), 0)
        for ident in ("ada", "bea", "lamp", "fog"):
            self.assertNotIn(ident, refused["sources"])
        self.assertEqual(refused["sources"]["lamp.light"], "kit.items.lamp.light")

        collided = compile_profile({
            "id": "field-book",
            "character": {
                "fields": [{
                    "id": "nerve", "type": "number", "owner": "personal",
                    "min": 0, "max": 6, "initial": 1,
                }],
            },
            "characters": [
                {"id": "ada", "nerve": 2},
                {"id": "bea", "nerve": 5},
            ],
            "procedures": _search("ada.nerve"),
        })
        self.assertTrue(collided["ok"], collided.get("diagnostics"))
        resources = collided["plan"]["document"]["resources"]
        self.assertFalse(any(row.get("id") == "nerve" for row in resources))
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "ada.nerve"), 2)
        self.assertEqual(next(row["initial"] for row in resources if row["id"] == "bea.nerve"), 5)
        self.assertEqual(run(collided["plan"]["document"], "search")["outputs"]["total"], 2)
        collapsed = compile_profile({
            "id": "field-book",
            "character": {
                "fields": [{
                    "id": "nerve", "type": "number", "owner": "personal",
                    "min": 0, "max": 6, "initial": 1,
                }],
            },
            "characters": [
                {"id": "ada", "nerve": 2},
                {"id": "bea", "nerve": 5},
            ],
            "procedures": _search("nerve"),
        })
        self.assertFalse(collapsed["ok"])
        self.assertTrue(any(
            "resource.nerve" in row["message"] for row in collapsed["diagnostics"]
        ))

        owned = compile_profile({
            "id": "field-book",
            "character": {
                "fields": [{
                    "id": "nerve", "type": "number", "owner": "personal",
                    "min": 0, "max": 6, "initial": 1,
                }],
            },
            "characters": [{"id": "ada", "nerve": 1}, {"id": "bea", "nerve": 1}],
            "procedures": _search(),
        })
        self.assertTrue(owned["ok"], owned.get("diagnostics"))
        nerve = [row for row in owned["plan"]["document"]["resources"] if row["id"] == "nerve"]
        self.assertEqual(len(nerve), 1)
        self.assertEqual(nerve[0]["initial"], 1)
        self.assertEqual(run(owned["plan"]["document"], "search")["outputs"]["total"], 1)
        moved = compile_profile({
            "id": "field-book",
            "character": {
                "fields": [{
                    "id": "nerve", "type": "number", "owner": "personal",
                    "min": 0, "max": 6, "initial": 4,
                }],
            },
            "characters": [{"id": "ada", "nerve": 4}, {"id": "bea", "nerve": 4}],
            "procedures": _search(),
        })
        self.assertEqual(len([row for row in moved["plan"]["document"]["resources"] if row["id"] == "nerve"]), 1)
        self.assertEqual(run(moved["plan"]["document"], "search")["outputs"]["total"], 4)

        plain = compile_profile({"id": "field-book", "procedures": PROCEDURES, "book": {"advice": []}})
        again = compile_profile({
            "id": "field-book",
            "procedures": PROCEDURES,
            "book": {"advice": [{"id": "search", "text": "Bring a lamp."}]},
        })
        self.assertTrue(plain["ok"], plain.get("diagnostics"))
        self.assertEqual(again["digest"], plain["digest"])
        self.assertEqual(run(plain["plan"]["document"], "search")["outputs"]["total"], 0)

    def test_a_saved_presentation_does_not_publish_owned_values(self):
        with TemporaryDirectory() as directory:
            with patch.object(systems, "OVERLAY_DIR", Path(directory)):
                saved = _draft(directory)
                for key in ("name", "art", "credit", "says", "layout", "rail", "wait"):
                    self.assertIn(key, saved["presentation"])
                live = compile_profile(systems.profile_for(saved["id"], book=True))
                self.assertTrue(live["ok"], live.get("diagnostics"))
                for ident in ("ada", "lamp", "fog"):
                    self.assertNotIn(ident, live["sources"])
                self.assertEqual(live["sources"]["lamp.light"], "kit.items.lamp.light")

                prose = dict(saved)
                prose["art"] = "other-cover"
                prose["chapters"][0]["entries"].append({
                    "id": "advice", "kind": "rule", "title": "Advice", "text": "Bring a lamp.",
                })
                prose["procedures_intent"] = "keep"
                again = save_studio_book(prose, {})
                kept = systems.profile_for(again["id"], book=True)
                self.assertEqual(kept["procedures"]["revision"], "fields-1")
                self.assertNotIn("Bring a lamp", json.dumps(kept["procedures"]))

                played = dict(again)
                played["characters"][0]["traits"] = ["keen", "steady", "quick", "bold"]
                played["kit"]["items"]["lamp"]["light"] = 0
                played["world"]["climates"]["fog"]["severity"] = 3
                played["procedures_intent"] = "keep"
                changed = save_studio_book(played, {})
                moved = compile_profile(systems.profile_for(changed["id"], book=True))
                self.assertTrue(moved["ok"], moved.get("diagnostics"))
                resources = moved["plan"]["document"]["resources"]
                self.assertEqual(next(row["initial"] for row in resources if row["id"] == "lamp.light"), 0)
                self.assertEqual(next(row["initial"] for row in resources if row["id"] == "fog.severity"), 3)
                self.assertEqual(
                    systems.profile_for(changed["id"], book=True)["procedures"]["resources"],
                    kept["procedures"]["resources"],
                )
