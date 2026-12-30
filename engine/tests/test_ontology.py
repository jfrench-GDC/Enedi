"""O-021: frozen graph speech/event ontology matches projection emit path."""
from __future__ import annotations

import os
import unittest

from dmcore import ontology
from dmcore.engine import Engine
from dmcore.graph import protocol_pack, sync_quorum
from dmcore.scenario import load_scenario
from dmcore.state import StateStore, new_id, now
from tests._util import FakeRoller

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "python_games", "scenarios", "fixtures", "quorum_minimal.yaml")


class TestOntologyRegistry(unittest.TestCase):
    def test_published_shapes_are_frozen(self):
        pub = ontology.published()
        self.assertEqual(pub["ontology_version"], ontology.ONTOLOGY_VERSION)
        self.assertEqual(
            set(pub["protocol_node_kinds"]),
            ontology.PROTOCOL_NODE_KINDS,
        )
        self.assertEqual(
            set(pub["protocol_edge_relations"]),
            ontology.PROTOCOL_EDGE_RELATIONS,
        )
        self.assertEqual(set(pub["play_event_types"]), ontology.PLAY_EVENT_TYPES)
        self.assertEqual(set(pub["provenance_keys"]), ontology.PROVENANCE_KEYS)
        self.assertEqual(
            set(pub["provenance_sources"]),
            ontology.PROVENANCE_SOURCES,
        )
        # Replace-set used by sync_quorum must stay ⊆ published freeze.
        self.assertTrue(
            ontology.PROTOCOL_NODE_KINDS <= ontology.PUBLISHED_NODE_KINDS
        )
        self.assertTrue(
            ontology.PROTOCOL_EDGE_RELATIONS
            <= ontology.PUBLISHED_EDGE_RELATIONS
        )

    def test_graph_imports_match_ontology(self):
        from dmcore import graph

        self.assertEqual(graph._QUORUM_NODE_KINDS, ontology.PROTOCOL_NODE_KINDS)
        self.assertEqual(
            graph._QUORUM_EDGE_RELS, ontology.PROTOCOL_EDGE_RELATIONS
        )
        self.assertEqual(graph._PLAY_EVENT_TYPES, ontology.PLAY_EVENT_TYPES)


class TestOntologyProjectionGuard(unittest.TestCase):
    def test_propose_cite_seal_utterance_kinds_subset(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("onto-freeze")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move(
            "pc", "propose",
            text="Carrier handshake holds",
            cites=["seed-carrier"],
            id="w-onto",
        )
        eng.quorum_move("pc", "seal")
        utt_id = new_id("utt")
        camp.utterances.append({
            "id": utt_id, "role": "player", "who": "pc",
            "text": "I Seal the Frame", "ts": now(),
        })
        sync_quorum(camp)
        store.save(camp)

        ontology.assert_projection_subset(camp)

        # Projected protocol nodes + play edges ⊆ freeze.
        proto = [
            e for e in camp.entities.values()
            if e.kind in ontology.PROTOCOL_NODE_KINDS
        ]
        self.assertTrue(proto)
        for ent in proto:
            self.assertIn(ent.kind, ontology.PUBLISHED_NODE_KINDS)
        for edge in camp.edges:
            self.assertIn(edge.relation, ontology.PUBLISHED_EDGE_RELATIONS)

        events = [e for e in proto if e.kind == "event"]
        self.assertTrue(events)
        for ent in events:
            self.assertTrue(
                ontology.EVENT_NODE_FIELDS <= set(ent.data.keys()),
                ent.data,
            )
            self.assertIn(ent.data.get("type"), ontology.PLAY_EVENT_TYPES)
            self.assertIn(ent.data.get("source"), ontology.PROVENANCE_SOURCES)

        utts = [e for e in proto if e.kind == "utterance"]
        self.assertTrue(utts)
        for ent in utts:
            self.assertTrue(
                ontology.UTTERANCE_NODE_FIELDS <= set(ent.data.keys()),
                ent.data,
            )

        pack = protocol_pack(camp, "pc", mirror=None)
        for entry in pack.get("entries") or []:
            self.assertIn(entry.get("kind"), ontology.PACK_ENTRY_KINDS)
            prov = entry.get("provenance") or {}
            self.assertEqual(set(prov.keys()), ontology.PROVENANCE_KEYS)
            if prov.get("source"):
                self.assertIn(prov["source"], ontology.PROVENANCE_SOURCES)


if __name__ == "__main__":
    unittest.main()
