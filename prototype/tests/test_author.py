"""The scenario editor writes the file, and refuses a scenario that cannot be played."""
import os
import shutil
import tempfile
import unittest

from dmcore.author import check_document, read_document, save_document


DOCK = os.path.join(os.path.dirname(__file__), "..", "scenarios", "nightmare_dicebound.yaml")


class TestAuthor(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.path = os.path.join(self.tmp, "dock.yaml")
        shutil.copyfile(DOCK, self.path)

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
        self.assertEqual(len(again["party"][0]["dice"]), 2)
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
