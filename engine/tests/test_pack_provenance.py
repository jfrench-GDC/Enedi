"""P3: pack provenance ids stable across save/reopen; SQLite + mirror agree."""
from __future__ import annotations

import os
import tempfile
import unittest

from dmcore.engine import Engine
from dmcore.graph import protocol_pack, sync_quorum
from dmcore.mnestic_store import mnestic_available, open_mirror
from dmcore.scenario import load_scenario
from dmcore.state import StateStore, new_id, now
from tests._util import FakeRoller

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "..", "scenarios", "fixtures", "quorum_minimal.yaml")


def _prov_snapshot(pack: dict) -> dict:
    """Comparable provenance fingerprint (stable ids only)."""
    return {
        "ids": list(pack.get("ids") or []),
        "frame": [
            (r["id"], (r.get("provenance") or {}).get("node_id"))
            for r in pack.get("frame") or []
        ],
        "ledger": [
            (r["id"], (r.get("provenance") or {}).get("node_id"),
             (r.get("provenance") or {}).get("source"))
            for r in pack.get("ledger_cites") or []
        ],
        "events": [
            (
                r["id"],
                r.get("event_id"),
                (r.get("provenance") or {}).get("event_id"),
                (r.get("provenance") or {}).get("node_id"),
            )
            for r in pack.get("events") or []
        ],
        "utterances": [
            (
                r["id"],
                r.get("utterance_id"),
                (r.get("provenance") or {}).get("utterance_id"),
                (r.get("provenance") or {}).get("node_id"),
            )
            for r in pack.get("utterances") or []
        ],
        "entry_nodes": [
            (
                e.get("kind"),
                (e.get("provenance") or {}).get("node_id"),
                (e.get("provenance") or {}).get("event_id"),
                (e.get("provenance") or {}).get("utterance_id"),
            )
            for e in pack.get("entries") or []
            if e.get("kind") != "section"
        ],
    }


