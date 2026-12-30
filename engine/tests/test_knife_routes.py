"""The skiffman's knife: ask with Insight, force with Brawn once he refuses.

Authored on the skiffman as ``knife: {ask: {ability, cost}, force: {ability, dc,
cost, needs_refusal}}``. A miss on the ask is his refusal; only then may the
Brawn route run (when ``needs_refusal`` is set). Each try spends its authored
pool cost, hit or miss. A cast-off skiffman ends both. An NPC with no ``knife``
block keeps the old pair (free Insight/Resolve ask, Finesse take).
"""
import copy

from dmcore.engine import Engine, EngineError, KnifeNotMentionedError, UnaffordableError

from ._util import FakeRoller, BaseTest
from .test_dicebound import dock


def _questioned():
    """A fresh dock where the player has questioned him and he has mentioned the knife."""
    _, eng, _ = dock()
    eng.talk("pc", "ask")
    return eng


def _pool(eng, **pool):
    eng._resolve("pc").data["pool"] = dict(pool)


def _pool_of(eng):
    return dict(eng._resolve("pc").data.get("pool") or {})


class TestKnifeAuthoring(BaseTest):
    def test_the_bells_scenario_authors_ask_then_force(self):
        eng = _questioned()
        captain = eng.campaign.entity("the-captain")
        self.assertEqual(captain.data["knife"], {
            "ask": {"ability": "Insight", "cost": {"Insight": 1}},
            "force": {"ability": "Brawn", "cost": {"Brawn": 1}, "dc": 12,
                      "needs_refusal": True},
            "revealed_by": "ask",
        })
        routes = eng.knife_routes()
        self.assertEqual(routes["ask"]["ability"], "Insight")
        self.assertEqual(routes["ask"]["dc"], 12)
        self.assertEqual(routes["ask"]["cost"], {"Insight": 1})
        self.assertEqual(routes["force"]["ability"], "Brawn")
        self.assertEqual(routes["force"]["dc"], 12)
        self.assertEqual(routes["force"]["cost"], {"Brawn": 1})
        self.assertTrue(routes["force"]["needs_refusal"])
        lines = captain.data["lines"]
        self.assertIn("knife_force", lines)
        self.assertIn("knife_force_fail", lines)
        self.assertNotIn("knife_finesse", lines)

    def test_a_questioned_dock_offers_only_the_ask(self):
        eng = _questioned()
        state = eng.knife_state("pc")
        self.assertTrue(state["mentioned"])
        self.assertTrue(state["ask"])
        self.assertFalse(state["force"])
        self.assertFalse(state["refused"])
        self.assertEqual(state["ask_route"]["ability"], "Insight")
        self.assertEqual(state["force_route"]["ability"], "Brawn")


class TestKnifeAsk(BaseTest):
    def test_an_insight_ask_that_lands_gives_the_knife_and_he_stays(self):
        eng = _questioned()
        _pool(eng, Insight=1, Brawn=1)
        eng.roller = FakeRoller([15])
        out = eng.talk("pc", "knife", ability="Insight")
        self.assertEqual(out["gate"]["outcome"], "success")
        self.assertEqual(out["gate"]["ability"], "Insight")
        self.assertEqual(out["granted"], "knife")
        self.assertEqual(out["item"], "Fisher's Knife")
        self.assertEqual(out["knife_route"], "ask")
        self.assertFalse(out["knife_refused"])
        self.assertEqual(out["knife_spent"], {"Insight": 1})
        self.assertTrue(eng.has_item("pc", "knife"))
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertEqual(eng._resolve("pc").data.get("sanity"), 10)
        # Insight is spent; the Brawn point is untouched.
        self.assertEqual(_pool_of(eng), {"Brawn": 1})
        self.assertFalse(eng.knife_state("pc")["on_belt"])

    def test_resolve_is_still_an_alias_for_the_ask(self):
        eng = _questioned()
        _pool(eng, Insight=1)
        eng.roller = FakeRoller([15])
        out = eng.talk("pc", "knife", ability="Resolve")
        self.assertEqual(out["knife_route"], "ask")
        self.assertEqual(out["gate"]["ability"], "Insight")
        self.assertTrue(eng.has_item("pc", "knife"))

    def test_the_gift_is_the_same_card_the_pack_equips(self):
        eng = _questioned()
        _pool(eng, Insight=1)
        eng.roller = FakeRoller([15])
        eng.talk("pc", "knife", ability="Insight")
        eng.equip("pc", "knife")
        self.assertEqual(list(eng._hands(eng._resolve("pc"))), ["knife"])

    def test_a_missed_ask_is_his_refusal_and_still_spends_insight(self):
        eng = _questioned()
        _pool(eng, Insight=1)
        eng.roller = FakeRoller([2])
        out = eng.talk("pc", "knife", ability="Insight")
        self.assertEqual(out["gate"]["outcome"], "fail")
        self.assertTrue(out["knife_refused"])
        self.assertTrue(out["knife_force_open"])
        self.assertIn("only thing I trust", out["text"])
        self.assertFalse(eng.has_item("pc", "knife"))
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertEqual(_pool_of(eng), {})
        self.assertTrue(eng.knife_state("pc")["force"])

    def test_a_near_miss_is_also_a_refusal(self):
        eng = _questioned()
        _pool(eng, Insight=1)
        # DC 12, partial width 3: a total of 9..11 is a partial (d20 8 + Insight 2).
        eng.roller = FakeRoller([8])
        out = eng.talk("pc", "knife", ability="Insight")
        self.assertEqual(out["gate"]["outcome"], "partial")
        self.assertTrue(out["knife_refused"])
        self.assertFalse(eng.has_item("pc", "knife"))
        self.assertTrue(eng.knife_state("pc")["force"])

    def test_asking_without_insight_is_refused_and_is_not_a_refusal(self):
        eng = _questioned()
        _pool(eng, Brawn=2)
        with self.assertRaises(UnaffordableError):
            eng.talk("pc", "knife", ability="Insight")
        self.assertFalse(eng.knife_state("pc")["refused"])
        self.assertFalse(eng.knife_state("pc")["force"])
        self.assertEqual(_pool_of(eng), {"Brawn": 2})


