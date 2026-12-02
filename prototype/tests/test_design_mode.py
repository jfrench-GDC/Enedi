"""In-play design mode: bed gains, action SFX, and YAML round-trip of place edits."""
from __future__ import annotations

import json
import os
import shutil
import tempfile
import threading
import unittest
import urllib.request

from dmcore.author import read_document, save_document
from dmcore.provider import ScriptedProvider
from dmcore.scenario import load_scenario, optional_gain, parse_sound_ref, sound_from_map
from dmcore.serve import build_app, make_server

from ._util import FakeRoller, copy_scenario, make_campaign

DOCK = os.path.join(os.path.dirname(__file__), "..", "scenarios", "nightmare_dicebound.yaml")
TOKEN = "design-mode-token"


class TestSoundRefs(unittest.TestCase):
    def test_parse_sound_ref_accepts_string_or_gain_map(self):
        self.assertEqual(parse_sound_ref("a.mp3"), {"file": "a.mp3"})
        self.assertEqual(
            parse_sound_ref({"file": "b.mp3", "gain": 0.75}),
            {"file": "b.mp3", "gain": 0.75},
        )
        self.assertIsNone(parse_sound_ref(""))
        self.assertIsNone(parse_sound_ref({}))

    def test_sound_from_map_and_optional_gain(self):
        self.assertEqual(
            sound_from_map({"fail": "x.mp3", "open": {"file": "y.mp3", "gain": 0.4}}, "open"),
            {"file": "y.mp3", "gain": 0.4},
        )
        self.assertIsNone(sound_from_map({"fail": "x.mp3"}, "partial"))
        self.assertAlmostEqual(optional_gain("0.62"), 0.62)
        self.assertIsNone(optional_gain(""))
        self.assertAlmostEqual(optional_gain("nope", default=0.5), 0.5)


