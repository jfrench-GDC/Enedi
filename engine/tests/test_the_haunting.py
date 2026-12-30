"""The Haunting — a Call of Cthulhu 7e one-shot authored for the coc7 ruleset.

This proves the coc7 path end to end, the way ``test_coc.py`` proves the procedure
but on the *book's* scenario: the file validates clean, the editor accepts it, it
builds into a campaign, and it runs through the same interpreter the editor and the
server use.

Call of Cthulhu has no d20 / AC economy, so two things are different from the
dicebound scenarios:

* Combat is a flat ``damage`` action — the keeper rolls the real dice (e.g. 1D3 +
  1D4) and hands the total to the engine. The enemy's stat block lives in the
  encounter's ``note``; the single ``damage`` die is only a placeholder the
  validator wants present.
* Horror is a cost-free ability whose ``effect`` carries a Sanity delta (read
  through ``use_ability``), the way the dicebound scenarios model their own
  economy — but with no dice spent, because CoC measures the loss in Sanity, not
  attribute-points.
"""
import http.cookiejar
import json
import os
import threading
import unittest
import urllib.error
import urllib.request

from dmcore.author import check_document, read_document
from dmcore.engine import EngineError
from dmcore.provider import ScriptedProvider, RoutedProvider
from dmcore.serve import build_app, make_server
from dmcore.session import Session, execute_action
from ._util import FakeRoller, make_campaign, signature, BaseTest

HAUNTING = "tests/python_games/scenarios/the_haunting.yaml"


class TestTheHauntingLoadsWithTheEditor(BaseTest):
    """The editor and the engine agree the scenario is sound."""

    def test_scenario_validates_clean(self):
        sc, eng, _ = make_campaign(HAUNTING)
        # No hard issues: a real start, every place reachable, every enemy complete.
        self.assertEqual(sc.validate(), [])

    def test_the_editor_accepts_it_without_advice(self):
        here = os.path.dirname(__file__)
        doc = read_document(os.path.join(here, "..", HAUNTING))
        result = check_document(doc)
        self.assertTrue(result["ok"], result.get("issues"))
        # It is fully wired: one thing in the open per place, and every feature,
        # ``known_by`` and ``reacts_to`` reference resolves — so the editor is
        # quiet, not just passing.
        self.assertEqual(result["warnings"], [])

    def test_it_builds_into_a_coc7_campaign(self):
        sc, eng, _ = make_campaign(HAUNTING)
        self.assertEqual(eng.campaign.ruleset, "coc7")
        # the four ready-made investigators, the focal one first
        for who in ("pc", "grad-student", "academic", "author"):
            self.assertIn(who, eng.campaign.entities)
        # the two threats exist as enemies the engine can strike
        corbitt = eng._resolve("corbitt")
        self.assertEqual(corbitt.kind, "enemy")
        self.assertEqual(corbitt.hp, 16)
        self.assertEqual(eng._resolve("rat-pack").hp, 9)
        # Sanity is a stored characteristic the horror effects read and write.
        self.assertEqual(eng._resolve("pc").data["sanity"], 60)


