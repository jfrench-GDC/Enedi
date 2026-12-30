"""The session loop: both run modes share one interpreter; a rejected action —
even one *proposed by the AI* — leaves the world unchanged.
"""
import os
import tempfile
import unittest

from dmcore.session import Session, parse_human_commands, execute_action
from dmcore.provider import Provider, ScriptedProvider, clean_gm_text
from dmcore.engine import Engine
from dmcore.graph import ground_text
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

    def test_a_typeless_action_is_not_an_action(self):
        narration, actions = Provider.parse_actions(
            'He waits.\n{"actions": [{}, {"type": null}, {"dc": 12}, '
            '{"type": "talk", "topic": "knife"}]}'
        )
        self.assertEqual([a.get("type") for a in actions], ["talk"])
        self.assertIn("waits", narration)

    def test_a_non_action_fence_keeps_later_narration(self):
        narration, actions = Provider.parse_actions(
            "The lamp holds.\n```json\n{\"note\": \"not an action list\"}\n```\n"
            "The door stays shut."
        )
        self.assertEqual(actions, [])
        self.assertIn("lamp holds", narration)
        self.assertIn("door stays shut", narration)
        broken, none = Provider.parse_actions(
            "The lamp holds.\n```json\n{not json}\n```\nThe door stays shut."
        )
        self.assertEqual(none, [])
        self.assertIn("door stays shut", broken)
        listed, _ = Provider.parse_actions(
            'The lamp holds.\n{"actions": "look"}\nThe door stays shut.'
        )
        self.assertIn("door stays shut", listed)
        between, later = Provider.parse_actions(
            "The lamp holds.\n```json\n{\"note\": \"not an action list\"}\n```\n"
            "The door stays shut.\n"
            "```json\n{\"actions\": [{\"type\": \"look\", \"actor\": \"pc\"}]}\n```\n"
            "The fog does not part."
        )
        self.assertEqual(later[0]["type"], "look")
        self.assertIn("lamp holds", between)
        self.assertIn("door stays shut", between)
        self.assertNotIn("does not part", between)
        self.assertNotIn("```", between)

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
        self.assertIn("not have", tr.rejections[0]["reason"])
        self.assertNotIn("'pc'", tr.rejections[0]["reason"])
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


DOCK = "tests/python_games/scenarios/nightmare_dicebound.yaml"


