"""P0 graph spine: Quorum Frame/Ledger projection + utterance memory."""
from __future__ import annotations

import os
import unittest

from dmcore.engine import Engine
from dmcore.graph import sync_quorum
from dmcore.mnestic_store import mnestic_available
from dmcore.scenario import load_scenario
from dmcore.state import StateStore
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


@unittest.skipUnless(mnestic_available(), "mnestic not installed")
class TestQuorumMnesticMirror(unittest.TestCase):
    def test_mirror_sees_warrants_after_save(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        self.assertTrue(store.mirror.ok)
        camp = scenario.build_campaign("q-mz")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move("pc", "propose", text="Mirrored warrant", cites=["seed-carrier"])
        ids = store.mirror.quorum_warrant_ids(camp.id)
        self.assertTrue(any(i.startswith("qwarrant:") for i in ids), ids)

    def test_utterances_mirror(self):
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


if __name__ == "__main__":
    unittest.main()
