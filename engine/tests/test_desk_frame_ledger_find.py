"""U3 desk findability: Frame + Ledger mid-pulse without a coach.

Asserts /api/state exposes RHSP rail labels (Play=Frame, Pack=Ledger) and
non-empty Frame/Ledger text a seated client can render from quorum.desk —
no facilitator strings required.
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
TOKEN = "frame-ledger-find"
FACILITATOR_MARKERS = (
    "ask the facilitator",
    "ask the gm",
    "host will point",
    "coach",
)


class DeskFrameLedgerFind(unittest.TestCase):
    def setUp(self) -> None:
        self.app = build_app(
            SCENARIO,
            db=":memory:",
            campaign_id="frame-ledger-find",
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

    def _get_raw(self, opener, path: str) -> tuple[int, bytes | dict]:
        with opener.open(self._url(path)) as r:
            body = r.read()
            ctype = r.headers.get("Content-Type", "")
            if "json" in ctype:
                return r.status, json.loads(body.decode("utf-8"))
            return r.status, body

    def _get(self, opener, path: str) -> tuple[int, dict]:
        code, body = self._get_raw(opener, path)
        self.assertIsInstance(body, dict, path)
        return code, body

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

    def _assert_no_facilitator(self, *parts: str) -> None:
        blob = " ".join(parts).lower()
        for marker in FACILITATOR_MARKERS:
            self.assertNotIn(marker, blob, f"facilitator chrome leaked: {marker!r}")

    def _assert_findable(self, state: dict, *, expect_frame: bool) -> dict:
        rail = ((state.get("system") or {}).get("rail") or {})
        self.assertEqual(rail.get("play"), "Frame", rail)
        self.assertEqual(rail.get("pack"), "Ledger", rail)

        q = state.get("quorum")
        self.assertIsInstance(q, dict)
        desk = q.get("desk")
        self.assertIsInstance(desk, dict, "quorum.desk missing — client cannot label Frame/Ledger")
        self.assertEqual(desk.get("frame_label"), "Frame")
        self.assertEqual(desk.get("ledger_label"), "Ledger")
        self.assertEqual(desk.get("play_rail"), "Frame")
        self.assertEqual(desk.get("pack_rail"), "Ledger")

        ledger = q.get("ledger") or []
        self.assertTrue(ledger, "Ledger empty mid-pulse")
        self.assertGreater(desk.get("ledger_count") or 0, 0)
        self.assertTrue(desk.get("ledger_lines"), "desk.ledger_lines empty — nothing to paint")
        self.assertTrue(str(desk.get("ledger_summary") or "").startswith("Ledger:"))
        self.assertIn("fact", str(desk.get("ledger_summary") or "").lower())

        frame = q.get("frame") or []
        if expect_frame:
            self.assertTrue(frame, "Frame empty after propose")
            self.assertGreater(desk.get("frame_count") or 0, 0)
            self.assertTrue(desk.get("frame_lines"), "desk.frame_lines empty — nothing to paint")
            self.assertTrue(desk.get("visible"))
        self.assertTrue(str(desk.get("frame_summary") or "").startswith("Frame:"))
        self.assertIn("warrant", str(desk.get("frame_summary") or "").lower())

        self._assert_no_facilitator(
            desk.get("frame_summary") or "",
            desk.get("ledger_summary") or "",
            *list(desk.get("frame_lines") or []),
            *list(desk.get("ledger_lines") or []),
        )
        return desk

    def test_seated_state_exposes_frame_ledger_find_cues(self) -> None:
        phone = self._opener()
        code, _ = self._get_raw(phone, f"/join?k={TOKEN}")
        self.assertEqual(code, 200)
        code, claimed = self._post(phone, "/api/seats/claim", {"seat": "composer"})
        self.assertEqual(code, 200, claimed)
        self.assertTrue(claimed["state"]["seated"])
        held = hold_presence_stream(phone, self._url("/api/stream"))
        self.addCleanup(held.close)

        code, state = self._get(phone, "/api/state")
        self.assertEqual(code, 200)
        desk0 = self._assert_findable(state, expect_frame=False)
        self.assertEqual(desk0["frame_count"], 0)
        self.assertTrue(desk0["visible"], "seed Ledger alone should show mid-pulse cue")
        self.assertIn("seed-carrier", " ".join(desk0["ledger_lines"]))

        # Mid-pulse: propose puts a warrant on the Frame; cite adds a Ledger fact id.
        code, after = self._post(phone, "/api/act", {
            "type": "propose",
            "text": "Keep the carrier at residual lock",
            "cites": ["seed-carrier"],
        })
        self.assertEqual(code, 200, after)
        desk1 = self._assert_findable(after, expect_frame=True)
        self.assertEqual(desk1["frame_count"], 1)
        self.assertIn("Keep the carrier at residual lock", desk1["frame_lines"][0])
        self.assertEqual(desk1["frame_summary"], "Frame: 1 warrant")
        self.assertRegex(desk1["ledger_summary"], r"^Ledger: \d+ facts?$")


if __name__ == "__main__":
    unittest.main()
