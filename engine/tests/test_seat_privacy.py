"""P3 multi-seat turn/privacy polish: private sheets, act binding, lobby clarity.

Reinforces D-014b without O-014 remote-sync redesign:
- Seated /api/state must not expose other PCs' pack / Attention / kernel hands.
- /api/act binds to the claimed seat (client actor spoof ignored).
- Unseated lobby state stays free of Frame/Ledger/cache secrets.
- Host/GM unseated tooling may still name an actor (documented exception).
"""
from __future__ import annotations

import http.cookiejar
import json
import os
import tempfile
import threading
import unittest
import urllib.error
import urllib.request

from dmcore import serve as serve_mod
from dmcore.engine import Engine
from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app, make_server

from ._util import hold_presence_stream

HERE = os.path.dirname(__file__)
TOKEN = "seat-privacy-token"
SCENARIO = os.path.join(HERE, "python_games", "scenarios", "signal_accord.yaml")

MULTI_YAML = """
id: seat-privacy
title: Seat Privacy
ruleset: quorum
starting_location: room
setup: Three seats; private Attention and packs.
locations:
- id: room
  name: Room
  description: A bare room.
  exits: []
party:
- id: alpha
  name: Alpha
  role: composer
  attention: 3
  refresh_attention: 3
  hp: 2
  max_hp: 2
- id: beta
  name: Beta
  role: critic
  attention: 5
  refresh_attention: 5
  hp: 2
  max_hp: 2
- id: gamma
  name: Gamma
  role: scout
  attention: 4
  refresh_attention: 4
  hp: 2
  max_hp: 2
facts:
- id: seed-public
  text: A public Ledger seed.
quorum:
  ticks: 6
  opacity: 1
  max_drift: 3
  cache:
  - id: secret-cache
    text: A cache fact seats must not preview.
"""


