"""P0 desk smoke: Signal Accord host + 3 seats, propose → cite → seal.

Usability anchors (roadmap U1 / U3), automated without LAN phones:
- Host boots signal_accord; Composer / Critic / Scout claim party seats.
- Scripted propose-with-cites, cite onto Frame, then all three Seals.
- Frame + Ledger keys present in /api/state (desk panel contract).
"""
from __future__ import annotations

import http.cookiejar
import json
import os
import threading
import unittest
import urllib.error
import urllib.request

from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app, make_server

from ._util import hold_presence_stream

HERE = os.path.dirname(__file__)
SCENARIO = os.path.join(HERE, "python_games", "scenarios", "signal_accord.yaml")
TOKEN = "signal-accord-smoke"
SEATS = ("composer", "critic", "scout")


class SignalAccordDeskSmoke(unittest.TestCase):
    def setUp(self) -> None:
        self.app = build_app(
            SCENARIO,
            db=":memory:",
            campaign_id="signal-accord-smoke",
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
            body = e.read().decode("utf-8")
            try:
                payload = json.loads(body)
            except json.JSONDecodeError:
                payload = {"error": body}
            return e.code, payload

    def _act(self, opener, body: dict) -> dict:
        code, state = self._post(opener, "/api/act", body)
        self.assertEqual(code, 200, state)
        self.assertNotIn("Unknown action type", str(state.get("error") or ""))
        meta = ((state.get("transcript") or [{}])[-1] or {}).get("meta") or {}
        if meta.get("kind") == "rejection":
            self.fail(f"hard rejection: {meta}")
        return state

    def _assert_desk_quorum_visible(self, state: dict, *, expect_frame: bool) -> dict:
        """U3: Frame + Ledger findable via keys / rail labels the desk panels use."""
        q = state.get("quorum")
        self.assertIsInstance(q, dict, "quorum block missing from state")
        ledger = q.get("ledger")
        self.assertIsInstance(ledger, list)
        self.assertTrue(ledger, "Ledger empty — desk Pack/Ledger panel would be blank")
        self.assertTrue(all(isinstance(f, dict) and f.get("id") and f.get("text") for f in ledger))

        frame = q.get("frame")
        self.assertIsInstance(frame, list)
        if expect_frame:
            self.assertTrue(frame, "Frame empty after propose — desk Play/Frame panel blank")
            self.assertTrue(all(isinstance(w, dict) and w.get("id") for w in frame))

        rail = ((state.get("system") or {}).get("rail") or {})
        self.assertEqual(rail.get("play"), "Frame", rail)
        self.assertEqual(rail.get("pack"), "Ledger", rail)

        desk = q.get("desk")
        self.assertIsInstance(desk, dict, "quorum.desk find cues missing")
        self.assertEqual(desk.get("frame_label"), "Frame")
        self.assertEqual(desk.get("ledger_label"), "Ledger")
        self.assertTrue(str(desk.get("ledger_summary") or "").startswith("Ledger:"))
        self.assertTrue(desk.get("ledger_lines"))
        if expect_frame:
            self.assertTrue(str(desk.get("frame_summary") or "").startswith("Frame:"))
            self.assertTrue(desk.get("frame_lines"))
        return q

    def test_host_three_seats_propose_cite_seal_win(self) -> None:
        host = self._opener()
        phones = {seat: self._opener() for seat in SEATS}

        # Host opens GM face; three phones join the lobby.
        code, _ = self._get(host, f"/gm?k={TOKEN}")
        self.assertEqual(code, 200)
        for opener in phones.values():
            code, body = self._get(opener, f"/join?k={TOKEN}")
            self.assertEqual(code, 200)
            self.assertIn(b"Take a seat", body)

        # Claim Composer / Critic / Scout (party ids from signal_accord.yaml).
        for seat, opener in phones.items():
            code, claimed = self._post(opener, "/api/seats/claim", {"seat": seat})
            self.assertEqual(code, 200, claimed)
            self.assertEqual(claimed["seat"], seat)
            self.assertEqual(claimed["state"]["pc"]["id"], seat)
            self.assertTrue(claimed["state"]["seated"])
            held = hold_presence_stream(opener, self._url("/api/stream"))
            self.addCleanup(held.close)

        code, roster = self._get(host, "/api/seats")
        self.assertEqual(code, 200)
        self.assertFalse(any(s.get("open") for s in roster["seats"]))

        # U3 mid-table: host + one seated client see seed Ledger before moves.
        code, host_state = self._get(host, "/api/state")
        self.assertEqual(code, 200)
        q0 = self._assert_desk_quorum_visible(host_state, expect_frame=False)
        seed_ids = {f["id"] for f in q0["ledger"]}
        self.assertTrue({"seed-carrier", "seed-scope", "seed-seals"} <= seed_ids, seed_ids)

        code, composer_state = self._get(phones["composer"], "/api/state")
        self.assertEqual(code, 200)
        self._assert_desk_quorum_visible(composer_state, expect_frame=False)
        self.assertEqual(composer_state["pc"]["id"], "composer")

        # Pulse 1 — propose → cite → pass (close pulse with all three seats).
        state = self._act(phones["composer"], {
            "type": "propose",
            "text": "Keep the carrier at residual lock",
            "cites": ["seed-carrier"],
        })
        q = self._assert_desk_quorum_visible(state, expect_frame=True)
        warrant_id = q["frame"][0]["id"]
        self.assertIn("seed-carrier", q["frame"][0].get("cites") or [])

        state = self._act(phones["critic"], {
            "type": "cite",
            "warrant": warrant_id,
            "cites": ["seed-scope"],
        })
        q = self._assert_desk_quorum_visible(state, expect_frame=True)
        cites = q["frame"][0].get("cites") or []
        self.assertIn("seed-carrier", cites)
        self.assertIn("seed-scope", cites)

        state = self._act(phones["scout"], {"type": "pass"})
        self.assertEqual(state["quorum"]["pulse"], 2)

        # Pulse 2 — two Seals + pass (Signal Accord needs all three).
        state = self._act(phones["composer"], {"type": "seal"})
        state = self._act(phones["critic"], {"type": "seal"})
        self.assertEqual(set(state["quorum"]["seals"]), {"composer", "critic"})
        state = self._act(phones["scout"], {"type": "pass"})
        self.assertFalse(state["quorum"].get("locked"))
        self.assertEqual(state["status"], "active")

        # Pulse 3 — third Seal locks the Frame.
        self._act(phones["composer"], {"type": "pass"})
        self._act(phones["critic"], {"type": "pass"})
        state = self._act(phones["scout"], {"type": "seal"})

        self.assertTrue(state["quorum"].get("locked"), state["quorum"])
        self.assertEqual(state["status"], "won")
        self.assertEqual(set(state["quorum"]["seals"]), set(SEATS))
        final = self._assert_desk_quorum_visible(state, expect_frame=True)
        self.assertTrue(final.get("digest"))

        # Host desk still shows Frame / Ledger after Seal win (U3).
        code, host_final = self._get(host, "/api/state")
        self.assertEqual(code, 200)
        host_q = self._assert_desk_quorum_visible(host_final, expect_frame=True)
        self.assertTrue(host_q.get("locked"))
        self.assertEqual(host_final["status"], "won")
        self.assertIn("party_sheets", host_final)


if __name__ == "__main__":
    unittest.main()