class TestTheHauntingRunsThroughTheInterpreter(BaseTest):
    """Deterministic CoC turns: a check, a kill, a move, a refusal, a sanity loss."""

    def test_a_percentile_check_resolves(self):
        sc, eng, _ = make_campaign(HAUNTING)
        eng.roller = FakeRoller([1, 0])  # tens 1, units 0 -> 10, a regular vs Library Use 15
        res = execute_action(
            {"type": "check", "actor": "pc", "ability": "Library Use",
             "difficulty": "regular"},
            eng,
        )
        self.assertTrue(res["ok"])
        self.assertEqual(res["result"]["roll"], 10)
        self.assertEqual(res["result"]["level"], "regular")
        self.assertTrue(res["result"]["success"])

    def test_flat_damage_can_put_down_corbitt(self):
        sc, eng, _ = make_campaign(HAUNTING)
        self.assertEqual(eng._resolve("corbitt").hp, 16)
        res = execute_action(
            {"type": "damage", "target": "corbitt", "amount": 16, "source": "the dagger"},
            eng,
        )
        self.assertTrue(res["ok"])
        self.assertEqual(res["new_hp"], 0)
        # a target reduced to 0 HP is marked down — Corbitt crumbles to dust.
        self.assertIn("down", eng._resolve("corbitt").conditions)

    def test_the_party_moves_through_the_graph(self):
        sc, eng, _ = make_campaign(HAUNTING)
        self.assertEqual(eng.campaign.current_location, "knott-office")
        res = execute_action({"type": "move", "location": "the-neighborhood"}, eng)
        self.assertEqual(res["location"], "the-neighborhood")
        self.assertEqual(eng.campaign.current_location, "the-neighborhood")

    def test_an_impossible_move_is_rejected_and_changes_nothing(self):
        sc, eng, _ = make_campaign(HAUNTING)
        before = signature(eng.campaign)
        with self.assertRaises(EngineError):
            # the basement is not an exit of Knott's office; the door is not there
            execute_action({"type": "move", "location": "house-basement"}, eng)
        # a rejected move leaves the world exactly as it was
        self.assertEqual(signature(eng.campaign), before)
        self.assertEqual(eng.campaign.current_location, "knott-office")

    def test_reading_the_diaries_costs_sanity(self):
        sc, eng, _ = make_campaign(HAUNTING)
        # walk the house: office -> neighbourhood -> the Corbitt House -> ground floor
        execute_action({"type": "move", "location": "the-neighborhood"}, eng)
        execute_action({"type": "move", "location": "corbitt-house"}, eng)
        execute_action({"type": "move", "location": "house-ground"}, eng)
        self.assertEqual(eng.campaign.current_location, "house-ground")
        # the diaries lie open in the boarded cupboard, so they need no revealing
        eng.take("pc", "corbitt-diaries")
        self.assertTrue(eng.has_item("pc", "corbitt-diaries"))
        self.assertEqual(eng._resolve("pc").data["sanity"], 60)
        # reading them is a cost-free play whose effect costs a little Sanity
        res = execute_action(
            {"type": "use_ability", "actor": "pc",
             "item": "corbitt-diaries", "ability": "study"},
            eng,
        )
        self.assertTrue(res["ok"])
        self.assertEqual(res["result"], "done")  # no check, no dice spent
        self.assertEqual(eng._resolve("pc").data["sanity"], 59)
        # and the investigator has learned the buried secret
        learned = next((f for f in eng.campaign.facts if f.id == "corbitt-buried"), None)
        self.assertIsNotNone(learned)
        self.assertIn("pc", learned.known_by)


# -- the scripted AI GM ----------------------------------------------------
# One response per turn of the playthrough. Each reads the player's words and
# proposes the engine action the book's procedure calls for, as fenced JSON — the
# exact protocol a real model uses, so the AI GM's /api/turn path runs it. The
# queue is one entry deep per turn; no turn triggers a look, so none fires the
# follow-up round that would otherwise spend a second response.
def _gm(narration: str, action: dict) -> str:
    return (f"{narration}\n```json\n"
            f"{json.dumps({'actions': [action]}, separators=(',', ':'))}\n```")