class SeatPrivacyHTTP(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.tmp.name, "multi.yaml")
        with open(self.path, "w", encoding="utf-8") as f:
            f.write(MULTI_YAML)
        self.app = build_app(
            self.path, db=":memory:", campaign_id="seat-privacy",
            provider=ScriptedProvider(["The room waits."]),
            seed=1, token=TOKEN, reset=True,
        )
        eng: Engine = self.app.engine
        alpha = eng.campaign.entity("alpha")
        alpha.data.setdefault("inventory", []).append(
            {"id": "alpha-pack", "name": "Alpha Pack Note", "kind": "tool", "abilities": []})
        alpha.data["kernel_hand"] = ["alpha_card"]
        beta = eng.campaign.entity("beta")
        beta.data.setdefault("inventory", []).append(
            {"id": "beta-pack", "name": "Beta Pack Note", "kind": "tool", "abilities": []})
        beta.data["kernel_hand"] = ["beta_secret"]
        beta.data["attention"] = 5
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

    def test_lobby_omits_frame_ledger_and_sheets(self) -> None:
        phone = self._opener()
        self._get(phone, f"/join?k={TOKEN}")
        code, state = self._get(phone, "/api/state")
        self.assertEqual(code, 200)
        self.assertFalse(state.get("seated"))
        for key in ("quorum", "pc", "hand", "party_sheets", "authored", "journal"):
            self.assertNotIn(key, state, key)
        self.assertIn("seats", state)

        code, seats = self._get(phone, "/api/seats")
        self.assertEqual(code, 200)
        for member in seats.get("party") or []:
            self.assertIn("id", member)
            for private in ("attention", "skills", "aspects", "inventory", "kernel_hand"):
                self.assertNotIn(private, member, private)

    def test_seated_state_hides_other_pack_attention_and_cache(self) -> None:
        a = self._opener()
        b = self._opener()
        self._get(a, f"/join?k={TOKEN}")
        self._get(b, f"/join?k={TOKEN}")
        self.assertEqual(self._post(a, "/api/seats/claim", {"seat": "alpha"})[0], 200)
        self.assertEqual(self._post(b, "/api/seats/claim", {"seat": "beta"})[0], 200)

        code, alpha_state = self._get(a, "/api/state")
        self.assertEqual(code, 200)
        self.assertEqual(alpha_state["pc"]["id"], "alpha")
        self.assertEqual(alpha_state["pc"]["attention"], 3)
        hand_ids = {c.get("id") for c in (alpha_state.get("hand") or [])}
        self.assertIn("alpha-pack", hand_ids)
        self.assertNotIn("beta-pack", hand_ids)
        self.assertNotIn("party_sheets", alpha_state)

        # Table-public Quorum surface: Ledger yes; raw cache contents no.
        q = alpha_state.get("quorum") or {}
        self.assertTrue(any(f.get("id") == "seed-public" for f in (q.get("ledger") or [])))
        self.assertEqual(q.get("cache_remaining"), 1)
        self.assertNotIn("cache", q)
        blob = json.dumps(alpha_state)
        self.assertNotIn("secret-cache", blob)
        self.assertNotIn("Beta Pack Note", blob)
        self.assertNotIn("beta_secret", blob)

        # Other seats' Attention must not appear on the public party roster.
        for row in alpha_state.get("party") or []:
            self.assertNotIn("attention", row)
            self.assertNotIn("refresh_attention", row)

        code, beta_state = self._get(b, "/api/state")
        self.assertEqual(code, 200)
        self.assertEqual(beta_state["pc"]["attention"], 5)
        beta_hand = {c.get("id") for c in (beta_state.get("hand") or [])}
        self.assertIn("beta-pack", beta_hand)
        self.assertNotIn("alpha-pack", beta_hand)

    def test_act_binds_to_claimed_seat_not_client_actor(self) -> None:
        a = self._opener()
        b = self._opener()
        self._get(a, f"/join?k={TOKEN}")
        self._get(b, f"/join?k={TOKEN}")
        self.assertEqual(self._post(a, "/api/seats/claim", {"seat": "alpha"})[0], 200)
        self.assertEqual(self._post(b, "/api/seats/claim", {"seat": "beta"})[0], 200)
        held_a = hold_presence_stream(a, self._url("/api/stream"))
        held_b = hold_presence_stream(b, self._url("/api/stream"))
        self.addCleanup(held_a.close)
        self.addCleanup(held_b.close)

        # Alpha tries to spend Beta's seat / Attention via spoofed actor.
        code, state = self._post(a, "/api/act", {"type": "pass", "actor": "beta"})
        self.assertEqual(code, 200, state)
        acted = (state.get("quorum") or {}).get("acted_this_pulse") or []
        self.assertEqual(acted, ["alpha"])
        self.assertEqual(self.app.engine.campaign.entity("beta").data.get("attention"), 5)
        # Pass costs 0 Attention; Alpha remains at 3 and is the one who acted.
        self.assertEqual(state["pc"]["id"], "alpha")
        self.assertEqual(state["pc"]["attention"], 3)

        code, beta_state = self._post(b, "/api/act", {"type": "pass", "actor": "alpha"})
        self.assertEqual(code, 200, beta_state)
        acted2 = (beta_state.get("quorum") or {}).get("acted_this_pulse") or []
        self.assertEqual(set(acted2), {"alpha", "beta"})

    def test_host_gm_sees_party_sheets_and_cache_count_only(self) -> None:
        gm = self._opener()
        self._get(gm, f"/gm?k={TOKEN}")
        code, state = self._get(gm, "/api/state")
        self.assertEqual(code, 200)
        sheets = {row["id"]: row for row in (state.get("party_sheets") or [])}
        self.assertEqual(sheets["beta"]["attention"], 5)
        self.assertNotIn("inventory", sheets["beta"])
        q = state.get("quorum") or {}
        self.assertEqual(q.get("cache_remaining"), 1)
        self.assertNotIn("cache", q)
        self.assertNotIn("secret-cache", json.dumps(state.get("quorum") or {}))


