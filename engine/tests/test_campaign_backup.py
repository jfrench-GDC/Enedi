"""P3 / O-012: desktop campaign backup → mutate → restore; provenance + mirror agree."""
from __future__ import annotations

import os
import tempfile
import unittest

from dmcore.engine import Engine
from dmcore.graph import protocol_pack, sync_quorum
from dmcore.mnestic_store import mnestic_available, open_mirror
from dmcore.scenario import load_scenario
from dmcore.state import (
    SCHEMA_VERSION,
    StateStore,
    backup_campaign_files,
    mirror_sidecar_path,
    restore_campaign_files,
)
from tests._util import FakeRoller
from tests.test_pack_provenance import _prov_snapshot

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "..", "scenarios", "fixtures", "quorum_minimal.yaml")


def _entity_fingerprint(camp) -> dict:
    return {
        eid: (e.kind, e.name, dict(e.data))
        for eid, e in sorted(camp.entities.items())
    }


class TestCampaignBackup(unittest.TestCase):
    def test_schema_version_stamped_on_open(self):
        with tempfile.TemporaryDirectory() as tmp:
            db = os.path.join(tmp, "schema.sqlite")
            store = StateStore(db)
            try:
                self.assertEqual(store.schema_version(), SCHEMA_VERSION)
                self.assertGreaterEqual(SCHEMA_VERSION, 1)
            finally:
                store.close()
            again = StateStore(db)
            try:
                self.assertEqual(again.schema_version(), SCHEMA_VERSION)
            finally:
                again.close()

    def test_backup_restore_preserves_pack_provenance_and_entities(self):
        with tempfile.TemporaryDirectory() as tmp:
            live = os.path.join(tmp, "live.sqlite")
            backup_dir = os.path.join(tmp, "backup")
            store = StateStore(live)
            scenario = load_scenario(FIXTURE)
            camp = scenario.build_campaign("bak-resume")
            eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
            eng.quorum_move(
                "pc", "propose",
                text="Backup warrant",
                cites=["seed-carrier"],
                id="w-backup",
            )
            eng.quorum_move("pc", "seal")
            utt_id = "utt-backup-1"
            camp.utterances.append({
                "id": utt_id, "role": "player", "who": "pc",
                "text": "Sealed before backup", "ts": "2026-12-03T00:00:00Z",
            })
            sync_quorum(camp)
            store.save(camp)

            before_pack = protocol_pack(camp, "pc", mirror=None)
            before_prov = _prov_snapshot(before_pack)
            before_entities = _entity_fingerprint(camp)
            cid = camp.id
            self.assertIn("qwarrant:w-backup", before_pack["ids"])
            self.assertTrue(any(u["utterance_id"] == utt_id for u in before_pack["utterances"]))
            self.assertEqual(store.schema_version(), SCHEMA_VERSION)

            meta = store.backup(backup_dir)
            self.assertEqual(meta["schema_version"], SCHEMA_VERSION)
            self.assertTrue(os.path.exists(meta["sqlite"]))
            had_mirror = bool(getattr(store.mirror, "ok", False))
            if had_mirror:
                self.assertTrue(meta["mnestic"] and os.path.exists(meta["mnestic"]))
            store.close()

            # Mutate / delete the live store so restore is the only recovery path.
            for path in (live, mirror_sidecar_path(live)):
                if not path:
                    continue
                for suffix in ("", "-wal", "-shm"):
                    side = path + suffix
                    if os.path.exists(side):
                        os.remove(side)

            restored_paths = restore_campaign_files(backup_dir, live)
            self.assertEqual(restored_paths["sqlite"], live)
            again = StateStore(live)
            try:
                self.assertEqual(again.schema_version(), SCHEMA_VERSION)
                loaded = again.load_campaign(cid)
                sync_quorum(loaded)
                after_pack = protocol_pack(loaded, "pc", mirror=None)
                self.assertEqual(before_prov, _prov_snapshot(after_pack))
                self.assertEqual(before_entities, _entity_fingerprint(loaded))
                self.assertEqual(
                    sorted(e["event_id"] for e in before_pack["events"]),
                    sorted(e["event_id"] for e in after_pack["events"]),
                )
                self.assertEqual(
                    sorted(u["utterance_id"] for u in before_pack["utterances"]),
                    sorted(u["utterance_id"] for u in after_pack["utterances"]),
                )
                self.assertEqual(
                    {w["id"] for w in before_pack["frame"]},
                    {w["id"] for w in after_pack["frame"]},
                )
            finally:
                again.close()

            if had_mirror and mnestic_available():
                mpath = restored_paths["mnestic"] or mirror_sidecar_path(live)
                self.assertTrue(mpath and os.path.exists(mpath))
                mirror = open_mirror(mpath)
                try:
                    self.assertTrue(mirror.ok)
                    py_events = {
                        e["event_id"] for e in before_pack["events"] if e.get("event_id")
                    }
                    mz_events = mirror.event_ids(cid, type="quorum_move")
                    self.assertTrue(py_events)
                    self.assertTrue(py_events <= mz_events, (py_events, mz_events))
                    py_play = {e["id"] for e in before_pack["events"]}
                    mz_play = mirror.play_event_entity_ids(cid)
                    self.assertEqual(py_play, py_play & mz_play)
                    py_utts = {u["utterance_id"] for u in before_pack["utterances"]}
                    mz_utts = mirror.utterance_ids(cid)
                    self.assertEqual(py_utts, py_utts & mz_utts)
                    py_warrants = {w["id"] for w in before_pack["frame"]}
                    mz_warrants = mirror.entity_ids_by_kind(cid, "warrant")
                    self.assertTrue(py_warrants <= mz_warrants)
                finally:
                    mirror.close()

    def test_restore_from_backup_opens_store(self):
        with tempfile.TemporaryDirectory() as tmp:
            live = os.path.join(tmp, "api.sqlite")
            backup_dir = os.path.join(tmp, "bak")
            store = StateStore(live)
            scenario = load_scenario(FIXTURE)
            camp = scenario.build_campaign("bak-api")
            eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
            eng.quorum_move(
                "pc", "propose",
                text="API backup",
                cites=["seed-carrier"],
                id="w-api",
            )
            store.save(camp)
            cid = camp.id
            store.backup(backup_dir)
            store.close()

            # Corrupt live DB then recover via class helper.
            with open(live, "wb") as fh:
                fh.write(b"not-a-sqlite-database")
            recovered = StateStore.restore_from_backup(backup_dir, live)
            try:
                loaded = recovered.load_campaign(cid)
                self.assertIn("qwarrant:w-api", protocol_pack(loaded, "pc")["ids"])
                self.assertEqual(recovered.schema_version(), SCHEMA_VERSION)
            finally:
                recovered.close()

    def test_backup_without_open_connection_copies_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            live = os.path.join(tmp, "closed.sqlite")
            backup_dir = os.path.join(tmp, "closed-bak")
            store = StateStore(live)
            scenario = load_scenario(FIXTURE)
            camp = scenario.build_campaign("bak-closed")
            Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
            store.save(camp)
            store.close()

            meta = backup_campaign_files(live, backup_dir)
            self.assertTrue(os.path.exists(meta["sqlite"]))
            self.assertEqual(meta["schema_version"], SCHEMA_VERSION)


if __name__ == "__main__":
    unittest.main()
