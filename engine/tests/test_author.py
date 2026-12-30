"""The scenario editor writes the file, and refuses a scenario that cannot be played."""
import os
import shutil
import tempfile
import unittest

from dmcore.author import check_document, read_document, save_document
from ._util import copy_scenario


DOCK = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml")


class TestAuthor(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.path = copy_scenario(DOCK, self.tmp, "dock.yaml")

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def test_a_save_keeps_the_party_and_a_hard_error_does_not_write(self):
        before = open(self.path, encoding="utf-8").read()
        doc = read_document(self.path)
        doc["title"] = "The Dock, revised"
        doc["party"] = []
        saved = save_document(self.path, doc)
        self.assertTrue(saved["ok"], saved.get("issues"))
        again = read_document(self.path)
        self.assertEqual(again["title"], "The Dock, revised")
        self.assertEqual(again["party"][0]["id"], "pc")
        self.assertEqual(len(again["party"][0]["dice"]), 4)
        knife = next(i for i in again["items"] if i["id"] == "knife")
        self.assertIn("hard_stab", [a.get("name") for a in knife["abilities"]])

        refused = save_document(self.path, {"starting_location": ""})
        self.assertFalse(refused["ok"])
        self.assertTrue(any("starting_location" in i for i in refused["issues"]))
        self.assertEqual(read_document(self.path)["title"], "The Dock, revised")
        self.assertNotEqual(open(self.path, encoding="utf-8").read(), before)
        self.assertTrue(os.path.exists(self.path + ".bak"))

    def test_two_things_in_the_open_is_a_warning(self):
        doc = read_document(self.path)
        for item in doc["items"]:
            if item["id"] in ("knife", "crowbar"):
                item["tucked"] = False
        checked = check_document(doc)
        self.assertTrue(checked["ok"], checked["issues"])
        self.assertTrue(any("in the open" in w for w in checked["warnings"]), checked["warnings"])

    def test_a_place_keeps_its_ambience_and_music(self):
        from dmcore.scenario import load_scenario
        doc = read_document(self.path)
        dock = next(l for l in doc["locations"] if l["id"] == "the-dock")
        dock["ambience"] = "slipway-fog.ogg"
        dock["music"] = "requiem.ogg"
        saved = save_document(self.path, doc)
        self.assertTrue(saved["ok"], saved.get("issues"))
        again = read_document(self.path)
        dock = next(l for l in again["locations"] if l["id"] == "the-dock")
        self.assertEqual(dock["ambience"], "slipway-fog.ogg")
        self.assertEqual(dock["music"], "requiem.ogg")
        loc = load_scenario(self.path).location("the-dock")
        self.assertEqual(loc.ambience, "slipway-fog.ogg")
        self.assertEqual(loc.music, "requiem.ogg")

    def test_a_door_and_a_pool_round_trip_without_becoming_rules(self):
        doc = read_document(self.path)
        dock = next(l for l in doc["locations"] if l["id"] == "the-dock")
        dock["doors"] = [{"to": "the-causeway", "locked": True, "opens_with": "knife"}]
        crate = next(f for f in dock["features"] if f["id"] == "crate")
        crate["pool"] = ["crowbar"]
        saved = save_document(self.path, doc)
        self.assertTrue(saved["ok"], saved.get("issues"))
        again = read_document(self.path)
        dock = next(l for l in again["locations"] if l["id"] == "the-dock")
        self.assertEqual(dock["doors"][0]["opens_with"], "knife")
        self.assertTrue(dock["doors"][0]["locked"])
        crate = next(f for f in dock["features"] if f["id"] == "crate")
        self.assertEqual(crate["pool"], ["crowbar"])
        self.assertTrue(next(i for i in again["items"] if i["id"] == "crowbar")["tucked"])
        self.assertFalse(next(i for i in again["items"] if i["id"] == "lantern")["tucked"])

    def test_editor_layout_is_stripped_before_the_file_is_written(self):
        doc = read_document(self.path)
        dock = next(l for l in doc["locations"] if l["id"] == "the-dock")
        dock["pos"] = {"x": 120, "y": 80}
        dock["features"][0]["pos"] = {"x": 5, "y": 6}
        dock["doors"] = [{"to": "the-causeway", "pos": {"x": 1, "y": 2}}]
        saved = save_document(self.path, doc)
        self.assertTrue(saved["ok"], saved.get("issues"))
        raw = open(self.path, encoding="utf-8").read()
        self.assertNotIn("pos:", raw)
        again = read_document(self.path)
        dock = next(l for l in again["locations"] if l["id"] == "the-dock")
        self.assertNotIn("pos", dock)
        self.assertNotIn("pos", dock["features"][0])
        self.assertNotIn("pos", dock["doors"][0])

    def test_dangling_references_are_warnings_not_refusals(self):
        doc = read_document(self.path)
        dock = next(l for l in doc["locations"] if l["id"] == "the-dock")
        dock["exits"] = [*dock.get("exits", []), "the-nowhere"]
        doc["items"][0]["at"] = "the-nowhere"
        doc["facts"][0]["known_by"] = ["nobody"]
        doc["npcs"][0]["reacts_to"] = ["no-such-secret"]
        checked = check_document(doc)
        self.assertTrue(checked["ok"], checked["issues"])
        warnings = "\n".join(checked["warnings"])
        self.assertIn("the-nowhere", warnings)
        self.assertIn("nobody", warnings)
        self.assertIn("no-such-secret", warnings)

    def test_a_page_keeps_what_it_says(self):
        doc = read_document(self.path)
        letter = next(i for i in doc["items"] if i["id"] == "jamersons-letter")
        chart = next(i for i in doc["items"] if i["id"] == "harbour-chart")
        self.assertIn("Minster-on-Sea", letter["text"])
        self.assertIn("missing", letter["journal"])
        self.assertEqual(
            chart["discovers"],
            ["the-causeway", "the-town-square", "the-side-street",
             "the-fish-market", "the-inn", "the-warehouse", "the-garden"])
        self.assertIn("side street", chart["journal"].lower())
        self.assertIn("inn", chart["text"].lower())
        self.assertIn("warehouse", chart["text"].lower())
        self.assertIn("fish market", chart["text"].lower())
        letter["text"] = letter["text"] + " A postscript."
        saved = save_document(self.path, doc)
        self.assertTrue(saved["ok"], saved.get("issues"))
        again = read_document(self.path)
        letter = next(i for i in again["items"] if i["id"] == "jamersons-letter")
        chart = next(i for i in again["items"] if i["id"] == "harbour-chart")
        self.assertIn("postscript", letter["text"])
        self.assertIn("missing", letter["journal"])
        self.assertEqual(
            chart["discovers"],
            ["the-causeway", "the-town-square", "the-side-street",
             "the-fish-market", "the-inn", "the-warehouse", "the-garden"])
        self.assertEqual(chart["kind"], "document")

    def test_a_duplicate_place_id_is_called_out(self):
        doc = read_document(self.path)
        doc["locations"][1]["id"] = doc["locations"][0]["id"]
        checked = check_document(doc)
        self.assertTrue(any("duplicate place id" in w for w in checked["warnings"]),
                        checked["warnings"])

    def test_a_character_sheet_and_a_reaction_round_trip(self):
        doc = read_document(self.path)
        doc["party"][0]["name"] = "Ada Mayhew"
        doc["party"][0]["hp"] = 18
        doc["party"][0]["sanity"] = 7
        block = next(r for r in doc["reactions"] if r["id"] == "block")
        block["defence"] = 3
        saved = save_document(self.path, doc)
        self.assertTrue(saved["ok"], saved.get("issues"))
        again = read_document(self.path)
        self.assertEqual(again["party"][0]["name"], "Ada Mayhew")
        self.assertEqual(again["party"][0]["hp"], 18)
        self.assertEqual(again["party"][0]["sanity"], 7)
        self.assertEqual(len(again["party"][0]["dice"]), 4)
        block = next(r for r in again["reactions"] if r["id"] == "block")
        self.assertEqual(block["defence"], 3)