class TestDesignModeRoundTrip(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.mkdtemp()
        self.path = copy_scenario(DOCK, self.tmp, "dock.yaml")

    def tearDown(self) -> None:
        shutil.rmtree(self.tmp)

    def test_place_gains_prose_and_sounds_round_trip(self):
        doc = read_document(self.path)
        dock = next(loc for loc in doc["locations"] if loc["id"] == "the-dock")
        dock["description"] = "Rewritten slipway fog for design mode."
        dock["ambience_gain"] = 0.71
        dock["music_gain"] = 0.44
        barrel = next(f for f in dock["features"] if f["id"] == "barrel")
        barrel["prose"]["fail"] = "The wax laughs at you."
        barrel["sounds"] = {
            "fail": "sfx-barrel-fail.mp3",
            "open": {"file": "sfx-barrel-open.mp3", "gain": 0.8},
        }
        letter = next(i for i in doc["items"] if i["id"] == "jamersons-letter")
        letter["sounds"] = {"read": "sfx-paper-read.mp3"}
        captain = next(n for n in doc["npcs"] if n["id"] == "the-captain")
        captain["sounds"] = {"knife_fail": "sfx-knife-fail.mp3"}

        saved = save_document(self.path, doc)
        self.assertTrue(saved["ok"], saved.get("issues"))

        again = read_document(self.path)
        dock = next(loc for loc in again["locations"] if loc["id"] == "the-dock")
        self.assertEqual(dock["description"], "Rewritten slipway fog for design mode.")
        self.assertAlmostEqual(float(dock["ambience_gain"]), 0.71)
        self.assertAlmostEqual(float(dock["music_gain"]), 0.44)
        barrel = next(f for f in dock["features"] if f["id"] == "barrel")
        self.assertEqual(barrel["prose"]["fail"], "The wax laughs at you.")
        self.assertEqual(barrel["sounds"]["fail"], "sfx-barrel-fail.mp3")
        self.assertEqual(barrel["sounds"]["open"]["file"], "sfx-barrel-open.mp3")
        letter = next(i for i in again["items"] if i["id"] == "jamersons-letter")
        self.assertEqual(letter["sounds"]["read"], "sfx-paper-read.mp3")
        captain = next(n for n in again["npcs"] if n["id"] == "the-captain")
        self.assertEqual(captain["sounds"]["knife_fail"], "sfx-knife-fail.mp3")

        loc = load_scenario(self.path).location("the-dock")
        self.assertAlmostEqual(loc.ambience_gain, 0.71)
        self.assertAlmostEqual(loc.music_gain, 0.44)
        feat = next(f for f in loc.features if f.get("id") == "barrel")
        self.assertEqual(feat["sounds"]["fail"], "sfx-barrel-fail.mp3")

    def test_aims_and_journal_round_trip(self):
        doc = read_document(self.path)
        self.assertTrue(doc.get("objectives"))
        self.assertTrue(doc.get("journal"))
        self.assertEqual(doc.get("journal_file"), "minster_journal.yaml")

        doc["objectives"][0]["description"] = "Track him to Room 3 — design mode rewrite."
        entry = next(e for e in doc["journal"] if e.get("id") == "dock-arrival")
        entry["text"] = "The slipway rewrite for design mode."

        saved = save_document(self.path, doc)
        self.assertTrue(saved["ok"], saved.get("issues"))

        again = read_document(self.path)
        self.assertEqual(
            again["objectives"][0]["description"],
            "Track him to Room 3 — design mode rewrite.",
        )
        entry = next(e for e in again["journal"] if e.get("id") == "dock-arrival")
        self.assertEqual(entry["text"], "The slipway rewrite for design mode.")
        # Sibling journal file keeps the book; main YAML keeps the pointer only.
        with open(self.path, encoding="utf-8") as fh:
            main_text = fh.read()
        self.assertIn("journal_file: minster_journal.yaml", main_text)
        self.assertNotIn("The slipway rewrite for design mode.", main_text)
        journal_path = os.path.join(self.tmp, "minster_journal.yaml")
        with open(journal_path, encoding="utf-8") as fh:
            self.assertIn("The slipway rewrite for design mode.", fh.read())


class TestDesignModeEngineSfx(unittest.TestCase):
    def test_examine_barrel_fail_carries_authored_sfx(self):
        _, eng, _ = make_campaign(DOCK)
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        eng.roller = FakeRoller(faces=[1])
        out = eng.examine("pc", "barrel")
        self.assertFalse(out.get("opened"))
        self.assertEqual(out.get("sfx", {}).get("file"), "sfx-barrel-fail.mp3")
        gate = out.get("gate") or {}
        self.assertEqual((gate.get("band_sfx") or {}).get("fail", {}).get("file"),
                         "sfx-barrel-fail.mp3")

    def test_read_letter_carries_authored_sfx(self):
        _, eng, _ = make_campaign(DOCK)
        out = eng.read("pc", "jamersons-letter")
        self.assertEqual(out.get("sfx", {}).get("file"), "sfx-paper-read.mp3")

    def test_knife_fail_carries_authored_sfx(self):
        _, eng, _ = make_campaign(DOCK)
        eng._resolve("pc").data["pool"] = {"Resolve": 1}
        eng.roller = FakeRoller(faces=[1])
        out = eng.talk("pc", "knife", ability="Resolve")
        self.assertEqual(out.get("sfx", {}).get("file"), "sfx-knife-fail.mp3")


class TestDesignModeStateGains(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.mkdtemp()
        self.path = copy_scenario(DOCK, self.tmp, "dock.yaml")
        self.app = build_app(
            self.path, db=":memory:", campaign_id="design",
            provider=ScriptedProvider(["The fog holds."]),
            seed=1, token=TOKEN,
        )
        loc = self.app.scenario.location("the-dock")
        loc.ambience_gain = 0.66
        loc.music_gain = 0.33
        self.httpd = make_server(self.app, "127.0.0.1", 0)
        self.port = self.httpd.server_address[1]
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor())

    def tearDown(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()
        self.app.store.close()
        shutil.rmtree(self.tmp)

    def _url(self, path: str) -> str:
        return f"http://127.0.0.1:{self.port}{path}"

    def test_state_exposes_authored_bed_gains(self):
        self.opener.open(self._url(f"/?k={TOKEN}")).read()
        payload = json.loads(self.opener.open(self._url("/api/state")).read().decode("utf-8"))
        self.assertAlmostEqual(payload["location"]["ambience_gain"], 0.66)
        self.assertAlmostEqual(payload["location"]["music_gain"], 0.33)

    def test_design_mode_script_is_served(self):
        self.opener.open(self._url(f"/?k={TOKEN}")).read()
        body = self.opener.open(self._url("/design_mode.js")).read().decode("utf-8")
        self.assertIn("window.designMode", body)
        self.assertIn("/api/scenario", body)
        self.assertIn("paintAims", body)
        self.assertIn("paintJournal", body)
        index = self.opener.open(self._url(f"/?k={TOKEN}")).read().decode("utf-8")
        self.assertIn('data-tab="aims"', index)
        self.assertIn('data-tab="journal"', index)
        self.assertIn("journal-tab-label", index)
        self.assertIn('width: min(560px, 100%)', index)