def _haunting_gm() -> ScriptedProvider:
    """The AI GM's script for the whole adventure: walk the house, take and read
    the diaries (a cost-free play whose effect costs Sanity and unlocks the
    buried secret), break into the basement, put down the Rat Pack and the Undead
    Fiend by flat damage, and close the objective. No d20 anywhere — CoC has no
    such economy.

    After each engine outcome that triggers a narrate follow-up (move, read, …),
    the session consumes a second provider reply. Interleave plain narration so
    the next decide line is not burned by that follow-up.
    """
    beat = "The moment settles. You take in the place."
    return ScriptedProvider([
        _gm("You step out of Mr. Knott's office into the Boston night.",
            {"type": "move", "location": "the-neighborhood"}),
        beat,
        _gm("You cross the quiet street and enter the old Corbitt Place.",
            {"type": "move", "location": "corbitt-house"}),
        beat,
        _gm("You go up into the house's ground floor.",
            {"type": "move", "location": "house-ground"}),
        beat,
        _gm("You pocket the bound diaries from where they lie open.",
            {"type": "take", "actor": "pc", "item": "corbitt-diaries"}),
        _gm("You read the diaries. The Macario tragedy is clear; one fact "
            "settles behind your eyes.",
            {"type": "use_ability", "actor": "pc", "item": "corbitt-diaries",
             "ability": "study"}),
        _gm("You go down into the dark below.",
            {"type": "move", "location": "house-basement"}),
        beat,
        _gm("You turn on the rat pack. The keeper rolls 1D3 plus 1D4 for the "
            "blow: nine.",
            {"type": "damage", "target": "rat-pack", "amount": 9}),
        _gm("You strike the Undead Fiend down. The keeper rolls the killing "
            "blow: sixteen.",
            {"type": "damage", "target": "corbitt", "amount": 16}),
        _gm("The fiend crumbles to dust and will not rise. The hunt is closed.",
            {"type": "objective", "name": "Dispose of Walter Corbitt",
             "status": "complete"}),
    ])


