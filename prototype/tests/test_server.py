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
from dmcore.serve import App, build_app, make_server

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
        """The Red Townsman stays hidden until the skiffman leaves. Combat tests opt in."""
        pc = self.app.engine._resolve("pc")
        self.app.engine._scene(pc, create=True)["threat"] = True

    def _take(self, item: str):
        """Pocket an item the test has already found. Tucked tools are not loot."""
        scene = self.app.engine._scene(self.app.engine._resolve("pc"), create=True)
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
        self.assertEqual(state["scenario"], "The Bell's Red Requiem (dicebound)")

    # -- the phone's dice loop --
    def test_round_then_a_gated_strike(self) -> None:
        self._login()
        # iron face 1 = Brawn 3; glass face 1 = Finesse 1
        self.app.engine.roller = FakeRoller([1, 1])
        state = self._post("/api/round", {})[1]
        self.assertEqual(state["pc"]["pool"],
                         {"Brawn": 3, "Finesse": 1, "Vision": 0, "Resolve": 0})
        self.assertTrue(any("Rolled" in e["text"] for e in state["transcript"]))

        # In combat a pack card is out of reach: ready the knife, then let a round
        # pass before it is active (D-019).
        self._wake()
        self._take("knife")
        code, state = self._post("/api/equip", {"item": "knife"})
        self.assertEqual(code, 200)
        self.assertEqual([h["id"] for h in state["pc"]["hands"]], ["knife"])
        self.assertFalse(state["pc"]["hands"][0]["ready"])
        # A second round refills the pool from the dice; the knife is now active.
        self.app.engine.roller = FakeRoller([1, 1])
        state = self._post("/api/round", {})[1]
        self.assertTrue(state["pc"]["hands"][0]["ready"])
        self.assertEqual(state["pc"]["pool"],
                         {"Brawn": 3, "Finesse": 1, "Vision": 0, "Resolve": 0})
        # d20 16 + Finesse proficiency 1 = 17 >= the Red Townsman's cut-resistant DC 15
        self.app.engine.roller = FakeRoller([16])
        code, state = self._post("/api/use", {
            "item": "knife", "ability": "hard_stab", "target": "red townsman",
        })
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["effective_dc"], 15)  # base 14 + cut 1
        self.assertEqual(state["last_gate"]["target_mod"], 1)
        self.assertEqual(state["last_gate"]["outcome"], "success")
        self.assertEqual(state["pc"]["pool"]["Brawn"], 2)          # both dice spent
        townsman = next(e for e in state["enemies"] if e["name"] == "Red Townsman")
        self.assertEqual(townsman["hp"], 2)                        # 6 - 4 damage

    def test_partial_band_is_visible_on_the_phone(self) -> None:
        self._login()
        # iron face 4 = Vision 1; glass face 2 = Vision 1
        self.app.engine.roller = FakeRoller([4, 2])
        state = self._post("/api/round", {})[1]
        self.assertEqual(state["pc"]["pool"]["Vision"], 2)
        self._post("/api/take", {"item": "lantern"})
        # The lantern cancels the fog (D-018): DC 12, partial band [9, 12).
        # d20 10 + Vision 1 = 11, inside it.
        self.app.engine.roller = FakeRoller([10])
        code, state = self._post("/api/use", {"item": "lantern", "ability": "decipher"})
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "partial")
        self.assertEqual(state["last_gate"]["effective_dc"], 12)  # base 12, fog dimmed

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
            "item": "knife", "ability": "hard_stab", "target": "red townsman",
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
        self.assertIn("light: fog", context)
        self.assertIn("sanity -1 per round", context)
        self.assertIn("anxious, superstitious", context)
        self.assertIn("No threat is apparent yet", context)
        self.assertNotIn("Red Townsman resists", context)
        self.assertIn("proficiency: Brawn +2, Finesse +1, Vision +1", context)
        self._wake()
        woken = self.app.session.gm.context_block()
        self.assertIn("Red Townsman resists: cut +1", woken)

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
        # Red Townsman. The damage effect on a *living* target provokes exactly one
        # enemy counterattack, staged with its d20 already rolled and shown.
        self.app.engine.roller = FakeRoller([1, 1, 10])  # iron Brawn3, glass Finesse1, d20 10
        self._post("/api/round", {})
        self._take("knife")
        code, state = self._post("/api/use",
                                 {"item": "knife", "ability": "quick_slash",
                                  "target": "red townsman"})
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
                                "target": "red townsman"})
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
                                "target": "red townsman"})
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

    def test_arrival_shows_the_open_dock_and_hides_the_fight(self) -> None:
        self._login()
        state = self._get_json("/api/state")
        self.assertEqual(state["hand"], [])
        # Standing here is enough to see the lantern on the barrel; the fight is
        # still hidden, and the crate and tide-stairs take a harder look.
        self.assertEqual([g["id"] for g in state["ground"]], ["lantern"])
        self.assertEqual([p["id"] for p in state["places"]], ["barrel", "boat"])
        self.assertEqual(state["scene"]["sight"], "partial")
        self.assertEqual(state["enemies"], [])
        self.assertEqual(state["scene"]["captain"], "here")
        self.assertNotIn("knife", state["intro"].lower())
        self.assertNotIn("crowbar", state["intro"].lower())
        self.assertEqual([o["name"] for o in state["objectives"]],
                         ["Find Jamerson", "Read the sigil"])

    def test_a_look_harder_finds_what_the_dock_hides(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([4, 2, 15])  # both Vision faces, then d20 15
        self._post("/api/round", {})
        code, state = self._post("/api/look", {})
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "success")
        self.assertEqual([g["id"] for g in state["ground"]], ["lantern"])
        self.assertEqual([p["id"] for p in state["places"]],
                         ["barrel", "crate", "boat", "tide-stairs"])
        self.assertEqual(state["scene"]["sight"], "all")
        note = state["transcript"][-1]["text"]
        self.assertIn("You can see", note)
        self.assertNotIn("Fisher's Knife", note)
        self.assertNotIn("Iron Wedge", note)
        self.assertIn("Salt-crust Crate", note)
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

    def test_a_failed_look_adds_nothing_but_does_not_blind_the_player(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([4, 2, 1])
        self._post("/api/round", {})
        code, state = self._post("/api/look", {})
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "fail")
        # The open lantern is still there; only the hidden places stay hidden.
        self.assertEqual([g["id"] for g in state["ground"]], ["lantern"])
        self.assertEqual(state["scene"]["sight"], "partial")
        note = state["transcript"][-1]["text"]
        self.assertIn("Failure", note)
        self.assertIn("still here", note)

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
        self.assertIn("Red Townsman", [e["name"] for e in state["enemies"]])
        self.assertNotIn("resist", state["intro"].lower())

    def test_state_reports_the_place_and_the_ruleset_profile(self) -> None:
        self._login()
        state = self._get_json("/api/state")
        self.assertEqual(state["location"]["environment"], "fog")
        self.assertEqual(state["location"]["effective_environment"], "fog")
        self.assertEqual(state["location"]["light"], 0)
        self.assertEqual(state["pc"]["hp"], 15)
        self.assertEqual(state["pc"]["sanity"], 10)
        self.assertEqual(state["pc"]["max_sanity"], 10)
        self.assertFalse(state["pc"]["vitals_chosen"])
        self.assertTrue(state["system"]["hands"])
        self.assertTrue(state["system"]["pool"])
        self.assertEqual(state["system"]["sheet"], "dice")
        play = state["system"]["layout"]["player"]["play"]
        self.assertIn("hands", play)
        self.assertIn("reactions", play)
        self.assertIn("sheet", state["system"]["layout"]["player"]["hero"])
        self.assertEqual(state["system"]["layout"]["gm"]["scene"][0], "narration")

    def test_character_vitals_split_is_validated(self) -> None:
        self._login()
        code, body = self._post("/api/character", {"skip": True, "hp": 12, "sanity": 12})
        self.assertEqual(code, 400)
        self.assertIn("25", body["error"])
        self.assertEqual(body["state"]["pc"]["hp"], 15)
        self.assertEqual(body["state"]["pc"]["sanity"], 10)
        self.assertFalse(body["state"]["pc"]["vitals_chosen"])
        code, state = self._post("/api/character", {"skip": True, "hp": 20, "sanity": 5})
        self.assertEqual(code, 200)
        self.assertEqual(state["pc"]["hp"], 20)
        self.assertEqual(state["pc"]["max_hp"], 20)
        self.assertEqual(state["pc"]["sanity"], 5)
        self.assertEqual(state["pc"]["max_sanity"], 5)
        self.assertTrue(state["pc"]["vitals_chosen"])
        self.assertTrue(state["pc"]["dice_chosen"])

    def test_combat_pack_use_waits_until_the_hand_is_ready(self) -> None:
        self._login()
        self._wake()
        self._take("knife")
        before = signature(self.app.engine.campaign)
        code, body = self._post("/api/use", {
            "item": "knife", "ability": "quick_slash", "target": "red townsman",
        })
        self.assertEqual(code, 400)
        self.assertIn("pack", body["error"])
        self.assertEqual(signature(self.app.engine.campaign), before)
        code, state = self._post("/api/equip", {"item": "knife"})
        self.assertEqual(code, 200)
        self.assertEqual([h["id"] for h in state["pc"]["hands"]], ["knife"])
        self.assertFalse(state["pc"]["hands"][0]["ready"])
        held = signature(self.app.engine.campaign)
        code, body = self._post("/api/use", {
            "item": "knife", "ability": "quick_slash", "target": "red townsman",
        })
        self.assertEqual(code, 400)
        self.assertIn("next round", body["error"])
        self.assertEqual(signature(self.app.engine.campaign), held)

    def test_a_bare_fist_deals_flat_damage(self) -> None:
        self._login()
        self._wake()
        self.app.engine._resolve("pc").data["pool"] = {"Brawn": 1}
        self.app.engine.roller = FakeRoller([15])
        code, state = self._post("/api/strike", {
            "target": "red townsman", "attribute": "Brawn",
        })
        self.assertEqual(code, 200)
        townsman = next(e for e in state["enemies"] if e["name"] == "Red Townsman")
        self.assertEqual(townsman["hp"], 5)  # 6 - 1, and a natural 20 would still be 1
        self.assertEqual(state["pc"]["pool"]["Brawn"], 0)
        self.assertIsNotNone(state["pc"]["pending_attack"])
        self.assertEqual(state["pc"]["sanity"], 9)  # the strike opened a fog round

    def test_an_improvised_bottle_is_used_and_breaks(self) -> None:
        self._login()
        for loc in ("the-causeway", "the-town-square", "the-inn"):
            self.app.engine.set_location(loc)
        self._wake()
        self.app.engine._resolve("pc").data["pool"] = {"Finesse": 2}
        self.app.engine.roller = FakeRoller([10])  # 10 + Finesse 1 = 11 vs DC 12
        code, state = self._post("/api/improvise", {
            "item": "bottle", "ability": "hurl_bottle", "target": "red townsman",
        })
        self.assertEqual(code, 200, state)
        townsman = next(e for e in state["enemies"] if e["name"] == "Red Townsman")
        self.assertEqual(townsman["hp"], 5)  # partial: 1 damage
        self.assertFalse(any(q["id"] == "bottle" for q in state["improvised"]))
        self.assertFalse(self.app.engine.has_item("pc", "bottle"))


