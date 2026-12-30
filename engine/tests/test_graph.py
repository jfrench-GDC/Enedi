"""Evidence packs are a walk of the campaign graph.

A sealed object and a hidden place stay out of the pack until a knows-edge or
the actor's own scene reaches them. Narration that names an unreached node is
dropped. Reading the pack does not write.
"""
import unittest

from dmcore.gm import GM
from dmcore.graph import (
    describe,
    evidence,
    ground_text,
    index_world,
    npc_surroundings_lines,
    speakers,
    sync_perception,
)
from dmcore.provider import ScriptedProvider
from ._util import FakeRoller, make_campaign, signature, BaseTest

DOCK = "tests/python_games/scenarios/nightmare_dicebound.yaml"


class TestEvidenceWalk(BaseTest):
    def setUp(self):
        self.sc, self.eng, _ = make_campaign(DOCK)
        self.gm = GM(self.sc, self.eng, ScriptedProvider())

    def test_a_sealed_chart_is_not_in_the_pack(self):
        reached = evidence(self.eng.campaign, "pc")
        self.assertNotIn("harbour-chart", reached)
        self.assertNotIn("the-dock#tide-stairs", reached)
        self.assertIn("the-dock#barrel", reached)
        self.assertIn("knife", reached)  # on the skiffman's belt, in sight
        self.assertIn("jamersons-letter", reached)
        block = self.gm.context_block()
        self.assertNotIn("Harbour Chart", block)
        self.assertNotIn("harbour-chart", block)
        self.assertNotIn("Tide-Stairs", block)
        self.assertNotIn("tide-stairs", block)
        self.assertNotIn("the seal of the thing in the abbey bell", block)
        self.assertNotIn("No word has followed", block)
        self.assertNotIn("You unfold", block)
        self.assertIn("Jamerson's Letter", block)
        self.assertIn("Wax-sealed Barrel", block)
        self.assertNotIn("red-marked", block.lower())
        self.assertIn("barrel", block)
        # Unread letter body is banned even while the page is in hand.
        said = ground_text(
            self.eng.campaign,
            "Please find me on the island before this place finishes what it has started. "
            "The barrel is still sealed.")
        self.assertNotIn("find me on the island", said.lower())
        self.assertIn("barrel", said.lower())
        self.assertFalse(any(f.id == "clue-jamersons-letter"
                             for f in self.eng.campaign.facts))

    def test_reading_the_pack_does_not_change_the_world(self):
        before = signature(self.eng.campaign)
        self.gm.context_block()
        evidence(self.eng.campaign, "pc")
        ground_text(self.eng.campaign, "The Harbour Chart is under the wax.")
        self.assertEqual(signature(self.eng.campaign), before)

    def test_narration_that_names_an_unreached_node_is_dropped(self):
        said = ground_text(
            self.eng.campaign,
            "The wax on the barrel is red. The Harbour Chart is folded under it. "
            "The tide-stairs drop into the water. The iron die comes up blank.")
        self.assertIn("wax on the barrel", said)
        self.assertIn("iron die", said)
        self.assertNotIn("Harbour Chart", said)
        self.assertNotIn("chart", said.lower())
        self.assertNotIn("tide-stairs", said.lower())
        self.assertNotIn("stairs", said.lower())

    def test_opening_the_barrel_reaches_the_chart_and_nothing_else(self):
        self.eng._scene(self.eng._resolve("pc"), create=True)["revealed"] = ["crowbar", "lantern"]
        self.eng.take("pc", "lantern")
        self.eng.take("pc", "crowbar")
        self.eng._resolve("pc").data["pool"] = {"Brawn": 2}
        self.eng.roller.queue = [20]
        out = self.eng.examine("pc", "barrel")
        self.assertTrue(out["note"].startswith(
            "The wax splits under the wedge. The lid comes up. "
            "Inside is a Harbour Chart."))
        self.assertNotIn("way off the slipway", out["note"])
        self.assertNotIn("Harbour Inn", out["note"])
        self.assertNotIn("Fish Market", out["note"])
        self.assertIn("harbour-chart", out["found"])
        reached = evidence(self.eng.campaign, "pc")
        self.assertIn("harbour-chart", reached)
        self.assertNotIn("the-dock#tide-stairs", reached)
        block = self.gm.context_block()
        self.assertIn("Harbour Chart", block)
        self.assertNotIn("Tide-Stairs", block)
        self.assertNotIn("tide-stairs", block)
        self.assertNotIn("way off the slipway", block)
        said = ground_text(
            self.eng.campaign,
            "The lid comes up. Inside is the Harbour Chart. "
            "The tide-stairs are still hidden.")
        self.assertIn("Harbour Chart", said)
        self.assertNotIn("tide-stairs", said.lower())
        self.assertNotIn("stairs", said.lower())
        self.assertFalse(any(f.id == "clue-harbour-chart"
                             for f in self.eng.campaign.facts))
        known = self.eng._resolve("pc").data["known_places"]
        self.assertNotIn("the-causeway", known)
        self.assertNotIn("the-town-square", known)
        self.eng.take("pc", "harbour-chart")
        page = self.eng.read("pc", "harbour-chart")
        self.assertIn("side street", page["note"].lower())
        self.assertIn("fish market", page["note"].lower())
        self.assertIn("warehouse", page["note"].lower())
        self.assertIn("garden", page["note"].lower())
        fact = next(f for f in self.eng.campaign.facts if f.id == "clue-harbour-chart")
        self.assertIn("pc", fact.known_by)
        known = self.eng._resolve("pc").data["known_places"]
        for place in ("the-causeway", "the-town-square", "the-side-street",
                      "the-fish-market", "the-inn", "the-warehouse", "the-garden"):
            self.assertIn(place, known)
        self.assertNotIn("the-crypt", known)
        self.assertNotIn("the-smugglers-tunnels", known)

    def test_cast_off_removes_the_skiffman_from_evidence(self):
        self.eng.roller = FakeRoller([1, 1, 1, 1])
        self.eng.roll_round("pc")
        self.eng.roll_round("pc")  # he warns he will not stay
        self.eng.roll_round("pc")  # counted round 3 — he casts off
        self.assertEqual(self.eng.captain_state("pc"), "left")
        self.assertEqual(
            self.eng.campaign.entity("the-captain").data.get("location"), "gone")
        self.assertNotIn("the-captain", speakers(self.eng.campaign))
        self.assertNotIn("the-captain", evidence(self.eng.campaign, "pc"))
        block = self.gm.context_block()
        self.assertIn("No NPC is here", block)
        self.assertNotIn("the-captain (", block)


