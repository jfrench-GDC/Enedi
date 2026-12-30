"""Multi-seat join / claim (D-014b): QR lobby, private hands, actor binding."""
from __future__ import annotations

import http.cookiejar
import json
import os
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.request

from dmcore.engine import Engine
from dmcore.provider import ScriptedProvider
from dmcore.serve import TABLE_CONNECTION, build_app, make_server

from ._util import hold_presence_stream

HERE = os.path.dirname(__file__)
TOKEN = "seat-token"

MULTI_YAML = """
id: seat-test
title: Seat Test
ruleset: contextbound
starting_location: room
setup: Three seats at the table.
locations:
- id: room
  name: Room
  description: A bare room.
  exits: []
party:
- id: alpha
  name: Alpha
  aspects: [High Concept: First Seat]
  skills: {Craft: 2}
  fate_points: 3
  refresh: 3
  hp: 2
  max_hp: 2
- id: beta
  name: Beta
  aspects: [High Concept: Second Seat]
  skills: {Notice: 2}
  fate_points: 3
  refresh: 3
  hp: 2
  max_hp: 2
- id: gamma
  name: Gamma
  aspects: [High Concept: Third Seat]
  skills: {Will: 2}
  fate_points: 3
  refresh: 3
  hp: 2
  max_hp: 2
"""


class TestSeatRegistry(unittest.TestCase):
    def test_party_size_drives_roster(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "multi.yaml")
            with open(path, "w", encoding="utf-8") as f:
                f.write(MULTI_YAML)
            app = build_app(
                path, db=":memory:", campaign_id="seat-unit",
                provider=ScriptedProvider(["ok"]), token=TOKEN, reset=True,
            )
            try:
                roster = app.seats.roster(app.engine.campaign)
                self.assertEqual(len(roster), 3)
                self.assertTrue(all(r["open"] for r in roster))
                ok, err, claimed = app.claim_seat("beta")
                self.assertTrue(ok)
                self.assertIsNone(err)
                self.assertEqual(claimed["seat"], "beta")
                ok2, err2, _ = app.claim_seat("beta")
                self.assertFalse(ok2)
                self.assertEqual(err2, "seat taken")
                app.release_seat("beta")
                self.assertTrue(app.seats.roster(app.engine.campaign)[1]["open"])
            finally:
                app.store.close()

    def test_view_hides_other_pc_inventory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "multi.yaml")
            with open(path, "w", encoding="utf-8") as f:
                f.write(MULTI_YAML)
            app = build_app(
                path, db=":memory:", campaign_id="seat-view",
                provider=ScriptedProvider(["ok"]), token=TOKEN, reset=True,
            )
            try:
                eng: Engine = app.engine
                alpha = eng.campaign.entity("alpha")
                alpha.data.setdefault("inventory", []).append(
                    {"id": "secret-note", "name": "Secret Note"})
                beta = eng.campaign.entity("beta")
                beta.data.setdefault("inventory", []).append(
                    {"id": "beta-tool", "name": "Beta Tool"})
                as_alpha = eng.view("alpha")
                by_id = {c["id"]: c for c in as_alpha["characters"] if c["kind"] == "pc"}
                self.assertIn("Secret Note", by_id["alpha"]["inventory"])
                self.assertEqual(by_id["beta"]["inventory"], [])
                as_gm = eng.view(None)
                gm_beta = next(c for c in as_gm["characters"] if c["id"] == "beta")
                self.assertIn("Beta Tool", gm_beta["inventory"])
            finally:
                app.store.close()


class SeatHTTPCase(unittest.TestCase):
    manual = False
    guest_token = None

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.tmp.name, "multi.yaml")
        with open(self.path, "w", encoding="utf-8") as f:
            f.write(MULTI_YAML)
        self.app = build_app(
            self.path, db=":memory:", campaign_id="seat-http",
            provider=ScriptedProvider(["The room waits."]),
            seed=1, token=TOKEN, reset=True,
            public_url="https://table.example",
            manual=self.manual,
            guest_token=self.guest_token,
        )
        self.httpd = make_server(self.app, "127.0.0.1", 0)
        self.port = self.httpd.server_address[1]
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()

    def tearDown(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()
        self.app.store.close()
        self.tmp.cleanup()

    def _opener(self) -> urllib.request.OpenerDirector:
        jar = http.cookiejar.CookieJar()
        return urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))

    def _url(self, path: str) -> str:
        return f"http://127.0.0.1:{self.port}{path}"

    def _get(self, opener, path: str) -> tuple[int, dict | bytes]:
        with opener.open(self._url(path)) as r:
            body = r.read()
            ctype = r.headers.get("Content-Type", "")
            if "json" in ctype:
                return r.status, json.loads(body.decode("utf-8"))
            return r.status, body

    def _post(self, opener, path: str, obj: dict) -> tuple[int, dict]:
        req = urllib.request.Request(
            self._url(path), data=json.dumps(obj).encode("utf-8"),
            headers={"Content-Type": "application/json"}, method="POST")
        try:
            with opener.open(req) as r:
                return r.status, json.loads(r.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read().decode("utf-8"))

    def _hold(self, opener):
        stream = hold_presence_stream(opener, self._url("/api/stream"))
        self.addCleanup(stream.close)
        return stream


