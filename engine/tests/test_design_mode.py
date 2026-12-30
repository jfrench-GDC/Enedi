"""In-play design mode: bed gains, action SFX, and YAML round-trip of place edits."""
from __future__ import annotations

import json
import os
import shutil
import tempfile
import threading
import unittest
import urllib.error
import urllib.request

from dmcore.author import document_revision, read_document, save_document
from dmcore.provider import ScriptedProvider
from dmcore.scenario import load_scenario, optional_gain, parse_sound_ref, sound_from_map
from dmcore.serve import build_app, make_server

from ._util import FakeRoller, copy_scenario, hold_presence_stream, make_campaign

DOCK = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml")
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

    def test_revision_is_bound_to_scenario_file_even_for_identical_content(self):
        identical = os.path.join(self.tmp, "other.yaml")
        shutil.copyfile(self.path, identical)
        document = read_document(self.path)
        self.assertEqual(document, read_document(identical))
        self.assertNotEqual(
            document_revision(self.path, document),
            document_revision(identical, document),
        )

    def test_new_campaign_resumes_with_its_transcript_after_restart(self):
        db = os.path.join(self.tmp, "campaign.sqlite")

        def reopen():
            return build_app(self.path, db=db, campaign_id="design", provider=ScriptedProvider())

        app = reopen()
        try:
            original = app.engine.campaign.id
            app.reset()
            active = app.engine.campaign.id
            self.assertNotEqual(original, active)
            app.transcript.append({"role": "system", "text": "Remember the slipway."})
            app._persist_transcript()
        finally:
            app.store.close()
        app = reopen()
        try:
            self.assertEqual(app.engine.campaign.id, active)
            self.assertEqual(app.transcript[-1]["text"], "Remember the slipway.")
            self.assertEqual(app.store.load_campaign(original).id, original)
        finally:
            app.store.close()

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
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["crowbar", "lantern"]
        eng.take("pc", "lantern")
        eng.take("pc", "crowbar")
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
        eng.talk("pc", "ask")
        eng._resolve("pc").data["pool"] = {"Insight": 1}
        eng.roller = FakeRoller(faces=[1])
        out = eng.talk("pc", "knife", ability="Insight")
        self.assertEqual(out.get("sfx", {}).get("file"), "sfx-knife-fail.mp3")


class TestDesignModeStateGains(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.mkdtemp()
        self.path = copy_scenario(DOCK, self.tmp, "dock.yaml")
        self.db = os.path.join(self.tmp, "table.sqlite")
        self.app = build_app(
            self.path, db=self.db, campaign_id="design",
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

    def test_scenario_rejects_stale_draft_and_keeps_newer_yaml(self):
        self.opener.open(self._url(f"/gm?k={TOKEN}")).close()
        endpoint = self._url("/api/scenario")
        with self.opener.open(endpoint) as response:
            snapshot = json.load(response)
        document = snapshot["document"]

        def post(**fields):
            request = urllib.request.Request(
                endpoint, json.dumps(fields).encode(), {"Content-Type": "application/json"},
            )
            with self.opener.open(request) as response:
                return json.load(response)

        first_title = "First saved design"
        document["title"] = first_title
        checked = post(document=document, revision=snapshot["revision"], dry=True)
        self.assertTrue(checked["ok"], checked.get("issues"))
        self.assertNotEqual(read_document(self.path)["title"], first_title)
        saved = post(document=document, revision=snapshot["revision"])
        self.assertNotEqual(saved["revision"], snapshot["revision"])
        document["title"] = "Out-of-date design"
        with self.assertRaises(urllib.error.HTTPError) as err:
            post(document=document, revision=snapshot["revision"])
        self.assertEqual(err.exception.code, 409)
        self.assertEqual(read_document(self.path)["title"], first_title)

    def test_state_exposes_authored_bed_gains(self):
        self.opener.open(self._url(f"/?k={TOKEN}")).read()
        payload = json.loads(self.opener.open(self._url("/api/state")).read().decode("utf-8"))
        self.assertAlmostEqual(payload["location"]["ambience_gain"], 0.66)
        self.assertAlmostEqual(payload["location"]["music_gain"], 0.33)

    def test_dicebound_edit_bind_roll_and_resume_through_shared_api(self):
        self.opener.open(self._url(f"/gm?k={TOKEN}")).close()

        def call(path, body=None):
            url = self._url(path)
            if body is not None:
                url = urllib.request.Request(
                    url, json.dumps(body).encode(), {"Content-Type": "application/json"},
                )
            with self.opener.open(url) as response:
                return json.load(response)

        snapshot = call("/api/scenario")
        snapshot["document"]["title"] = "Dicebound parity playtest"
        body = {"document": snapshot["document"], "revision": snapshot["revision"]}
        self.assertTrue(call("/api/scenario", {**body, "dry": True})["ok"])
        self.assertTrue(call("/api/scenario", body)["ok"])
        call("/api/reset", {})
        self.opener.open(self._url(f"/?k={TOKEN}")).close()
        held = hold_presence_stream(self.opener, self._url("/api/stream"))
        self.addCleanup(held.close)
        dice = self.app.engine._resolve("pc").data["dice"]
        forged = call("/api/character", {"dice": dice, "hp": 15, "sanity": 10})
        self.assertTrue(forged["pc"]["vitals_chosen"])
        call("/api/glance", {})
        parked = call("/api/round", {})
        self.assertEqual(parked.get("waiting"), "Waiting for the roll")
        rolled = call("/api/act", {"type": "continue_roll"})
        self.assertTrue(rolled["last_shown"])
        active = self.app.engine.campaign.id

        restored = build_app(self.path, db=self.db, campaign_id="design", provider=ScriptedProvider())
        try:
            self.assertEqual(restored.scenario.title, "Dicebound parity playtest")
            self.assertEqual(restored.engine.campaign.id, active)
            self.assertTrue(restored.engine._resolve("pc").data["vitals_chosen"])
            self.assertEqual(restored.last_shown, rolled["last_shown"])
        finally:
            restored.store.close()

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
