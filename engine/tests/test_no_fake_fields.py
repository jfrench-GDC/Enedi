"""Every saved field is presentation, or the plan reads it and play changes."""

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


class TestNoFakeFields(unittest.TestCase):
    def test_a_saved_field_is_presentation_or_it_changes_play(self):
        with TemporaryDirectory() as directory:
            with patch.object(systems, "OVERLAY_DIR", Path(directory)):
                saved = _draft(directory)
                live = systems.profile_for(saved["id"], book=True)
                compiled = compile_profile(live)
                self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
                self.assertEqual(run(compiled["plan"]["document"], "search")["outputs"]["total"], 4)
                for key in ("name", "art", "credit", "says", "layout", "rail", "wait"):
                    self.assertIn(key, saved["presentation"])

                prose = dict(saved)
                prose["art"] = "other-cover"
                prose["chapters"][0]["entries"].append({
                    "id": "advice", "kind": "rule", "title": "Advice", "text": "Bring a lamp.",
                })
                prose["procedures_intent"] = "keep"
                again = save_studio_book(prose, {})
                prose_plan = compile_profile(systems.profile_for(again["id"], book=True))
                self.assertEqual(prose_plan["digest"], compiled["digest"])

                played = dict(again)
                played["characters"][0]["traits"] = ["keen", "steady", "quick", "bold"]
                played["kit"]["items"]["lamp"]["light"] = 0
                played["world"]["climates"]["fog"]["severity"] = 3
                played["procedures_intent"] = "keep"
                changed = save_studio_book(played, {})
                moved = compile_profile(systems.profile_for(changed["id"], book=True))
                self.assertNotEqual(moved["digest"], compiled["digest"])
                self.assertEqual(run(moved["plan"]["document"], "search")["outputs"]["total"], 7)
                self.assertEqual(moved["sources"]["ada"], "characters.ada.traits")
                self.assertEqual(moved["sources"]["lamp"], "kit.items.lamp.light")
                self.assertEqual(moved["sources"]["fog"], "world.climates.fog.severity")
