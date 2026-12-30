"""Compilation of rulebooks for requirements 06 and 10."""

import json
import unittest
from pathlib import Path

from tests.host import EngineError, call


ROOT = Path(__file__).resolve().parents[2]


class InstalledCompile(unittest.TestCase):
    def test_valid_costs_guards_and_helpers_compile(self):
        """06. Valid costs, guards, and helpers compile."""
        document = json.loads((ROOT / "core" / "tests" / "harbour.json").read_text())
        report = call("author", document)
        self.assertEqual(report["diagnostics"], [])
        rules = report["plan"]["rules"]
        board = rules["procedures"][0]
        helper = rules["procedures"][1]
        self.assertEqual(board["costs"][0]["account"], "ada.resource.oil")
        self.assertEqual(board["available"]["kind"], "compare")
        self.assertEqual(board["steps"][3]["pass"][0]["procedure"], "port.procedure.warn")
        self.assertEqual(helper["access"], "helper")
        self.assertEqual(helper["id"], "warn")

    def test_a_book_with_no_procedures_keeps_its_definitions_and_book_links(self):
        """10. A book with no procedures keeps characters, kit, world, engine values, seats, and book links."""
        source = {
            "name": "Lamp",
            "family": "blank",
            "sheet": "written",
            "kit": {"items": {"lamp": {"id": "lamp", "name": "Lamp", "light": 2}}},
            "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
            "world": {
                "climates": {"fog": {"label": "Fog", "severity": 1}},
                "places": {
                    "room": {"name": "The room", "connections": [{"to": "hall"}]},
                    "hall": {"name": "The hall"},
                },
            },
            "rules": {"target": 11},
            "layout": {"player": {"hero": ["actions"]}, "gm": {"scene": ["actions"]}},
            "book": {"advice": [{"id": "bell", "rule": "bell", "text": "Sound it."}]},
            "procedures": {"version": 1, "procedures": []},
        }
        compiled = call("bundle", source)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        self.assertEqual(compiled["counts"]["procedures"], 0)
        fields = {
            (row["owner"], row["id"]): row["initial"]["number"]
            for row in compiled["draft"]["rules"]["fields"]
        }
        self.assertEqual(fields[("ada", "nerve")], 2)
        self.assertEqual(fields[("lamp", "light")], 2)
        self.assertEqual(fields[("fog", "severity")], 1)
        self.assertEqual(len(compiled["draft"]["rules"]["places"]), 2)
        self.assertEqual(compiled["draft"]["rules"]["values"][0]["initial"]["number"], 11)
        seats = {(row["id"], row["role"]) for row in compiled["draft"]["rules"]["seats"]}
        self.assertIn(("player", "player"), seats)
        self.assertIn(("gm", "gm"), seats)
        link = {
            "procedure": "actor.procedure.bell",
            "chapter": "book",
            "entry": "bell",
        }
        self.assertEqual(compiled["draft"]["rules"]["book_links"], [link])
        self.assertEqual(compiled["report"]["plan"]["rules"]["book_links"], [link])
        with self.assertRaises(EngineError) as refused:
            call("import_checks", source)
        self.assertIn("nonempty", str(refused.exception))