class TestItemCalloutAndDialogue(unittest.TestCase):
    """Bugs #2 and #3, pinned on the server layer.

    * #2: an item the player gains or lost this turn surfaces as a centred callout
      on the phone (``state["callout"]``), and a fresh game clears it.
    * #3: an NPC's line is split out of the GM's narration into its own bubble
      (with a name), and the player's own line is never echoed as a bubble.
    """

    def _app(self, provider) -> App:
        return build_app(DOCK, db=":memory:", campaign_id="co-test",
                         provider=provider, seed=1, token=TOKEN)

    def _reveal(self, app, item: str) -> None:
        """Open a room object the engine hides until it is found."""
        scene = app.engine._scene(app.engine._resolve("pc"), create=True)
        scene.setdefault("revealed", []).append(item)

    # -- bug #2: the item callout --
    def test_a_taken_item_surfaces_as_a_received_callout(self) -> None:
        app = self._app(ScriptedProvider(["The fog shifts."]))
        self._reveal(app, "lantern")
        ok, err = app.take("lantern")
        self.assertTrue(ok, err)
        payload = app.state_payload()
        self.assertIn("lantern", [h.get("id") for h in payload["hand"]])
        co = payload["callout"]
        self.assertEqual(co["kind"], "received")
        self.assertEqual(co["item"], "Dock Lantern")

    def test_a_new_game_clears_the_callout(self) -> None:
        app = self._app(ScriptedProvider(["The fog shifts."]))
        self._reveal(app, "lantern")
        app.take("lantern")
        self.assertIsNotNone(app.state_payload()["callout"])
        app.reset()
        self.assertIsNone(app.state_payload()["callout"])

    # -- bug #3: NPC speech splits out; the player's line is never echoed --
    def test_an_npc_line_splits_out_into_its_own_bubble(self) -> None:
        app = self._app(ScriptedProvider([
            'You stand at the dock in the red fog. '
            'The Skiffman: "The fog is not weather. Get back in the skiff."']))
        state = app.turn("I ask the captain about the fog.")
        gm = [e for e in state["transcript"] if e["role"] == "gm"]
        self.assertTrue(gm, "the GM should have spoken")
        bubbles = gm[-1].get("bubbles") or []
        self.assertTrue(any(b.get("who") == "The Skiffman" for b in bubbles),
                        bubbles)
        # the line left the prose: it now lives only in the bubble
        self.assertNotIn("The fog is not weather", gm[-1]["text"])

    def test_the_players_own_line_is_never_echoed_as_a_bubble(self) -> None:
        app = self._app(ScriptedProvider(["The skiffman does not answer. "
                                         "The fog presses in."]))
        state = app.turn('I say: "I know about the bell."')
        gm = [e for e in state["transcript"] if e["role"] == "gm"]
        bubbles = [b for e in gm for b in (e.get("bubbles") or [])]
        # nothing the player said is turned into an NPC bubble
        self.assertFalse(any("I know about the bell" in (b.get("text") or "")
                             for b in bubbles))
        # the player's line lives as its own entry, not folded into the GM's
        players = [e for e in state["transcript"] if e["role"] == "player"]
        self.assertTrue(any("I know about the bell" in (e.get("text") or "")
                            for e in players))