class TestKnifeForce(BaseTest):
    def test_brawn_is_not_offered_before_he_refuses(self):
        eng = _questioned()
        _pool(eng, Insight=1, Brawn=1)
        eng.roller = FakeRoller([20])
        before = copy.deepcopy(_pool_of(eng))
        out = eng.talk("pc", "knife", ability="Brawn")
        self.assertIsNone(out.get("gate"))
        self.assertEqual(out["knife_route"], "")
        self.assertFalse(out["knife_force_open"])
        self.assertIn("has not offered it", out["text"])
        self.assertFalse(eng.has_item("pc", "knife"))
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertEqual(_pool_of(eng), before)
        # The word "force" is the same route and is shut the same way.
        again = eng.talk("pc", "knife", ability="force")
        self.assertIsNone(again.get("gate"))
        self.assertEqual(_pool_of(eng), before)

    def test_finesse_no_longer_takes_it(self):
        eng = _questioned()
        _pool(eng, Finesse=2, Insight=1)
        eng.roller = FakeRoller([2, 20])
        eng.talk("pc", "knife", ability="Insight")  # refused
        out = eng.talk("pc", "knife", ability="Finesse")
        self.assertIsNone(out.get("gate"))
        self.assertFalse(eng.has_item("pc", "knife"))

    def test_insight_fails_then_brawn_forces_it(self):
        eng = _questioned()
        _pool(eng, Insight=1, Brawn=2)
        eng.roller = FakeRoller([2, 15])
        missed = eng.talk("pc", "knife", ability="Insight")
        self.assertEqual(missed["gate"]["outcome"], "fail")
        out = eng.talk("pc", "knife", ability="Brawn")
        self.assertEqual(out["gate"]["outcome"], "success")
        self.assertEqual(out["gate"]["ability"], "Brawn")
        self.assertEqual(out["gate"]["action"], "Forcing the knife from him")
        self.assertEqual(out["knife_route"], "force")
        self.assertEqual(out["knife_spent"], {"Brawn": 1})
        self.assertEqual(out["granted"], "knife")
        self.assertTrue(eng.has_item("pc", "knife"))
        # He goes over the side and it costs 1 Sanity; the skiff stays.
        self.assertEqual(eng.captain_state("pc"), "overboard")
        self.assertFalse(eng.campaign.entity("the-captain").alive())
        self.assertEqual(eng._resolve("pc").data.get("sanity"), 9)
        self.assertEqual(_pool_of(eng), {"Brawn": 1})
        self.assertIn("over the side", out["text"])

    def test_a_failed_force_spends_brawn_and_leaves_him_standing(self):
        eng = _questioned()
        _pool(eng, Insight=1, Brawn=2)
        eng.roller = FakeRoller([2, 2, 15])
        eng.talk("pc", "knife", ability="Insight")
        out = eng.talk("pc", "knife", ability="Brawn")
        self.assertEqual(out["gate"]["outcome"], "fail")
        self.assertIn("knuckles white", out["text"])
        self.assertFalse(eng.has_item("pc", "knife"))
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertEqual(eng._resolve("pc").data.get("sanity"), 10)
        self.assertEqual(_pool_of(eng), {"Brawn": 1})
        # He is still refusing, so the force can be tried again.
        retry = eng.talk("pc", "knife", ability="Brawn")
        self.assertEqual(retry["gate"]["outcome"], "success")
        self.assertTrue(eng.has_item("pc", "knife"))

    def test_forcing_without_brawn_is_unaffordable(self):
        eng = _questioned()
        _pool(eng, Insight=1)
        eng.roller = FakeRoller([2])
        eng.talk("pc", "knife", ability="Insight")
        with self.assertRaises(UnaffordableError):
            eng.talk("pc", "knife", ability="Brawn")
        self.assertEqual(eng.captain_state("pc"), "here")


