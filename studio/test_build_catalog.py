"""Verify Studio's rules adapter without writing to the author's rules folder."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from dmcore import kernels, systems
from studio.build_catalog import project, reset_studio_book, save_studio_book


class TestStudioRules(unittest.TestCase):
    def test_round_trip_preserves_profile_and_rejects_stale_draft(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            original = systems.profile_for("dicebound", book=True)
            draft = project(original, {})
            action = next(zone for zone in draft["screens"]["player"] if any(
                block["id"] == "actions" for block in zone["blocks"]
            ))
            action["blocks"] = [block for block in action["blocks"] if block["id"] != "actions"]
            off = next(zone for zone in draft["screens"]["player"] if zone["id"] == "off")
            off["blocks"].append({"id": "actions", "title": "Actions"})
            next(tab for tab in draft["screens"]["rail"] if tab["id"] == "play")["label"] = "At the table"
            draft["flags"]["improvised"] = False
            locked = next((chapter["id"], entry["id"]) for chapter in draft["chapters"]
                          for entry in chapter["entries"] if entry["locked"])
            next(entry for chapter in draft["chapters"] if chapter["id"] == locked[0]
                 for entry in chapter["entries"] if entry["id"] == locked[1])["title"] = "Unsafe override"

            saved = save_studio_book(draft, {})
            reopened = systems.profile_for("dicebound", book=True)
            self.assertEqual(saved, project(reopened, {}))
            self.assertIn("actions", reopened["layout"]["player"]["off"])
            self.assertEqual(reopened["rail"]["play"], "At the table")
            self.assertFalse(reopened["improvised"])
            for key, value in original["rules"].items():
                if key == "labels":
                    self.assertEqual({name: reopened["rules"]["labels"][name] for name in value}, value)
                else:
                    self.assertEqual(reopened["rules"][key], value)
            self.assertEqual(reopened["book"], original["book"])
            with self.assertRaisesRegex(ValueError, "changed on disk"):
                save_studio_book(draft, {})

    def test_new_rules_book_remains_reference_only(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            draft = {
                "id": "studio-fixture", "name": "Studio Fixture", "family": "ember",
                "revision": "", "screens": {"player": [], "gm": []},
                "chapters": [{"id": "resolution", "entries": [
                    {"id": "plain-rule", "kind": "rule", "title": "Plain rule", "text": "Roll and compare."},
                ]}],
            }
            saved = save_studio_book(draft, {})
            self.assertFalse(saved["runs"])
            self.assertTrue(saved["revision"])
            self.assertIn("plain-rule", {
                entry["id"] for chapter in saved["chapters"] for entry in chapter["entries"]
            })

    def test_typed_mechanics_and_wait_lines_are_shared_and_validated(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            original = systems.profile_for("dicebound", book=True)
            draft = project(original, {})
            wait_key = next(iter(draft["wait_lines"]))
            draft["mechanics"] = {**draft["mechanics"], "prof_divisor": "4"}
            with self.assertRaisesRegex(ValueError, "incorrectly typed"):
                save_studio_book(draft, {})
            self.assertFalse(list(Path(directory).iterdir()))
            draft["mechanics"]["prof_divisor"] = 4
            draft["wait_lines"] = {**draft["wait_lines"], wait_key: "Listening for the bell."}
            result = save_studio_book(draft, {})
            live = systems.profile_for("dicebound")
            self.assertEqual(live["rules"]["prof_divisor"], 4)
            self.assertEqual(live["wait"][wait_key], "Listening for the bell.")
            self.assertEqual(result["mechanics"], live["rules"])
            with self.assertRaisesRegex(ValueError, "changed on disk"):
                reset_studio_book(draft, {})
            restored = reset_studio_book(result, {})
            self.assertEqual(restored, project(original, {}))

    def test_authored_components_save_and_project_as_independent_slots(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            rule = systems.save_profile({
                "name": "Custom test", "family": "blank", "kernels": kernels.starter(),
                "layout": {"player": {"hero": ["actions"]}},
            })
            self.assertEqual(rule["layout"]["player"]["hero"][:3], [
                "actions", "authored_resources", "authored_actions",
            ])
            draft = project(rule, {})
            hero = next(z["blocks"] for z in draft["screens"]["player"] if z["id"] == "hero")
            resources = next(b for b in hero if b["id"] == "authored_resources")
            self.assertEqual(resources["group"], "authored")
            self.assertNotIn("hands", resources["zones"])
            hero.remove(resources)
            next(z["blocks"] for z in draft["screens"]["player"] if z["id"] == "off").append(resources)
            gm_off = next(z["blocks"] for z in draft["screens"]["gm"] if z["id"] == "off")
            gm_resources = next(b for b in gm_off if b["id"] == "authored_resources")
            gm_off.remove(gm_resources)
            next(z["blocks"] for z in draft["screens"]["gm"] if z["id"] == "scene").insert(0, gm_resources)
            save_studio_book(draft, {})
            live = systems.profile_for(rule["id"])
            self.assertIn("authored_resources", live["layout"]["player"]["off"])
            self.assertIn("authored_actions", live["layout"]["player"]["hero"])
            self.assertEqual(live["layout"]["gm"]["scene"][0], "authored_resources")
