"""P0/P1 graph spine: Quorum projection, utterance stubs, protocol packs."""
from __future__ import annotations

import os
import unittest

from dmcore.engine import Engine
from dmcore.graph import describe, ground_utterance, protocol_pack, sync_quorum
from dmcore.mnestic_store import mnestic_available
from dmcore.scenario import load_scenario
from dmcore.state import Entity, StateStore, new_id, now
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
        # Allowed protocol jargon (no unreached object names) survives grounding.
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


class TestProtocolPack(unittest.TestCase):
    """P1: Frame/Ledger/seal slice + last-N quorum_move events; omit non-Frame."""

    def _engine(self, cid: str):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign(cid)
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        return eng, camp, store

    def test_propose_cite_seal_pack_has_frame_ledger_seal_and_events(self):
        eng, camp, _store = self._engine("q-pack")
        eng.quorum_move(
            "pc", "propose",
            text="Carrier handshake holds",
            cites=["seed-carrier"],
            id="w-carrier",
        )
        eng.quorum_move("pc", "cite", warrant="w-carrier", cites=["seed-carrier"])
        eng.quorum_move("pc", "seal")

        pack = protocol_pack(camp, "pc", mirror=None)
        frame_ids = {w["id"] for w in pack["frame"]}
        self.assertIn("qwarrant:w-carrier", frame_ids)
        self.assertTrue(
            any(r["id"] == "qledger:seed-carrier" for r in pack["ledger_cites"]),
            pack["ledger_cites"],
        )
        self.assertTrue(pack["seals"], pack["seals"])
        self.assertTrue(any(s["actor"] == "pc" for s in pack["seals"]))
        moves = {e["move"] for e in pack["events"]}
        self.assertIn("propose", moves)
        self.assertIn("seal", moves)
        blob = "\n".join(pack["lines"])
        self.assertIn("Quorum Frame", blob)
        self.assertIn("Cite closure", blob)
        self.assertIn("Seals:", blob)
        self.assertIn("Recent protocol events", blob)
        # describe() wires the pack into the GM evidence path.
        desc = "\n".join(describe(camp, "pc", mirror=None))
        self.assertIn("Quorum Frame", desc)
        self.assertIn("qwarrant:w-carrier", desc)

    def test_pack_omits_non_frame_warrants(self):
        eng, camp, _store = self._engine("q-pack-omit")
        eng.quorum_move(
            "pc", "propose",
            text="On the Frame",
            cites=["seed-carrier"],
            id="w-live",
        )
        # Phantom warrant entity with no on_frame edge — must not appear as Frame.
        camp.entities["qwarrant:phantom"] = Entity(
            id="qwarrant:phantom",
            kind="warrant",
            name="Off-frame phantom",
            data={
                "warrant_id": "phantom",
                "text": "SECRET OFF FRAME CLAIM",
                "cites": ["seed-carrier"],
                "gap": False,
                "author": "pc",
            },
        )
        pack = protocol_pack(camp, "pc", mirror=None)
        frame_ids = {w["id"] for w in pack["frame"]}
        self.assertIn("qwarrant:w-live", frame_ids)
        self.assertNotIn("qwarrant:phantom", frame_ids)
        blob = "\n".join(pack["lines"])
        self.assertNotIn("SECRET OFF FRAME CLAIM", blob)
        self.assertNotIn("qwarrant:phantom", blob)

        # Strike removes a Frame warrant; pack must drop it.
        eng.quorum_move("pc", "revise", warrant="w-live", strike=True)
        pack2 = protocol_pack(camp, "pc", mirror=None)
        self.assertFalse(any(w["id"] == "qwarrant:w-live" for w in pack2["frame"]))
        self.assertNotIn("On the Frame", "\n".join(pack2["lines"]))

    def test_pack_python_fallback_without_mirror(self):
        eng, camp, _store = self._engine("q-pack-fallback")
        eng.quorum_move("pc", "propose", text="Fallback warrant", cites=["seed-carrier"])
        pack = protocol_pack(camp, "pc", mirror=None)
        self.assertTrue(pack["frame"])
        self.assertTrue(pack["events"])


@unittest.skipUnless(mnestic_available(), "mnestic not installed")
class TestProtocolPackMnestic(unittest.TestCase):
    def test_mirror_frame_warrant_ids_and_pack_intersect(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("q-pack-mz")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move(
            "pc", "propose",
            text="Mirrored Frame claim",
            cites=["seed-carrier"],
            id="w-mz",
        )
        eng.quorum_move("pc", "seal")
        self.assertTrue(store.mirror.ok)
        frame = store.mirror.frame_warrant_ids(camp.id)
        self.assertIn("qwarrant:w-mz", frame)
        # Off-frame phantom must not appear in mirror Frame ids.
        camp.entities["qwarrant:ghost"] = Entity(
            id="qwarrant:ghost", kind="warrant", name="ghost",
            data={"warrant_id": "ghost", "text": "GHOST", "cites": [], "gap": True},
        )
        store.save(camp)
        frame2 = store.mirror.frame_warrant_ids(camp.id)
        self.assertNotIn("qwarrant:ghost", frame2)
        pack = protocol_pack(camp, "pc", mirror=store.mirror)
        self.assertTrue(any(w["id"] == "qwarrant:w-mz" for w in pack["frame"]))
        self.assertFalse(any(w["id"] == "qwarrant:ghost" for w in pack["frame"]))
        self.assertTrue(store.mirror.protocol_event_entity_ids(camp.id))


if __name__ == "__main__":
    unittest.main()