class TestPackProvenance(unittest.TestCase):
    def test_pack_rows_carry_stable_provenance_fields(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("prov-shape")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move(
            "pc", "propose",
            text="Carrier handshake holds",
            cites=["seed-carrier"],
            id="w-prov",
        )
        utt_id = new_id("utt")
        camp.utterances.append({
            "id": utt_id, "role": "player", "who": "pc",
            "text": "I Seal the Frame", "ts": now(),
        })
        sync_quorum(camp)
        store.save(camp)

        pack = protocol_pack(camp, "pc", mirror=None)
        self.assertTrue(pack["entries"], "expected line-aligned entries")
        self.assertTrue(pack["frame"])
        self.assertTrue(pack["events"])
        self.assertTrue(pack["utterances"])

        for row in pack["frame"]:
            prov = row["provenance"]
            self.assertEqual(prov["node_id"], row["id"])
            self.assertEqual(prov["campaign_id"], camp.id)
            self.assertEqual(prov["scenario_id"], camp.scenario_id)
            self.assertEqual(prov["source"], "engine")

        for row in pack["ledger_cites"]:
            prov = row["provenance"]
            self.assertEqual(prov["node_id"], row["id"])
            self.assertEqual(prov["source"], "scenario")

        for row in pack["events"]:
            prov = row["provenance"]
            self.assertEqual(prov["node_id"], row["id"])
            self.assertEqual(prov["event_id"], row["event_id"])
            self.assertTrue(row["event_id"], "event_id must be non-empty")
            self.assertTrue(row["id"].startswith("qev:"))
            self.assertEqual(prov["source"], "engine")

        for row in pack["utterances"]:
            prov = row["provenance"]
            self.assertEqual(prov["node_id"], row["id"])
            self.assertEqual(prov["utterance_id"], row["utterance_id"])
            self.assertEqual(prov["utterance_id"], utt_id)
            self.assertEqual(prov["source"], "speech")

        # Content entries cite the same node/event/utterance ids as structured rows.
        event_nodes = {r["id"] for r in pack["events"]}
        utt_nodes = {r["id"] for r in pack["utterances"]}
        for entry in pack["entries"]:
            if entry["kind"] == "event":
                self.assertIn(entry["provenance"]["node_id"], event_nodes)
                self.assertTrue(entry["provenance"]["event_id"])
            if entry["kind"] == "utterance":
                self.assertIn(entry["provenance"]["node_id"], utt_nodes)
                self.assertEqual(entry["provenance"]["utterance_id"], utt_id)

    def test_resume_pack_provenance_stable_across_reopen(self):
        with tempfile.TemporaryDirectory() as tmp:
            db = os.path.join(tmp, "prov.sqlite")
            store = StateStore(db)
            scenario = load_scenario(FIXTURE)
            camp = scenario.build_campaign("prov-resume")
            eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
            eng.quorum_move(
                "pc", "propose",
                text="Resume warrant",
                cites=["seed-carrier"],
                id="w-resume",
            )
            eng.quorum_move("pc", "seal")
            utt_id = "utt-resume-1"
            camp.utterances.append({
                "id": utt_id, "role": "player", "who": "pc",
                "text": "Sealed for resume", "ts": now(),
            })
            sync_quorum(camp)
            store.save(camp)

            before = protocol_pack(camp, "pc", mirror=None)
            snap = _prov_snapshot(before)
            self.assertIn("qwarrant:w-resume", before["ids"])
            self.assertTrue(any(e["event_id"] for e in before["events"]))
            self.assertTrue(
                any(u["utterance_id"] == utt_id for u in before["utterances"]),
            )
            cid = camp.id
            mpath = store.path + ".mnestic.db"
            had_mirror = bool(getattr(store.mirror, "ok", False))
            store.close()

            # Kill / reopen mid-session: fresh StateStore + sync projection.
            again = StateStore(db)
            try:
                loaded = again.load_campaign(cid)
                sync_quorum(loaded)
                after = protocol_pack(loaded, "pc", mirror=None)
                self.assertEqual(snap, _prov_snapshot(after))
                # Event / utterance / warrant ids identical byte-for-byte.
                self.assertEqual(
                    sorted(e["event_id"] for e in before["events"]),
                    sorted(e["event_id"] for e in after["events"]),
                )
                self.assertEqual(
                    sorted(u["utterance_id"] for u in before["utterances"]),
                    sorted(u["utterance_id"] for u in after["utterances"]),
                )
                self.assertEqual(
                    {w["id"] for w in before["frame"]},
                    {w["id"] for w in after["frame"]},
                )
            finally:
                again.close()

            if had_mirror and mnestic_available():
                mirror = open_mirror(mpath)
                try:
                    self.assertTrue(mirror.ok)
                    py_events = {e["event_id"] for e in before["events"] if e.get("event_id")}
                    mz_events = mirror.event_ids(cid, type="quorum_move")
                    self.assertTrue(py_events)
                    self.assertTrue(py_events <= mz_events, (py_events, mz_events))
                    py_play = {e["id"] for e in before["events"]}
                    mz_play = mirror.play_event_entity_ids(cid)
                    self.assertEqual(py_play, py_play & mz_play)
                    py_utts = {u["utterance_id"] for u in before["utterances"]}
                    mz_utts = mirror.utterance_ids(cid)
                    self.assertEqual(py_utts, py_utts & mz_utts)
                    py_warrants = {w["id"] for w in before["frame"]}
                    mz_warrants = mirror.entity_ids_by_kind(cid, "warrant")
                    self.assertTrue(py_warrants <= mz_warrants)
                finally:
                    mirror.close()


@unittest.skipUnless(mnestic_available(), "mnestic not installed")
class TestPackProvenanceMnestic(unittest.TestCase):
    def test_live_mirror_agrees_on_key_ids_after_save(self):
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        self.assertTrue(store.mirror.ok)
        camp = scenario.build_campaign("prov-mz")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move(
            "pc", "propose",
            text="Mirrored provenance",
            cites=["seed-carrier"],
            id="w-mz-prov",
        )
        utt_id = new_id("utt")
        camp.utterances.append({
            "id": utt_id, "role": "player", "who": "pc",
            "text": "Propose then mirror", "ts": now(),
        })
        sync_quorum(camp)
        store.save(camp)

        pack = protocol_pack(camp, "pc", mirror=store.mirror)
        event_ids = {e["event_id"] for e in pack["events"] if e.get("event_id")}
        self.assertTrue(event_ids <= store.mirror.event_ids(camp.id, type="quorum_move"))
        play_ids = {e["id"] for e in pack["events"]}
        self.assertTrue(play_ids <= store.mirror.play_event_entity_ids(camp.id))
        utt_ids = {u["utterance_id"] for u in pack["utterances"]}
        self.assertTrue(utt_ids <= store.mirror.utterance_ids(camp.id))
        frame_ids = {w["id"] for w in pack["frame"]}
        self.assertTrue(frame_ids <= store.mirror.frame_warrant_ids(camp.id))
        store.close()


if __name__ == "__main__":
    unittest.main()