class TestSeatHTTP(SeatHTTPCase):
    def test_join_url_uses_public_url(self) -> None:
        self.assertEqual(
            self.app.join_url(),
            "https://table.example/join?k=seat-token",
        )

    def test_join_url_prefers_lan_without_public_url(self) -> None:
        self.app.public_url = None
        from unittest import mock
        with mock.patch("dmcore.serve.lan_ips", return_value=["192.168.4.20"]):
            url = self.app.join_url(f"127.0.0.1:{self.port}")
        self.assertEqual(url, f"http://192.168.4.20:{self.port}/join?k={TOKEN}")

    def test_claim_fills_and_isolates(self) -> None:
        a = self._opener()
        b = self._opener()
        self._get(a, f"/join?k={TOKEN}")
        self._get(b, f"/join?k={TOKEN}")

        code, seats = self._get(a, "/api/seats")
        self.assertEqual(code, 200)
        self.assertEqual(len(seats["seats"]), 3)
        self.assertTrue(all(s["open"] for s in seats["seats"]))

        code, claimed = self._post(a, "/api/seats/claim", {"seat": "alpha"})
        self.assertEqual(code, 200)
        self.assertEqual(claimed["seat"], "alpha")
        self.assertEqual(claimed["state"]["pc"]["id"], "alpha")
        self.assertTrue(claimed["state"]["seated"])

        code, again = self._post(b, "/api/seats/claim", {"seat": "alpha"})
        self.assertEqual(code, 409)

        code, beta = self._post(b, "/api/seats/claim", {"seat": "beta"})
        self.assertEqual(code, 200)
        self.assertEqual(beta["state"]["pc"]["id"], "beta")

        # Alpha's private pack must not appear on beta's state hand from alpha inventory.
        alpha = self.app.engine.campaign.entity("alpha")
        alpha.data.setdefault("inventory", []).append(
            {"id": "alpha-only", "name": "Alpha Only", "kind": "tool", "abilities": []})
        code, beta_state = self._get(b, "/api/state")
        self.assertEqual(code, 200)
        self.assertEqual(beta_state["pc"]["id"], "beta")
        hand_ids = {c.get("id") for c in (beta_state.get("hand") or [])}
        self.assertNotIn("alpha-only", hand_ids)

    def test_host_relaunch_resumes_its_own_seat(self) -> None:
        before = self._opener()
        self._get(before, f"/join?k={TOKEN}")
        self.assertEqual(self._post(before, "/api/seats/claim", {"seat": "alpha"})[0], 200)

        relaunched = self._opener()
        self._get(relaunched, f"/join?k={TOKEN}")
        self.assertEqual(self._post(relaunched, "/api/seats/claim", {"seat": "alpha"})[0], 409)
        code, resumed = self._post(relaunched, "/api/seats/claim", {"seat": "alpha", "resume": True})
        self.assertEqual(code, 200)
        self.assertEqual(resumed["state"]["pc"]["id"], "alpha")

    def test_action_requires_seat_when_multi(self) -> None:
        opener = self._opener()
        self._get(opener, f"/gm?k={TOKEN}")
        code, body = self._post(opener, "/api/look", {})
        self.assertEqual(code, 403)
        self.assertIn("seat", body.get("error", "").lower())

    def test_unseated_player_gets_lobby_not_party_sheets(self) -> None:
        phone = self._opener()
        self._get(phone, f"/join?k={TOKEN}")
        code, state = self._get(phone, "/api/state")
        self.assertEqual(code, 200)
        self.assertFalse(state.get("seated"))
        self.assertNotIn("party_sheets", state)
        self.assertNotIn("pc", state)
        self.assertIn("seats", state)

        code, seats = self._get(phone, "/api/seats")
        self.assertEqual(code, 200)
        # Public roster only — no full sheet fields (skills/aspects/etc.).
        for member in seats.get("party") or []:
            self.assertIn("id", member)
            self.assertNotIn("skills", member)
            self.assertNotIn("aspects", member)

    def test_player_cannot_reset_or_release(self) -> None:
        phone = self._opener()
        self._get(phone, f"/join?k={TOKEN}")
        self._post(phone, "/api/seats/claim", {"seat": "alpha"})
        code, body = self._post(phone, "/api/reset", {})
        self.assertEqual(code, 403)
        self.assertIn("gm", body.get("error", "").lower())
        code, body = self._post(phone, "/api/seats/release", {"seat": "alpha"})
        self.assertEqual(code, 403)

    def test_gm_state_includes_party_sheets(self) -> None:
        gm = self._opener()
        self._get(gm, f"/gm?k={TOKEN}")
        code, state = self._get(gm, "/api/state")
        self.assertEqual(code, 200)
        sheets = state.get("party_sheets") or []
        self.assertEqual(len(sheets), 3)
        code, seats = self._get(gm, "/api/seats")
        self.assertEqual(code, 200)
        self.assertTrue(any("hp" in (m or {}) for m in (seats.get("party") or [])))

    def test_release_frees_seat(self) -> None:
        a = self._opener()
        self._get(a, f"/join?k={TOKEN}")
        self._post(a, "/api/seats/claim", {"seat": "gamma"})
        gm = self._opener()
        self._get(gm, f"/gm?k={TOKEN}")
        code, body = self._post(gm, "/api/seats/release", {"seat": "gamma"})
        self.assertEqual(code, 200)
        open_gamma = next(s for s in body["seats"] if s["id"] == "gamma")
        self.assertTrue(open_gamma["open"])

    def test_join_page_serves(self) -> None:
        opener = self._opener()
        code, body = self._get(opener, f"/join?k={TOKEN}")
        self.assertEqual(code, 200)
        self.assertIn(b"Take a seat", body)