class TestNpcSurroundings(BaseTest):
    def setUp(self):
        self.sc, self.eng, _ = make_campaign(DOCK)
        self.gm = GM(self.sc, self.eng, ScriptedProvider())
        index_world(self.eng.campaign)
        for who in ("pc", "the-captain"):
            sync_perception(self.eng.campaign, who)

    def test_captain_sees_pc_and_open_place(self):
        reached = evidence(self.eng.campaign, "the-captain", mirror=None)
        self.assertIn("pc", reached)
        self.assertIn("the-dock", reached)
        self.assertIn("the-dock#barrel", reached)
        self.assertNotIn("harbour-chart", reached)
        seen = npc_surroundings_lines(self.eng.campaign, "the-captain", mirror=None)
        blob = "\n".join(seen)
        self.assertIn("People in sight:", blob)
        self.assertIn("Places in sight:", blob)
        block = "\n".join(describe(self.eng.campaign, "pc", mirror=None))
        self.assertIn("What The Skiffman perceives here", block)
        self.assertIn("live — updates as the place changes", block)

    def test_opening_and_taking_chart_updates_captain_sight(self):
        self.eng._scene(self.eng._resolve("pc"), create=True)["revealed"] = ["crowbar", "lantern"]
        self.eng.take("pc", "lantern")
        self.eng.take("pc", "crowbar")
        self.eng._resolve("pc").data["pool"] = {"Brawn": 2}
        self.eng.roller.queue = [20]
        out = self.eng.examine("pc", "barrel")
        self.assertIn("harbour-chart", out["found"])
        reached = evidence(self.eng.campaign, "the-captain", mirror=None)
        self.assertIn("harbour-chart", reached)
        self.assertNotIn("the-dock#tide-stairs", reached)
        self.eng.take("pc", "harbour-chart")
        reached = evidence(self.eng.campaign, "the-captain", mirror=None)
        self.assertIn("harbour-chart", reached)
        holds = [
            e for e in self.eng.campaign.edges
            if e.relation == "holds" and e.src == "pc" and e.dst == "harbour-chart"
        ]
        self.assertTrue(holds, "take must refresh holds so watchers see the grab")
        seen = npc_surroundings_lines(self.eng.campaign, "the-captain", mirror=None)
        people = next((ln for ln in seen if ln.startswith("People in sight:")), "")
        self.assertIn("Harbour Chart", people)
        blob = "\n".join(seen).lower()
        self.assertIn("recent changes here:", blob)
        self.assertIn("took", blob)
        block = self.gm.context_block().lower()
        self.assertIn("perceives here", block)
        self.assertIn("harbour chart", block)


class TestNarrativePlaceEdges(BaseTest):
    def setUp(self):
        self.sc, self.eng, self.store = make_campaign(DOCK)
        index_world(self.eng.campaign)

    def test_mentioned_exit_persists_and_grows_knows_edge(self):
        pc = self.eng._resolve("pc")
        before = set(pc.data.get("known_places") or [])
        added = self.eng.learn_places_mentioned(
            "pc", "Fog thins toward the causeway ahead.")
        self.assertEqual(added, ["the-causeway"])
        self.assertIn("the-causeway", pc.data.get("known_places") or [])
        self.assertTrue(any(
            e.src == pc.id and e.dst == "the-causeway" and e.relation == "knows"
            for e in self.eng.campaign.edges
        ), "narration must sync a knows edge via _save")
        # Survive a store round-trip — the old path only mutated memory.
        reloaded = self.store.load_campaign(self.eng.campaign.id)
        known = next(e for e in reloaded.entities.values() if e.kind == "pc")
        self.assertIn("the-causeway", known.data.get("known_places") or [])
        self.assertTrue(before.isdisjoint(added) or "the-causeway" not in before)

    def test_cast_off_stops_narrating_the_skiff_at_the_dock(self):
        pc = self.eng._resolve("pc")
        self.eng.glance("pc")
        scene = self.eng._scene(pc)
        self.assertIn("boat", scene.get("features") or [])
        self.assertIn("skiff", self.eng._seen_place_prose(scene).lower())
        self.eng._captain_leaves(scene, "left")
        self.eng._reveal_adjacent(pc, "the-dock")
        scene = self.eng._scene(pc)
        self.assertNotIn("boat", scene.get("features") or [])
        self.assertNotIn("skiff", self.eng._seen_place_prose(scene).lower())
        self.assertFalse(any(f.get("id") == "boat" for f in self.eng._here_features()))


if __name__ == "__main__":
    unittest.main()
