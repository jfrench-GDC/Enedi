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
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from unittest.mock import patch

from dmcore.provider import ScriptedProvider
from dmcore.serve import App, build_app, make_server

from ._util import FakeRoller, hold_presence_stream, signature

HERE = os.path.dirname(__file__)
DOCK = os.path.join(HERE, "python_games", "scenarios", "nightmare_dicebound.yaml")
TOKEN = "test-token"


class TestServer(unittest.TestCase):
    database = ":memory:"

    def setUp(self) -> None:
        self.app = build_app(
            DOCK, db=self.database, campaign_id="srv-test",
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
        stream = getattr(self, "_presence", None)
        if stream is not None:
            stream.close()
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

    def _finish_roll(self, code: int, state: dict) -> tuple[int, dict]:
        while (
            code == 200
            and state.get("waiting") == "Waiting for the roll"
            and state.get("roll_continue")
        ):
            code, state = self._post("/api/act", {"type": "continue_roll"})
        return code, state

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
        stream = getattr(self, "_presence", None)
        if stream is not None:
            stream.close()
        self._presence = hold_presence_stream(self.opener, self._url("/api/stream"))

    def _roll(self) -> tuple[int, dict]:
        code, state = self._post("/api/round", {})
        if code == 200 and state.get("waiting") == "Waiting for the roll":
            self.assertTrue(state.get("roll_continue"))
            code, state = self._post("/api/act", {"type": "continue_roll"})
        return code, state

    def _wake(self) -> None:
        """The Red Townsman stays hidden until the skiffman leaves. Combat tests opt in."""
        pc = self.app.engine._resolve("pc")
        self.app.engine._scene(pc, create=True)["threat"] = True
        here = self.app.engine.campaign.current_location
        for e in self.app.engine.campaign.entities.values():
            if e.kind == "enemy" and e.data.get("encounter") == "red-procession":
                e.data["location"] = here
                # Authored dock pacing uses 3 HP; combat fixtures need a durable target.
                e.data["hp"] = 6
                e.data["max_hp"] = max(int(e.data.get("max_hp") or 0), 6)

    def _take(self, item: str):
        """Pocket an item the test has already found. Tucked tools are not loot.

        The knife is not on the dock: the skiffman wears it. A combat test that
        needs the blade is past the conversation that earned it.
        """
        world = self.app.engine._world_item(item)
        here = self.app.engine.campaign.current_location
        if world is not None and world.data.get("at") != here:
            self.app.engine.add_item("pc", item)
            world.data["at"] = None
            world.data["held_by"] = "pc"
            return 200, self.app.state_payload()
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
        self.assertEqual(state["scenario"], "The Bell's Red Requiem")

    # -- the phone's dice loop --
    def test_round_then_a_gated_strike(self) -> None:
        self._login()
        # Face 1 on each die: Brawn, Finesse, Insight, Brawn.
        n = len(self.app.engine.campaign.entities["pc"].data.get("dice") or [])
        self.app.engine.roller = FakeRoller([1] * max(2, n))
        state = self._roll()[1]
        self.assertEqual(state["pc"]["pool"],
                         {"Brawn": 2, "Finesse": 1, "Vision": 0, "Insight": 1})
        self.assertEqual(state["pc"]["pool_at_roll"]["Brawn"], 2)
        self.assertEqual(state["pc"]["round"], 1)
        self.assertTrue(any("Rolled" in e["text"] for e in state["transcript"]))

        # In combat a pack card is out of reach: ready the knife, then let a round
        # pass before it is active (D-019).
        self._wake()
        self._take("knife")
        code, state = self._post("/api/equip", {"item": "knife"})
        self.assertEqual(code, 200)
        self.assertEqual([h["id"] for h in state["pc"]["hands"]], ["knife"])
        self.assertFalse(state["pc"]["hands"][0]["ready"])
        # A second round refills the pool; the knife is active; enemies open (D-015).
        self.app.engine.roller = FakeRoller([1, 1, 1, 1, 2])  # pool + miss open
        state = self._roll()[1]
        self.assertTrue(state["pc"]["hands"][0]["ready"])
        self.assertEqual(state["pc"]["round"], 2)
        self.assertIsNotNone(state["pc"]["pending_attack"])
        self._finish_roll(*self._post("/api/resolve", {}))
        # d20 16 + Finesse proficiency 1 = 17 >= the Red Townsman's cut-resistant DC 15.
        # Then damage 1d6+1 (face 3 → 4). No counter on hit.
        self.app.engine.roller = FakeRoller([16, 3])
        code, state = self._finish_roll(*self._post("/api/use", {
            "item": "knife", "ability": "hard_stab", "target": "red townsman",
        }))
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["effective_dc"], 15)  # base 14 + cut 1
        self.assertEqual(state["last_gate"]["target_mod"], 1)
        self.assertEqual(state["last_gate"]["outcome"], "success")
        townsman = next(e for e in state["enemies"] if e["name"] == "Red Townsman")
        self.assertEqual(townsman["hp"], 2)                        # 6 - 4 damage
        self.assertIsNone(state["pc"]["pending_attack"])

    def test_a_parked_roll_publishes_the_wait_line(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([1, 1, 1, 1])
        code, paused = self._post("/api/round", {})
        self.assertEqual(code, 200, paused)
        pending = (self.app.engine.campaign.procedure_state or {}).get("pending") or {}
        self.assertEqual(pending.get("kind"), "waiting_roll")
        self.assertEqual(paused.get("waiting"), "Waiting for the roll")
        self.assertTrue(paused.get("roll_continue"))
        self.assertFalse(paused.get("last_shown"))
        self.assertEqual(paused["pc"]["pool"],
                         {"Brawn": 0, "Finesse": 0, "Vision": 0, "Insight": 0})
        self.assertEqual(paused["pc"]["round"], 0)
        state = self._get_json("/api/state")
        self.assertEqual(state.get("waiting"), "Waiting for the roll")
        self.assertIsNone(state.get("authored"))
        self.assertFalse(state.get("last_shown"))
        code, finished = self._post("/api/act", {"type": "continue_roll"})
        self.assertEqual(code, 200, finished)
        self.assertFalse(finished.get("waiting"))
        self.assertFalse(finished.get("roll_continue"))
        self.assertTrue(finished.get("last_shown"))
        self.assertEqual(finished["pc"]["round"], 1)
        pending = (self.app.engine.campaign.procedure_state or {}).get("pending") or {}
        self.assertNotEqual(pending.get("kind"), "waiting_roll")
        self.app.engine.roller = FakeRoller([2, 2, 2, 2])
        code, parked_again = self._post("/api/round", {})
        self.assertEqual(code, 200, parked_again)
        self.assertEqual(parked_again.get("waiting"), "Waiting for the roll")
        self.assertTrue(parked_again.get("roll_continue"))
        self.assertFalse(parked_again.get("last_shown"))
        self.assertEqual(parked_again["pc"]["round"], 1)
        state = self._get_json("/api/state")
        self.assertEqual(state.get("waiting"), "Waiting for the roll")
        self.assertFalse(state.get("last_shown"))
        code, finished_again = self._post("/api/act", {"type": "continue_roll"})
        self.assertEqual(code, 200, finished_again)
        self.assertFalse(finished_again.get("waiting"))
        self.assertTrue(finished_again.get("last_shown"))
        self.assertEqual(finished_again["pc"]["round"], 2)

    def test_partial_band_is_visible_on_the_phone(self) -> None:
        self._login()
        # Dock starts lit; force fog so lantern mitigation is what the gate measures.
        self.app.engine.campaign.entities["the-dock"].data["environment"] = "fog"
        # Four d4s: glass face 2 = Vision 1 (iron/bone/ash blank or other attrs).
        self.app.engine.roller = FakeRoller([4, 2, 4, 4])
        state = self._roll()[1]
        self.assertEqual(state["pc"]["pool"]["Vision"], 1)
        self._post("/api/glance", {})
        self._post("/api/take", {"item": "lantern"})  # empty hands → auto-equipped
        # Lantern dims the fog (D-018): DC 12, partial band [9, 12).
        # d20 9 + Vision proficiency 2 = 11, inside the partial band.
        self.app.engine.roller = FakeRoller([9])
        code, state = self._finish_roll(*self._post("/api/use", {"item": "lantern", "ability": "decipher"}))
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
    def test_turn_status_remains_responsive_while_the_engine_is_busy(self) -> None:
        self._login()
        committed = self._get_json("/api/state")
        entered = threading.Event()
        release = threading.Event()
        turn = App.turn

        def delayed(draft, text):
            payload = turn(draft, text)
            entered.set()
            if not release.wait(5):
                raise TimeoutError("test did not release the turn")
            return payload

        reply = []
        with patch.object(App, "turn", delayed):
            worker = threading.Thread(target=lambda: reply.append(self._post("/api/turn", {"text": "look"})))
            worker.start()
            try:
                self.assertTrue(entered.wait(2))
                with self.opener.open(self._url("/api/turn-status"), timeout=1) as response:
                    self.assertEqual(json.load(response), {"pending": True})
                with self.opener.open(self._url("/api/state"), timeout=1) as response:
                    pending = json.load(response)
                self.assertTrue(pending["turn_pending"])
                self.assertEqual(pending["transcript"], committed["transcript"])
                self.assertNotIn("look", self.app.store.read_transcript("srv-test"))
            finally:
                release.set()
                worker.join(5)
        self.assertFalse(worker.is_alive())
        self.assertEqual(reply[0][0], 200)
        self.assertIn("look", self.app.store.read_transcript("srv-test"))
        self.assertEqual(self._get_json("/api/turn-status"), {"pending": False})

    def test_turn_commit_failure_keeps_the_table_and_transcript(self) -> None:
        self._login()
        before = self._get_json("/api/state")
        initial = self.app.store.read_transcript("srv-test")
        with patch.object(self.app.store, "_write_transcript", side_effect=ValueError("injected")):
            code, _ = self._post("/api/turn", {"text": "I study the barrel."})
        self.assertEqual(code, 500)
        after = self._get_json("/api/state")
        self.assertEqual(after, before)
        self.assertEqual(self.app.store.read_transcript("srv-test"), initial)
        self.assertEqual(self.app.session.turns, [])
        self.assertEqual(self.app.session.gm.history, [])

    def test_round_commit_failure_does_not_consume_dice_or_save_a_partial_round(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([1, 1, 1, 1])
        before = self._get_json("/api/state")
        initial = signature(self.app.store.load_campaign("srv-test"))
        with patch.object(self.app.store, "_write_transcript", side_effect=ValueError("injected")):
            code, _ = self._post("/api/round", {})
        self.assertEqual(code, 500)
        self.assertEqual(self._get_json("/api/state"), before)
        self.assertEqual(signature(self.app.store.load_campaign("srv-test")), initial)
        code, retried = self._roll()
        self.assertEqual(code, 200)
        self.assertEqual(retried["pc"]["round"], 1)
        self.assertEqual(retried["pc"]["pool"]["Brawn"], 2)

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
        self.assertIn("light: lit", context)
        # Dock starts lit with the barrel lantern; no fog toll yet.
        self.assertIn("→ lit", context)
        self.assertIn("sanity +0 per round", context)
        self.assertIn("anxious, superstitious", context)
        self.assertIn("No threat is apparent yet", context)
        self.assertNotIn("Red Townsman resists", context)
        self.assertIn("proficiency: Brawn +4, Finesse +2, Vision +2, Insight +2", context)
        self.assertIn("second person, as you", context)
        self.assertNotIn("Address them as", context)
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
        code, state = self._finish_roll(*self._post("/api/turn", {"text": "You owe me. Turn this boat around."}))
        self.assertEqual(code, 200)
        self.assertEqual(state["scene"]["captain"], "here")
        self.assertTrue(any("shakes his head" in e["text"] for e in state["transcript"]))

    def test_looking_is_an_engine_roll_even_if_the_model_forgets(self) -> None:
        self._login()
        self.app.engine.campaign.entities["the-dock"].data["environment"] = "fog"
        # glass face 2 = Vision 1; dock lantern dims fog; look d20 9 + prof 2 → partial.
        self.app.engine.roller = FakeRoller([4, 2, 4, 4, 9])
        self._roll()
        script = ScriptedProvider([
            "You lean in. The fog hides everything and you see a knife.",
            "The fog stays shut. You cannot make out what shares the dock.",
        ])
        self.app.session.gm.provider = script
        code, state = self._finish_roll(*self._post("/api/turn", {"text": "I look into the fog."}))
        self.assertEqual(code, 200)
        self.assertEqual(int((state["pc"]["pool"] or {}).get("Vision") or 0), 0)
        self.assertEqual(state["last_gate"]["d20"], 9)
        self.assertEqual(state["last_gate"]["outcome"], "partial")
        said = [e["text"] for e in state["transcript"] if e["role"] == "gm"][-1]
        self.assertNotIn("knife", said.lower())
        self.assertNotIn("```", said)
        self.assertIn("fog stays shut", said)

    def test_a_model_look_discards_the_invented_result(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([4, 2, 4, 4, 3])
        self._roll()
        script = ScriptedProvider([
            "You step to the edge of the planks.\n\n"
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```\n\nThe fog does not part. You see the whole dock.",
            "The fog stays shut.",
        ])
        self.app.session.gm.provider = script
        code, state = self._finish_roll(*self._post("/api/turn", {"text": "I peer into the mist."}))
        self.assertEqual(code, 200)
        self.assertEqual(int((state["pc"]["pool"] or {}).get("Vision") or 0), 0)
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
        # Play past forge, glance, and loot so reset must wipe real progress.
        dice = self.app.engine._resolve("pc").data.get("dice") or []
        code, forged = self._post("/api/character", {
            "dice": dice, "hp": 15, "sanity": 10,
        })
        self.assertEqual(code, 200, forged)
        self.assertTrue(forged["pc"]["dice_chosen"])
        self.assertTrue(forged["pc"]["vitals_chosen"])
        code, glanced = self._post("/api/glance", {})
        self.assertEqual(code, 200, glanced)
        code, taken = self._post("/api/take", {"item": "lantern"})
        self.assertEqual(code, 200, taken)
        self.assertIn("lantern", [h["id"] for h in taken["hand"]])
        # Leave mid-fight so reset must clear combat chrome too.
        code, stayed = self._post("/api/talk", {"topic": "stay"})
        self.assertEqual(code, 200, stayed)
        self.assertTrue(stayed["scene"]["threat"])
        self.assertTrue(stayed["pc"]["in_combat"])

        code, state = self._post("/api/reset", {})
        self.assertEqual(code, 200)
        self.assertNotEqual(state["campaign_id"], first)
        self.assertTrue(state["campaign_id"].startswith("srv-test-"), state["campaign_id"])
        self.assertEqual(state["location"]["id"], "the-dock")
        self.assertEqual([h["id"] for h in state["hand"]], ["jamersons-letter"])
        self.assertEqual(state["pc"]["ailments"], [])
        self.assertEqual(state["pc"]["pool"],
                         {"Brawn": 0, "Finesse": 0, "Vision": 0, "Insight": 0})
        self.assertFalse(state["pc"]["vitals_chosen"])
        self.assertFalse(state["pc"]["dice_chosen"])
        self.assertFalse(state["pc"]["in_combat"])
        self.assertIsNone(state["pc"]["pending_attack"])
        self.assertEqual(state["scene"]["captain"], "here")
        self.assertFalse(state["scene"]["threat"])
        self.assertTrue(state["scene"]["needs_glance"])
        self.assertEqual(state["enemies"], [])
        self.assertEqual(state["ground"], [])
        self.assertIsNone(state["last_gate"])
        self.assertIsNone(state["callout"])
        self.assertEqual(
            [e.get("text") for e in state["transcript"]],
            ["A new game begins at The Slipway."],
        )

    def test_repeated_resets_do_not_chain_ids(self) -> None:
        self._login()
        first = self._post("/api/reset", {})[1]["campaign_id"]
        second = self._post("/api/reset", {})[1]["campaign_id"]
        self.assertNotEqual(first, second)
        # Each reset derives from the *base* id, not the previous reset's id.
        self.assertTrue(first.startswith("srv-test-"), first)
        self.assertTrue(second.startswith("srv-test-"), second)

    def test_reset_reloads_example_dice_from_disk(self) -> None:
        """New game must pick up authored party dice, not a stale in-memory book."""
        self._login()
        pc = self.app.engine._resolve("pc")
        # Poison the live book the way an old 2×d6 truncate used to look.
        self.app.scenario.party[0]["dice"] = [
            {"id": "iron", "faces": [{"Brawn": 3}, {"Brawn": 2}, {"Finesse": 1}, {"Vision": 1}]},
            {"id": "glass", "faces": [{"Finesse": 1}, {"Vision": 1}, {}, {}]},
        ]
        pc.data["dice"] = list(self.app.scenario.party[0]["dice"]) + [
            {"id": "bone", "faces": [{}, {}, {}, {}]},
            {"id": "ash", "faces": [{}, {}, {}, {}]},
        ]
        code, state = self._post("/api/reset", {})
        self.assertEqual(code, 200, state)
        faces = {
            die["id"]: die["faces"]
            for die in (state["pc"].get("dice") or [])
        }
        self.assertEqual(faces["iron"][0], {"Brawn": 1})
        self.assertEqual(faces["bone"][0], {"Insight": 1})
        self.assertEqual(faces["ash"][0], {"Brawn": 1})
        self.assertNotEqual(faces["iron"][0], {"Brawn": 3})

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

    # -- Dicebound enemy open: reaction window over HTTP (D-015) --
    def _armed_fight(self, faces: list) -> None:
        """Ready the knife (D-019), then wake the Red Townsman without opening yet."""
        self.app.engine.roller = FakeRoller(faces[:2] if len(faces) >= 2 else faces)
        self._roll()
        self._take("knife")
        self._post("/api/equip", {"item": "knife"})
        # Second roll activates the hand before the fight opens.
        self.app.engine.roller = FakeRoller(faces[:2] if len(faces) >= 2 else [1, 1])
        self._roll()
        self._wake()

    def test_a_new_round_opens_a_reaction_window(self) -> None:
        self._login()
        self._armed_fight([1, 1, 1, 1])
        # Four pool faces then the enemy's open d20.
        self.app.engine.roller = FakeRoller([1, 1, 1, 1, 10])
        code, state = self._roll()
        self.assertEqual(code, 200)
        pend = state["pc"]["pending_attack"]
        self.assertIsNotNone(pend, "a fighting round must open an enemy blow")
        self.assertEqual(pend["d20"], 10)
        self.assertTrue(pend["would_hit"])            # 10 + 0 >= AC 10
        self.assertEqual(pend["effective_ac"], 10)
        incoming = state.get("last_incoming")
        self.assertIsNotNone(incoming)
        self.assertEqual(incoming.get("d20"), 10)
        self.assertTrue(incoming.get("incoming"))

    def test_a_reaction_raises_ac_and_can_dodge_the_pending_blow(self) -> None:
        self._login()
        self._armed_fight([1, 1, 1, 1])
        self.app.engine.roller = FakeRoller([1, 1, 1, 1, 10])
        _code, state = self._roll()
        # Block costs Brawn 1 -> +2 AC. The d20 is already in the air (10); +2 AC
        # (10 -> 12) turns the 10-vs-10 hit into a dodge.
        incoming = state.get("last_incoming") or {}
        incoming_id = incoming.get("event_id")
        code, state = self._finish_roll(*self._post("/api/react", {"reaction": "block"}))
        self.assertEqual(code, 200)
        pend = state["pc"]["pending_attack"]
        self.assertEqual(pend["d20"], 10)
        self.assertEqual(pend["effective_ac"], 12)
        self.assertFalse(pend["would_hit"])            # 10 + 0 < 12 now
        self.assertEqual(state["pc"]["pool"]["Brawn"], 1)   # spent one of the two from face-1 pool
        # The enemy card keeps its id. The new tumble is the player's action die.
        self.assertEqual((state.get("last_incoming") or {}).get("event_id"), incoming_id)
        self.assertEqual((state.get("last_incoming") or {}).get("d20"), 10)
        self.assertTrue((state.get("last_incoming") or {}).get("incoming"))
        theater = state.get("last_theater") or {}
        self.assertEqual(theater.get("die"), "player")
        self.assertEqual(theater.get("kind"), "react")
        self.assertNotEqual(theater.get("event_id"), incoming_id)
        self.assertFalse(theater.get("enemy"))
        self.assertFalse(theater.get("incoming"))

    def test_resolving_a_dodged_blow_deals_no_damage_and_clears_the_window(self) -> None:
        self._login()
        self._armed_fight([1, 1, 1, 1])
        # Four pool faces, the Townsman's d20 (10), then his attack die (1 -> Strike).
        self.app.engine.roller = FakeRoller([1, 1, 1, 1, 10, 1])
        self._roll()
        self._finish_roll(*self._post("/api/react", {"reaction": "block"}))     # AC 10 -> 12, now dodged
        code, state = self._finish_roll(*self._post("/api/resolve", {}))
        self.assertEqual(code, 200)
        self.assertIsNone(state["pc"]["pending_attack"])     # window closed
        self.assertIsNotNone(state["last_attack"])
        self.assertFalse(state["last_attack"]["hit"])        # it dodged
        self.assertEqual(state["last_attack"]["damage"], 0)  # no damage die rolled
        self.assertIsNone(state.get("last_incoming"))
        resolve_theater = state.get("last_theater") or state.get("last_gate")
        self.assertIsNotNone(resolve_theater)
        self.assertEqual(resolve_theater.get("d20"), 10)
        self.assertEqual(resolve_theater.get("outcome"), "fail")
        self.assertIs(resolve_theater.get("tumble"), False)
        told = next(t["text"] for t in reversed(state["transcript"]) if t["role"] == "system")
        self.assertIn("Red Townsman · Strike (d6 1): d20 10", told)
        self.assertNotIn("{", told)

    def test_cannot_slash_a_foe_in_another_place(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([1, 1])
        self._roll()
        self._take("knife")
        # Townsman stays in the square; player is on the dock — no telefrag.
        code, body = self._post("/api/use", {"item": "knife", "ability": "quick_slash",
                                             "target": "red townsman"})
        self.assertEqual(code, 400)
        self.assertIn("not here", body.get("error") or "")

    def test_a_non_combat_action_is_refused_while_the_townsman_is_on_you(self) -> None:
        self._login()
        calm = self._get_json("/api/state")["pc"]["phase"]
        self.assertFalse(calm["in_combat"])
        self.assertEqual(calm["blocked"], [])
        self._wake()
        held = signature(self.app.engine.campaign)
        code, body = self._post("/api/talk", {"topic": "ask"})
        self.assertEqual(code, 400)
        self.assertEqual(body["error"], "Not while the Red Townsman is on you")
        self.assertEqual(signature(self.app.engine.campaign), held)
        phase = self._get_json("/api/state")["pc"]["phase"]
        self.assertEqual(phase["phase"], "combat")
        self.assertIn("talk", phase["blocked"])
        self.assertIn("strike", phase["allowed"])
        self.assertEqual(phase["reason"], "Not while the Red Townsman is on you.")

    def test_a_failed_counter_lands_the_blow_over_http(self) -> None:
        """D-038: a failed counter lands the hit in the same call; there is nothing to take."""
        self._login()
        self._armed_fight([1, 1, 1, 1])
        self.app.engine.roller = FakeRoller([1, 1, 1, 1, 4, 1])
        _code, state = self._roll()
        reaction = state["pc"]["phase"]["reaction"]
        self.assertTrue(reaction["allowed"])
        self.assertEqual((reaction["used"], reaction["limit"]), (0, 1))
        self.assertEqual([o["id"] for o in reaction["options"]], ["block", "dodge", "cover"])
        hp = state["pc"]["hp"]
        for r in self.app.engine._resolve("pc").data["pending_attack"]["reactions"]:
            r["check"] = {"ability": "Brawn", "dc": 18}   # a counter the die cannot meet
        self.app.engine.roller = FakeRoller([1, 3])       # the player's die, then the damage
        code, state = self._finish_roll(*self._post("/api/react", {"reaction": "block"}))
        self.assertEqual(code, 200)
        self.assertIsNone(state["pc"]["pending_attack"])
        self.assertTrue(state["last_attack"]["hit"])      # even a 4 against AC 10 lands now
        self.assertGreater(state["last_attack"]["damage"], 0)
        self.assertEqual(state["pc"]["hp"], hp - state["last_attack"]["damage"])
        self.assertIsNone(state.get("last_incoming"))
        theater = state.get("last_theater") or {}
        self.assertEqual(theater.get("kind"), "react")    # the counter's die stays the theater
        self.assertEqual(theater["bands"]["fail"], "You failed to block — the blow lands.")
        lines = [t["text"] for t in state["transcript"] if t["role"] == "system"]
        self.assertIn("You failed to block — the blow lands.", lines[-2])
        self.assertNotIn("stands", lines[-2])
        self.assertIn("Red Townsman", lines[-1])
        self.assertIn("damage", lines[-1])
        reaction = state["pc"]["phase"]["reaction"]
        self.assertFalse(reaction["allowed"])
        self.assertEqual(reaction["used"], 1)
        # No blow is left to counter or to take.
        held = signature(self.app.engine.campaign)
        for path, body in (("/api/react", {"reaction": "dodge"}), ("/api/resolve", {})):
            code, err = self._post(path, body)
            self.assertEqual(code, 400)
            self.assertIn("incoming attack", err["error"])
        self.assertEqual(signature(self.app.engine.campaign), held)

    def test_a_held_counter_spends_the_round_over_http(self) -> None:
        self._login()
        self._armed_fight([1, 1, 1, 1])
        self.app.engine.roller = FakeRoller([1, 1, 1, 1, 10])
        self._roll()
        self._finish_roll(*self._post("/api/react", {"reaction": "block"}))
        state = self._get_json("/api/state")
        reaction = state["pc"]["phase"]["reaction"]
        self.assertFalse(reaction["allowed"])
        self.assertEqual(reaction["code"], "spent")
        self.assertEqual(reaction["reason"], "You have already reacted this round.")
        code, body = self._post("/api/react", {"reaction": "dodge"})
        self.assertEqual(code, 400)
        self.assertEqual(body["error"], "You have already reacted this round.")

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
        # The letter is why he came. It is already in the pack, not in the barrel.
        # The lantern is in the open, but not in reach until he looks around.
        self.assertEqual([h["id"] for h in state["hand"]], ["jamersons-letter"])
        self.assertEqual(state["ground"], [])
        self.assertTrue(state["scene"]["needs_glance"])
        self.assertEqual([p["id"] for p in state["places"]],
                         ["barrel", "boat"])
        self.assertFalse(any("check" in p for p in state["places"]))
        self.assertEqual(state["tracked"], [])
        self.assertEqual(state["scene"]["sight"], "partial")
        self.assertEqual(state["enemies"], [])
        self.assertEqual(state["scene"]["captain"], "here")
        self.assertNotIn("knife", state["intro"].lower())
        self.assertNotIn("crowbar", state["intro"].lower())
        self.assertEqual([o["name"] for o in state["objectives"]],
                         ["Find Jamerson's Lodgings"])
        self.assertEqual(
            [(e["id"], e["name"], e["known"]) for e in state["location"]["exits"]],
            [("the-causeway", "Unknown", False)])
        self.assertEqual([p["name"] for p in state["present"]], ["The Skiffman"])

    def test_looking_around_shows_the_lantern_and_does_not_pocket_it(self) -> None:
        self._login()
        code, state = self._post("/api/glance", {})
        self.assertEqual(code, 200)
        self.assertEqual([g["id"] for g in state["ground"]], ["lantern"])
        self.assertEqual([h["id"] for h in state["hand"]], ["jamersons-letter"])
        self.assertFalse(state["scene"]["needs_glance"])
        names = [t["name"] for t in state["tracked"]]
        self.assertIn("Dock Lantern", names)
        self.assertIn("Wax-sealed Barrel", names)
        told = " ".join(e.get("text", "") for e in state["transcript"])
        self.assertNotIn("seen before", told.lower())
        self.assertNotIn("red-marked", told.lower())
        self.assertIn("The Skiff", names)
        self.assertNotIn("way", [t["kind"] for t in state["tracked"]])
        self.assertIsNone(state["last_gate"])

    def test_the_barrel_opens_on_a_brawn_check_and_it_is_not_the_letter(self) -> None:
        self._login()
        self.app.engine._resolve("pc").data["pool"] = {"Brawn": 4}
        self._take("lantern")
        self._take("crowbar")
        self.app.engine.roller = FakeRoller([1])
        code, shut = self._post("/api/examine", {"feature": "barrel"})
        self.assertEqual(code, 200)
        self.assertEqual(shut["last_gate"]["outcome"], "fail")
        self.assertIn("seal", shut["transcript"][-1]["text"].lower())
        self.assertNotIn("brawn", shut["transcript"][-1]["text"].lower())
        self.assertNotIn("harbour-chart", [g["id"] for g in shut["ground"]])
        self.app.engine.roller = FakeRoller([15])
        code, open_ = self._finish_roll(*self._post("/api/examine", {"feature": "barrel"}))
        self.assertEqual(code, 200)
        self.assertEqual(open_["last_gate"]["outcome"], "success")
        self.assertIn("harbour-chart", [g["id"] for g in open_["ground"]])
        self.assertIn(
            "Inside is a Harbour Chart.",
            open_["transcript"][-1]["text"],
        )
        chart_note = open_["transcript"][-1]["text"]
        self.assertNotIn("way off the slipway", chart_note)
        self.assertNotIn("Harbour Inn", chart_note)
        self.assertNotIn("Fish Market", chart_note)
        self.assertNotIn("jamersons-letter", [g["id"] for g in open_["ground"]])
        self.assertEqual(
            [(e["id"], e["name"], e["known"]) for e in open_["location"]["exits"]],
            [("the-causeway", "Unknown", False)])
        known = self.app.engine._resolve("pc").data["known_places"]
        self.assertNotIn("the-causeway", known)
        self.assertFalse(any(f.id == "clue-harbour-chart"
                             for f in self.app.engine.campaign.facts))

    def test_forge_and_start_do_not_impart_the_letter(self) -> None:
        self._login()
        state = self._get_json("/api/state")
        self.assertEqual([h["id"] for h in state["hand"]], ["jamersons-letter"])
        joined = " ".join(e.get("text") or "" for e in state["transcript"])
        self.assertNotIn("No word has followed", joined)
        self.assertNotIn("You unfold", joined)
        self.assertNotIn("already read", joined.lower())
        self.assertFalse(any(f.id == "clue-jamersons-letter"
                             for f in self.app.engine.campaign.facts))
        dice = self.app.engine._resolve("pc").data.get("dice") or []
        code, forged = self._post("/api/character", {
            "dice": dice, "hp": 15, "sanity": 10,
        })
        self.assertEqual(code, 200, forged)
        joined = " ".join(e.get("text") or "" for e in forged["transcript"])
        self.assertNotIn("No word has followed", joined)
        self.assertNotIn("You unfold", joined)
        self.assertFalse(any(f.id == "clue-jamersons-letter"
                             for f in self.app.engine.campaign.facts))
        self.assertNotIn("No word has followed",
                         self.app.session.gm.context_block())
        code, glanced = self._post("/api/glance", {})
        self.assertEqual(code, 200)
        code, rolled = self._roll()
        self.assertEqual(code, 200)
        for blob in (glanced, rolled):
            joined = " ".join(e.get("text") or "" for e in blob["transcript"])
            self.assertNotIn("No word has followed", joined)
            self.assertNotIn("You unfold", joined)
        self.assertFalse(any(f.id == "clue-jamersons-letter"
                             for f in self.app.engine.campaign.facts))

    def test_forge_starts_without_a_jinx_fog_tolls_on_first_blind_round(self) -> None:
        """A Jinx at the table is fog Mind loss after Roll — not forge leftover.

        Looking around first reveals the dock lantern; its ground light softens
        fog to dim so the first Round does not burn Sanity or roll an omen.
        """
        self._login()
        state = self._get_json("/api/state")
        self.assertEqual(state["pc"]["ailments"], [])
        self.assertEqual(state["pc"]["sanity"], 10)
        self.assertTrue(state["scene"]["needs_glance"])
        dice = self.app.engine._resolve("pc").data.get("dice") or []
        code, forged = self._post("/api/character", {
            "dice": dice, "hp": 15, "sanity": 10,
        })
        self.assertEqual(code, 200, forged)
        self.assertEqual(forged["pc"]["ailments"], [])
        self.assertEqual(forged["pc"]["sanity"], 10)

        # Dock lantern is already burning open: first Round keeps Mind (no fog toll).
        self.app.engine.roller = FakeRoller([1, 1, 10])
        code, rolled = self._roll()
        self.assertEqual(code, 200, rolled)
        self.assertEqual(rolled["pc"]["sanity"], 10)
        self.assertEqual(rolled["pc"]["ailments"], [])

        # Without the open lantern (stand inland), fog tolls and can jinx.
        code, _ = self._post("/api/reset", {})
        self.assertEqual(code, 200)
        self._login()
        dice = self.app.engine._resolve("pc").data.get("dice") or []
        self._post("/api/character", {"dice": dice, "hp": 15, "sanity": 10})
        # Warp so the setup itself is not a walked round (walks also toll fog).
        self.app.engine.campaign.current_location = "the-causeway"
        self.app.engine.learn_places("pc", ["the-causeway"])
        self.app.engine.roller = FakeRoller([1, 1, 10])
        code, fogged = self._roll()
        self.assertEqual(code, 200, fogged)
        self.assertEqual(fogged["pc"]["sanity"], 9)
        self.assertTrue(fogged["pc"]["ailments"])
        self.assertEqual(fogged["pc"]["ailments"][0]["name"], "The Worse Roll")
        self.assertEqual(fogged["pc"]["ailments"][0]["tier"], "Jinx")

        # Back on the dock with a glance: lantern still protects.
        code, _ = self._post("/api/reset", {})
        self.assertEqual(code, 200)
        self._login()
        dice = self.app.engine._resolve("pc").data.get("dice") or []
        self._post("/api/character", {"dice": dice, "hp": 15, "sanity": 10})
        code, glanced = self._post("/api/glance", {})
        self.assertEqual(code, 200, glanced)
        self.assertIn("lantern", [g["id"] for g in glanced["ground"]])
        self.assertEqual(glanced["pc"]["ailments"], [])
        self.assertEqual(glanced["pc"]["sanity"], 10)
        self.app.engine.roller = FakeRoller([1, 1, 10])
        code, lit = self._roll()
        self.assertEqual(code, 200, lit)
        self.assertEqual(lit["pc"]["sanity"], 10)
        self.assertEqual(lit["pc"]["ailments"], [])

    def test_reading_the_letter_is_speech_and_keeps_the_page(self) -> None:
        self._login()
        before = self.app.session.gm.context_block()
        self.assertNotIn("No word has followed", before)
        self.assertNotIn("harbour-chart", before)
        self.assertFalse(any(f.id == "clue-jamersons-letter"
                             for f in self.app.engine.campaign.facts))
        code, state = self._post("/api/turn", {"text": "I read the letter."})
        self.assertEqual(code, 200)
        reads = [e for e in state["transcript"]
                 if (e.get("meta") or {}).get("kind") == "read"]
        self.assertTrue(reads, state["transcript"])
        page = reads[-1].get("page") or reads[-1].get("text") or ""
        self.assertIn("Minster-on-Sea", page)
        self.assertIn("missing girl", page.lower())
        self.assertNotIn("Harbour Inn", page)
        self.assertNotIn("Room 3", page)
        self.assertIn("find me on the island", page)
        self.assertIn("One week after my arrival", page)
        self.assertTrue(reads[-1].get("page"), "letter body must be a separate page block")
        self.assertNotIn("pact", page.lower())
        self.assertNotIn("sigil", page.lower())
        self.assertNotIn("crimson", page.lower())
        self.assertNotIn("crypt", page.lower())
        self.assertIn("jamersons-letter", [h["id"] for h in state["hand"]])
        self.assertEqual(state["location"]["exits"][0]["name"], "Unknown")
        self.assertFalse(state["location"]["exits"][0]["known"])
        self.assertEqual(state["scene"]["captain"], "here")
        fact = next(f for f in self.app.engine.campaign.facts
                    if f.id == "clue-jamersons-letter")
        self.assertEqual(fact.known_by, ["pc"])
        after = self.app.session.gm.context_block()
        self.assertNotIn("Harbour Inn", after)
        self.assertIn("missing girl", after.lower())
        code, again = self._post("/api/turn", {"text": "I examine the letter."})
        self.assertEqual(code, 200)
        facts = [f for f in self.app.engine.campaign.facts
                 if f.id == "clue-jamersons-letter"]
        self.assertEqual(len(facts), 1)
        reread = [e for e in again["transcript"]
                  if (e.get("meta") or {}).get("kind") == "read"]
        self.assertGreaterEqual(len(reread), 2)
        self.assertIn("Minster-on-Sea", reread[-1].get("page") or reread[-1].get("text") or "")

    def test_the_chart_cannot_be_read_until_the_barrel_is_open(self) -> None:
        self._login()
        code, shut = self._post("/api/turn", {"text": "I read the chart."})
        self.assertEqual(code, 200)
        # Unseen pages are not offered as reads.
        self.assertFalse(any((e.get("meta") or {}).get("kind") == "read"
                             for e in shut["transcript"]))
        self.assertFalse(shut["location"]["exits"][0]["known"])
        self.assertEqual(shut["scene"]["captain"], "here")
        self.assertFalse(any(f.id == "clue-harbour-chart"
                             for f in self.app.engine.campaign.facts))
        self.app.engine._resolve("pc").data["pool"] = {"Brawn": 2}
        self._take("lantern")
        self._take("crowbar")
        self.app.engine.roller = FakeRoller([15])
        code, open_ = self._finish_roll(*self._post("/api/examine", {"feature": "barrel"}))
        self.assertEqual(code, 200)
        self.assertIn("Inside is a Harbour Chart.", open_["transcript"][-1]["text"])
        self.assertNotIn("side street", open_["transcript"][-1]["text"].lower())
        self.assertFalse(open_["location"]["exits"][0]["known"])
        self.assertFalse(any(f.id == "clue-harbour-chart"
                             for f in self.app.engine.campaign.facts))
        code, taken = self._post("/api/take", {"item": "harbour-chart"})
        self.assertEqual(code, 200)
        self.assertIn("harbour-chart", [h["id"] for h in taken["hand"]])
        self.assertFalse(taken["location"]["exits"][0]["known"])
        code, seen = self._post("/api/turn", {"text": "I read the chart."})
        self.assertEqual(code, 200)
        pages = [e.get("page") or "" for e in seen["transcript"] if e.get("page")]
        notes = [e["text"] for e in seen["transcript"]
                 if (e.get("meta") or {}).get("kind") == "read"]
        body = "\n".join(pages + notes).lower()
        self.assertIn("causeway", body)
        self.assertIn("side street", body)
        self.assertIn("fish market", body)
        self.assertIn("warehouse", body)
        self.assertTrue(seen["location"]["exits"][0]["known"])
        known = self.app.engine._resolve("pc").data["known_places"]
        for place in ("the-causeway", "the-town-square", "the-side-street",
                      "the-fish-market", "the-inn", "the-warehouse", "the-garden"):
            self.assertIn(place, known)
        self.assertNotIn("the-crypt", known)
        self.assertNotIn("the-smugglers-tunnels", known)
        code, held = self._post("/api/turn", {"text": "I examine the chart."})
        self.assertEqual(code, 200)
        self.assertIn("harbour-chart", [h["id"] for h in held["hand"]])
        again = [e["text"] for e in held["transcript"]
                 if (e.get("meta") or {}).get("kind") == "read"]
        self.assertGreaterEqual(len(again), 2)
        facts = [f for f in self.app.engine.campaign.facts
                 if f.id == "clue-harbour-chart"]
        self.assertEqual(len(facts), 1)
        self.assertEqual(facts[0].known_by, ["pc"])

    def test_the_barrel_stays_after_its_lantern_is_taken(self) -> None:
        self._login()
        self.app.engine.glance("pc")
        self.app.engine._resolve("pc").data["pool"] = {"Brawn": 2}
        code, blocked = self._post("/api/examine", {"feature": "barrel"})
        self.assertNotEqual(code, 200)
        self.assertIn("lantern", str(blocked).lower())
        self._take("lantern")
        self._take("crowbar")
        self.app.engine.roller = FakeRoller([15])
        code, state = self._finish_roll(*self._post("/api/examine", {"feature": "barrel"}))
        self.assertEqual(code, 200, state)
        self.assertIn("lantern", [h["id"] for h in state["hand"]])
        self.assertIn("barrel", [p["id"] for p in state["places"]])
        self.assertIn("harbour-chart", [g["id"] for g in state["ground"]])

    def test_taking_the_chart_does_not_repeat_where_it_was_found(self) -> None:
        self._login()
        self.app.engine.glance("pc")
        self.app.engine._resolve("pc").data["pool"] = {"Brawn": 2}
        self._take("lantern")
        self._take("crowbar")
        self.app.engine.roller = FakeRoller([15])
        self._finish_roll(*self._post("/api/examine", {"feature": "barrel"}))
        code, state = self._post("/api/take", {"item": "harbour-chart"})
        self.assertEqual(code, 200, state)
        taken = [e["text"] for e in state["transcript"]
                 if (e.get("meta") or {}).get("kind") == "take"]
        self.assertTrue(taken, state["transcript"])
        self.assertIn("Harbour Chart", taken[-1])
        self.assertNotIn("Folded", taken[-1])
        self.assertNotIn("seal-wax", taken[-1])

    def test_the_third_roll_sends_the_skiff_away(self) -> None:
        self._login()
        # Round 1: first player roll — boat stays.
        self.app.engine.roller = FakeRoller([1, 1])
        code, first = self._roll()
        self.assertEqual(code, 200)
        self.assertEqual(first["scene"]["captain"], "here")
        self.assertEqual([p["name"] for p in first["present"]], ["The Skiffman"])
        self.assertFalse(first["scene"]["threat"])
        self.assertFalse(any("pushes away" in e["text"] for e in first["transcript"]))
        # Round 2: he warns he will not stay. The skiff is still here.
        self.app.engine.roller = FakeRoller([1, 1])
        code, warned = self._roll()
        self.assertEqual(code, 200)
        self.assertEqual(warned["scene"]["captain"], "here")
        self.assertEqual([p["name"] for p in warned["present"]], ["The Skiffman"])
        self.assertTrue(any("will not stay" in e["text"].lower() for e in warned["transcript"]))
        self.assertFalse(any("pushes away" in e["text"] for e in warned["transcript"]))
        # Round 3: cast_off.
        self.app.engine.roller = FakeRoller([1, 1])
        code, state = self._roll()
        self.assertEqual(code, 200)
        self.assertEqual(state["scene"]["captain"], "left")
        self.assertEqual(state["present"], [])
        self.assertEqual(
            self.app.engine.campaign.entity("the-captain").data.get("location"),
            "gone")
        self.assertFalse(state["scene"]["threat"])
        self.assertEqual(state["enemies"], [])
        self.assertTrue(any("pushes away" in e["text"] for e in state["transcript"]))
        # Round 4: climate fog over the gap. Threat has not closed in yet.
        self.app.engine.roller = FakeRoller([1, 1])
        code, fogged = self._roll()
        self.assertEqual(code, 200)
        self.assertEqual(fogged["scene"]["captain"], "left")
        self.assertEqual(
            self.app.engine.campaign.entities["the-dock"].data.get("weather"),
            ["fog"],
        )
        self.assertFalse(fogged["scene"]["threat"])
        self.assertTrue(any("fog" in e["text"].lower() for e in fogged["transcript"]))
        # Round 5: close_in — something comes up the slipway. The abbey does not.
        self.app.engine.roller = FakeRoller([1, 1])
        code, again = self._roll()
        self.assertEqual(again["scene"]["captain"], "left")
        self.assertEqual(again["present"], [])
        self.assertTrue(again["scene"]["threat"])
        names = [e["name"] for e in again["enemies"]]
        self.assertIn("Red Townsman", names)
        self.assertNotIn("The Bell-Horror", names)

    def test_the_knife_stays_on_his_belt_until_he_is_convinced(self) -> None:
        self._login()
        state = self._get_json("/api/state")
        # He has not mentioned it yet: nothing is offered, and asking is refused.
        self.assertFalse(state["scene"]["ask_knife"])
        self.assertFalse(state["scene"]["knife"]["mentioned"])
        self.assertEqual(state["scene"]["knife"]["reason"],
                         "The Skiffman hasn't mentioned a knife.")
        code, early_ask = self._finish_roll(*self._post("/api/talk", {"topic": "knife", "ability": "Insight"}))
        self.assertEqual(code, 400)
        self.assertIn("hasn't mentioned a knife", early_ask["error"])
        self.app.engine.talk("pc", "ask")  # questioning him brings the knife up
        state = self._get_json("/api/state")
        self.assertTrue(state["scene"]["ask_knife"])
        self.assertTrue(state["scene"]["knife"]["mentioned"])
        self.assertNotIn("knife", [h["id"] for h in state["hand"]])
        code, refused = self._post("/api/take", {"item": "knife"})
        self.assertEqual(code, 400)
        self.assertIn("belt", refused["error"])
        self.assertFalse(state["scene"]["force_knife"])
        self.app.engine._resolve("pc").data["pool"] = {"Insight": 2, "Brawn": 1}
        # Brawn is not on the table until he has refused: nothing rolls.
        code, early = self._finish_roll(*self._post("/api/talk", {"topic": "knife", "ability": "Brawn"}))
        self.assertEqual(code, 200)
        self.assertIsNone(early.get("last_gate"))
        self.assertEqual(self.app.engine._resolve("pc").data["pool"],
                         {"Insight": 2, "Brawn": 1})
        self.app.engine.roller = FakeRoller([2])  # 2 + Insight < DC 12
        code, missed = self._finish_roll(*self._post("/api/talk", {"topic": "knife", "ability": "Insight"}))
        self.assertEqual(code, 200)
        self.assertEqual(missed["last_gate"]["outcome"], "fail")
        self.assertNotIn("knife", [h["id"] for h in missed["hand"]])
        self.assertEqual(missed["scene"]["captain"], "here")
        self.assertEqual([p["name"] for p in missed["present"]], ["The Skiffman"])
        self.assertTrue(missed["scene"]["ask_knife"])
        # His refusal opens the Brawn route.
        self.assertTrue(missed["scene"]["force_knife"])
        self.assertTrue(missed["scene"]["knife"]["refused"])
        self.app.engine.roller = FakeRoller([15])  # 15 + Insight 0 = 15 vs DC 12
        code, won = self._finish_roll(*self._post("/api/talk", {"topic": "knife", "ability": "Insight"}))
        self.assertEqual(code, 200)
        self.assertEqual(won["last_gate"]["outcome"], "success")
        self.assertIn("knife", [h["id"] for h in won["hand"]])
        self.assertFalse(won["scene"]["ask_knife"])
        self.assertEqual(won["callout"]["item"], "Fisher's Knife")
        self.assertEqual(won["callout"]["by"], "The Skiffman")
        self.assertEqual(won["scene"]["captain"], "here")
        self.assertEqual([p["name"] for p in won["present"]], ["The Skiffman"])
        self.assertEqual(
            self.app.engine.campaign.entity("the-captain").data.get("location"),
            "the-dock")
        self.assertEqual(won["pc"]["sanity"], 10)

    def test_forcing_the_knife_puts_him_overboard_and_costs_sanity(self) -> None:
        self._login()
        self.app.engine.talk("pc", "ask")
        self.app.engine._resolve("pc").data["pool"] = {"Insight": 1, "Brawn": 1}
        self.app.engine.roller = FakeRoller([2, 15])  # refused, then Brawn 15 vs DC 12
        code, refused = self._finish_roll(*self._post("/api/talk", {"topic": "knife", "ability": "Insight"}))
        self.assertEqual(code, 200)
        self.assertTrue(refused["scene"]["force_knife"])
        code, state = self._finish_roll(*self._post("/api/talk", {"topic": "knife", "ability": "Brawn"}))
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "success")
        self.assertIn("knife", [h["id"] for h in state["hand"]])
        # Overboard: he dies in the red water; the skiff stays at the slipway.
        self.assertEqual(state["scene"]["captain"], "overboard")
        self.assertEqual(state["present"], [])
        self.assertEqual(
            self.app.engine.campaign.entity("the-captain").data.get("location"),
            "gone")
        self.assertFalse(state["scene"]["ask_knife"])
        self.assertEqual(state["pc"]["sanity"], 9)
        self.assertIn("over", state["transcript"][-1]["text"].lower())

    def test_a_spoken_name_makes_an_unknown_way_known(self) -> None:
        self._login()
        script = ScriptedProvider([
            "The fog thins for a breath. The Causeway climbs away from the water."
        ])
        self.app.session.gm.provider = script
        code, state = self._post("/api/turn", {"text": "What is out there?"})
        self.assertEqual(code, 200)
        self.assertEqual(state["location"]["exits"][0]["name"], "The Causeway")
        self.assertTrue(state["location"]["exits"][0]["known"])
        self.assertIn("The Causeway", [t["name"] for t in state["tracked"]])

    def test_a_way_out_walks_and_a_closed_way_stays_shut(self) -> None:
        self._login()
        code, refused = self._post("/api/move", {"location": "minster-abbey"})
        self.assertEqual(code, 400)
        self.assertEqual(refused["state"]["location"]["id"], "the-dock")
        code, moved = self._post("/api/move", {"location": "the-causeway"})
        self.assertEqual(code, 200)
        self.assertEqual(moved["location"]["id"], "the-causeway")
        arrival = [e for e in moved["transcript"]
                   if e.get("role") in ("gm", "system")
                   and ("Causeway" in e.get("text", "")
                        or "red mist" in e.get("text", "").lower())]
        self.assertTrue(arrival, moved["transcript"][-3:])
        self.assertNotRegex(arrival[-1]["text"], r"(?i)you come to\b")
        self.assertIsNone(moved["callout"])

    def test_a_second_step_the_same_round_stays_and_says_so(self) -> None:
        self._login()
        code, _ = self._post("/api/move", {"location": "the-causeway"})
        self.assertEqual(code, 200)
        script = ScriptedProvider([
            "You are back on the slipway, the skiff at your feet."
        ])
        self.app.session.gm.provider = script
        code, state = self._post("/api/turn", {"text": "I go back to the slipway."})
        self.assertEqual(code, 200)
        self.assertEqual(state["location"]["id"], "the-causeway")
        told = " ".join(e.get("text", "") for e in state["transcript"][-8:])
        self.assertIn("already moved this round", told)
        self.assertNotIn("back on the slipway", told)

    def test_asking_him_to_wait_is_spoken_once(self) -> None:
        self._login()
        pc = self.app.engine._resolve("pc")
        pc.data["pool"] = {"Insight": 1}
        self.app.engine.roller = FakeRoller([20])
        code, state = self._finish_roll(*self._post("/api/talk", {"topic": "wait"}))
        self.assertEqual(code, 200)
        texts = [e.get("text") or "" for e in state["transcript"]]
        hits = [t for t in texts if "tiller" in t.lower() or "while longer" in t.lower()]
        self.assertEqual(hits, [
            'He keeps a hand on the tiller. "A while longer. Not the night."',
        ])

    def test_the_town_square_wakes_the_procession(self) -> None:
        self._login()
        code, _ = self._post("/api/move", {"location": "the-causeway"})
        self.assertEqual(code, 200)
        # One door per round — roll before the next step.
        code, _ = self._roll()
        self.assertEqual(code, 200)
        code, state = self._post("/api/move", {"location": "the-town-square"})
        self.assertEqual(code, 200)
        self.assertEqual(state["location"]["id"], "the-town-square")
        self.assertTrue(state["scene"]["threat"])
        self.assertEqual([e["name"] for e in state["enemies"]], ["Red Townsman"])
        told = " ".join(e.get("text", "") for e in state["transcript"])
        self.assertIn("Red Townsman is here", told)
        self.assertNotIn("Bell-Horror", told)

    def test_a_look_harder_finds_what_the_dock_hides(self) -> None:
        self._login()
        # Four pool faces then look d20 15 (lantern dims fog → success).
        self.app.engine.roller = FakeRoller([4, 2, 4, 4, 15])
        self._roll()
        code, state = self._finish_roll(*self._post("/api/look", {}))
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "success")
        self.assertEqual([g["id"] for g in state["ground"]], ["lantern"])
        self.assertEqual([p["id"] for p in state["places"]],
                         ["barrel", "crate", "tide-stairs", "boat"])
        self.assertEqual(state["scene"]["sight"], "all")
        by_id = {p["id"]: p for p in state["places"]}
        self.assertEqual(by_id["crate"]["hint"], "Fisher's Knife · Finesse 1")
        self.assertEqual(by_id["crate"]["cost"], {"Finesse": 1})
        self.assertFalse(by_id["crate"]["affordable"])  # no knife yet
        self.assertEqual(by_id["barrel"]["hint"], "Iron Wedge · Brawn 1")
        self.assertEqual(by_id["barrel"]["cost"], {"Brawn": 1})
        self.assertFalse(by_id["barrel"]["affordable"])  # no pry yet
        note = state["transcript"][-1]["text"]
        self.assertIn("You can see", note)
        self.assertNotIn("Fisher's Knife", note)
        self.assertNotIn("Iron Wedge", note)
        self.assertIn("Salt-crust Crate", note)
        self.assertEqual([h["id"] for h in state["hand"]], ["jamersons-letter"])
        code, state = self._finish_roll(*self._post("/api/examine", {"feature": "boat"}))
        self.assertEqual(code, 200)
        self.assertEqual([g["id"] for g in state["ground"]], ["lantern"])
        self.assertNotIn("knife", [g["id"] for g in state["ground"]])
        self.assertNotIn("crowbar", [g["id"] for g in state["ground"]])
        self.assertIn("boat", [p["id"] for p in state["places"]])

    def test_a_partial_look_lists_only_part_of_what_is_here(self) -> None:
        self._login()
        self.app.engine.campaign.entities["the-dock"].data["environment"] = "fog"
        # Dock lantern dims fog: DC 12, partial [9, 12). d20 9 + Vision prof 2 = 11.
        self.app.engine.roller = FakeRoller([4, 2, 4, 4, 9])
        self._roll()
        code, state = self._finish_roll(*self._post("/api/look", {}))
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "partial")
        self.assertEqual(state["scene"]["sight"], "partial")
        self.assertEqual(len(state["ground"]), 1)
        self.assertIn("just make out", state["transcript"][-1]["text"])
        self.assertIn("stays hidden", state["transcript"][-1]["text"])

    def test_a_failed_look_adds_nothing_but_does_not_blind_the_player(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([4, 2, 4, 4, 1])
        self._roll()
        code, state = self._finish_roll(*self._post("/api/look", {}))
        self.assertEqual(code, 200)
        self.assertEqual(state["last_gate"]["outcome"], "fail")
        # The open lantern is still there; only the hidden places stay hidden.
        self.assertEqual([g["id"] for g in state["ground"]], ["lantern"])
        self.assertEqual(state["scene"]["sight"], "partial")
        note = state["transcript"][-1]["text"]
        self.assertIn("stays shut", note)
        self.assertIn("still here", note)

    def test_talking_the_captain_round_can_leave_without_a_fight(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([15])
        code, state = self._finish_roll(*self._post("/api/talk", {"topic": "plea"}))
        self.assertEqual(code, 200)
        self.assertEqual(state["scene"]["captain"], "escaped")
        self.assertEqual(state["status"], "won")
        self.assertEqual(state["enemies"], [])
        line = next(e for e in state["transcript"] if "casting off" in e["text"])
        self.assertEqual(line["role"], "gm")
        self.assertNotIn("who", line)
        self.assertTrue(any(
            e["role"] == "player" and e["text"] == "Pleading to leave"
            for e in state["transcript"]
        ))

    def test_a_saved_plea_that_left_you_standing_closes(self) -> None:
        self._login()
        pc = self.app._pc()
        scene = self.app.engine._scene(pc, create=True)
        scene["captain"] = "escaped"
        self.app.last_gate = None
        self.app.transcript.append({
            "role": "npc",
            "who": "The Skiffman",
            "text": "He nods once, already casting off.",
            "meta": {"kind": "talk", "topic": "plea", "captain": "escaped"},
        })
        state = self.app.state_payload()
        self.assertEqual(state["status"], "won")

    def test_casting_off_without_a_plea_does_not_close_the_case(self) -> None:
        self._login()
        pc = self.app._pc()
        scene = self.app.engine._scene(pc, create=True)
        scene["captain"] = "escaped"
        self.app.last_gate = None
        state = self.app.state_payload()
        self.assertEqual(state["status"], "active")

    def test_a_failed_plea_leaves_you_on_the_dock(self) -> None:
        self._login()
        self.app.engine.roller = FakeRoller([1])
        code, state = self._finish_roll(*self._post("/api/talk", {"topic": "plea"}))
        self.assertEqual(code, 200)
        self.assertEqual(state["scene"]["captain"], "left")
        self.assertEqual(state["status"], "active")
        self.assertTrue(state["scene"]["threat"])

    def test_refusing_the_boat_wakes_the_threat(self) -> None:
        self._login()
        code, state = self._post("/api/talk", {"topic": "stay"})
        self.assertEqual(code, 200)
        self.assertTrue(state["scene"]["threat"])
        self.assertIn("Red Townsman", [e["name"] for e in state["enemies"]])
        self.assertNotIn("The Bell-Horror", [e["name"] for e in state["enemies"]])
        self.assertNotIn("resist", state["intro"].lower())

    def test_state_reports_the_place_and_the_ruleset_profile(self) -> None:
        self._login()
        state = self._get_json("/api/state")
        self.assertEqual(state["location"]["environment"], "lit")
        self.assertEqual(state["location"]["effective_environment"], "lit")  # dock starts lit; lantern too
        self.assertEqual(state["location"]["light"], 2)
        self.assertEqual(state["pc"]["hp"], 15)
        self.assertEqual(state["pc"]["sanity"], 10)
        self.assertEqual(state["pc"]["max_sanity"], 10)
        self.assertFalse(state["pc"]["vitals_chosen"])
        self.assertTrue(state["system"]["hands"])
        self.assertTrue(state["system"]["pool"])
        self.assertEqual(state["system"]["sheet"], "dice")
        play = state["system"]["layout"]["player"]["play"]
        self.assertNotIn("hands", play)
        self.assertIn("hands", state["system"]["layout"]["player"]["hands"])
        self.assertIn("journal", state["system"]["layout"]["player"]["journal"])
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
        code, state = self._finish_roll(*self._post("/api/strike", {
            "target": "red townsman", "attribute": "Brawn",
        }))
        self.assertEqual(code, 200)
        townsman = next(e for e in state["enemies"] if e["name"] == "Red Townsman")
        fist = int(self.app.engine._rules().get("fist_damage", 1))
        self.assertEqual(townsman["hp"], 6 - fist)
        self.assertEqual(state["pc"]["pool"]["Brawn"], 0)
        # Fist wakes the fight; enemies open on the next round (D-015).
        self.assertIsNone(state["pc"]["pending_attack"])
        self.assertTrue(state["pc"]["in_combat"])
        self.assertEqual(state["pc"]["sanity"], 10)  # dock lantern keeps fog from draining

    def test_an_improvised_bottle_is_used_and_breaks(self) -> None:
        self._login()
        for loc in ("the-causeway", "the-town-square", "the-side-street", "the-inn"):
            self.app.engine._resolve("pc").data.pop("moved_round", None)
            self.app.engine.set_location(loc)
        self._wake()
        self.app.engine.glance("pc")
        self.app.engine._resolve("pc").data["pool"] = {"Finesse": 2}
        self.app.engine.roller = FakeRoller([9])  # 9 + Finesse 2 = 11 vs DC 12 → partial
        code, state = self._finish_roll(*self._post("/api/improvise", {
            "item": "bottle", "ability": "hurl_bottle", "target": "red townsman",
        }))
        self.assertEqual(code, 200, state)
        townsman = next(e for e in state["enemies"] if e["name"] == "Red Townsman")
        self.assertEqual(townsman["hp"], 5)  # partial: 1 damage
        self.assertEqual(state["last_gate"]["outcome"], "partial")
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

    def _settle(self, app) -> dict:
        state = app.state_payload()
        while state.get("waiting") == "Waiting for the roll" and state.get("roll_continue"):
            ok, err, state = app.run_act({"type": "continue_roll"})
            self.assertTrue(ok, err)
        return state

    def _engine_roll(self, app) -> dict:
        pool = app.engine.roll_round("pc")
        pending = ((app.engine.campaign.procedure_state or {}).get("pending") or {})
        if pending.get("kind") == "waiting_roll":
            app.engine.stop_at_roll_pause = False
            session_engine = getattr(app.session, "engine", None)
            if session_engine is not None:
                session_engine.stop_at_roll_pause = False
            try:
                pool = app.engine.roll_round("pc")
            finally:
                app._hold_live_rolls()
        return pool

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

    def test_jamersons_letter_is_readable_from_the_pack(self) -> None:
        app = self._app(ScriptedProvider(["The fog shifts."]))
        hand = app.state_payload()["hand"]
        letter = next(h for h in hand if h["id"] == "jamersons-letter")
        self.assertTrue(letter["readable"])
        self.assertTrue(letter["unread"], "the letter starts unread in the pack")
        ok, err = app.read("jamersons-letter")
        self.assertTrue(ok, err)
        letter = next(h for h in app.state_payload()["hand"] if h["id"] == "jamersons-letter")
        self.assertFalse(letter["unread"], "reading clears the unread mark")
        again, err = app.read("jamersons-letter")
        self.assertTrue(again, err)
        note = [e for e in app.transcript if e.get("meta", {}).get("kind") == "read"]
        self.assertGreaterEqual(len(note), 2)
        self.assertIn("Minster-on-Sea", note[-1].get("page") or "")
        self.assertEqual(note[-1].get("page_name"), "Jamerson's Letter")

    def test_read_keeps_page_apart_from_framing(self) -> None:
        """Letter body is a page block; mixed LLM echo does not stay in framing."""
        app = self._app(ScriptedProvider([
            "The page is brittle. Please find me, and we can get to the bottom of all of this. "
            "The fog thickens."
        ]))
        ok, err = app.read("jamersons-letter")
        self.assertTrue(ok, err)
        entry = [e for e in app.transcript if e.get("meta", {}).get("kind") == "read"][-1]
        self.assertNotIn("Harbour Inn", entry.get("page") or "")
        self.assertIn("find me", (entry.get("page") or "").lower())
        framing = (entry.get("text") or "").lower()
        self.assertNotIn("get to the bottom of all of this", framing)
        self.assertIn("jamerson", (entry.get("page_name") or "").lower())

    # -- bug #3: NPC speech splits out; the player's line is never echoed --
    def test_an_npc_line_splits_out_into_its_own_bubble(self) -> None:
        app = self._app(ScriptedProvider([
            'You stand at the dock in the red fog. '
            'The Skiffman: "The fog is not weather. Get back in the skiff."']))
        state = app.turn("I wait by the pilings.")
        gm = [e for e in state["transcript"] if e["role"] == "gm"]
        self.assertTrue(gm, "the GM should have spoken")
        bubbles = gm[-1].get("bubbles") or []
        self.assertTrue(any(b.get("who") == "The Skiffman" for b in bubbles),
                        bubbles)
        # the line left the prose: it now lives only in the bubble
        self.assertNotIn("The fog is not weather", gm[-1]["text"])

    def test_a_gone_skiffman_is_not_spoken_as_present(self) -> None:
        # Decide + look consequence each consume a scripted reply.
        app = self._app(ScriptedProvider([
            "You search the empty slip.",
            'No skiff. A voice on the wind says: "I am still at the tiller." The fog alone answers.',
        ]))
        app.engine.roller = FakeRoller([1, 1, 1, 1])
        self._engine_roll(app)
        self._engine_roll(app)  # warning
        self._engine_roll(app)  # cast_off
        self.assertEqual(app.engine.captain_state("pc"), "left")
        self.assertEqual(app.state_payload()["present"], [])
        block = app.session.gm.context_block()
        self.assertIn("No NPC is here", block)
        self.assertNotIn("NPCs here", block)
        self.assertIn("not here", block.lower())
        parked = app.turn("I look for the skiffman.")
        state = self._settle(app) if parked.get("waiting") else parked
        gm = [e for e in state["transcript"] if e["role"] == "gm"][-1]
        bubbles = gm.get("bubbles") or []
        self.assertFalse(any(b.get("who") == "The Skiffman" for b in bubbles), bubbles)
        self.assertIn("still at the tiller", gm["text"])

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

    def test_prose_quotes_from_the_skiffman_become_his_bubble(self) -> None:
        app = self._app(ScriptedProvider([
            "The Skiffman's knuckles whiten on the tiller. "
            "\"You think you're rid of me?\" His voice drops, almost to himself: "
            "\"The bell's still ringing.\" He mutters, \"Stay. For now.\""
        ]))
        state = app.turn("I wait by the pilings.")
        gm = [e for e in state["transcript"] if e["role"] == "gm"]
        bubbles = gm[-1].get("bubbles") or []
        lines = [b.get("text") for b in bubbles]
        self.assertEqual(bubbles[0]["who"], "The Skiffman")
        self.assertIn("rid of me", lines[0])
        self.assertEqual([b.get("who") for b in bubbles], ["The Skiffman"])
        self.assertIn("still ringing", lines[0])
        self.assertIn("Stay. For now.", lines[0])
        self.assertNotIn("rid of me", gm[-1]["text"])

    def test_a_quote_stays_his_when_the_line_starts_with_youd(self) -> None:
        app = self._app(ScriptedProvider([
            "The Skiffman's hands tighten on the tiller. "
            "\"You'd think the bell was a mercy.\""
        ]))
        state = app.turn("I ask him why he will not step off.")
        gm = [e for e in state["transcript"] if e["role"] == "gm"][-1]
        bubbles = gm.get("bubbles") or []
        self.assertTrue(bubbles and bubbles[0]["who"] == "The Skiffman")
        self.assertIn("mercy", bubbles[0]["text"])
        self.assertNotIn("mercy", gm["text"])
        players = [e for e in state["transcript"] if e["role"] == "player"]
        self.assertTrue(any("step off" in e["text"] for e in players))

    def test_a_lifted_quote_does_not_leave_he_mutters(self) -> None:
        app = self._app(ScriptedProvider([
            "The Skiffman watches from the bow. he mutters. "
            "\"That barrel's been here since the bell stopped.\""
        ]))
        state = app.turn("I wait by the pilings.")
        gm = [e for e in state["transcript"] if e["role"] == "gm"][-1]
        self.assertNotIn("he mutters", gm["text"].lower())
        self.assertTrue(gm.get("bubbles"))
        self.assertIn("barrel", gm["bubbles"][0]["text"])

    def test_an_engine_knife_line_becomes_his_card(self) -> None:
        app = self._app(ScriptedProvider(["He considers it."]))
        app.engine.roller = FakeRoller([18])
        app.engine.talk("pc", "ask")
        app.engine._resolve("pc").data["pool"] = {"Insight": 1}
        state = app.turn('I look him in the eye. "Please? Let me have the knife."')
        npc = [e for e in state["transcript"] if e["role"] == "npc"]
        self.assertTrue(npc, state["transcript"])
        self.assertEqual(npc[0]["who"], "The Skiffman")
        self.assertIn("Bring it back", npc[0]["text"])
        systems = [e for e in state["transcript"] if e["role"] == "system"]
        self.assertFalse(any("Bring it back" in (e.get("text") or "") for e in systems))
        self.assertFalse(any("Please" in (e.get("text") or "") for e in npc))
        self.assertIn("knife", [h["id"] for h in state["hand"]])
        self.assertEqual(state["scene"]["captain"], "here")
        self.assertEqual(state["pc"]["sanity"], 10)
        players = [e for e in state["transcript"] if e["role"] == "player"]
        self.assertTrue(any("Please?" in e["text"] for e in players))
        self.assertEqual(state["callout"]["item"], "Fisher's Knife")

    def test_an_omen_already_shown_is_not_printed_on_the_next_roll(self) -> None:
        from tests.test_dicebound import warp
        app = self._app(ScriptedProvider(["You have it."]))
        # Snatch rolls action d20 then Red Die: 18 success, 18 Restless Mind Sign.
        # Round inland (no dock lantern): four pool faces, then Red Die 3 = Spawn Maggot.
        # Warp so the fog toll is only the inland roll, not a walk.
        app.engine.roller = FakeRoller([18, 18, 1, 1, 1, 1, 3])
        # Brawn forces the knife only after he has refused the ask.
        app.engine.talk("pc", "ask")
        pc_ent = app.engine._resolve("pc")
        pc_ent.data["pool"] = {"Brawn": 1}
        app.engine._scene(pc_ent, create=True)["knife_refused"] = True
        parked = app.turn("I snatch the knife off his belt.")
        state = self._settle(app) if parked.get("waiting") else parked
        signs = [e for e in state["transcript"] if "only the quiet" in (e.get("text") or "")]
        self.assertEqual(len(signs), 1, [e.get("text") for e in state["transcript"]])
        self.assertTrue(state.get("last_omen"))
        self.assertEqual(state["last_omen"]["die"], "red")
        self.assertEqual(state["last_omen"]["die_label"], "Red Die")
        self.assertEqual(state["last_omen"]["d20"], 18)
        warp(app.engine, "the-causeway")
        state = app.roll_round()
        if state.get("waiting") == "Waiting for the roll":
            state = self._settle(app)
        signs = [e for e in state["transcript"] if "only the quiet" in (e.get("text") or "")]
        self.assertEqual(len(signs), 1, [e.get("text") for e in state["transcript"]])
        self.assertTrue(any("steps out" in (e.get("text") or "") for e in state["transcript"]))
        self.assertEqual(state["pc"]["sanity"], 8)
        self.assertEqual(state["last_omen"]["die"], "red")
        self.assertEqual(state["last_omen"]["d20"], 3)

    def test_a_closed_case_drops_the_omen_card(self) -> None:
        app = self._app(ScriptedProvider(["The fog holds."]))
        app.last_omen = {
            "kind": "omen",
            "d20": 9,
            "name": "Tunnel Vision",
            "line": "The edges close in.",
        }
        app.engine.campaign.status = "won"
        state = app.state_payload()
        self.assertIsNone(state["last_omen"])
        self.assertIsNone(app.last_omen)
        self.assertEqual(state["status"], "won")

    def test_two_quotes_in_one_paragraph_both_become_his(self) -> None:
        paragraph = (
            "The Skiffman's jaw tightens. He snorts, the word tasting like ash. "
            "\"You think a blade'll make this fog spit out its secrets? "
            "The bell's been dead three weeks, and every man who asked please "
            "got swallowed by the tide.\" His fingers dig into the oar, knuckles "
            "bleeding. \"Take your troubles elsewhere. This knife's got a mind "
            "of its own.\" The fog swallows his voice, and for a moment, the "
            "skiff rocks as if the water itself holds its breath."
        )
        app = self._app(ScriptedProvider([
            'The Skiffman: "Please?"\n' + paragraph
        ]))
        state = app.turn("Please?")
        gm = [e for e in state["transcript"] if e["role"] == "gm"][-1]
        bubbles = gm.get("bubbles") or []
        lines = [b.get("text") or "" for b in bubbles]
        # Both quotes are his, and one speaker's consecutive lines are one bubble.
        self.assertEqual([b.get("who") for b in bubbles], ["The Skiffman"])
        self.assertIn("blade'll", lines[0])
        self.assertIn("troubles elsewhere", lines[0])
        self.assertFalse(any(line.strip() == "Please?" for line in lines))
        self.assertIn("jaw tightens", gm["text"])
        self.assertIn("fingers dig", gm["text"])
        self.assertIn("fog swallows", gm["text"])
        self.assertNotIn("blade'll", gm["text"])
        self.assertNotIn("troubles elsewhere", gm["text"])
        self.assertNotIn("Please?", gm["text"])
        players = [e for e in state["transcript"] if e["role"] == "player"]
        self.assertTrue(any(e["text"] == "Please?" for e in players))

    def test_a_knife_refusal_quote_leaves_the_paragraph(self) -> None:
        app = self._app(ScriptedProvider(["The fog does not answer."]))
        app.engine.roller = FakeRoller([2])
        app.engine.talk("pc", "ask")
        app.engine._resolve("pc").data["pool"] = {"Insight": 1}
        state = app.turn("Please? I need the knife.")
        npc = [e for e in state["transcript"] if e["role"] == "npc"]
        self.assertTrue(npc, state["transcript"])
        self.assertEqual(npc[-1]["who"], "The Skiffman")
        # Authored knife_fail beat plays as the skiffman (stage + quote together).
        self.assertIn("His hand stays on the blade", npc[-1]["text"])
        self.assertIn("only thing I trust", npc[-1]["text"])
        self.assertNotIn("Please", npc[-1]["text"])
        players = [e for e in state["transcript"] if e["role"] == "player"]
        self.assertTrue(any("Please?" in e["text"] for e in players))

    def test_move_narration_still_lifts_skiffman_speech(self) -> None:
        """A stay-put move must not swallow his quotes into place prose."""
        from dmcore.session import TurnResult
        app = self._app(ScriptedProvider(["unused"]))
        spoken = (
            "The Skiffman's hands grip the oar. "
            '"But mind the water. It\'s not weather." '
            "He jerks his chin at the slipway."
        )
        app.session.turn = (  # type: ignore[method-assign]
            lambda text, log_player=True, actor=None: TurnResult(
                player_text=text,
                narration=spoken,
                results=[{
                    "ok": True, "kind": "move", "location": "the-dock",
                    "name": "The Slipway", "stayed": True,
                }],
                rejections=[],
            )
        )
        state = app.turn("I'll be getting off here. Anything I should know?")
        gm = [e for e in state["transcript"] if e["role"] == "gm"][-1]
        bubbles = gm.get("bubbles") or []
        self.assertTrue(any("mind the water" in (b.get("text") or "") for b in bubbles),
                        bubbles)
        self.assertEqual(bubbles[0]["who"], "The Skiffman")
        self.assertNotIn("mind the water", gm["text"])

    def test_asking_about_the_bell_uses_ceiling_not_invented_lore(self) -> None:
        """Lore talk is performed from the Mnestic ceiling — not freestyle prisons/kings."""
        app = self._app(ScriptedProvider([
            'The Skiffman: "The bell is a prison for the abomination king."',
            'The Skiffman looks away. "The fog is not natural. That is all I know of it."',
        ]))
        state = app.turn("What do you mean the bell?")
        blob = " ".join(
            (e.get("text") or "")
            + " "
            + " ".join(b.get("text") or "" for b in (e.get("bubbles") or []))
            for e in state["transcript"]
        )
        self.assertNotIn("prison", blob.lower())
        self.assertNotIn("abomination", blob.lower())
        self.assertNotIn("king", blob.lower())
        self.assertTrue(
            "fog is not natural" in blob.lower(),
            state["transcript"][-6:],
        )
        talks = [e for e in state["transcript"]
                 if (e.get("meta") or {}).get("kind") == "talk"]
        self.assertTrue(talks)
        meta = talks[-1].get("meta") or {}
        self.assertEqual(meta.get("topic"), "ask")
        self.assertTrue(meta.get("perform"))

    def test_thanking_the_captain_does_not_dump_his_ask_monologue(self) -> None:
        """Social address stays free narration — not a forced ask dump."""
        app = self._app(ScriptedProvider([
            'The Skiffman tips his cap. "Aye. Keep your wits."'
        ]))
        state = app.turn(
            "Thank you, Captain. Much appreciated. I won't forget this."
        )
        blob = " ".join(
            (e.get("text") or "")
            + " "
            + " ".join(b.get("text") or "" for b in (e.get("bubbles") or []))
            for e in state["transcript"]
        ).lower()
        self.assertNotIn("fog is not natural", blob)
        self.assertNotIn("inspector", blob)
        talks = [e for e in state["transcript"]
                 if (e.get("meta") or {}).get("kind") == "talk"]
        self.assertFalse(talks, talks)
        gm = [e for e in state["transcript"] if e["role"] == "gm"]
        self.assertTrue(gm)
        bubbles = gm[-1].get("bubbles") or []
        self.assertTrue(
            any("keep your wits" in (b.get("text") or "").lower() for b in bubbles)
            or "keep your wits" in (gm[-1].get("text") or "").lower(),
            gm[-1],
        )

    def test_gm_context_exposes_skiffman_hard_ceiling(self) -> None:
        """Present NPCs carry a single HARD CEILING pack for speech (D-002b)."""
        app = self._app(ScriptedProvider(["The fog holds."]))
        block = app.session.gm.context_block()
        self.assertIn("HARD CEILING", block)
        self.assertIn("fog is not natural", block.lower())
        self.assertIn("jamerson", block.lower())
        # Personality stays on the NPC card; knowledge is not duplicated there.
        self.assertIn("The Skiffman", block)
        self.assertNotIn("knows (HARD CEILING — invent nothing beyond this):", block)

    def test_gm_context_never_feeds_outcome_lines_as_his_voice(self) -> None:
        """The failed-knife line is not how he answers an ordinary question."""
        app = self._app(ScriptedProvider(["The fog holds."]))
        block = app.session.gm.context_block()
        self.assertNotIn("Find your own", block)
        self.assertNotIn("pushes off without you", block)
        self.assertNotIn("He will not meet your eye", block)
        # He has a knowledge ceiling, so no authored line is offered to recite.
        self.assertNotIn("I suggest you get back in the skiff", block)
        self.assertNotIn("voice sample", block)

    def test_npc_card_offers_a_voice_sample_only_without_a_ceiling(self) -> None:
        import dataclasses
        app = self._app(ScriptedProvider(["The fog holds."]))
        skiffman = app.scenario.npcs["the-captain"]
        self.assertNotIn("voice sample", skiffman.context())
        bare = dataclasses.replace(skiffman, knowledge=[])
        card = bare.context()
        self.assertIn("voice sample", card)
        self.assertIn("fog is not natural", card)
        self.assertNotIn("Find your own", card)

    def test_narrator_knows_what_the_player_carries_and_what_lights_the_scene(self) -> None:
        app = self._app(ScriptedProvider(["The fog shifts."]))
        self._reveal(app, "lantern")
        ok, err = app.take("lantern")
        self.assertTrue(ok, err)
        block = app.session.gm.context_block()
        carrying = next(line for line in block.splitlines()
                        if line.startswith("The player is carrying now"))
        self.assertIn("Dock Lantern", carrying)
        self.assertIn("out of date", carrying)
        self.assertIn("light comes from: Dock Lantern", block)

    def test_two_labelled_lines_on_one_line_are_one_reply_and_prose_agrees(self) -> None:
        """The screenshot turn: silent prose, then two cards from the same man."""
        reply = (
            "The Skiffman's hand tightens on the blade at his hip. "
            "He does not meet your eye, nor does he offer more than that. "
            "The lantern's glow sways between you.\n"
            'The Skiffman: "I brought another man like you in, weeks back. Never heard of him since." '
            'The Skiffman: "The fog is not natural."'
        )
        app = self._app(ScriptedProvider([reply, reply]))
        state = app.turn("Ask the Skiffman if he has anything to help with my investigation")
        gm = [e for e in state["transcript"] if e["role"] == "gm"][-1]
        bubbles = gm.get("bubbles") or []
        self.assertEqual([b["who"] for b in bubbles], ["The Skiffman"], bubbles)
        self.assertIn("weeks back", bubbles[0]["text"])
        self.assertIn("fog is not natural", bubbles[0]["text"])
        self.assertNotIn("The Skiffman:", bubbles[0]["text"])
        self.assertNotIn("offer more than that", gm["text"])
        self.assertIn("lantern's glow", gm["text"])

    def test_players_do_not_see_a_default_fantasy_calendar(self) -> None:
        app = self._app(ScriptedProvider(["The fog holds."]))
        shown = app.state_payload()["shown"]
        self.assertNotIn("clock", shown)
        cal = app.gm_desk().data["calendar"]
        self.assertNotIn("Deepwinter", cal["months"])
        app.commit_action(App.gm_act, {"op": "calendar", "share": True})
        clock = app.state_payload()["shown"]["clock"]
        self.assertTrue(clock.startswith("1 January"), clock)


class FakeTranscriber:
    """The server only needs the two-method voice contract."""

    def __init__(self) -> None:
        self.seen: list[tuple[bytes, str]] = []

    def status(self) -> dict:
        return {"ok": True, "backend": "parakeet", "model": "Parakeet Unified English 0.6B",
                "detail": "ready"}

    def transcribe_bytes(self, raw: bytes, content_type: str = "") -> dict:
        self.seen.append((raw, content_type))
        if raw == b"silence":
            return {"ok": False, "error": "Parakeet heard nothing in that recording"}
        return {"ok": True, "text": "I ease the door open.", "ms": 42}


class TestServerStart(unittest.TestCase):
    def test_starting_a_table_does_not_look_up_the_machine_name(self) -> None:
        # The lookup can take over 30 seconds on a Mac, and nothing uses the name.
        app = build_app(
            DOCK, db=":memory:", campaign_id="start-test",
            provider=ScriptedProvider([]), seed=1, token=TOKEN,
        )
        with patch("socket.getfqdn", side_effect=AssertionError("looked up a name")):
            httpd = make_server(app, "127.0.0.1", 0)
        httpd.server_close()
        self.assertEqual(app.listen_port, httpd.server_port)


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
        stream = getattr(self, "_presence", None)
        if stream is not None:
            stream.close()
        self.httpd.shutdown()
        self.httpd.server_close()
        self.app.store.close()

    def _url(self, path: str) -> str:
        return f"http://127.0.0.1:{self.port}{path}"

    def _login(self) -> None:
        with self.opener.open(self._url(f"/?k={TOKEN}")) as r:
            r.read()
        stream = getattr(self, "_presence", None)
        if stream is not None:
            stream.close()
        self._presence = hold_presence_stream(self.opener, self._url("/api/stream"))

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
        self.assertEqual(status["backend"], "parakeet")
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
        db = tempfile.TemporaryDirectory()
        self.addCleanup(db.cleanup)
        host = TestServer()
        host.database = os.path.join(db.name, "table.sqlite")
        host.setUp()
        try:
            with self.assertRaises(urllib.error.HTTPError) as blocked:
                urllib.request.urlopen(host._url("/api/library"))
            self.assertEqual(blocked.exception.code, 403)
            host._login()
            host._get("/gm?k=test-token")
            library = host._get_json("/api/library")
            files = [row["file"] for row in library["scenarios"]]
            self.assertIn("nightmare_dicebound.yaml", files)
            self.assertIn("the_haunting.yaml", files)
            running = next(row for row in library["scenarios"] if row["running"])
            self.assertEqual(running["ruleset"], "dicebound")
            self.assertTrue(running.get("start"))
            self.assertTrue(library["bases"])
            original_campaign = host.app.engine.campaign.id
            host.app.transcript.append({"role": "system", "text": "Remember the Dicebound table."})
            code, denied = host._post("/api/launch", {"file": "../serve.py"})
            self.assertEqual(code, 400)
            self.assertEqual(host._get_json("/api/state")["ruleset"], "dicebound")
            code, launched = host._post("/api/launch", {"file": "the_haunting.yaml"})
            self.assertEqual(code, 200, launched)
            self.assertTrue(any(row["file"] == "the_haunting.yaml" and row["running"] for row in launched["scenarios"]))
            # Multi-seat table: host state comes from /gm (dm_gm), not a seatless phone.
            status, gm, _ = host._get("/gm?view=phone")
            self.assertEqual(status, 200)
            self.assertIn(b"master", gm)
            self.assertIn(b"narration", gm)
            state = host._get_json("/api/state")
            self.assertEqual(state["ruleset"], "coc7")
            self.assertEqual(state["system"]["sheet"], "percentile")
            self.assertTrue(state.get("party_sheets"))
            status, player, _ = host._get("/play?view=desk")
            self.assertIn(b"Library", player)
            host._get("/gm")
            code, resumed = host._post("/api/launch", {
                "file": "nightmare_dicebound.yaml", "fresh": False,
            })
            self.assertEqual(code, 200, resumed)
            self.assertEqual(host.app.engine.campaign.id, original_campaign)
            self.assertTrue(any(line["text"] == "Remember the Dicebound table."
                                for line in host.app.transcript))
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
            # A percentile sheet is a family sheet: it runs on the percentile engine, but it
            # is an authored ruleset, never one of the built-in profile ids.
            self.assertEqual(saved["profile"]["runtime_status"], "authored")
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
            self.assertEqual(len(listed["chapters"]), 10)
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
            self.assertTrue(profile["engine"], "a gumshoe ruleset runs on the gumshoe engine")
            self.assertEqual(profile["runtime_status"], "authored")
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