class FakeTranscriber:
    """The server only needs the two-method voice contract."""

    def __init__(self) -> None:
        self.seen: list[tuple[bytes, str]] = []

    def status(self) -> dict:
        return {"ok": True, "backend": "hex", "model": "Parakeet (via Hex)",
                "detail": "ready"}

    def transcribe_bytes(self, raw: bytes, content_type: str = "") -> dict:
        self.seen.append((raw, content_type))
        if raw == b"silence":
            return {"ok": False, "error": "Hex heard nothing in that recording"}
        return {"ok": True, "text": "I ease the door open.", "ms": 42}


class TestVoiceRoutes(unittest.TestCase):
    def setUp(self) -> None:
        self.voice = FakeTranscriber()
        self.app = build_app(
            DOCK, db=":memory:", campaign_id="voice-test",
            provider=ScriptedProvider(["The fog shifts."]),
            seed=1, token=TOKEN, transcriber=self.voice,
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

    def _url(self, path: str) -> str:
        return f"http://127.0.0.1:{self.port}{path}"

    def _login(self) -> None:
        with self.opener.open(self._url(f"/?k={TOKEN}")) as r:
            r.read()

    def _post_audio(self, data: bytes, ctype: str = "audio/wav"):
        req = urllib.request.Request(
            self._url("/api/transcribe"), data=data,
            headers={"Content-Type": ctype}, method="POST")
        try:
            with self.opener.open(req) as r:
                return r.status, json.loads(r.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read().decode("utf-8"))

    def test_voice_status_reports_the_local_backend(self) -> None:
        self._login()
        with self.opener.open(self._url("/api/voice")) as r:
            status = json.loads(r.read().decode("utf-8"))
        self.assertEqual(status["backend"], "hex")
        self.assertTrue(status["ok"])

    def test_audio_bytes_are_transcribed_and_never_touch_the_engine(self) -> None:
        self._login()
        code, result = self._post_audio(b"RIFFphone-clip", "audio/wav")
        self.assertEqual(code, 200)
        self.assertEqual(result["text"], "I ease the door open.")
        self.assertEqual(self.voice.seen[0][0], b"RIFFphone-clip")
        self.assertEqual(self.voice.seen[0][1], "audio/wav")

    def test_a_failed_transcription_is_a_400_with_a_readable_error(self) -> None:
        self._login()
        code, result = self._post_audio(b"silence")
        self.assertEqual(code, 400)
        self.assertIn("heard nothing", result["error"])

    def test_voice_routes_require_the_token(self) -> None:
        with self.assertRaises(urllib.error.HTTPError) as status:
            urllib.request.urlopen(self._url("/api/voice"))
        self.assertEqual(status.exception.code, 403)
        code, _ = self._post_audio(b"RIFFphone-clip")
        self.assertEqual(code, 403)

    def test_an_empty_upload_is_refused(self) -> None:
        self._login()
        code, result = self._post_audio(b"")
        self.assertEqual(code, 400)
        self.assertIn("empty", result["error"])


class TestLibraryAndRules(unittest.TestCase):
    """The library launches a scenario. The rules editor stores a profile, not an engine."""

    def setUp(self) -> None:
        self._cleanup = []

    def tearDown(self) -> None:
        for path in self._cleanup:
            path.unlink(missing_ok=True)

    def test_library_lists_scenarios_and_launch_switches_the_table(self) -> None:
        host = TestServer()
        host.setUp()
        try:
            with self.assertRaises(urllib.error.HTTPError) as blocked:
                urllib.request.urlopen(host._url("/api/library"))
            self.assertEqual(blocked.exception.code, 403)
            host._login()
            status, body, _ = host._get("/app?k=test-token")
            self.assertEqual(status, 200)
            self.assertIn(b"Launch", body)
            self.assertIn(b"Editor", body)
            library = host._get_json("/api/library")
            files = [row["file"] for row in library["scenarios"]]
            self.assertIn("nightmare_dicebound.yaml", files)
            self.assertIn("the_haunting.yaml", files)
            running = next(row for row in library["scenarios"] if row["running"])
            self.assertEqual(running["ruleset"], "dicebound")
            self.assertTrue(library["bases"])
            code, denied = host._post("/api/launch", {"file": "../serve.py"})
            self.assertEqual(code, 400)
            self.assertEqual(host._get_json("/api/state")["ruleset"], "dicebound")
            code, launched = host._post("/api/launch", {"file": "the_haunting.yaml"})
            self.assertEqual(code, 200, launched)
            self.assertTrue(any(row["file"] == "the_haunting.yaml" and row["running"] for row in launched["scenarios"]))
            state = host._get_json("/api/state")
            self.assertEqual(state["ruleset"], "coc7")
            self.assertEqual(state["system"]["sheet"], "percentile")
            status, gm, _ = host._get("/gm?view=phone")
            self.assertEqual(status, 200)
            self.assertIn(b"master", gm)
            self.assertIn(b"narration", gm)
            status, player, _ = host._get("/play?view=desk")
            self.assertIn(b"Library", player)
            status, rules, _ = host._get("/rules")
            self.assertIn(b"New ruleset", rules)
            self.assertIn(b"Contents", rules)
        finally:
            host.tearDown()

    def test_a_rules_profile_round_trips_without_becoming_an_engine(self) -> None:
        from dmcore import systems
        host = TestServer()
        host.setUp()
        overlay = systems.OVERLAY_DIR / "table-scratch.json"
        self._cleanup.append(overlay)
        try:
            host._login()
            code, bad = host._post("/api/ruleset", {"profile": {"id": "../nope", "name": "No"}})
            self.assertEqual(code, 400)
            code, saved = host._post("/api/ruleset", {"profile": {
                "id": "table-scratch",
                "name": "Table scratch",
                "sheet": "percentile",
                "pool": False,
                "hands": False,
                "labels": {"look": "Hunt"},
                "attributes": ["Luck"],
                "notes": "A profile, not an engine.",
            }})
            self.assertEqual(code, 200, saved)
            self.assertEqual(saved["profile"]["name"], "Table scratch")
            self.assertFalse(saved["profile"]["engine"])
            self.assertEqual(saved["profile"]["labels"]["look"], "Hunt")
            listed = host._get_json("/api/rulesets")
            ids = [row["id"] for row in listed["profiles"]]
            self.assertIn("table-scratch", ids)
            self.assertIn("dicebound", ids)
            self.assertTrue(next(row for row in listed["profiles"] if row["id"] == "dicebound")["engine"])
            code, sheet = host._post("/api/ruleset", {"profile": {"id": "table-scratch", "sheet": "coins"}})
            self.assertEqual(code, 400)
            self.assertIn("sheet", sheet["error"])
        finally:
            host.tearDown()

    def test_the_rules_editor_makes_a_ruleset_from_a_family_and_deletes_it(self) -> None:
        from dmcore import systems
        host = TestServer()
        host.setUp()
        self._cleanup.append(systems.OVERLAY_DIR / "server-scratch-book.json")
        try:
            host._login()
            listed = host._get_json("/api/rulesets")
            self.assertEqual(len(listed["chapters"]), 8)
            self.assertIn("gumshoe", [family["id"] for family in listed["families"]])
            self.assertEqual(listed["catalog"]["written"], [])
            dicebound = next(row for row in listed["profiles"] if row["id"] == "dicebound")
            self.assertIn("omen-physical", [entry["id"] for entry in dicebound["book"]["price"]])
            code, refused = host._post("/api/ruleset", {"profile": {"name": "Server scratch book"}})
            self.assertEqual(code, 400)
            self.assertIn("family", refused["error"])
            code, made = host._post("/api/ruleset", {"profile": {"name": "Server scratch book", "family": "gumshoe"}})
            self.assertEqual(code, 200, made)
            profile = made["profile"]
            self.assertEqual(profile["id"], "server-scratch-book")
            self.assertFalse(profile["engine"])
            self.assertEqual(len(profile["book"]["resolution"]), 2)
            profile["book"]["price"].append({
                "kind": "card", "title": "Shaken", "type": "Ailment",
                "text": "Difficulties rise by 1.", "cure": "A night's rest.",
            })
            code, saved = host._post("/api/ruleset", {"profile": profile})
            self.assertEqual(code, 200, saved)
            self.assertEqual(saved["profile"]["book"]["price"][-1]["cure"], "A night's rest.")
            self.assertNotIn("book", host._get_json("/api/state")["system"])
            code, gone = host._post("/api/ruleset/delete", {"id": "server-scratch-book"})
            self.assertEqual(code, 200, gone)
            self.assertNotIn("server-scratch-book", [row["id"] for row in gone["profiles"]])
            code, missing = host._post("/api/ruleset/delete", {"id": "server-scratch-book"})
            self.assertEqual(code, 400)
        finally:
            host.tearDown()


if __name__ == "__main__":
    unittest.main()
