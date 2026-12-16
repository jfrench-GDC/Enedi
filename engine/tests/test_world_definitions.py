"""Places, climates, conditions, clocks, and tables are the world the procedure reads."""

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


WORLD = {
    "climates": {"fog": {"label": "Fog", "severity": 1, "vision": 2, "sanity": -1}},
    "conditions": {"wet": {"label": "Wet", "modifier": 1}},
    "clocks": {"tide": {"label": "Tide", "max": 4, "initial": 1}},
    "places": {
        "room": {"name": "The room", "climate": "fog", "connections": [{"to": "hall"}]},
        "hall": {"name": "The hall", "climate": "lit"},
    },
    "tables": [{
        "id": "omen",
        "min": 1,
        "max": 6,
        "rows": [
            {"name": "low", "min": 1, "max": 2, "consumer": "search"},
            {"name": "mid", "min": 3, "max": 4, "consumer": "search"},
            {"name": "high", "min": 5, "max": 6, "consumer": "search"},
        ],
    }],
}

PROCEDURES = {
    "version": 1,
    "revision": "world-1",
    "resources": [
        {"id": "fog", "label": "Fog", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
        {"id": "fog-vision", "label": "Fog vision", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
        {"id": "fog-sanity", "label": "Fog sanity", "min": -9, "max": 9, "initial": 0, "owner": "personal"},
        {"id": "wet", "label": "Wet", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
    ],
    "tracks": [{"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0}],
    "procedures": [{
        "id": "search",
        "label": "Search",
        "outputs": [{"name": "total", "type": "number"}],
        "steps": [
            {"op": "adjust", "track": "tide", "amount": {"lit": 1}},
            {"op": "set", "name": "total", "type": "number", "value": {"calc": "add", "of": [
                {"ref": "resource.fog"},
                {"ref": "resource.fog-vision"},
                {"ref": "resource.fog-sanity"},
                {"ref": "resource.wet"},
                {"ref": "track.tide"},
            ]}},
        ],
    }],
}


def _profile(world=None):
    return {
        "id": "world-book",
        "name": "World Book",
        "family": "blank",
        "sheet": "written",
        "world": WORLD if world is None else world,
        "procedures": PROCEDURES,
    }


def _draft(directory, world):
    with patch.object(systems, "OVERLAY_DIR", Path(directory)):
        made = systems.save_profile({"name": "World Book", "family": "blank"})
        draft = project(made, {})
        draft["world"] = world
        draft["mechanics"] = {**draft["mechanics"], "procedures": PROCEDURES}
        draft["procedures_intent"] = "replace"
        return draft


class TestWorldDefinitions(unittest.TestCase):
    def test_a_clock_is_on_the_plan_and_places_climates_and_tables_are_refused(self):
        compiled = compile_profile({
            "id": "world-book",
            "procedures": {
                "version": 1,
                "revision": "world-1",
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "outputs": [{"name": "total", "type": "number"}],
                    "steps": [{
                        "op": "set", "name": "total", "type": "number",
                        "value": {"ref": "track.tide"},
                    }],
                }],
            },
            "world": {
                "clocks": {"tide": {"label": "Tide", "max": 4, "initial": 1}},
                "conditions": {"wet": {"label": "Wet"}},
            },
        })
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        tide = next(track for track in compiled["plan"]["document"]["tracks"] if track["id"] == "tide")
        self.assertEqual(tide["initial"], 1)
        self.assertEqual(tide["max"], 4)
        wet = next(row for row in compiled["plan"]["document"]["conditions"] if row["id"] == "wet")
        self.assertEqual(wet["id"], "wet")
        self.assertNotIn("modifier", wet)
        self.assertEqual(run(compiled["plan"]["document"], "search")["outputs"]["total"], 1)
        higher = compile_profile({
            "id": "world-book",
            "procedures": {
                "version": 1,
                "revision": "world-1",
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "outputs": [{"name": "total", "type": "number"}],
                    "steps": [{
                        "op": "set", "name": "total", "type": "number",
                        "value": {"ref": "track.tide"},
                    }],
                }],
            },
            "world": {
                "clocks": {"tide": {"label": "Tide", "max": 4, "initial": 3}},
                "conditions": {"wet": {"label": "Wet"}},
            },
        })
        self.assertEqual(run(higher["plan"]["document"], "search")["outputs"]["total"], 3)

        refused = compile_profile(_profile())
        self.assertFalse(refused["ok"])
        self.assertIsNone(refused.get("plan"))
        paths = [row["path"] for row in refused["diagnostics"]]
        for path in (
            "world.climates.fog.severity",
            "world.climates.fog.vision",
            "world.climates.fog.sanity",
            "world.conditions.wet.modifier",
            "definitions.places.room",
            "definitions.places.hall",
            "definitions.tables.omen",
        ):
            self.assertIn(path, paths)
        self.assertTrue(all(
            row["code"] == "NOT_EXECUTABLE"
            for row in refused["diagnostics"]
            if row["path"] in (
                "world.climates.fog.severity",
                "definitions.places.room",
                "definitions.tables.omen",
            )
        ))
        for ident in ("fog", "fog-vision", "fog-sanity", "wet"):
            self.assertNotIn(ident, refused.get("sources") or {})

    def test_a_saved_world_reopens_with_the_same_connection(self):
        with TemporaryDirectory() as directory:
            with patch.object(systems, "OVERLAY_DIR", Path(directory)):
                draft = _draft(directory, WORLD)
                first = save_studio_book(draft, {})
                second = save_studio_book(first, {})
                self.assertEqual(second["world"]["places"]["room"]["connections"], [{"to": "hall"}])
                self.assertEqual(second["world"]["clocks"]["tide"]["initial"], 1)
                self.assertEqual(second["world"]["conditions"]["wet"]["modifier"], 1)
                self.assertEqual(second["world"]["tables"][0]["id"], "omen")
                live = compile_profile(systems.profile_for(second["id"], book=True))
                self.assertFalse(live["ok"])
                self.assertIsNone(live.get("plan"))
                self.assertTrue(any(
                    row["path"] == "definitions.places.room" and row["code"] == "NOT_EXECUTABLE"
                    for row in live["diagnostics"]
                ))
                self.assertNotIn("fog", live.get("sources") or {})

    def test_a_gap_or_an_overlap_is_refused_on_save(self):
        gap = {
            "climates": {"fog": {"label": "Fog", "severity": 1, "vision": 0, "sanity": 0}},
            "tables": [{
                "id": "omen",
                "min": 1,
                "max": 6,
                "rows": [
                    {"name": "low", "min": 1, "max": 3, "consumer": "search"},
                    {"name": "high", "min": 5, "max": 6, "consumer": "search"},
                ],
            }],
        }
        overlap = {
            "climates": {"fog": {"label": "Fog", "severity": 1, "vision": 0, "sanity": 0}},
            "tables": [{
                "id": "omen",
                "min": 1,
                "max": 6,
                "rows": [
                    {"name": "low", "min": 1, "max": 4, "consumer": "search"},
                    {"name": "high", "min": 3, "max": 6, "consumer": "search"},
                ],
            }],
        }
        with TemporaryDirectory() as directory:
            with patch.object(systems, "OVERLAY_DIR", Path(directory)):
                with self.assertRaises(ValueError) as gap_error:
                    save_studio_book(_draft(directory, gap), {})
                self.assertIn("missing coverage", str(gap_error.exception))
                with self.assertRaises(ValueError) as overlap_error:
                    save_studio_book(_draft(directory, overlap), {})
                self.assertIn("overlapping coverage", str(overlap_error.exception))
