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

    def _wake(self) -> None:
        """The Marauder stays hidden until the captain leaves. Combat tests opt in."""
        pc = self.app.engine._resolve("pc")
        self.app.engine._scene(pc)["threat"] = True

    def _take(self, item: str):
        """Pocket an item the test has already found. Tucked tools are not loot."""
        scene = self.app.engine._scene(self.app.engine._resolve("pc"))
        found = scene.setdefault("revealed", [])
        if item not in found:
            found.append(item)
        return self._post("/api/take", {"item": item})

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
                         {"Brawn": 3, "Finesse": 1, "Vision": 0, "Resolve": 0})
        self.assertTrue(any("Rolled" in e["text"] for e in state["transcript"]))

        # d20 16 + Finesse proficiency 1 = 17 >= the Marauder's cut-resistant DC 15
        self._wake()
        self._take("knife")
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
        self._post("/api/take", {"item": "lantern"})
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
        self._take("knife")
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
        self.assertIn("anxious, superstitious", context)
        self.assertIn("No threat is apparent yet", context)
        self.assertNotIn("Night Marauder resists", context)
        self.assertIn("proficiency: Brawn +2, Finesse +1, Vision +1", context)
        self._wake()
        woken = self.app.session.gm.context_block()
        self.assertIn("Night Marauder resists: cut +1", woken)

    def test_the_phone_does_not_offer_canned_questions(self) -> None:
        _, body, _ = self._get(f"/?k={TOKEN}")
        self.assertNotIn(b"Ask what he is afraid of", body)
        self.assertNotIn(b"data-topic", body)

    def test_a_spoken_plea_is_answered_after_the_engine_rolls(self) -> None:
        self._login()
        script = ScriptedProvider([
            'He watches the water and does not answer yet.\n'
            '```json\n{"actions":[{"type":"check","actor":"pc","ability":"Resolve",'
            '"dc":12,"purpose":"be taken back"}]}\n```',
            'He shakes his head. "Not for that. Get in, or get off my boat."\n'
            '```json\n{"actions":[]}\n```',
        ])
        self.app.session.gm.provider = script
        self.app.engine.roller = FakeRoller([2])
        code, state = self._post("/api/turn", {"text": "You owe me. Turn this boat around."})
        self.assertEqual(code, 200)
        self.assertEqual(state["scene"]["captain"], "here")
        self.assertTrue(any("shakes his head" in e["text"] for e in state["transcript"]))

    def test_looking_is_an_engine_roll_even_if_the_model_forgets(self) -> None:
        self._login()
        # iron 4 and glass 2 are both Vision, then the look's d20.
        self.app.engine.roller = FakeRoller([4, 2, 11])
        self._post("/api/round", {})
        script = ScriptedProvider([
            "You lean in. The fog hides everything and you see a knife.",
            "The fog stays shut. You cannot make out what shares the dock.",
        ])
        self.app.session.gm.provider = script
        code, state = self._post("/api/turn", {"text": "I look into the fog."})
        self.assertEqual(code, 200)
        self.assertEqual(state["pc"]["pool"]["Vision"], 1)  # both faces, then one spent
        self.assertEqual(state["last_gate"]["d20"], 11)
        self.assertEqual(state["last_gate"]["outcome"], "partial")
        said = [e["text"] for e in state["transcript"] if e["role"] == "gm"][-1]
        self.assertNotIn("knife", said.lower())
        self.assertNotIn("```", said)
        self.assertIn("fog stays shut", said)

    def test_a_model_look_discards_the_invented_result(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([4, 2, 3])
        self._post("/api/round", {})
        script = ScriptedProvider([
            "You step to the edge of the planks.\n\n"
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```\n\nThe fog does not part. You see the whole dock.",
            "The fog stays shut.",
        ])
        self.app.session.gm.provider = script
        code, state = self._post("/api/turn", {"text": "I peer into the mist."})
        self.assertEqual(code, 200)
        self.assertEqual(state["pc"]["pool"]["Vision"], 1)
        self.assertEqual(state["last_gate"]["d20"], 3)
        said = [e["text"] for e in state["transcript"] if e["role"] == "gm"][-1]
        self.assertIn("step to the edge", said)
        self.assertIn("fog stays shut", said)
        self.assertNotIn("whole dock", said)
        self.assertNotIn("```", said)
        self.assertNotIn("</think>", said)

    # -- housekeeping --
    def test_reset_starts_a_fresh_campaign(self) -> None:
        self._login()
        first = self._get_json("/api/state")["campaign_id"]
        code, state = self._post("/api/reset", {})
        self.assertEqual(code, 200)
        self.assertNotEqual(state["campaign_id"], first)
        self.assertEqual(state["pc"]["pool"],
                         {"Brawn": 0, "Finesse": 0, "Vision": 0, "Resolve": 0})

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

    # -- the GM master screen (the PC's half of the split) --
    def test_gm_master_screen_is_served(self) -> None:
        # The same tokenised URL serves two faces of one world: the phone console
        # and the GM master screen. Both are token-gated; the engine is shared.
        status, body, headers = self._get(f"/gm?k={TOKEN}")
        self.assertEqual(status, 200)
        self.assertIn(b"master", body)              # the "GM · master" role badge
        self.assertIn(b"narration", body)           # the scene feed
        self.assertIn(f"dm_token={TOKEN}", headers.get("Set-Cookie", ""))

    def test_gm_master_screen_requires_the_token(self) -> None:
        with self.assertRaises(urllib.error.HTTPError) as err:
            urllib.request.urlopen(self._url("/gm"))
        self.assertEqual(err.exception.code, 403)

    # -- the enemy's answer: the reaction window, end to end over HTTP --
    def test_striking_a_living_enemy_opens_a_reaction_window(self) -> None:
        self._login()
        # Roll a pool, then land a quick_slash (Finesse 1, 2 damage) on the living
        # Marauder. The damage effect on a *living* target provokes exactly one
        # enemy counterattack, staged with its d20 already rolled and shown.
        self.app.engine.roller = FakeRoller([1, 1, 10])  # iron Brawn3, glass Finesse1, d20 10
        self._post("/api/round", {})
        self._take("knife")
        code, state = self._post("/api/use",
                                 {"item": "knife", "ability": "quick_slash",
                                  "target": "night marauder"})
        self.assertEqual(code, 200)
        pend = state["pc"]["pending_attack"]
        self.assertIsNotNone(pend, "a living target must provoke a counterattack")
        self.assertEqual(pend["d20"], 10)
        self.assertTrue(pend["would_hit"])            # 10 + 0 >= AC 10
        self.assertEqual(pend["effective_ac"], 10)

    def test_a_reaction_raises_ac_and_can_dodge_the_pending_blow(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([1, 1, 10])
        self._post("/api/round", {})
        self._take("knife")
        self._post("/api/use", {"item": "knife", "ability": "quick_slash",
                                "target": "night marauder"})
        # Block costs Brawn 1 -> +2 AC. The d20 is already in the air (10); +2 AC
        # (10 -> 12) turns the 10-vs-10 hit into a dodge.
        code, state = self._post("/api/react", {"reaction": "block"})
        self.assertEqual(code, 200)
        pend = state["pc"]["pending_attack"]
        self.assertEqual(pend["effective_ac"], 12)
        self.assertFalse(pend["would_hit"])            # 10 + 0 < 12 now
        self.assertEqual(state["pc"]["pool"]["Brawn"], 2)   # spent one of the 3

    def test_resolving_a_dodged_blow_deals_no_damage_and_clears_the_window(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([1, 1, 10])
        self._post("/api/round", {})
        self._take("knife")
        self._post("/api/use", {"item": "knife", "ability": "quick_slash",
                                "target": "night marauder"})
        self._post("/api/react", {"reaction": "block"})     # AC 10 -> 12, now dodged
        code, state = self._post("/api/resolve", {})
        self.assertEqual(code, 200)
        self.assertIsNone(state["pc"]["pending_attack"])     # window closed
        self.assertIsNotNone(state["last_attack"])
        self.assertFalse(state["last_attack"]["hit"])        # it dodged
        self.assertEqual(state["last_attack"]["damage"], 0)  # no damage die rolled

    def test_react_without_a_pending_attack_is_rejected(self) -> None:
        self._login()
        before = signature(self.app.engine.campaign)
        code, body = self._post("/api/react", {"reaction": "block"})
        self.assertEqual(code, 400)
        self.assertIn("incoming attack", body["error"])
        self.assertEqual(signature(self.app.engine.campaign), before)

    def test_resolve_without_a_pending_attack_is_rejected(self) -> None:
        self._login()
        before = signature(self.app.engine.campaign)
        code, body = self._post("/api/resolve", {})
        self.assertEqual(code, 400)
        self.assertIn("incoming attack", body["error"])
        self.assertEqual(signature(self.app.engine.campaign), before)

    def test_arrival_hides_the_dock_and_the_fight(self) -> None:
        self._login()
        state = self._get_json("/api/state")
        self.assertEqual(state["hand"], [])
        self.assertEqual(state["ground"], [])
        self.assertEqual(state["enemies"], [])
        self.assertEqual(state["scene"]["captain"], "here")
        self.assertNotIn("knife", state["intro"].lower())
        self.assertNotIn("crowbar", state["intro"].lower())
        self.assertEqual([o["name"] for o in state["objectives"]], ["Find Jamerson"])

    def test_a_vision_check_is_what_reveals_the_dock(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([4, 2, 15])  # both Vision faces, then d20 15
        self._post("/api/round", {})
        code, state = self._post("/api/look", {})
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "success")
        self.assertEqual([g["id"] for g in state["ground"]], ["lantern"])
        self.assertEqual([p["id"] for p in state["places"]], ["barrel", "crate", "boat"])
        self.assertEqual(state["scene"]["sight"], "all")
        note = state["transcript"][-1]["text"]
        self.assertIn("You can see", note)
        self.assertNotIn("Bone Knife", note)
        self.assertNotIn("Crowbar", note)
        self.assertIn("Marked barrel", note)
        self.assertEqual(state["hand"], [])
        code, state = self._post("/api/examine", {"feature": "boat"})
        self.assertEqual(code, 200)
        self.assertEqual(sorted(g["id"] for g in state["ground"]), ["knife", "lantern"])
        self.assertNotIn("crowbar", [g["id"] for g in state["ground"]])

    def test_a_partial_look_lists_only_part_of_what_is_here(self) -> None:
        self._login()
        # d20 11 + Vision proficiency 1 = 12, inside the foggy partial band [11, 14)
        self.app.engine.roller = FakeRoller([4, 2, 11])
        self._post("/api/round", {})
        code, state = self._post("/api/look", {})
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "partial")
        self.assertEqual(state["scene"]["sight"], "partial")
        self.assertEqual(len(state["ground"]), 1)
        self.assertIn("just make out", state["transcript"][-1]["text"])
        self.assertIn("stays hidden", state["transcript"][-1]["text"])

    def test_a_failed_look_lists_nothing(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([4, 2, 1])
        self._post("/api/round", {})
        code, state = self._post("/api/look", {})
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "fail")
        self.assertEqual(state["ground"], [])
        self.assertEqual(state["scene"]["sight"], "none")
        self.assertIn("cannot make out", state["transcript"][-1]["text"])

    def test_talking_the_captain_round_can_leave_without_a_fight(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([15])
        code, state = self._post("/api/talk", {"topic": "plea"})
        self.assertEqual(code, 200)
        self.assertEqual(state["scene"]["captain"], "escaped")
        self.assertEqual(state["enemies"], [])
        self.assertTrue(any("casting off" in e["text"] for e in state["transcript"]))

    def test_refusing_the_boat_wakes_the_threat(self) -> None:
        self._login()
        code, state = self._post("/api/talk", {"topic": "stay"})
        self.assertEqual(code, 200)
        self.assertTrue(state["scene"]["threat"])
        self.assertEqual(state["enemies"][0]["name"], "Night Marauder")
        self.assertNotIn("resist", state["intro"].lower())


if __name__ == "__main__":
    unittest.main()