class TestHumanGM(SeatHTTPCase):
    manual = True

    def test_host_can_narrate_and_apply_commands_and_player_text_stays_text(self):
        gm = self._opener()
        phone = self._opener()
        self._get(gm, f"/gm?k={TOKEN}")
        self._hold(gm)
        self._get(phone, f"/join?k={TOKEN}")
        code, _ = self._post(phone, "/api/seats/claim", {"seat": "alpha"})
        self.assertEqual(code, 200)
        self._hold(phone)
        code, state = self._post(phone, "/api/turn", {"text": "@damage beta 1"})
        self.assertEqual(code, 200)
        self.assertEqual(state["gm_mode"], "human")
        self.assertEqual(state["transcript"][-1]["role"], "player")
        self.assertEqual(self.app.engine.campaign.entity("beta").hp, 2)
        code, state = self._post(gm, "/api/turn", {"text": "The room darkens.\n@damage beta 1"})
        self.assertEqual(code, 200)
        self.assertEqual(self.app.engine.campaign.entity("beta").hp, 1)
        self.assertTrue(any(line["role"] == "gm" and line["text"] == "The room darkens."
                            for line in state["transcript"]))
        self.assertIsNone(self.app.session.gm)

    def test_dropping_the_gm_stream_detaches_the_table(self):
        """A GM stream holds TABLE_CONNECTION. Dropping it leaves the host table detached."""
        gm = self._opener()
        self._get(gm, f"/gm?k={TOKEN}")
        self.assertFalse(self.app.presence.gate(TABLE_CONNECTION).get("ok"))
        stream = self._hold(gm)
        self.assertTrue(self.app.presence.gate(TABLE_CONNECTION).get("ok"))
        stream.close()
        deadline = time.time() + 5
        while time.time() < deadline and self.app.presence.gate(TABLE_CONNECTION).get("ok"):
            time.sleep(0.05)
        self.assertFalse(self.app.presence.gate(TABLE_CONNECTION).get("ok"))
        before = self.app.engine.campaign.entity("beta").hp
        code, body = self._post(gm, "/api/gm/act", {"op": "damage", "target": "beta", "amount": 1})
        self.assertEqual(code, 400, body)
        self.assertEqual(body.get("code"), "NO_SESSION")
        self.assertEqual(self.app.engine.campaign.entity("beta").hp, before)


