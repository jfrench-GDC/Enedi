"""P2: speech utterances + grounding ceilings (design-graph-memory §5 / §7)."""
from __future__ import annotations

import os
import unittest

from dmcore.engine import Engine
from dmcore.graph import (
    evidence,
    ground_npc_speech,
    ground_text,
    ground_utterance,
    index_world,
    npc_ceiling_lines,
    npc_reference_beats,
    sync_perception,
    sync_quorum,
)
from dmcore.mnestic_store import mnestic_available
from dmcore.scenario import load_scenario
from dmcore.state import Campaign, Edge, Entity, StateStore, new_id, now
from tests._util import FakeRoller, make_campaign, BaseTest

HERE = os.path.dirname(os.path.abspath(__file__))
DOCK = os.path.join(HERE, "..", "scenarios", "nightmare_dicebound.yaml")
QUORUM = os.path.join(HERE, "..", "scenarios", "fixtures", "quorum_minimal.yaml")


class TestSpeechGroundingCeilings(BaseTest):
    def setUp(self):
        self.sc, self.eng, self.store = make_campaign(DOCK, campaign_id="speech-p2")
        self.camp = self.eng.campaign
        index_world(self.camp)
        sync_perception(self.camp, "pc")

    def test_ground_utterance_drops_unreached_object_name(self):
        raw = (
            "The wax on the barrel is red. The Harbour Chart is folded under it. "
            "The iron die comes up blank."
        )
        said = ground_utterance(self.camp, raw)
        self.assertIn("wax on the barrel", said)
        self.assertIn("iron die", said)
        self.assertNotIn("Harbour Chart", said)
        self.assertNotIn("chart", said.lower())
        # Same ceiling as GM narration.
        self.assertEqual(said, ground_text(self.camp, raw))

    def test_utterance_naming_unreached_object_does_not_add_knows(self):
        before_knows = {
            (e.src, e.dst)
            for e in self.camp.edges
            if e.relation == "knows"
        }
        reached = evidence(self.camp, "pc")
        self.assertNotIn("harbour-chart", reached)

        text = ground_utterance(
            self.camp,
            "I found the Harbour Chart under the wax. The barrel is still sealed.",
        )
        self.assertNotIn("Harbour Chart", text)
        self.assertIn("barrel", text.lower())

        row = {
            "id": new_id("utt"),
            "role": "player",
            "who": "pc",
            "text": text[:2000],
            "ts": now(),
        }
        self.camp.utterances.append(row)
        sync_quorum(self.camp)

        after_knows = {
            (e.src, e.dst)
            for e in self.camp.edges
            if e.relation == "knows"
        }
        self.assertEqual(before_knows, after_knows)
        self.assertFalse(
            any(
                e.relation == "knows" and e.dst == "harbour-chart"
                for e in self.camp.edges
            ),
        )
        # No grounds edge to the still-unreached chart.
        self.assertFalse(
            any(
                e.relation == "grounds" and e.dst == "harbour-chart"
                for e in self.camp.edges
            ),
        )
        # Chart remains outside the evidence walk.
        self.assertNotIn("harbour-chart", evidence(self.camp, "pc"))

    def test_grounds_edge_for_clearly_named_reached_object(self):
        text = ground_utterance(
            self.camp,
            "The Wax-sealed Barrel sits by the slipway.",
        )
        self.assertIn("Wax-sealed Barrel", text)
        row = {
            "id": "utt-barrel",
            "role": "player",
            "who": "pc",
            "text": text,
            "ts": now(),
        }
        self.camp.utterances.append(row)
        sync_quorum(self.camp)
        grounds = [
            e for e in self.camp.edges
            if e.relation == "grounds" and e.dst == "the-dock#barrel"
        ]
        self.assertTrue(grounds, "expected grounds → the-dock#barrel")
        # Still no knows invented from speech alone beyond prior perception.
        self.assertFalse(
            any(
                e.relation == "knows" and e.dst == "harbour-chart"
                for e in self.camp.edges
            ),
        )

    def test_resume_loads_utterances_with_campaign(self):
        text = ground_utterance(self.camp, "The iron die comes up blank.")
        self.camp.utterances.append({
            "id": "utt-resume-1",
            "role": "player",
            "who": "pc",
            "text": text,
            "ts": now(),
        })
        sync_quorum(self.camp)
        self.store.save(self.camp)

        loaded = self.store.load_campaign(self.camp.id)
        self.assertTrue(
            any("iron die" in (u.get("text") or "") for u in loaded.utterances),
            loaded.utterances,
        )
        sync_quorum(loaded)
        said = [e for e in loaded.edges if e.relation == "said" and e.src == "pc"]
        self.assertTrue(said)
        utts = [e for e in loaded.entities.values() if e.kind == "utterance"]
        self.assertTrue(utts)

    def test_skiffman_ceiling_and_reference_beats(self):
        ceiling = npc_ceiling_lines(self.camp, "the-captain")
        blob = " ".join(ceiling).lower()
        self.assertIn("fog is not natural", blob)
        captain = self.camp.entities["the-captain"]
        beats = npc_reference_beats(captain.data or {})
        self.assertTrue(any("fog is not natural" in b.lower() for b in beats), beats)
        # Authored ask line informs the model; it is guidance, not the only speech.
        self.assertTrue(any("inspector" in b.lower() for b in beats), beats)
        # Outcome lines (a failed knife grab) and stage directions are not voice.
        self.assertFalse(any("find your own" in b.lower() for b in beats), beats)
        self.assertFalse(any("meet your eye" in b.lower() for b in beats), beats)
        whole = npc_reference_beats(captain.data or {}, outcomes=True)
        self.assertTrue(any("find your own" in b.lower() for b in whole), whole)

    def test_ground_text_keeps_dialogue_lines_apart(self):
        raw = 'The fog holds.\nThe Skiffman: "Go back."\nThe Skiffman: "Now."'
        self.assertEqual(ground_text(self.camp, raw), raw)

    def test_ground_npc_speech_strips_invented_lore(self):
        raw = (
            "The fog is not natural. "
            "The bell is a prison for the Abomination King beneath the abbey."
        )
        said = ground_npc_speech(self.camp, raw, "the-captain")
        self.assertIn("fog is not natural", said.lower())
        self.assertNotIn("prison", said.lower())
        self.assertNotIn("abomination", said.lower())
        self.assertNotIn("king", said.lower())