class TestTheHauntingPlaysThroughTheAiGm(unittest.TestCase):
    """The true end-to-end test: the whole adventure is driven through the AI GM —
    the same path the phone hits, POST /api/turn — not typed by hand. A scripted
    GM reads each player utterance and proposes the engine actions the book's
    procedure calls for; the same interpreter /api/turn runs resolves them, and we
    assert the final world both in the engine and in the phone's own state payload.

    This is the difference from a manual ``@``-command run: the player never names
    an action, and the GM (here scripted, there a model) decides the engine action
    from the words — exactly what happens when a person plays on the phone."""

    def setUp(self) -> None:
        self.app = build_app(
            HAUNTING, db=":memory:", campaign_id="haunting-ai",
            provider=_haunting_gm(), seed=7, token="haunting-ai-token",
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

    # -- the phone's transport --
    def _url(self, path: str) -> str:
        return f"http://127.0.0.1:{self.port}{path}"

    def _login(self) -> None:
        with self.opener.open(self._url(f"/?k=haunting-ai-token")) as r:
            r.read()
        # Multi-seat party: claim the lead investigator before turns.
        req = urllib.request.Request(
            self._url("/api/seats/claim"),
            data=json.dumps({"seat": "pc"}).encode("utf-8"),
            headers={"Content-Type": "application/json"}, method="POST")
        with self.opener.open(req) as r:
            r.read()
        from ._util import hold_presence_stream
        stream = getattr(self, "_presence", None)
        if stream is not None:
            stream.close()
        self._presence = hold_presence_stream(self.opener, self._url("/api/stream"))

    def _post_turn(self, text: str) -> dict:
        req = urllib.request.Request(
            self._url("/api/turn"),
            data=json.dumps({"text": text}).encode("utf-8"),
            headers={"Content-Type": "application/json"}, method="POST")
        with self.opener.open(req) as r:
            return json.loads(r.read().decode("utf-8"))

    def _state(self) -> dict:
        with self.opener.open(self._url("/api/state")) as r:
            return json.loads(r.read().decode("utf-8"))

    def test_the_whole_adventure_runs_through_the_ai_gm(self):
        self._login()
        # One player utterance per turn. The GM proposes the engine action from the
        # words; the words name no look and no place, so nothing is injected.
        self._post_turn("Move out into the dark.")
        self._post_turn("Cross the street and enter the old house.")
        self._post_turn("Go up into the house.")
        self._post_turn("Pocket the papers.")
        self._post_turn("Study the diaries.")
        self._post_turn("Go down into the dark below.")
        self._post_turn("Fight the swarm.")
        self._post_turn("Strike the fiend down.")
        self._post_turn("The fiend is destroyed; close the objective.")

        # -- the world ends where the book says it should (engine: the source of truth) --
        c = self.app.engine.campaign
        self.assertEqual(c.current_location, "house-basement")
        self.assertEqual(self.app.engine._resolve("pc").data["sanity"], 59)
        self.assertTrue(self.app.engine.has_item("pc", "corbitt-diaries"))
        # the reading unlocked the buried secret a GM only learns from the diaries
        buried = next((f for f in c.facts if f.id == "corbitt-buried"), None)
        self.assertIsNotNone(buried)
        self.assertIn("pc", buried.known_by)
        # both threats are down — the pack and the fiend
        self.assertIn("down", self.app.engine._resolve("rat-pack").conditions)
        self.assertIn("down", self.app.engine._resolve("corbitt").conditions)
        # the final objective is closed — what the landlord was paid to do
        self.assertEqual(
            c.objectives["Dispose of Walter Corbitt"]["status"], "complete")

        # -- and the phone's own view agrees, in coc7 shape --
        state = self._state()
        self.assertEqual(state["ruleset"], "coc7")
        self.assertEqual(state["location"]["id"], "house-basement")
        self.assertEqual(state["pc"]["sanity"], 59)
        self.assertEqual(state["pc"]["characteristics"]["STR"], 55)
        self.assertIn("corbitt-diaries", [h.get("id") for h in state["hand"]])
        self.assertTrue(any(
            o["name"] == "Dispose of Walter Corbitt" and o["status"] == "complete"
            for o in state["objectives"]))
        # the phone read a coc7 narration, with no d20 dice-theatre in it
        said = [e["text"] for e in state["transcript"] if e["role"] == "gm"]
        self.assertTrue(said)
        self.assertNotIn("d20", " ".join(said).lower())

    def test_the_ai_gm_playthrough_matches_running_actions_by_hand(self):
        # The AI-GM run is just execute_action repeated through the GM's proposed
        # actions: the bare engine agrees on the final world, so the "proper"
        # interface and the manual one are the same game.
        sc, eng, _ = make_campaign(HAUNTING)
        for spec in [
            {"type": "move", "location": "the-neighborhood"},
            {"type": "move", "location": "corbitt-house"},
            {"type": "move", "location": "house-ground"},
            {"type": "take", "actor": "pc", "item": "corbitt-diaries"},
            {"type": "use_ability", "actor": "pc", "item": "corbitt-diaries", "ability": "study"},
            {"type": "move", "location": "house-basement"},
            {"type": "damage", "target": "rat-pack", "amount": 9},
            {"type": "damage", "target": "corbitt", "amount": 16},
            {"type": "objective", "name": "Dispose of Walter Corbitt", "status": "complete"},
        ]:
            execute_action(spec, eng)
        self.assertEqual(eng.campaign.current_location, "house-basement")
        self.assertEqual(eng._resolve("pc").data["sanity"], 59)
        self.assertTrue(eng.has_item("pc", "corbitt-diaries"))
        self.assertIn("down", eng._resolve("corbitt").conditions)
        self.assertIn("down", eng._resolve("rat-pack").conditions)
        self.assertEqual(
            eng.campaign.objectives["Dispose of Walter Corbitt"]["status"], "complete")


class TestTheHauntingMoveInject(BaseTest):
    """A small model narrates a crossing *without* emitting the ``move`` action — its
    real failure mode on a long walk (it stays "one turn behind", the world not
    advancing). The session must inject the move from the player's words, paired with
    the graph, so the engine cannot be stalled: office -> neighbourhood -> house ->
    ground, then the diaries land the moment the walk succeeds.

    This is the deterministic proof of the behaviour the live 14B run could not show:
    the model's words name a reachable exit, it emits no move, and the session still
    walks the party the real exit graph."""

    def setUp(self) -> None:
        sc, eng, self.store = make_campaign(HAUNTING, campaign_id="haunting-move")
        # An uncooperative GM: it narrates every crossing but emits NO action — the
        # way a small model narrates movement without emitting the move. The session's
        # injected move gives the crossing a voice via the follow-up, which this
        # fallback narration stands in for.
        self.s = Session(sc, eng,
                         provider=ScriptedProvider(
                             [], fallback_narration="You cross into the next place."))

    def test_a_silent_crossing_is_injected_as_a_move(self) -> None:
        eng = self.s.engine
        self.assertEqual(eng.campaign.current_location, "knott-office")
        # Three crossings, each narrated by a model that emits no move at all.
        self.s.turn("I go to the neighbourhood.")
        self.assertEqual(eng.campaign.current_location, "the-neighborhood")
        self.s.turn("I go to the old Corbitt Place.")
        self.assertEqual(eng.campaign.current_location, "corbitt-house")
        self.s.turn("I go to the ground floor.")
        self.assertEqual(eng.campaign.current_location, "house-ground")
        # The crossing that just resolved was a move the engine *accepted* (a result,
        # not a rejection) — the inject ran and the engine advanced, not the model.
        last = self.s.turns[-1]
        self.assertTrue(any(r.get("kind") == "move" and r.get("ok")
                            for r in last.results), last.results)
        # And the injected move is the one the session added: it is in the turn's
        # action list, not the model's (the model offered none).
        self.assertTrue(any(a.get("type") == "move" and
                            a.get("location") == "house-ground" for a in last.actions))

    def test_an_injected_walk_reaches_the_diaries(self) -> None:
        eng = self.s.engine
        # The whole walk by injected moves...
        self.s.turn("I go to the neighbourhood.")
        self.s.turn("I go to the old Corbitt Place.")
        self.s.turn("I go to the ground floor.")
        self.assertEqual(eng.campaign.current_location, "house-ground")
        # ...then the diaries — the thing the live model could not reach — land in
        # the Pack the moment the walk succeeds, with no move emitted by the GM.
        execute_action({"type": "take", "actor": "pc", "item": "corbitt-diaries"},
                       eng)
        self.assertTrue(eng.has_item("pc", "corbitt-diaries"))

    def test_a_misnamed_crossing_does_not_move(self) -> None:
        # Words that name no reachable exit must not invent a move: a crossing the
        # graph cannot honour is left to the engine, not forced by the session.
        eng = self.s.engine
        self.s.turn("I walk to the Sanitarium out in the country.")
        self.assertEqual(eng.campaign.current_location, "knott-office")


class TestTheHauntingRoutesDecideAndNarrate(BaseTest):
    """The routed provider splits a turn across two models: a small, JSON-constrained
    model *decides* the engine action; a larger model *narrates* the resolved result.

    The decider writes no prose (its output is JSON-only), so the narration the player
    reads is the *narrator's* — proof the decide -> resolve -> narrate sequence fired
    and that a take the decider picked lands in the Pack, not guessed by a single
    free-form model. This is the deterministic proof of the live split (the 230M
    decides, the 8B narrates) that the flaky 14B run could not show.
    """

    def setUp(self) -> None:
        sc, eng, self.store = make_campaign(HAUNTING, campaign_id="haunting-routed")
        self.sc = sc
        self.eng = eng

    @staticmethod
    def _decide(*actions: dict) -> dict:
        """A decider turn: JSON actions only, no narration the player can read."""
        return {"actions": list(actions)}

    def test_the_decider_decides_the_narrator_narrates(self) -> None:
        # Four crossings plus the pickup, each split: the decider picks the engine
        # action, the narrator speaks the scene the engine just resolved.
        decider = ScriptedProvider([
            self._decide({"type": "move", "location": "the-neighborhood"}),
            self._decide({"type": "move", "location": "corbitt-house"}),
            self._decide({"type": "move", "location": "house-ground"}),
            self._decide({"type": "take", "actor": "pc", "item": "corbitt-diaries"}),
        ])
        narrator = ScriptedProvider([
            "The Boston night closes over you.",
            "The old Corbitt Place waits at the end of the street.",
            "Upstairs, the floorboards hold their breath.",
            "You fold the diaries into your coat.",
        ])
        self.s = Session(self.sc, self.eng,
                         provider=RoutedProvider(decider, narrator))

        self.s.turn("Move out into the dark.")
        self.s.turn("Enter the old Corbitt Place.")
        self.s.turn("Go up into the house.")
        last = self.s.turn("Pocket the papers.")

        # the decider's actions moved the party and took the diaries (bug #1 via routing)
        self.assertEqual(self.eng.campaign.current_location, "house-ground")
        self.assertTrue(self.eng.has_item("pc", "corbitt-diaries"))
        # the narration the player reads is the *narrator's* prose, not the decider's
        # (the decider wrote nothing) — the guess-then-discard path is gone
        self.assertIn("diaries into your coat", last.narration)
        self.assertNotIn("{", last.narration)  # the decider's JSON never leaks
        # the take the decider chose is in the turn's actions, resolved by the engine
        self.assertTrue(any(a.get("type") == "take" and
                            a.get("item") == "corbitt-diaries" for a in last.actions))

    def test_the_decider_writes_no_narration_itself(self) -> None:
        # The decider is JSON-only: a decide call carries actions and no prose; the
        # prose is the narrator's, on the narrate call.
        routed = RoutedProvider(
            ScriptedProvider([self._decide({"type": "move", "location": "the-neighborhood"})]),
            ScriptedProvider(["A crossing into the dark."]),
        )
        self.assertTrue(routed.needs_separate_narration)
        self.assertTrue(routed.is_routed)
        decided = routed.chat([], system="x", phase="decide")
        self.assertEqual(decided.narration, "")
        self.assertEqual(decided.actions, [{"type": "move", "location": "the-neighborhood"}])
        narrated = routed.chat([], system="x", phase="narrate")
        self.assertEqual(narrated.narration, "A crossing into the dark.")


class TestTheHauntingServerLoads(BaseTest):
    """The server loads the same file the editor checks: ``/api/scenario`` runs the
    editor's validator over the loaded document."""

    def setUp(self) -> None:
        here = os.path.dirname(__file__)
        path = os.path.join(here, "..", HAUNTING)
        self.app = build_app(
            path, db=":memory:", campaign_id="haunting-test",
            provider=ScriptedProvider(["The house withdraws into the dark."]),
            seed=1, token="haunting-token",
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

    def _get(self, path: str) -> None:
        url = f"http://127.0.0.1:{self.port}{path}"
        with self.opener.open(url) as r:
            r.read()

    def _get_json(self, path: str) -> dict:
        url = f"http://127.0.0.1:{self.port}{path}"
        with self.opener.open(url) as r:
            return json.loads(r.read().decode("utf-8"))

    def test_the_server_loads_the_coc7_scenario(self):
        # the load path itself built the campaign for the coc7 ruleset
        self.assertEqual(self.app.scenario.ruleset, "coc7")
        self.assertEqual(self.app.engine.campaign.ruleset, "coc7")
        # the editor's validator, run server-side, is happy
        self._get(f"/?k=haunting-token")  # log in: set the token cookie
        result = self._get_json("/api/scenario")
        self.assertTrue(result["ok"], result.get("issues"))
        self.assertEqual(result["document"]["id"], "the-haunting")
        self.assertEqual(result["warnings"], [])


if __name__ == "__main__":
    unittest.main()