class TestRoleScopedTable(SeatHTTPCase):
    guest_token = "test-guest-token"

    def test_guest_invite_claims_seat_without_gaining_host_access(self):
        guest = self._opener()
        host = self._opener()
        self._get(host, f"/gm?k={TOKEN}")
        invite = self._get(host, "/api/seats")[1]["join_url"]
        self.assertIn(f"k={self.guest_token}", invite)
        self.assertNotIn(f"k={TOKEN}", invite)
        self._get(guest, f"/join?k={self.guest_token}")
        for path in ("/gm", "/edit", "/rules", "/api/scenario", "/api/library"):
            with self.subTest(path=path), self.assertRaises(urllib.error.HTTPError) as response:
                # The UI context cookie requests a face; the credential establishes role.
                request = urllib.request.Request(self._url(path),
                    headers={"Cookie": f"dm_token={self.guest_token}; dm_gm=1"})
                urllib.request.urlopen(request)
            self.assertEqual(response.exception.code, 403)
        self.assertEqual(self._post(guest, "/api/look", {})[0], 403)
        self.assertEqual(self._post(guest, "/api/seats/claim", {"seat": "alpha"})[0], 200)
        self._hold(guest)
        self.assertEqual(self._post(guest, "/api/seats/claim", {"seat": "alpha"})[0], 200)
        self.assertEqual(self._post(guest, "/api/seats/claim", {"seat": "beta"})[0], 409)
        stranger = self._opener()
        self._get(stranger, f"/join?k={self.guest_token}")
        self.assertEqual(
            self._post(stranger, "/api/seats/claim", {"seat": "alpha", "resume": True})[0], 409)
        _, state = self._get(guest, "/api/state")
        self.assertEqual(state["pc"]["id"], "alpha")
        self.assertNotIn("party_sheets", state)
        code, checked = self._post(guest, "/api/act", {
            "type": "check", "ability": "Craft", "actor": "beta", "purpose": "create", "dc": 99,
        })
        self.assertEqual(code, 200, checked)
        if checked.get("waiting") == "Waiting for the roll":
            code, checked = self._post(guest, "/api/act", {"type": "continue_roll"})
            self.assertEqual(code, 200, checked)
        self.assertEqual(self.app.engine.campaign.roll_log[-1].actor, "alpha")
        self.assertEqual(checked["last_check"]["difficulty"], 0)
        self.assertEqual(self._post(guest, "/api/act", {
            "type": "damage", "target": "beta", "amount": 1,
        })[0], 400)
        self.assertEqual(self.app.engine.campaign.entity("beta").hp, 2)
        self.assertEqual(self._post(guest, "/api/reset", {})[0], 403)
        self.assertEqual(self._post(guest, "/api/seats/release", {"seat": "beta"})[0], 403)
        self.assertEqual(self._post(guest, "/api/seats/release", {"seat": "alpha"})[0], 200)
        self.assertFalse(self._get(guest, "/api/state")[1]["seated"])
        self.assertEqual(self._post(guest, "/api/audio", {})[0], 403)
        self.assertEqual(self._post(guest, "/api/portraits", {})[0], 403)
        self.assertTrue(self._get(host, "/api/state")[1]["party_sheets"])


class TestSoloStillWorks(unittest.TestCase):
    def test_solo_auto_claims(self) -> None:
        dock = os.path.join(HERE, "python_games", "scenarios", "nightmare_dicebound.yaml")
        app = build_app(
            dock, db=":memory:", campaign_id="solo-seat",
            provider=ScriptedProvider(["Fog."]), seed=1, token="solo-tok",
        )
        httpd = make_server(app, "127.0.0.1", 0)
        port = httpd.server_address[1]
        thread = threading.Thread(target=httpd.serve_forever, daemon=True)
        thread.start()
        try:
            jar = http.cookiejar.CookieJar()
            opener = urllib.request.build_opener(
                urllib.request.HTTPCookieProcessor(jar))
            with opener.open(f"http://127.0.0.1:{port}/?k=solo-tok") as r:
                self.assertEqual(r.status, 200)
            with opener.open(f"http://127.0.0.1:{port}/api/state") as r:
                state = json.loads(r.read().decode("utf-8"))
            self.assertEqual(state["pc"]["id"], "pc")
            self.assertTrue(state.get("seated"))
        finally:
            httpd.shutdown()
            httpd.server_close()
            app.store.close()


if __name__ == "__main__":
    unittest.main()