class TestListenerGrounding(unittest.TestCase):
    def _table(self):
        return Campaign(
            id="table", scenario_id="scene", ruleset="blank", current_location="room",
            entities={
                "alice": Entity("alice", "pc", "Alice", {}),
                "bob": Entity("bob", "pc", "Bob", {}),
                "quill": Entity("quill", "npc", "Quill", {"location": "room"}),
                "black-ledger": Entity("black-ledger", "object", "Black Ledger", {}),
                "silver-key": Entity("silver-key", "object", "Silver Key", {}),
            },
            edges=[
                Edge("quill", "black-ledger", "knows"),
                Edge("alice", "silver-key", "knows"),
            ],
        )

    def test_a_secret_stays_with_the_listener_who_knows_it(self):
        camp = self._table()
        ledger = "The Black Ledger is under the floor."
        self.assertNotIn("Black Ledger", ground_text(camp, ledger))

        clue = "The Silver Key is in the desk."
        self.assertNotIn("Silver Key", ground_text(camp, clue))
        self.assertIn("Silver Key", ground_text(camp, clue, listeners=["alice"]))
        self.assertNotIn("Silver Key", ground_text(camp, clue, listeners=["bob"]))

        class Behind:
            ok = True

            def evidence(self, campaign_id, knower):
                return set()

        walk = evidence(camp, "alice")
        self.assertIn("silver-key", walk)
        self.assertEqual(evidence(camp, "alice", mirror=Behind()), walk)
        self.assertIn("Silver Key", ground_text(camp, clue, mirror=Behind(), listeners=["alice"]))


@unittest.skipUnless(mnestic_available(), "mnestic not installed")
class TestSpeechGroundingMnestic(BaseTest):
    def test_grounded_utterance_round_trip_in_mirror(self):
        scenario = load_scenario(QUORUM)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("q-speech-mz")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        text = ground_utterance(camp, "Composer: Seal the Frame.")
        row = {
            "id": new_id("utt"),
            "role": "player",
            "who": "pc",
            "text": text[:2000],
            "ts": now(),
        }
        camp.utterances.append(row)
        sync_quorum(camp)
        store.save(camp)
        texts = store.mirror.utterance_texts(camp.id)
        self.assertTrue(any("Seal the Frame" in t for t in texts), texts)
        loaded = store.load_campaign(camp.id)
        self.assertTrue(
            any("Seal the Frame" in (u.get("text") or "") for u in loaded.utterances),
        )
        # Engine path still independent of speech memory.
        eng.quorum_move("pc", "propose", text="After speech", cites=["seed-carrier"])
        self.assertTrue(store.mirror.event_ids(camp.id, type="quorum_move"))


if __name__ == "__main__":
    unittest.main()