class TestEngineViewPrivacy(unittest.TestCase):
    def test_view_hides_other_kernel_hand_and_attention(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "multi.yaml")
            with open(path, "w", encoding="utf-8") as f:
                f.write(MULTI_YAML)
            app = build_app(
                path, db=":memory:", campaign_id="seat-view-priv",
                provider=ScriptedProvider(["ok"]), token=TOKEN, reset=True,
            )
            try:
                eng: Engine = app.engine
                beta = eng.campaign.entity("beta")
                beta.data["kernel_hand"] = ["hidden"]
                beta.data["attention"] = 9
                as_alpha = eng.view("alpha")
                by_id = {c["id"]: c for c in as_alpha["characters"] if c["kind"] == "pc"}
                self.assertEqual(by_id["beta"]["inventory"], [])
                self.assertEqual(by_id["beta"]["kernel_hand"], [])
                self.assertNotIn("attention", by_id["beta"])
                as_gm = eng.view(None)
                gm_beta = next(c for c in as_gm["characters"] if c["id"] == "beta")
                self.assertEqual(gm_beta["kernel_hand"], ["hidden"])
                self.assertEqual(gm_beta["attention"], 9)
            finally:
                app.store.close()


class TestHostActorException(unittest.TestCase):
    def test_unseated_host_tooling_may_name_actor(self) -> None:
        """Documented exception: no claim cookie → actor may be supplied (unit/GM tooling)."""
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "multi.yaml")
            with open(path, "w", encoding="utf-8") as f:
                f.write(MULTI_YAML)
            app = build_app(
                path, db=":memory:", campaign_id="seat-host-act",
                provider=ScriptedProvider(["ok"]), token=TOKEN, reset=True,
            )
            try:
                serve_mod._request_ctx.seat = None
                serve_mod._request_ctx.gm = True
                ok, err, state = app.run_act({"type": "pass", "actor": "gamma"})
                self.assertTrue(ok, err)
                acted = (state.get("quorum") or {}).get("acted_this_pulse") or []
                self.assertEqual(acted, ["gamma"])
            finally:
                serve_mod._request_ctx.seat = None
                serve_mod._request_ctx.gm = False
                app.store.close()


class TestSignalAccordSeatPrivacySmoke(unittest.TestCase):
    """Keep Quorum desk smoke posture: three seats, private Attention, bound acts."""

    def setUp(self) -> None:
        self.app = build_app(
            SCENARIO,
            db=":memory:",
            campaign_id="signal-privacy-smoke",
            provider=ScriptedProvider(["The station waits on the rail."]),
            seed=7,
            token=TOKEN,
            reset=True,
        )
        self.httpd = make_server(self.app, "127.0.0.1", 0)
        self.port = self.httpd.server_address[1]
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()

    def tearDown(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()
        self.app.store.close()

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

    def test_three_seats_cannot_spoof_pass_actor(self) -> None:
        seats = ("composer", "critic", "scout")
        phones = {seat: self._opener() for seat in seats}
        for seat, opener in phones.items():
            self._get(opener, f"/join?k={TOKEN}")
            code, claimed = self._post(opener, "/api/seats/claim", {"seat": seat})
            self.assertEqual(code, 200, claimed)
            held = hold_presence_stream(opener, self._url("/api/stream"))
            self.addCleanup(held.close)

        # Critic cannot spend Scout's Pulse by spoofing actor.
        code, state = self._post(phones["critic"], "/api/act", {
            "type": "pass", "actor": "scout",
        })
        self.assertEqual(code, 200, state)
        self.assertEqual((state.get("quorum") or {}).get("acted_this_pulse") or [], ["critic"])
        self.assertEqual(state["pc"]["id"], "critic")
        # Own Attention visible; other seats' Attention absent from party rows.
        self.assertIsNotNone(state["pc"].get("attention"))
        for row in state.get("party") or []:
            self.assertNotIn("attention", row)


if __name__ == "__main__":
    unittest.main()
