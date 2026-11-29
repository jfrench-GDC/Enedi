"""The solo phone + PC server (milestone M1).

These tests pin the *transport*, not the rules: the token gate, the phone payload,
the dice buttons, and — most importantly — that a rejected action still leaves the
campaign unchanged when it arrives over HTTP. The rules themselves are covered by
``test_dicebound.py`` / ``test_engine.py``; the server must not grow a second path.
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

from ._util import FakeRoller, signature

HERE = os.path.dirname(__file__)
DOCK = os.path.join(HERE, "..", "scenarios", "nightmare_dicebound.yaml")
TOKEN = "test-token"


class TestServer(unittest.TestCase):
    def setUp(self) -> None:
        self.app = build_app(
            DOCK, db=":memory:", campaign_id="srv-test",
            provider=ScriptedProvider(["The fog shifts around the barrel."]),
            seed=1, token=TOKEN,
        )
        self.httpd = make_server(self.app, "127.0.0.1", 0)
        self.port = self.httpd.server_address[1]
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(self.jar))

    def tearDown(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()
        self.app.store.close()

    # -- helpers --
    def _url(self, path: str) -> str:
        return f"http://127.0.0.1:{self.port}{path}"

    def _get(self, path: str) -> tuple[int, bytes, dict]:
        with self.opener.open(self._url(path)) as r:
            return r.status, r.read(), dict(r.headers)

    def _get_json(self, path: str) -> dict:
        _, body, _ = self._get(path)
        return json.loads(body)

    def _post(self, path: str, obj: dict) -> tuple[int, dict]:
        req = urllib.request.Request(
            self._url(path), data=json.dumps(obj).encode("utf-8"),
            headers={"Content-Type": "application/json"}, method="POST")
        try:
            with self.opener.open(req) as r:
                return r.status, json.loads(r.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read().decode("utf-8"))

    def _login(self) -> None:
        self._get(f"/?k={TOKEN}")

    # -- the gate in front of the phone --
    def test_page_and_api_require_the_token(self) -> None:
        with self.assertRaises(urllib.error.HTTPError) as page:
            urllib.request.urlopen(self._url("/"))
        self.assertEqual(page.exception.code, 403)
        with self.assertRaises(urllib.error.HTTPError) as api:
            urllib.request.urlopen(self._url("/api/state"))
        self.assertEqual(api.exception.code, 403)

    def test_tokenised_page_sets_a_cookie(self) -> None:
        status, body, headers = self._get(f"/?k={TOKEN}")
        self.assertEqual(status, 200)
        self.assertIn(b"DungeonMaster", body)
        self.assertIn(f"dm_token={TOKEN}", headers.get("Set-Cookie", ""))
        state = self._get_json("/api/state")
        self.assertEqual(state["pc"]["id"], "pc")
        self.assertEqual(state["scenario"], "The Dock — Nightmare (dicebound)")

    # -- the phone's dice loop --
    def test_round_then_a_gated_strike(self) -> None:
        self._login()
        # iron face 1 = Brawn 3; glass face 1 = Finesse 1
        self.app.engine.roller = FakeRoller([1, 1])
        state = self._post("/api/round", {})[1]
        self.assertEqual(state["pc"]["pool"],
                         {"Brawn": 3, "Finesse": 1, "Vision": 0, "Sanity": 0})
        self.assertTrue(any("Rolled" in e["text"] for e in state["transcript"]))

        # d20 16 + Finesse proficiency 1 = 17 >= the Marauder's cut-resistant DC 15
        self.app.engine.roller = FakeRoller([16])
        code, state = self._post("/api/use", {
            "item": "knife", "ability": "hard_stab", "target": "night marauder",
        })
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["effective_dc"], 15)  # base 14 + cut 1
        self.assertEqual(state["last_gate"]["target_mod"], 1)
        self.assertEqual(state["last_gate"]["outcome"], "success")
        self.assertEqual(state["pc"]["pool"]["Brawn"], 2)          # both dice spent
        self.assertEqual(state["enemies"][0]["hp"], 2)             # 6 - 4 damage

    def test_partial_band_is_visible_on_the_phone(self) -> None:
        self._login()
        # iron face 4 = Vision 1; glass face 2 = Vision 1
        self.app.engine.roller = FakeRoller([4, 2])
        state = self._post("/api/round", {})[1]
        self.assertEqual(state["pc"]["pool"]["Vision"], 2)
        # d20 11 + Vision 1 = 12, inside the foggy Dock's partial band [11, 14)
        self.app.engine.roller = FakeRoller([11])
        code, state = self._post("/api/use", {"item": "lantern", "ability": "decipher"})
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "partial")
        self.assertEqual(state["last_gate"]["effective_dc"], 14)  # base 12 + fog 2

    # -- the headline property, over HTTP --
    def test_rejected_use_leaves_the_world_unchanged(self) -> None:
        self._login()
        before = signature(self.app.engine.campaign)
        code, body = self._post("/api/use", {"item": "coins", "ability": "pry"})
        self.assertEqual(code, 400)
        self.assertIn("in hand", body["error"])
        self.assertEqual(signature(self.app.engine.campaign), before)
        # the phone still gets a state payload to re-render
        self.assertIn("pc", body["state"])

    def test_unaffordable_use_is_rejected(self) -> None:
        self._login()
        before = signature(self.app.engine.campaign)
        code, body = self._post("/api/use", {
            "item": "knife", "ability": "hard_stab", "target": "night marauder",
        })
        self.assertEqual(code, 400)
        self.assertIn("cannot afford", body["error"])
        self.assertEqual(signature(self.app.engine.campaign), before)

    # -- the AI GM path --
    def test_a_turn_returns_narration_and_keeps_engine_state(self) -> None:
        self._login()
        code, state = self._post("/api/turn", {"text": "I study the barrel."})
        self.assertEqual(code, 200)
        self.assertTrue(any(e["role"] == "gm" and "fog" in e["text"]
                            for e in state["transcript"]))
        self.assertEqual(state["campaign_id"], "srv-test")
        self.assertIsNotNone(state["last_turn_ms"])

    def test_gm_context_explains_the_situational_modifiers(self) -> None:
        context = self.app.session.gm.context_block()
        self.assertIn("environment shifts checks here: Vision +2", context)
        self.assertIn("Night Marauder resists: cut +1", context)
        self.assertIn("proficiency: Finesse +1, Vision +1", context)

    # -- housekeeping --
    def test_reset_starts_a_fresh_campaign(self) -> None:
        self._login()
        first = self._get_json("/api/state")["campaign_id"]
        code, state = self._post("/api/reset", {})
        self.assertEqual(code, 200)
        self.assertNotEqual(state["campaign_id"], first)
        self.assertEqual(state["pc"]["pool"],
                         {"Brawn": 0, "Finesse": 0, "Vision": 0, "Sanity": 0})

    def test_repeated_resets_do_not_chain_ids(self) -> None:
        self._login()
        first = self._post("/api/reset", {})[1]["campaign_id"]
        second = self._post("/api/reset", {})[1]["campaign_id"]
        self.assertNotEqual(first, second)
        # Each reset derives from the *base* id, not the previous reset's id.
        self.assertTrue(first.startswith("srv-test-"), first)
        self.assertTrue(second.startswith("srv-test-"), second)

    def test_unknown_route_is_404(self) -> None:
        self._login()
        with self.assertRaises(urllib.error.HTTPError) as err:
            self._get("/api/nope")
        self.assertEqual(err.exception.code, 404)


if __name__ == "__main__":
    unittest.main()
