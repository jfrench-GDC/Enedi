"""O-014 pragmatic slice: host vs guest invite + /api/state revision polling."""
from __future__ import annotations

import http.cookiejar
import json
import tempfile
import threading
import unittest
import urllib.error
import urllib.request

from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app, make_server

from tests._util import hold_presence_stream

HOST = "remote-host-token"
GUEST = "remote-guest-token"

MULTI_YAML = """
id: remote-auth
title: Remote Auth
ruleset: contextbound
starting_location: room
setup: Two seats; host vs guest credentials.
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
"""


class RemoteAuthHTTP(unittest.TestCase):
    guest_token: str | None = GUEST

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.path = f"{self.tmp.name}/remote.yaml"
        with open(self.path, "w", encoding="utf-8") as f:
            f.write(MULTI_YAML)
        self.app = build_app(
            self.path, db=":memory:", campaign_id="remote-auth",
            provider=ScriptedProvider(["The lantern flickers."]),
            seed=1, token=HOST, reset=True,
            public_url="https://table.example",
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

    def _get(self, opener, path: str, *, headers: dict | None = None):
        req = urllib.request.Request(self._url(path), headers=headers or {}, method="GET")
        try:
            with opener.open(req) as r:
                body = r.read()
                ctype = r.headers.get("Content-Type", "")
                parsed = json.loads(body.decode("utf-8")) if "json" in ctype and body else body
                return r.status, parsed, r.headers
        except urllib.error.HTTPError as e:
            raw = e.read()
            try:
                parsed = json.loads(raw.decode("utf-8")) if raw else {}
            except json.JSONDecodeError:
                parsed = raw
            return e.code, parsed, e.headers

    def _post(self, opener, path: str, obj: dict) -> tuple[int, dict]:
        req = urllib.request.Request(
            self._url(path), data=json.dumps(obj).encode("utf-8"),
            headers={"Content-Type": "application/json"}, method="POST")
        try:
            with opener.open(req) as r:
                return r.status, json.loads(r.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read().decode("utf-8"))


class TestGuestCannotHitGMRoutes(RemoteAuthHTTP):
    def test_guest_token_rejected_for_gm_mutations_and_faces(self) -> None:
        guest = self._opener()
        self._get(guest, f"/join?k={GUEST}")
        self.assertEqual(self._post(guest, "/api/seats/claim", {"seat": "alpha"})[0], 200)
        held = hold_presence_stream(guest, self._url("/api/stream"))
        self.addCleanup(held.close)

        for path in ("/gm", "/edit", "/app", "/rules"):
            with self.subTest(path=path):
                req = urllib.request.Request(
                    self._url(path),
                    headers={"Cookie": f"dm_token={GUEST}; dm_gm=1"},
                )
                with self.assertRaises(urllib.error.HTTPError) as raised:
                    urllib.request.urlopen(req)
                self.assertEqual(raised.exception.code, 403)

        for path, body in (
            ("/api/reset", {}),
            ("/api/launch", {"file": "remote.yaml"}),
            ("/api/invite/rotate", {}),
            ("/api/scenario", {"document": {}, "revision": "x"}),
        ):
            with self.subTest(path=path):
                code, payload = self._post(guest, path, body)
                self.assertEqual(code, 403, payload)
                self.assertIn("gm", payload.get("error", "").lower())

        # Player act still works for the claimed seat.
        code, checked = self._post(guest, "/api/act", {
            "type": "check", "ability": "Craft", "purpose": "create", "dc": 99,
        })
        self.assertEqual(code, 200, checked)


class TestHostTokenRequired(RemoteAuthHTTP):
    def test_host_can_rotate_invite_and_mutate(self) -> None:
        host = self._opener()
        self._get(host, f"/gm?k={HOST}")
        before = self.app.guest_token
        code, body = self._post(host, "/api/invite/rotate", {})
        self.assertEqual(code, 200, body)
        self.assertTrue(body["ok"])
        self.assertNotEqual(body["guest_token"], before)
        self.assertEqual(self.app.guest_token, body["guest_token"])
        self.assertIn(f"k={body['guest_token']}", body["join_url"])
        self.assertNotIn(f"k={HOST}", body["join_url"])

        # Old guest invite no longer authenticates.
        stale = self._opener()
        code, _, _ = self._get(stale, f"/join?k={before}")
        self.assertEqual(code, 403)

        # Host still reaches GM state.
        code, state, _ = self._get(host, "/api/state")
        self.assertEqual(code, 200)
        self.assertIn("party_sheets", state)


class TestEnsureGuestInvite(unittest.TestCase):
    def test_rotate_creates_guest_when_missing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = f"{tmp}/solo-ish.yaml"
            with open(path, "w", encoding="utf-8") as f:
                f.write(MULTI_YAML)
            app = build_app(
                path, db=":memory:", campaign_id="ensure-guest",
                provider=ScriptedProvider(["ok"]), token=HOST, reset=True,
                guest_token=None,
            )
            try:
                self.assertIsNone(app.guest_token)
                minted = app.ensure_guest_invite()
                self.assertEqual(app.guest_token, minted)
                self.assertNotEqual(minted, HOST)
                again = app.ensure_guest_invite()
                self.assertEqual(again, minted)
            finally:
                app.store.close()

    def test_host_and_guest_must_differ(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = f"{tmp}/dup.yaml"
            with open(path, "w", encoding="utf-8") as f:
                f.write(MULTI_YAML)
            with self.assertRaises(ValueError):
                build_app(
                    path, db=":memory:", campaign_id="dup-tok",
                    provider=ScriptedProvider(["x"]), token="same",
                    guest_token="same", reset=True,
                )


class TestStateRevision(RemoteAuthHTTP):
    def test_revision_changes_after_act_and_304_when_unchanged(self) -> None:
        guest = self._opener()
        self._get(guest, f"/join?k={GUEST}")
        self.assertEqual(self._post(guest, "/api/seats/claim", {"seat": "alpha"})[0], 200)
        held = hold_presence_stream(guest, self._url("/api/stream"))
        self.addCleanup(held.close)

        code, state, headers = self._get(guest, "/api/state")
        self.assertEqual(code, 200)
        rev = int(headers.get("X-State-Revision") or state["state_revision"])
        etag = headers.get("ETag")
        self.assertEqual(etag, f'"{rev}"')
        self.assertGreaterEqual(rev, 1)

        code304, body, headers304 = self._get(
            guest, "/api/state", headers={"If-None-Match": etag})
        self.assertEqual(code304, 304)
        self.assertEqual(body, b"" if isinstance(body, (bytes, bytearray)) else body)
        self.assertEqual(headers304.get("ETag"), etag)
        self.assertEqual(int(headers304.get("X-State-Revision")), rev)

        code, acted = self._post(guest, "/api/act", {
            "type": "check", "ability": "Craft", "purpose": "create", "dc": 99,
        })
        self.assertEqual(code, 200, acted)

        code2, state2, headers2 = self._get(
            guest, "/api/state", headers={"If-None-Match": etag})
        self.assertEqual(code2, 200)
        rev2 = int(headers2.get("X-State-Revision") or state2["state_revision"])
        self.assertGreater(rev2, rev)
        self.assertEqual(headers2.get("ETag"), f'"{rev2}"')


class TestSoloKeepsSingleToken(unittest.TestCase):
    def test_solo_without_guest_token_still_hosts(self) -> None:
        import os
        dock = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml")
        app = build_app(
            dock, db=":memory:", campaign_id="solo-remote",
            provider=ScriptedProvider(["Fog."]), seed=1, token="solo-tok",
            guest_token=None,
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
            req = urllib.request.Request(f"http://127.0.0.1:{port}/api/state")
            with opener.open(req) as r:
                state = json.loads(r.read().decode("utf-8"))
                self.assertEqual(state["pc"]["id"], "pc")
                self.assertIn("ETag", r.headers)
                self.assertIn("X-State-Revision", r.headers)
            # Solo shared-token holder can reset (host).
            reset_req = urllib.request.Request(
                f"http://127.0.0.1:{port}/api/reset",
                data=b"{}",
                headers={"Content-Type": "application/json"},
                method="POST",
            )
            with opener.open(reset_req) as r:
                self.assertEqual(r.status, 200)
        finally:
            httpd.shutdown()
            httpd.server_close()
            app.store.close()


if __name__ == "__main__":
    unittest.main()
