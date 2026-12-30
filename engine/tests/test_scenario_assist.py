"""Scenario AI assist Phase A: hand-built ops go through check_document / save_document.

No live LLM — ops are fixtures. Commit must not write when validation fails.
"""
import os
import shutil
import tempfile
import unittest

from dmcore.author import apply_scenario_ops, check_document, read_document
from ._util import copy_scenario


DOCK = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml")


def _read_text(path: str) -> str:
    with open(path, encoding="utf-8") as fh:
        return fh.read()


class TestScenarioAssist(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.path = copy_scenario(DOCK, self.tmp, "dock.yaml")
        base = check_document(read_document(self.path))
        self.assertTrue(base["ok"], base.get("issues"))

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def test_upsert_location_with_exit_and_fact(self):
        before = read_document(self.path)
        dock_id = before["starting_location"]
        dock = next(l for l in before["locations"] if l["id"] == dock_id)
        result = apply_scenario_ops(
            [
                {
                    "op": "upsert",
                    "collection": "locations",
                    "id": "vestry",
                    "value": {
                        "name": "Vestry",
                        "exits": [dock_id],
                        "features": [],
                    },
                },
                {
                    "op": "patch",
                    "collection": "locations",
                    "id": dock_id,
                    "fields": {
                        "exits": list(dict.fromkeys([*(dock.get("exits") or []), "vestry"])),
                    },
                },
                {
                    "op": "upsert",
                    "collection": "facts",
                    "id": "letter_seal",
                    "value": {
                        "kind": "gm_secret",
                        "text": "The vestry lock still bears Jamerson's wax.",
                        "known_by": [],
                    },
                },
                {"op": "set", "path": "voice", "value": "Assist draft voice."},
            ],
            path=self.path,
            commit=True,
        )
        self.assertTrue(result["ok"], result.get("issues"))
        again = read_document(self.path)
        vestry = next(l for l in again["locations"] if l["id"] == "vestry")
        self.assertEqual(vestry["name"], "Vestry")
        self.assertIn(dock_id, vestry["exits"])
        dock = next(l for l in again["locations"] if l["id"] == dock_id)
        self.assertIn("vestry", dock["exits"])
        fact = next(f for f in again["facts"] if f["id"] == "letter_seal")
        self.assertIn("Jamerson", fact["text"])
        self.assertEqual(again["voice"].strip(), "Assist draft voice.")

    def test_illegal_clock_verb_refuses_and_skips_save(self):
        before = _read_text(self.path)
        doc_before = read_document(self.path)
        title = doc_before["title"]
        result = apply_scenario_ops(
            [
                {
                    "op": "upsert",
                    "collection": "locations",
                    "id": "vestry",
                    "value": {
                        "name": "Vestry",
                        "exits": [doc_before["starting_location"]],
                        "features": [],
                        "clock": [{"after_round": 2, "do": "omen_meter"}],
                    },
                },
            ],
            path=self.path,
            commit=True,
        )
        self.assertFalse(result["ok"])
        self.assertTrue(
            any("not supported" in i for i in result["issues"]),
            result["issues"],
        )
        self.assertEqual(_read_text(self.path), before)
        self.assertEqual(read_document(self.path)["title"], title)
        self.assertFalse(
            any(l.get("id") == "vestry" for l in read_document(self.path)["locations"])
        )

    def test_bad_structure_refuses_without_write(self):
        before = _read_text(self.path)
        result = apply_scenario_ops(
            [{"op": "set", "path": "starting_location", "value": ""}],
            path=self.path,
            commit=True,
        )
        self.assertFalse(result["ok"])
        self.assertTrue(any("starting_location" in i for i in result["issues"]))
        self.assertEqual(_read_text(self.path), before)

    def test_check_only_does_not_write(self):
        before = _read_text(self.path)
        result = apply_scenario_ops(
            [
                {
                    "op": "upsert",
                    "collection": "facts",
                    "id": "dry_fact",
                    "value": {
                        "kind": "gm_secret",
                        "text": "Only a proposal.",
                        "known_by": [],
                    },
                },
            ],
            path=self.path,
            commit=False,
        )
        self.assertTrue(result["ok"], result.get("issues"))
        self.assertTrue(any(f.get("id") == "dry_fact" for f in result["document"]["facts"]))
        self.assertEqual(_read_text(self.path), before)
        self.assertFalse(
            any(f.get("id") == "dry_fact" for f in read_document(self.path)["facts"])
        )

    def test_layout_fields_are_stripped(self):
        before = read_document(self.path)
        dock_id = before["starting_location"]
        dock = next(l for l in before["locations"] if l["id"] == dock_id)
        result = apply_scenario_ops(
            [
                {
                    "op": "upsert",
                    "collection": "locations",
                    "id": "vestry",
                    "value": {
                        "name": "Vestry",
                        "exits": [dock_id],
                        "features": [
                            {"id": "desk", "name": "Desk", "pos": {"x": 1, "y": 2}},
                        ],
                        "pos": {"x": 9, "y": 9},
                    },
                },
                {
                    "op": "patch",
                    "collection": "locations",
                    "id": dock_id,
                    "fields": {
                        "exits": list(dict.fromkeys([*(dock.get("exits") or []), "vestry"])),
                    },
                },
            ],
            path=self.path,
            commit=True,
        )
        self.assertTrue(result["ok"], result.get("issues"))
        raw = _read_text(self.path)
        self.assertNotIn("pos:", raw)
        vestry = next(l for l in read_document(self.path)["locations"] if l["id"] == "vestry")
        self.assertNotIn("pos", vestry)
        self.assertNotIn("pos", vestry["features"][0])

    def test_unknown_collection_and_illegal_set_path(self):
        bad_collection = apply_scenario_ops(
            [{"op": "upsert", "collection": "party", "id": "pc", "value": {"name": "X"}}],
            path=self.path,
            commit=False,
        )
        self.assertFalse(bad_collection["ok"])
        self.assertTrue(any("collection" in i for i in bad_collection["issues"]))

        bad_set = apply_scenario_ops(
            [{"op": "set", "path": "locations", "value": []}],
            path=self.path,
            commit=False,
        )
        self.assertFalse(bad_set["ok"])
        self.assertTrue(any("not allowed" in i for i in bad_set["issues"]))


if __name__ == "__main__":
    unittest.main()
