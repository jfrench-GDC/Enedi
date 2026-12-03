"""P0 graph spine: Quorum Frame/Ledger/events projection + utterance stubs."""
from __future__ import annotations

import os
import unittest

from dmcore.engine import Engine
from dmcore.graph import ground_utterance, sync_quorum
from dmcore.mnestic_store import mnestic_available
from dmcore.scenario import load_scenario
from dmcore.state import StateStore, new_id, now
from tests._util import FakeRoller

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "..", "scenarios", "fixtures", "quorum_minimal.yaml")


class TestQuorumGraphProjection(unittest.TestCase):
    def test_propose_projects_warrant_and_cites(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("q-graph")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move(
            "pc", "propose",
            text="Carrier handshake holds",
            cites=["seed-carrier"],
        )
        warrants = [e for e in camp.entities.values() if e.kind == "warrant"]
        ledgers = [e for e in camp.entities.values() if e.kind == "ledger_fact"]
        self.assertTrue(warrants, "warrant nodes missing")
        self.assertTrue(any(e.data.get("ledger_id") == "seed-carrier" for e in ledgers))
        cite_edges = [
            e for e in camp.edges
            if e.relation == "cites" and e.dst == "qledger:seed-carrier"
        ]
        self.assertTrue(cite_edges)

    def test_propose_projects_quorum_move_event(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("q-ev-graph")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move(
            "pc", "propose",
            text="Carrier handshake holds",
            cites=["seed-carrier"],
        )
        events = [e for e in camp.entities.values() if e.kind == "event"]
        self.assertTrue(events, "quorum_move event nodes missing")
        self.assertTrue(all(e.data.get("type") == "quorum_move" for e in events))
        self.assertTrue(any(e.data.get("move") == "propose" for e in events))
        acted = [e for e in camp.edges if e.relation == "acted" and e.src == "pc"]
        self.assertTrue(acted, "acted edges missing")
        in_pulse = [e for e in camp.edges if e.relation == "in_pulse"]
        self.assertTrue(in_pulse, "in_pulse edges missing")
        targets = [e for e in camp.edges if e.relation == "targets"]
        self.assertTrue(
            any(t.dst == "qledger:seed-carrier" for t in targets),
            targets,
        )

    def test_seal_win_projects_digest_and_sealed_edge(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("q-seal-graph")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move("pc", "propose", text="Ok", cites=["seed-carrier"])
        eng.quorum_move("pc", "seal")
        digests = [e for e in camp.entities.values() if e.kind == "frame_digest"]
        self.assertTrue(digests)
        sealed = [e for e in camp.edges if e.relation == "sealed" and e.src == "pc"]
        self.assertTrue(sealed)
        self.assertEqual(camp.status, "won")
        move_events = [
            e for e in camp.entities.values()
            if e.kind == "event" and e.data.get("move") in ("propose", "seal")
        ]
        self.assertGreaterEqual(len(move_events), 2)

    def test_utterance_said_edge_stub(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("q-said")
        camp.utterances.append({
            "id": "utt-said-1", "role": "player", "who": "pc",
            "text": "I Seal the Frame", "ts": "now",
        })
        sync_quorum(camp)
        utts = [e for e in camp.entities.values() if e.kind == "utterance"]
        self.assertTrue(utts)
        said = [e for e in camp.edges if e.relation == "said" and e.src == "pc"]
        self.assertTrue(said)
        # P0 ground_utterance is a passthrough hook for P2 ceilings.
        self.assertEqual(
            ground_utterance(camp, "I Seal the Frame"),
            "I Seal the Frame",
        )


@unittest.skipUnless(mnestic_available(), "mnestic not installed")
class TestQuorumMnesticMirror(unittest.TestCase):
    def test_mirror_sees_warrants_and_quorum_move_after_save(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        self.assertTrue(store.mirror.ok)
        camp = scenario.build_campaign("q-mz")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move("pc", "propose", text="Mirrored warrant", cites=["seed-carrier"])
        ids = store.mirror.quorum_warrant_ids(camp.id)
        self.assertTrue(any(i.startswith("qwarrant:") for i in ids), ids)
        cite_pairs = store.mirror.edge_pairs(camp.id, "cites")
        self.assertTrue(
            any(dst == "qledger:seed-carrier" for _src, dst in cite_pairs),
            cite_pairs,
        )
        # dm_event log row + projected event entity both present.
        self.assertTrue(store.mirror.event_ids(camp.id, type="quorum_move"))
        play_ids = store.mirror.play_event_entity_ids(camp.id)
        self.assertTrue(any(i.startswith("qev:") for i in play_ids), play_ids)
        acted = store.mirror.edge_pairs(camp.id, "acted")
        self.assertTrue(any(src == "pc" for src, _dst in acted), acted)
        in_pulse = store.mirror.edge_pairs(camp.id, "in_pulse")
        self.assertTrue(in_pulse, "expected in_pulse edges in mirror")

    def test_utterances_mirror_round_trip(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("q-utt")
        camp.utterances.append({
            "id": "utt1", "role": "player", "who": "pc",
            "text": "I Seal the Frame", "ts": "now",
        })
        sync_quorum(camp)
        store.save(camp)
        texts = store.mirror.utterance_texts(camp.id)
        self.assertTrue(any("Seal the Frame" in t for t in texts), texts)
        said = store.mirror.edge_pairs(camp.id, "said")
        self.assertTrue(any(src == "pc" for src, _dst in said), said)
        # SQLite reload keeps utterances for the next dual-write.
        loaded = store.load_campaign(camp.id)
        self.assertTrue(any("Seal the Frame" in (u.get("text") or "") for u in loaded.utterances))

    def test_remember_utterance_path_lands_in_mirror(self):
        """Direct equivalent of serve._remember_utterance without live STT."""
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("q-utt-hook")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        text = ground_utterance(camp, "Composer: propose the carrier claim")
        row = {
            "id": new_id("utt"),
            "role": "player",
            "who": "pc",
            "text": text[:2000],
            "ts": now(),
        }
        camp.utterances.append(row)
        sync_quorum(camp)
        store.mirror.record_utterance(camp.id, row)
        store.save(camp)
        texts = store.mirror.utterance_texts(camp.id)
        self.assertTrue(any("carrier claim" in t for t in texts), texts)
        said = store.mirror.edge_pairs(camp.id, "said")
        self.assertTrue(any(src == "pc" for src, _dst in said), said)
        # Engine path still projects protocol events independently.
        eng.quorum_move("pc", "propose", text="Mirrored after talk", cites=["seed-carrier"])
        self.assertTrue(store.mirror.event_ids(camp.id, type="quorum_move"))
        self.assertTrue(store.mirror.play_event_entity_ids(camp.id))


if __name__ == "__main__":
    unittest.main()
