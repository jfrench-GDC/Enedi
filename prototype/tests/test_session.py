"""The session loop: both run modes share one interpreter; a rejected action —
even one *proposed by the AI* — leaves the world unchanged.
"""
import os
import tempfile
import unittest

from dmcore.session import Session, parse_human_commands, execute_action
from dmcore.provider import Provider, ScriptedProvider, clean_gm_text
from dmcore.engine import Engine
from dmcore.state import StateStore
from dmcore.scenario import load_scenario
from ._util import make_campaign, FakeRoller, signature, BaseTest


class TestNarrationCleaning(unittest.TestCase):
    def test_parse_keeps_the_scene_and_drops_the_guess(self):
        raw = (
            "a private draft of the whole dock</think>\n\n"
            "You stand on the dock. The barrel is there.\n\n"
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```\n\n"
            "The fog does not part. You see everything."
        )
        narration, actions = Provider.parse_actions(raw)
        self.assertEqual(actions[0]["type"], "look")
        self.assertIn("barrel", narration)
        self.assertNotIn("does not part", narration)
        self.assertNotIn("```", narration)
        self.assertNotIn("think", narration.lower())

    def test_unfenced_actions_and_emphasis_do_not_survive(self):
        narration, actions = Provider.parse_actions(
            'He is *very* friendly.\n{"actions": [{"type": "remain"}]}'
        )
        self.assertEqual(actions[0]["type"], "remain")
        self.assertIn("very", narration)
        self.assertNotIn("*", narration)
        self.assertNotIn("actions", narration)

    def test_stored_text_keeps_the_answer_after_the_thinking_tag(self):
        cleaned = clean_gm_text(
            "draft</think>\n\nThe captain looks away.\n\n"
            "```json\n{\"actions\": []}\n```\n\n"
            "He will not meet your eye."
        )
        self.assertIn("will not meet your eye", cleaned)
        self.assertNotIn("draft", cleaned)
        self.assertNotIn("```", cleaned)


class TestHumanCommands(BaseTest):
    def test_parse_splits_narration_and_actions(self):
        narration, actions = parse_human_commands(
            "The mist closes in.\n@check pc WIS 15\n@attack pc ashward"
        )
        self.assertIn("mist", narration)
        self.assertEqual(len(actions), 2)
        self.assertEqual(actions[0]["type"], "check")
        self.assertEqual(actions[1]["type"], "attack")

    def test_manual_turn_executes(self):
        sc, eng, _ = make_campaign()
        sess = Session(sc, eng, manual=True)
        tr = sess.turn("@transfer pc halven ring")
        self.assertTrue(eng.has_item("halven", "ring"))
        self.assertFalse(tr.rejections)

    def test_rejected_command_is_surfaceed_not_applied(self):
        sc, eng, _ = make_campaign()
        sess = Session(sc, eng, manual=True)
        tr = sess.turn("@transfer pc halven lantern")  # pc doesn't have it
        self.assertEqual(len(tr.rejections), 1)
        self.assertIn("does not have", tr.rejections[0]["reason"])
        self.assertFalse(eng.has_item("halven", "lantern"))


class TestAIMode(BaseTest):
    def test_fenced_json_action_is_routed_through_engine(self):
        sc, eng, _ = make_campaign()
        provider = ScriptedProvider(responses=[
            "You hand over the signet.\n\n"
            "```json\n"
            '{"actions": [{"type": "transfer", "from": "pc", "to": "halven", "item": "ring"}]}\n'
            "```",
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I give Halven the ring.")
        self.assertTrue(eng.has_item("halven", "ring"))
        self.assertTrue(tr.narration.strip())  # the GM narrated
        self.assertFalse(tr.rejections)

    def test_ai_rejected_action_leaves_state_unchanged(self):
        sc, eng, _ = make_campaign()
        # AI *proposes* an impossible transfer; the engine must reject it.
        provider = ScriptedProvider(responses=[
            "We offer the ring again, though we already gave it away.\n\n"
            "```json\n"
            '{"actions": [{"type": "transfer", "from": "pc", "to": "halven", "item": "ring"}]}\n'
            "```",
        ])
        # first, legitimately move the ring out of pc's hands
        execute_action({"type": "transfer", "from": "pc", "to": "halven", "item": "ring"}, eng)
        before = signature(eng.campaign)
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I try to give the ring to Halven again.")
        self.assertEqual(len(tr.rejections), 1)
        self.assertEqual(before, signature(eng.campaign))  # unchanged


class TestSaveResume(BaseTest):
    def test_session_survives_reload(self):
        with tempfile.TemporaryDirectory() as d:
            db = os.path.join(d, "s.sqlite")
            sc, eng, store = make_campaign(db=db)
            sess = Session(sc, eng, manual=True)
            sess.turn("@transfer pc halven ring")
            sess.turn("@attack pc ashward")
            store.close()
            # reopen and resume
            store2 = StateStore(db)
            c2 = store2.load_campaign(eng.campaign.id)
            eng2 = Engine(c2, store=store2)
            self.assertTrue(eng2.has_item("halven", "ring"))
            store2.close()


DOCK = "scenarios/nightmare_dicebound.yaml"


class TestDiceboundRoundPreamble(BaseTest):
    """dicebound: a look and a card play spend the round's pool. A small local
    model may forget the roll_round preamble (the state literally says
    "(empty — roll_round first)"), so the session guarantees it mechanically —
    but it must never *re-roll* a pool that already exists: "cannot afford" is
    a game state, not a bookkeeping failure.
    """

    def test_look_without_a_pool_rolls_the_round_first(self):
        sc, eng, _ = make_campaign(DOCK)
        # iron face 4 (Vision 1), glass face 2 (Vision 1), then the look's d20.
        eng.roller = FakeRoller(faces=[4, 2, 15])
        provider = ScriptedProvider(responses=[
            "The fog presses in.\n\n"
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```",
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I look around the slipway.")
        kinds = [r.get("kind") for r in tr.results]
        self.assertEqual(kinds[:2], ["roll_round", "look"],
                         "the session must roll the round before a look spends it")
        self.assertFalse(any("cannot afford" in rj["reason"] for rj in tr.rejections),
                         tr.rejections)
        pool = eng._resolve("pc").data.get("pool") or {}
        self.assertEqual(pool.get("Vision"), 1)  # 2 rolled, 1 spent on the look

    def test_a_live_pool_is_never_rerolled(self):
        sc, eng, _ = make_campaign(DOCK)
        eng._resolve("pc").data["pool"] = {"Brawn": 2}  # a pool that cannot see
        eng.roller = FakeRoller()  # nothing should be consumed
        provider = ScriptedProvider(responses=[
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```",
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        before = signature(eng.campaign)
        tr = sess.turn("I try to make out the fog.")
        after = signature(eng.campaign)
        self.assertEqual(len(tr.rejections), 1)
        self.assertIn("cannot afford", tr.rejections[0]["reason"])
        self.assertNotIn("roll_round", [r.get("kind") for r in tr.results],
                         "a refusal must not trigger a fresh roll")
        # the pool is untouched: the round was paid for, the dice said no
        self.assertEqual(eng._resolve("pc").data.get("pool"), {"Brawn": 2})

        def no_empty_scenes(s):
            # a refused look leaves an empty scene skeleton (all defaults) —
            # structurally new, semantically identical to "no scene yet"
            for data in s.get("entities", {}).values():
                edata = data.get("data") or {}
                scenes = edata.get("scenes")
                if not scenes:
                    continue
                for key, val in list(scenes.items()):
                    if not any(val.values()):
                        del scenes[key]
                if not scenes:
                    del edata["scenes"]
            return s

        self.assertEqual(no_empty_scenes(before), no_empty_scenes(after))

    def test_a_card_play_without_a_pool_rolls_the_round_first(self):
        sc, eng, _ = make_campaign(DOCK)
        # iron face 3 (Finesse 1), glass face 1 (Finesse 1); the d20 is unneeded
        # for an un-gated quick_slash, but the queue is consumed in order.
        eng.roller = FakeRoller(faces=[3, 1, 15])
        provider = ScriptedProvider(responses=[
            "```json\n"
            '{"actions": [{"type": "use_ability", "actor": "pc", '
            '"item": "knife", "ability": "quick_slash"}]}\n'
            "```",
        ])
        # the knife must be in hand for the play to be affordable at all:
        # it is tucked in the skiff, so reveal it first, then take it
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["knife"]
        eng.take("pc", "knife")
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I cut at the shape in the fog.")
        kinds = [r.get("kind") for r in tr.results]
        self.assertEqual(kinds[0], "roll_round",
                         "the round must be rolled before a card play spends it")
        self.assertFalse(any("cannot afford" in rj["reason"] for rj in tr.rejections),
                         tr.rejections)

    def test_needs_round_roll_refuses_during_a_pending_attack(self):
        sc, eng, _ = make_campaign(DOCK)
        sess = Session(sc, eng, manual=True)
        pc = eng._resolve("pc")
        self.assertTrue(sess._needs_round_roll("pc"))
        pc.data["pool"] = {"Vision": 1}
        self.assertFalse(sess._needs_round_roll("pc"), "a live pool is already paid for")
        del pc.data["pool"]
        pc.data["pending_attack"] = {"attacker": "the-fog"}
        self.assertFalse(sess._needs_round_roll("pc"),
                         "a pending attack bars a fresh roll; the player defends with what is left")


if __name__ == "__main__":
    unittest.main()