class TestKnifeAfterHeLeaves(BaseTest):
    def test_a_skiffman_who_cast_off_blocks_both_routes(self):
        eng = _questioned()
        _pool(eng, Insight=1, Brawn=1)
        eng.roller = FakeRoller([2])
        eng.talk("pc", "knife", ability="Insight")  # refused: Brawn is open
        eng._captain_leaves(eng._scene(eng._resolve("pc"), create=True), "left")
        for ability in ("Insight", "Brawn"):
            with self.assertRaises(EngineError):
                eng.talk("pc", "knife", ability=ability)
        self.assertFalse(eng.has_item("pc", "knife"))
        state = eng.knife_state("pc")
        self.assertFalse(state["ask"])
        self.assertFalse(state["force"])

    def test_the_round_three_clock_still_casts_him_off(self):
        eng = _questioned()
        pc = eng._resolve("pc")
        pc.data["pool"] = {"Insight": 1, "Brawn": 1}
        eng.roller = FakeRoller([2])
        eng.talk("pc", "knife", ability="Insight")
        eng.roller = FakeRoller(faces=[1, 1, 1, 1] * 8)
        for _ in range(3):
            eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "left")
        pc.data["pool"] = {"Brawn": 1}
        with self.assertRaises(EngineError):
            eng.talk("pc", "knife", ability="Brawn")
        self.assertFalse(eng.has_item("pc", "knife"))


class TestKnifeLegacyShape(BaseTest):
    """A skiffman with no ``knife`` block keeps the old ask / take pair."""

    def _legacy(self):
        eng = _questioned()
        eng.campaign.entity("the-captain").data.pop("knife", None)
        return eng

    def test_legacy_ask_is_free_and_finesse_takes_without_a_refusal(self):
        eng = self._legacy()
        self.assertEqual(eng.knife_routes()["force"]["ability"], "Finesse")
        self.assertFalse(eng.knife_routes()["force"]["needs_refusal"])
        eng.roller = FakeRoller([15])
        out = eng.talk("pc", "knife", ability="Finesse")
        self.assertEqual(out["gate"]["outcome"], "success")
        self.assertEqual(out["knife_route"], "force")
        self.assertEqual(eng.captain_state("pc"), "overboard")
        self.assertEqual(eng._resolve("pc").data.get("sanity"), 9)
        self.assertTrue(eng.has_item("pc", "knife"))

    def test_legacy_ask_costs_nothing(self):
        eng = self._legacy()
        eng.roller = FakeRoller([15])
        out = eng.talk("pc", "knife", ability="Resolve")
        self.assertEqual(out["knife_spent"], {})
        self.assertTrue(eng.has_item("pc", "knife"))
        self.assertEqual(eng.captain_state("pc"), "here")


