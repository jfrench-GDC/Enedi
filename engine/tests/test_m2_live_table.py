"""A live table played over HTTP, the way a guest plays it.

The acceptance suites call the engine directly. These go through the server and
its session host, which saves the whole table after every action.
"""

import http.cookiejar
import json
import sqlite3
import tempfile
import threading
import unittest
import urllib.request
from pathlib import Path
from unittest.mock import patch

from dmcore import procedures, session_host, systems
from dmcore.engine import Engine
from dmcore.provider import build_provider
from dmcore.scenario import Scenario
from dmcore.serve import build_app, describe_result, make_server
from dmcore.state import StateStore

from tests._util import FakeRoller, hold_presence_stream

BOOK = {
    "version": 1, "revision": "1",
    "resources": [{"id": "store", "label": "Store", "min": 0, "max": 99, "initial": 0, "owner": "shared"}],
    "procedures": [{
        "id": "signal", "label": "Signal", "actor": "self", "player_action": True,
        "inputs": [], "outputs": [],
        "steps": [{"op": "adjust", "resource": "store", "amount": {"lit": 1}}],
    }],
}
SCENE = {
    "id": "scene", "title": "Table", "ruleset": "book", "starting_location": "quay",
    "locations": [{"id": "quay", "name": "The quay"}],
    "party": [{"id": "ada", "name": "Ada", "hp": 9}, {"id": "bo", "name": "Bo", "hp": 9}],
}


class LiveTable(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        overlays = patch.object(systems, "OVERLAY_DIR", self.folder)
        overlays.start()
        self.addCleanup(overlays.stop)

    def open(self):
        systems.save_profile({"id": "book", "name": "book", "family": "blank",
                              "procedures": BOOK, "procedures_intent": "replace"})
        scene = self.folder / "scene.yaml"
        scene.write_text(json.dumps(SCENE), encoding="utf-8")
        self.db = self.folder / "table.db"
        app = build_app(str(scene), db=str(self.db), campaign_id="live", manual=True, seed=3,
                        provider=build_provider("scripted"), validate=True, force=True,
                        token="HOST", guest_token="GUEST")
        server = make_server(app, "127.0.0.1", 0)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(thread.join, 5)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.at = f"http://127.0.0.1:{server.server_address[1]}"
        self.guest = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
        self.get("/join?k=GUEST")
        self.post("/api/seats/claim", {"seat": "ada"})
        self.stream = hold_presence_stream(self.guest, self.at + "/api/stream")

    def get(self, path):
        with self.guest.open(self.at + path, timeout=60) as answer:
            return answer.read()

    def post(self, path, body):
        request = urllib.request.Request(
            self.at + path, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
        with self.guest.open(request, timeout=60) as answer:
            return json.loads(answer.read())

    def signal(self, command_id):
        return self.post("/api/act", {"type": "kernel_action", "actor": "ada", "action": "signal",
                                      "command_id": command_id})

    def saved(self):
        with sqlite3.connect(self.db) as db:
            (campaign,), = db.execute("select campaign_id from session_host")
        # The settled commands have rows of their own. This is the save as a table reads it back.
        store = StateStore(str(self.db), enable_mirror=False)
        try:
            return json.loads(store._native.load_session_host(campaign))
        finally:
            store.close()

    def store(self):
        return next(row["current"] for row in json.loads(self.get("/api/state"))["authored"]["resources"]
                    if row["id"] == "store")

    def test_every_action_adds_the_same_small_amount_to_the_save(self):
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            self.open()
            sizes = []
            for turn in range(12):
                self.signal(f"signal-{turn}")
                sizes.append(len(json.dumps(self.saved())))
            self.assertEqual(self.store(), 12)
            # Each receipt stays whole enough to answer a retry, and moves nothing twice.
            self.signal("signal-3")
            self.signal("signal-11")
            self.assertEqual(self.store(), 12)
        early, late = sizes[5] - sizes[3], sizes[11] - sizes[9]
        self.assertLess(late, early * 1.5, sizes)
        self.assertLess(sizes[11], 200_000, sizes)
        for receipt in self.saved()["receipts"].values():
            self.assertFalse({"state", "view"} & receipt.keys())

    def test_a_long_game_asks_the_core_no_more_than_a_short_one(self):
        self.open()
        call, asked = session_host._call, []

        def measured(request):
            asked[-1] += len(json.dumps(request))
            return call(request)

        with patch.object(session_host, "_call", measured):
            for turn in range(30):
                asked.append(0)
                self.signal(f"signal-{turn}")
        self.assertLess(asked[29], asked[4] * 1.1, asked)
        saved = self.saved()
        self.assertEqual(len(saved["receipts"]), 30)
        # The event log stays behind, and the save still holds all of it.
        campaign, = saved["campaigns"].values()
        self.assertGreater(len(campaign["events"]), 29)
        self.assertNotIn("held-log", json.dumps(saved))
        # An early command is still known, although its receipt no longer travels each time.
        self.signal("signal-2")
        self.assertEqual(self.store(), 30)


class CheckLines(unittest.TestCase):
    def test_a_check_line_says_what_fell_in_every_kind_of_ruleset(self):
        for ruleset, faces, line in (
            ("vampire-masquerade", 6, "Strength: rolled 6, 6, 6, 6 for 4. Complete."),
            ("year-zero", 1, "Strength: rolled 1, 1, 1, 1 for 0. Fail."),
            ("gurps", 6, "Strength: rolled 6, 6, 6 for 18. Critical fail."),
            ("d20", 6, "Strength: rolled 6 for 10. Fail."),
            ("coc7", 6, "Strength: 66 is a fail (rating 4, regular needed)."),
        ):
            with self.subTest(ruleset=ruleset):
                campaign = Scenario.from_dict({
                    **SCENE, "ruleset": ruleset,
                    "party": [{"id": "ada", "name": "Ada", "hp": 9, "stats": {"Strength": 4}}],
                }).build_campaign(ruleset + "-check", seed=1)
                store = StateStore(enable_mirror=False)
                store.create_campaign(campaign)
                engine = Engine(campaign, store=store, roller=FakeRoller([faces] * 8))
                engine.system_check("ada", "Strength")
                check = next(row for row in engine._results if row["kind"] == "check")
                self.assertEqual(describe_result(check), line)


if __name__ == "__main__":
    unittest.main()
