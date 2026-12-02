"""Multi-seat join / claim (D-014b): QR lobby, private hands, actor binding."""
from __future__ import annotations

import http.cookiejar
import json
import os
import tempfile
import threading
import unittest
import urllib.error
import urllib.request

from dmcore.engine import Engine
from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app, make_server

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


class TestSeatHTTP(unittest.TestCase):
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

    def test_join_url_uses_public_url(self) -> None:
        self.assertEqual(
            self.app.join_url(),
            "https://table.example/join?k=seat-token",
        )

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


class TestSoloStillWorks(unittest.TestCase):
    def test_solo_auto_claims(self) -> None:
        dock = os.path.join(HERE, "..", "scenarios", "nightmare_dicebound.yaml")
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