class TestKnifeMention(BaseTest):
    """The knife is offered only after he has mentioned it (D-035)."""

    def _fresh(self):
        _, eng, _ = dock()
        return eng

    def test_the_bells_mention_is_authored_on_the_question(self):
        eng = self._fresh()
        routes = eng.knife_routes()
        self.assertEqual(routes["mention"], {"topic": "ask", "required": True})
        lines = eng.campaign.entity("the-captain").data["lines"]
        self.assertIn("knife", lines["ask"].lower())

    def test_a_fresh_dock_offers_no_knife_and_says_why(self):
        eng = self._fresh()
        state = eng.knife_state("pc")
        self.assertFalse(state["mentioned"])
        self.assertTrue(state["needs_mention"])
        self.assertEqual(state["mention_topic"], "ask")
        self.assertFalse(state["ask"])
        self.assertFalse(state["force"])
        self.assertFalse(state["closed"])
        self.assertEqual(state["reason"], "The Skiffman hasn't mentioned a knife.")
        view = eng.phase("pc")["knife"]
        self.assertFalse(view["mentioned"])
        self.assertEqual(view["ask"],
                         {"allowed": False, "reason": "The Skiffman hasn't mentioned a knife."})
        self.assertFalse(view["force"]["allowed"])
        self.assertEqual(view["force"]["reason"], "The Skiffman hasn't mentioned a knife.")

    def test_asking_or_forcing_before_he_mentions_it_is_refused_and_free(self):
        eng = self._fresh()
        _pool(eng, Insight=1, Brawn=1)
        eng.roller = FakeRoller([20, 20])
        before = _pool_of(eng)
        for ability in ("Insight", "Resolve", "Brawn", "ask", "force"):
            with self.assertRaises(KnifeNotMentionedError) as ctx:
                eng.talk("pc", "knife", ability=ability)
            self.assertEqual(ctx.exception.player_message,
                             "The Skiffman hasn't mentioned a knife.")
        self.assertEqual(_pool_of(eng), before)
        self.assertFalse(eng.has_item("pc", "knife"))
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertFalse(eng.knife_state("pc")["refused"])

    def test_questioning_him_mentions_it_and_unlocks_the_ask(self):
        eng = self._fresh()
        out = eng.talk("pc", "ask")
        self.assertTrue(out["knife_mentioned"])
        self.assertTrue(out["knife_revealed"])
        self.assertIn("knife", out["knife_mention"].lower())
        state = eng.knife_state("pc")
        self.assertTrue(state["mentioned"])
        self.assertTrue(state["ask"])
        self.assertFalse(state["force"])  # still needs his refusal
        self.assertIsNone(state["reason"])
        view = eng.phase("pc")["knife"]
        self.assertEqual(view["ask"], {"allowed": True, "reason": None})
        self.assertEqual(view["force"],
                         {"allowed": False, "reason": "He has not refused you yet."})
        # The reveal fires once; asking again keeps it mentioned.
        again = eng.talk("pc", "ask")
        self.assertTrue(again["knife_mentioned"])
        self.assertNotIn("knife_revealed", again)

    def test_only_the_revealing_topic_sets_the_flag(self):
        eng = self._fresh()
        _pool(eng, Insight=1)
        eng.roller = FakeRoller([2])
        # Asking him to wait is not the question: it does not bring the knife up.
        waited = eng.talk("pc", "wait")
        self.assertFalse(waited["knife_mentioned"])
        self.assertFalse(eng.knife_state("pc")["mentioned"])
        with self.assertRaises(KnifeNotMentionedError):
            eng.talk("pc", "knife", ability="Insight")

    def test_a_tiered_mention_needs_the_revealing_question(self):
        eng = self._fresh()
        captain = eng.campaign.entity("the-captain")
        captain.data["knife"]["revealed_by"] = "plea"
        eng.talk("pc", "ask")
        self.assertFalse(eng.knife_state("pc")["mentioned"])
        self.assertTrue(eng.knife_state("pc")["needs_mention"])

    def test_the_flag_survives_save_and_reload(self):
        _, eng, store = dock()
        eng.talk("pc", "ask")
        self.assertTrue(eng._scene(eng._resolve("pc"))["knife_mentioned"])
        # A campaign read back from the store still knows he mentioned it.
        reloaded = store.load_campaign("test-camp")
        pc = reloaded.entity("pc")
        self.assertTrue(pc.data["scenes"]["the-dock"]["knife_mentioned"])
        fresh = Engine(reloaded, store)
        self.assertTrue(fresh.knife_state("pc")["mentioned"])
        _pool(fresh, Insight=1)
        fresh.roller = FakeRoller([15])
        self.assertEqual(fresh.talk("pc", "knife", ability="Insight")["knife_route"], "ask")

    def test_the_flag_is_in_the_replayed_talk_event(self):
        eng = self._fresh()
        eng.talk("pc", "ask")
        talk = [r for r in eng._results if r.get("kind") == "talk"][-1]
        self.assertTrue(talk["knife_mentioned"])
        self.assertTrue(talk["knife_revealed"])

    def test_he_leaving_before_the_mention_closes_the_route(self):
        eng = self._fresh()
        eng._captain_leaves(eng._scene(eng._resolve("pc"), create=True), "left")
        state = eng.knife_state("pc")
        self.assertFalse(state["mentioned"])
        self.assertTrue(state["closed"])
        self.assertEqual(state["reason"], "The Skiffman is gone.")
        self.assertFalse(state["ask"])
        for ability in ("Insight", "Brawn"):
            with self.assertRaises(EngineError):
                eng.talk("pc", "knife", ability=ability)
        with self.assertRaises(EngineError):
            eng.talk("pc", "ask")  # he can no longer be questioned either
        self.assertFalse(eng.knife_state("pc")["mentioned"])
        view = eng.phase("pc")["knife"]
        self.assertEqual(view["ask"], {"allowed": False, "reason": "The Skiffman is gone."})

    def test_the_cast_off_clock_closes_it_when_nobody_asked(self):
        eng = self._fresh()
        eng.roller = FakeRoller(faces=[1, 1, 1, 1] * 8)
        for _ in range(3):
            eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "left")
        self.assertTrue(eng.knife_state("pc")["closed"])
        with self.assertRaises(EngineError):
            eng.talk("pc", "ask")

    def test_a_scenario_without_revealed_by_offers_the_knife_from_the_start(self):
        eng = self._fresh()
        eng.campaign.entity("the-captain").data["knife"].pop("revealed_by")
        state = eng.knife_state("pc")
        self.assertTrue(state["mentioned"])
        self.assertFalse(state["needs_mention"])
        self.assertTrue(state["ask"])
        _pool(eng, Insight=1)
        eng.roller = FakeRoller([15])
        self.assertTrue(eng.talk("pc", "knife", ability="Insight")["granted"])

    def test_the_mention_does_not_touch_the_combat_lock_or_the_ending(self):
        eng = self._fresh()
        phase = eng.phase("pc")
        self.assertFalse(phase["in_combat"])
        self.assertIn("talk", phase["allowed"])
        before = (eng.campaign.status, tuple(sorted(phase["verbs"])))
        eng.talk("pc", "ask")
        after = eng.phase("pc")
        self.assertEqual((eng.campaign.status, tuple(sorted(after["verbs"]))), before)
        self.assertEqual(after["allowed"], phase["allowed"])
        self.assertEqual(eng.campaign.status, "active")

    def test_scenario_validation_warns_when_the_mention_is_unreachable(self):
        from dmcore.scenario import load_scenario
        sc = load_scenario("tests/python_games/scenarios/nightmare_dicebound.yaml")
        self.assertEqual([i for i in sc.validate() if "knife" in i], [])
        npc = sc.npcs["the-captain"]
        npc.data["lines"]["ask"] = "He says nothing of use."
        self.assertTrue(any("never mentions the knife" in i for i in sc.validate()))
        npc.data["knife"].pop("revealed_by")
        self.assertTrue(any("no mention" in i for i in sc.validate()))
        npc.data["knife"]["revealed_by"] = "stay"
        self.assertTrue(any("not a question topic" in i for i in sc.validate()))

    def test_studio_authoring_round_trips_revealed_by(self):
        from dmcore.studio_author import _person
        before = {"knife": {"revealed_by": "ask", "ask_ability": "Insight", "ask_cost": "1",
                            "force_ability": "Brawn", "force_cost": "1", "force_dc": "12",
                            "force_needs_refusal": True},
                  "lines": [], "sounds": [], "plea_dc": "", "knife_dc": ""}
        row = {"id": "the-captain", "knife": {"ask": {"ability": "Insight"}}}
        after = copy.deepcopy(before)
        row = _person(row, {**before, "knife": {}}, after)
        self.assertEqual(row["knife"]["revealed_by"], "ask")
        self.assertEqual(row["knife"]["ask"], {"ability": "Insight", "cost": {"Insight": 1}})
        self.assertEqual(row["knife"]["force"]["dc"], 12)
        # Clearing the picker drops the mention but keeps the routes.
        cleared = copy.deepcopy(after)
        cleared["knife"]["revealed_by"] = ""
        row = _person(row, after, cleared)
        self.assertNotIn("revealed_by", row["knife"])
        self.assertIn("ask", row["knife"])
        # A mention alone is still a block.
        only = copy.deepcopy(cleared)
        only.update(knife={"revealed_by": "ask"})
        row = _person(row, cleared, only)
        self.assertEqual(row["knife"], {"revealed_by": "ask"})