class TestDiceboundRoundPreamble(BaseTest):
    """dicebound: a look and a card play spend the round's pool. A small local
    model may forget the roll_round preamble (the state literally says
    "(empty — roll_round first)"), so the session guarantees it mechanically —
    but it must never *re-roll* a pool that already exists: "cannot afford" is
    a game state, not a bookkeeping failure.
    """

    def test_look_without_a_pool_rolls_the_round_first(self):
        sc, eng, _ = make_campaign(DOCK)
        # Dock lantern lifts fog, so the preamble is four attribute dice + look d20.
        # Glass face 2 is Vision 1 — the look spends it; Brawn remains from iron/ash.
        eng.roller = FakeRoller(faces=[1, 2, 1, 1, 15])
        provider = ScriptedProvider(responses=[
            "The fog presses in.\n\n"
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```",
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I search the fog for what it hides.")
        kinds = [r.get("kind") for r in tr.results]
        self.assertEqual(kinds[:2], ["roll_round", "look"],
                         "the session must roll the round before a look spends it")
        self.assertFalse(any(r.get("kind") == "omen" for r in tr.results),
                         "open dock lantern keeps fog from charging Sanity")
        self.assertFalse(any("cannot afford" in rj["reason"] for rj in tr.rejections),
                         tr.rejections)
        pool = eng._resolve("pc").data.get("pool") or {}
        self.assertNotIn("Vision", pool)  # the look spent the only Vision pip
        self.assertEqual(pool.get("Brawn"), 2)
        # Preamble roll opens the pool but does not start the dock clock.
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertEqual(int(eng._resolve("pc").data.get("clock_round", 0) or 0), 0)
        rolled = next(r for r in tr.results if r.get("kind") == "roll_round")
        self.assertFalse(rolled.get("clock"))

    def test_look_preamble_does_not_count_as_dock_round_one(self):
        sc, eng, _ = make_campaign(DOCK)
        eng.roller = FakeRoller(faces=[4, 2, 10, 15, 15, 1, 1])
        provider = ScriptedProvider(responses=[
            "The fog presses in.\n\n"
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```",
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        sess.turn("I search the fog for what it hides.")
        self.assertEqual(eng.captain_state("pc"), "here")
        # First real player roll is Round 1 — boat still here (cast_off is after_round 3).
        eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertEqual(int(eng._resolve("pc").data.get("clock_round", 0) or 0), 1)
        # Second real roll is the warning. The third casts him off.
        eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "here")
        eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "left")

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
        self.assertNotIn("pc", tr.rejections[0]["reason"].lower())
        self.assertTrue(tr.rejections[0]["reason"].startswith("You "))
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
        # The knife starts on the skiffman's belt. This test is past that talk.
        eng.add_item("pc", "knife")
        blade = eng._world_item("knife")
        blade.data["at"] = None
        blade.data["held_by"] = "pc"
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

    def test_look_around_glances_even_when_the_skiff_is_named(self):
        sc, eng, _ = make_campaign(DOCK)
        provider = ScriptedProvider([
            "Nothing else holds your gaze.\n```json\n"
            '{"actions": [{"type": "examine", "actor": "pc", "feature": "boat"},'
            ' {"type": "depart"}]}\n```'
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I climb out of the skiff onto the planks and look around.")
        kinds = [r.get("kind") for r in tr.results]
        self.assertIn("glance", kinds)
        self.assertNotIn("examine", kinds)
        self.assertNotIn("depart", kinds)
        self.assertNotIn("holds your gaze", tr.narration)

    def test_asking_for_the_knife_does_not_sail_away(self):
        sc, eng, _ = make_campaign(DOCK)
        eng.talk("pc", "ask")  # he brings the knife up first
        eng.roller = FakeRoller([15])
        eng._resolve("pc").data["pool"] = {"Insight": 1}
        provider = ScriptedProvider([
            "You take the knife and stay.\n```json\n"
            '{"actions": [{"type": "depart"}]}\n```'
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I use Insight to convince him to hand me the knife.")
        kinds = [r.get("kind") for r in tr.results]
        self.assertIn("talk", kinds)
        self.assertNotIn("depart", kinds)
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertTrue(eng.has_item("pc", "knife"))
        self.assertEqual(tr.narration, "")

    def test_convincing_him_does_not_require_naming_the_stat(self):
        sc, eng, _ = make_campaign(DOCK)
        eng.talk("pc", "ask")  # he brings the knife up first
        eng.roller = FakeRoller([15])
        eng._resolve("pc").data["pool"] = {"Insight": 1}
        provider = ScriptedProvider(["He agrees.\n```json\n{\"actions\": []}\n```"])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I convince him to give me the knife.")
        talk = next(r for r in tr.results if r.get("kind") == "talk")
        self.assertEqual(talk.get("topic"), "knife")
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertTrue(eng.has_item("pc", "knife"))
        self.assertEqual(eng._resolve("pc").data.get("sanity"), 10)

    def test_grabbing_the_knife_is_the_other_act(self):
        sc, eng, _ = make_campaign(DOCK)
        eng.talk("pc", "ask")  # he brings the knife up first
        eng.roller = FakeRoller([15])
        pc = eng._resolve("pc")
        pc.data["pool"] = {"Brawn": 1}
        provider = ScriptedProvider(["You have it.\n```json\n{\"actions\": []}\n```"])
        sess = Session(sc, eng, provider=provider, manual=False)
        # He has not refused yet: the grab is not on the table, nothing rolls.
        tr = sess.turn("I grab the knife off his belt.")
        self.assertIn("talk", [r.get("kind") for r in tr.results])
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertFalse(eng.has_item("pc", "knife"))
        self.assertEqual(pc.data["pool"], {"Brawn": 1})
        # After his refusal, the words take it by force.
        eng._scene(pc, create=True)["knife_refused"] = True
        tr = sess.turn("I grab the knife off his belt.")
        self.assertIn("talk", [r.get("kind") for r in tr.results])
        self.assertEqual(eng.captain_state("pc"), "overboard")
        self.assertTrue(eng.has_item("pc", "knife"))
        self.assertEqual(eng._resolve("pc").data.get("sanity"), 9)

    def test_standing_still_is_not_an_arrival(self):
        sc, eng, _ = make_campaign(DOCK)
        result = execute_action(
            {"type": "move", "actor": "pc", "location": eng.campaign.current_location},
            eng,
        )
        self.assertTrue(result.get("stayed"))
        self.assertEqual(eng.campaign.current_location, "the-dock")
        from dmcore.serve import describe_result
        self.assertEqual(describe_result(result), "")

    def test_return_visit_does_not_repeat_location_description(self):
        sc, eng, _ = make_campaign(DOCK)
        first = execute_action(
            {"type": "move", "actor": "pc", "location": "the-causeway"}, eng)
        self.assertTrue(first.get("first_visit"))
        self.assertTrue(str(first.get("description") or "").strip())
        eng._resolve("pc").data.pop("moved_round", None)
        execute_action({"type": "move", "actor": "pc", "location": "the-dock"}, eng)
        eng._resolve("pc").data.pop("moved_round", None)
        back = execute_action(
            {"type": "move", "actor": "pc", "location": "the-causeway"}, eng)
        self.assertFalse(back.get("first_visit"))
        self.assertEqual(str(back.get("description") or "").strip(), "")

    def test_a_check_without_a_difficulty_is_refused(self):
        sc, eng, _ = make_campaign(DOCK)
        provider = ScriptedProvider([
            '```json\n{"actions": [{"type": "check", "actor": "pc", '
            '"ability": "Resolve"}]}\n```'
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        before = signature(eng.campaign)
        tr = sess.turn("I attempt something the fog does not offer.")
        self.assertTrue(tr.rejections)
        self.assertIn("difficulty", tr.rejections[0]["reason"])
        self.assertNotIn("'dc'", tr.rejections[0]["reason"])
        self.assertNotIn("Unknown action type", tr.rejections[0]["reason"])
        self.assertEqual(signature(eng.campaign), before)

    def test_asking_while_looking_him_in_the_eye_does_not_cast_off(self):
        sc, eng, _ = make_campaign(DOCK)
        eng.talk("pc", "ask")  # he brings the knife up first
        eng.roller = FakeRoller([15])
        eng._resolve("pc").data["pool"] = {"Insight": 1}
        provider = ScriptedProvider([
            "You search the fog and he sails.\n```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}, '
            '{"type": "roll_round", "actor": "pc"}, {"type": "depart"}]}\n```'
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn('I look the skiffman in the eye. "Please? Let me have the knife."')
        kinds = [r.get("kind") for r in tr.results]
        self.assertIn("talk", kinds)
        self.assertNotIn("roll_round", kinds)
        self.assertNotIn("look", kinds)
        self.assertNotIn("depart", kinds)
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertTrue(eng.has_item("pc", "knife"))
        self.assertEqual(eng._resolve("pc").data.get("sanity"), 10)
        self.assertFalse(tr.rejections)

    def test_the_knife_is_refused_until_he_has_mentioned_it(self):
        sc, eng, _ = make_campaign(DOCK)
        eng._resolve("pc").data["pool"] = {"Insight": 1}
        eng.roller = FakeRoller([15])
        provider = ScriptedProvider(["He considers it.\n```json\n{\"actions\": []}\n```"])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I convince him to give me the knife.")
        self.assertTrue(any("hasn't mentioned a knife" in rj["reason"] for rj in tr.rejections),
                        tr.rejections)
        self.assertFalse(eng.has_item("pc", "knife"))
        self.assertEqual(eng._resolve("pc").data["pool"], {"Insight": 1})
        # Questioning him brings it up; now the same words work.
        eng.talk("pc", "ask")
        tr = sess.turn("I convince him to give me the knife.")
        self.assertFalse(tr.rejections)
        self.assertTrue(eng.has_item("pc", "knife"))

    def test_wanting_the_knife_does_not_roll(self):
        sc, eng, _ = make_campaign(DOCK)
        eng.talk("pc", "ask")  # he brings the knife up first
        provider = ScriptedProvider(["His hand is on it.\n```json\n{\"actions\": []}\n```"])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I want the knife.")
        talk = next(r for r in tr.results if r.get("kind") == "talk")
        self.assertIsNone(talk.get("gate"))
        self.assertFalse(eng.has_item("pc", "knife"))
        self.assertEqual(eng.captain_state("pc"), "here")

    def test_saying_you_take_the_lantern_takes_it(self):
        sc, eng, _ = make_campaign(DOCK)
        eng.glance("pc")
        provider = ScriptedProvider([
            "You lift the lantern.\n```json\n{\"actions\": []}\n```"
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I take the dock lantern.")
        self.assertIn("take", [r.get("kind") for r in tr.results])
        self.assertTrue(eng.has_item("pc", "lantern"))

    def test_opening_the_barrel_does_not_keep_a_pocket_the_engine_skipped(self):
        sc, eng, _ = make_campaign(DOCK)
        eng.roller = FakeRoller([18])
        eng.glance("pc")
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["crowbar", "lantern"]
        eng.take("pc", "lantern")
        eng.take("pc", "crowbar")
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        provider = ScriptedProvider([
            "The lid comes up. You slip the chart into your coat.\n"
            "```json\n{\"actions\": []}\n```"
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I open the barrel.")
        self.assertIn("examine", [r.get("kind") for r in tr.results])
        self.assertNotIn("take", [r.get("kind") for r in tr.results])
        self.assertNotIn("coat", (tr.narration or "").lower())
        self.assertIn("lid", (tr.narration or "").lower())
        self.assertFalse(eng.has_item("pc", "harbour-chart"))

    def test_opening_the_barrel_examines_it_when_the_model_only_talks(self):
        sc, eng, _ = make_campaign(DOCK)
        eng.roller = FakeRoller([1])
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["crowbar", "lantern"]
        eng.take("pc", "lantern")
        eng.take("pc", "crowbar")
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        provider = ScriptedProvider([
            "You set your hands on the lid.\n```json\n"
            '{"actions": [{"type": "depart"}]}\n```'
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I open the barrel.")
        kinds = [r.get("kind") for r in tr.results]
        self.assertIn("examine", kinds)
        self.assertNotIn("depart", kinds)

    def test_the_letter_stays_unread_until_speech(self):
        sc, eng, _ = make_campaign(DOCK)
        provider = ScriptedProvider(["The fog holds.\n```json\n{\"actions\": []}\n```"])
        sess = Session(sc, eng, provider=provider, manual=False)
        self.assertTrue(eng.has_item("pc", "jamersons-letter"))
        self.assertFalse(any(f.id == "clue-jamersons-letter" for f in eng.campaign.facts))
        block = sess.gm.context_block()
        self.assertNotIn("No word has followed", block)
        self.assertNotIn("You unfold", block)
        self.assertIn("Jamerson's Letter", block)
        eng.glance("pc")
        eng.roller = FakeRoller([1, 1])
        eng.roll_round("pc")
        self.assertFalse(any(f.id == "clue-jamersons-letter" for f in eng.campaign.facts))
        self.assertNotIn("No word has followed", sess.gm.context_block())
        said = ground_text(
            eng.campaign,
            "Please find me on the island before this place finishes what it has started. "
            "The fog still sits on the slipway.")
        self.assertNotIn("find me on the island", said.lower())
        self.assertIn("fog", said.lower())

    def test_saying_you_read_the_letter_reads_it_and_does_not_roll(self):
        sc, eng, _ = make_campaign(DOCK)
        provider = ScriptedProvider([
            "You squint at the page.\n```json\n"
            '{"actions": [{"type": "roll_round", "actor": "pc"}, '
            '{"type": "look", "actor": "pc"}]}\n```'
        ])
        sess = Session(sc, eng, provider=provider, manual=False)
        self.assertNotIn("No word has followed", sess.gm.context_block())
        self.assertFalse(any(f.id == "clue-jamersons-letter" for f in eng.campaign.facts))
        tr = sess.turn("I read the letter.")
        kinds = [r.get("kind") for r in tr.results]
        self.assertEqual(kinds, ["read"])
        self.assertFalse(tr.rejections)
        note = tr.results[0]["note"]
        self.assertIn("Minster-on-Sea", note)
        self.assertIn("missing", note)
        self.assertNotIn("pact", note.lower())
        self.assertNotIn("sigil", note.lower())
        self.assertNotIn("gate", tr.results[0])
        self.assertEqual(eng.roller.history, [])
        self.assertTrue(eng.has_item("pc", "jamersons-letter"))
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertNotIn("the-causeway", eng._resolve("pc").data["known_places"])
        fact = next(f for f in eng.campaign.facts if f.id == "clue-jamersons-letter")
        self.assertEqual(fact.known_by, ["pc"])
        self.assertIn("missing girl", fact.text)
        # The letter never says where he is staying (D-036).
        self.assertNotIn("Harbour Inn", fact.text)
        self.assertNotIn("Room 3", fact.text)
        self.assertIn("find me on the island", fact.text)
        block = sess.gm.context_block()
        self.assertIn("missing girl", block)
        self.assertNotIn("Harbour Inn", block)
        again = sess.turn("I examine the letter.")
        self.assertEqual([r.get("kind") for r in again.results], ["read"])
        self.assertEqual(again.results[0]["learned"], [])
        self.assertEqual(again.results[0]["places"], [])
        self.assertIn("Minster-on-Sea", again.results[0]["note"])
        facts = [f for f in eng.campaign.facts if f.id == "clue-jamersons-letter"]
        self.assertEqual(len(facts), 1)
        self.assertEqual(facts[0].known_by, ["pc"])

    def test_the_chart_is_unread_until_it_is_found(self):
        sc, eng, _ = make_campaign(DOCK)
        before = signature(eng.campaign)
        provider = ScriptedProvider(["The wax stays shut.\n```json\n{\"actions\": []}\n```"])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I read the chart.")
        # Unseen pages are not offered as reads — no engine rejection needed.
        self.assertFalse(tr.results)
        self.assertEqual(signature(eng.campaign), before)
        self.assertNotIn("the-causeway", eng._resolve("pc").data["known_places"])
        block = sess.gm.context_block()
        self.assertNotIn("side street", block.lower())
        self.assertNotIn("harbour-chart", block)

    def test_opening_the_barrel_shows_the_chart_and_reading_it_again_does_not_duplicate(self):
        sc, eng, _ = make_campaign(DOCK)
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["crowbar", "lantern"]
        eng.take("pc", "lantern")
        eng.take("pc", "crowbar")
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        eng.roller = FakeRoller([18])
        opened = eng.examine("pc", "barrel")
        self.assertIn("Harbour Chart", opened["note"])
        self.assertNotIn("side street", opened["note"].lower())
        self.assertNotIn("Fish Market", opened["note"])
        self.assertFalse(any(f.id == "clue-harbour-chart" for f in eng.campaign.facts))
        known = eng._resolve("pc").data["known_places"]
        self.assertNotIn("the-causeway", known)
        self.assertNotIn("the-town-square", known)
        self.assertNotIn("the-inn", known)
        self.assertNotIn("the-side-street", known)
        self.assertNotIn("the-warehouse", known)
        eng.take("pc", "harbour-chart")
        self.assertTrue(eng.has_item("pc", "harbour-chart"))
        provider = ScriptedProvider(["You hold the page to the light.\n```json\n{\"actions\": []}\n```"])
        sess = Session(sc, eng, provider=provider, manual=False)
        tr = sess.turn("I read the chart.")
        self.assertEqual([r.get("kind") for r in tr.results], ["read"])
        self.assertIn("causeway", tr.results[0]["note"].lower())
        self.assertIn("side street", tr.results[0]["note"].lower())
        self.assertIn("fish market", tr.results[0]["note"].lower())
        self.assertIn("warehouse", tr.results[0]["note"].lower())
        self.assertIn("garden", tr.results[0]["note"].lower())
        self.assertEqual(tr.results[0]["learned"], ["clue-harbour-chart"])
        known = eng._resolve("pc").data["known_places"]
        for place in ("the-causeway", "the-town-square", "the-side-street",
                      "the-fish-market", "the-inn", "the-warehouse", "the-garden"):
            self.assertIn(place, known)
        self.assertNotIn("the-crypt", known)
        self.assertNotIn("the-smugglers-tunnels", known)
        held = eng.read("pc", "harbour-chart")
        self.assertIn("side street", held["note"].lower())
        self.assertIn("fish market", held["note"].lower())
        self.assertEqual(held["learned"], [])
        self.assertEqual(held["places"], [])
        self.assertTrue(eng.has_item("pc", "harbour-chart"))
        facts = [f for f in eng.campaign.facts if f.id == "clue-harbour-chart"]
        self.assertEqual(len(facts), 1)
        self.assertEqual(facts[0].known_by, ["pc"])
        self.assertNotIn("pact", facts[0].text.lower())
        self.assertNotIn("sigil", facts[0].text.lower())
        sigil = next(f for f in eng.campaign.facts if f.id == "sigil-true")
        self.assertNotIn("pc", sigil.known_by)
        again = sess.turn("I examine the chart.")
        self.assertEqual([r.get("kind") for r in again.results], ["read"])
        self.assertEqual(again.results[0]["learned"], [])
        self.assertEqual(again.results[0]["places"], [])
        self.assertIn("side street", again.results[0]["note"].lower())

    def test_a_page_check_is_the_only_roll_and_a_miss_teaches_nothing(self):
        sc, eng, _ = make_campaign(DOCK)
        letter = eng._world_item("jamersons-letter")
        letter.data["check"] = {"ability": "Vision", "dc": 12, "tag": "perception"}
        eng.roller = FakeRoller([1])
        shut = eng.read("pc", "jamersons-letter")
        self.assertEqual(shut["gate"]["outcome"], "fail")
        self.assertNotIn("Minster-on-Sea", shut["note"])
        self.assertTrue(eng.has_item("pc", "jamersons-letter"))
        self.assertFalse(any(f.id == "clue-jamersons-letter" for f in eng.campaign.facts))
        eng.roller = FakeRoller([15])
        opened = eng.read("pc", "jamersons-letter")
        self.assertEqual(opened["gate"]["outcome"], "success")
        self.assertIn("Minster-on-Sea", opened["note"])
        self.assertIn("missing", opened["note"])
        self.assertTrue(eng.has_item("pc", "jamersons-letter"))


if __name__ == "__main__":
    unittest.main()
