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
from ._util import make_campaign, signature, BaseTest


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


if __name__ == "__main__":
    unittest.main()
