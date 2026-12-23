"""Native close releases the live SQLite handle.

Windows cannot delete a temp campaign file while NativeStore.close,
NativeArchive.close, or NativeGraphMirror.close is a no-op (WinError 32).
Close during an open write rolls that write back, so the campaign is not left
half-written. Committed rows survive close and reopen. A neighbour campaign
stays put.
"""
from __future__ import annotations

import json
import os
import sqlite3
from pathlib import Path
import tempfile
import unittest

import enedi_core


def _campaign(campaign_id: str, location: str) -> dict:
    return {
        "id": campaign_id,
        "scenario_id": "square",
        "ruleset": "harbour",
        "status": "active",
        "current_location": location,
        "entities": {
            "pc": {
                "id": "pc",
                "kind": "pc",
                "name": "Ada",
                "data": {"hp": 10, "location": location},
            }
        },
        "edges": [],
        "facts": [],
        "roll_log": [],
        "event_log": [],
    }


def _plan(digest: str) -> dict:
    return {
        "digest": digest,
        "plan": {
            "compiler": 1,
            "catalogue_digest": "cat",
            "document": {"procedures": []},
            "source": {},
            "operations": [],
            "digest": digest,
        },
    }


def _mirror_campaign(include_ally: bool) -> dict:
    entities = {
        "pc": {
            "id": "pc",
            "kind": "pc",
            "name": "Ada",
            "data": {"hp": 10, "location": "hall"},
        },
        "guide": {
            "id": "guide",
            "kind": "npc",
            "name": "Bo",
            "data": {"location": "hall"},
        },
    }
    if include_ally:
        entities["ally"] = {
            "id": "ally",
            "kind": "npc",
            "name": "Cy",
            "data": {"location": "hall"},
        }
    return {
        "id": "played",
        "current_location": "hall",
        "entities": entities,
        "edges": [],
        "facts": [],
        "event_log": [],
        "utterances": [],
    }


def _remove_sqlite(path: str) -> None:
    for suffix in ("", "-wal", "-shm"):
        candidate = path + suffix
        if os.path.exists(candidate):
            os.remove(candidate)


class NativeCloseReleasesSqlite(unittest.TestCase):
    def test_native_store_close_releases_the_file_and_rolls_back_an_open_write(self):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "campaign.sqlite")
            store = enedi_core.NativeStore(path)
            store.save_snapshot(json.dumps(_campaign("played", "square")))
            store.save_snapshot(json.dumps(_campaign("other", "gate")))
            store.begin_immediate()
            store.save_snapshot(json.dumps(_campaign("played", "cellar")))
            store.close()
            store.close()
            with self.assertRaises(Exception) as raised:
                store.path()
            self.assertIn("closed", str(raised.exception).lower())

            reopened = enedi_core.NativeStore(path)
            played = json.loads(reopened.load_snapshot("played"))
            other = json.loads(reopened.load_snapshot("other"))
            self.assertEqual(played["current_location"], "square")
            self.assertEqual(other["current_location"], "gate")
            self.assertEqual(played["entities"]["pc"]["data"]["hp"], 10)
            reopened.close()
            _remove_sqlite(path)

    def test_a_closed_state_store_connection_matches_sqlite_programming_error(self):
        """sqlite3 raises ProgrammingError on a closed connection; teardown relies on that."""
        from dmcore.state import StateStore

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "campaign.sqlite")
            store = StateStore(path, enable_mirror=False)
            store.close()
            with self.assertRaises(sqlite3.ProgrammingError):
                store.conn.execute("SELECT 1")
            store.close()
            _remove_sqlite(path)

    def test_native_archive_close_releases_the_file_and_rolls_back_an_open_write(self):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "archive.sqlite")
            archive = enedi_core.NativeArchive(path)
            archive.put_plan(json.dumps(_plan("plan-kept")))
            archive.begin_immediate()
            archive.put_plan(json.dumps(_plan("plan-open")))
            archive.close()
            archive.close()
            with self.assertRaises(Exception) as raised:
                archive.path()
            self.assertIn("closed", str(raised.exception).lower())

            reopened = enedi_core.NativeArchive(path)
            kept = json.loads(reopened.plan_document("plan-kept"))
            opened = json.loads(reopened.plan_document("plan-open"))
            self.assertEqual(kept["procedures"], [])
            self.assertIsNone(opened)
            reopened.close()
            _remove_sqlite(path)

    def test_native_graph_mirror_close_releases_the_sidecar_and_keeps_the_sync(self):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "campaign.sqlite.mnestic.db")
            mirror = enedi_core.NativeGraphMirror(path)
            mirror.replace_campaign(json.dumps(_mirror_campaign(True)))
            self.assertIn("ally", mirror.entity_ids_by_kind("played", "npc"))
            mirror.close()
            mirror.close()
            with self.assertRaises(Exception) as raised:
                mirror.entity_ids_by_kind("played", "npc")
            self.assertIn("closed", str(raised.exception).lower())

            reopened = enedi_core.NativeGraphMirror(path)
            npcs = reopened.entity_ids_by_kind("played", "npc")
            self.assertIn("ally", npcs)
            self.assertIn("guide", npcs)
            reopened.close()
            _remove_sqlite(path)


class NativeCloseTests(unittest.TestCase):
    def test_close_releases_the_campaign_file(self):
        """Windows refuses to delete a SQLite file while the native handle is open."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        path = str(Path(folder.name) / "campaign.sqlite")

        store = enedi_core.NativeStore(path)
        store.execute("SELECT 1", "[]")
        store.close()
        store.close()
        with self.assertRaises(Exception) as caught:
            store.execute("SELECT 1", "[]")
        self.assertIn("closed", str(caught.exception).lower())

        archive = enedi_core.NativeArchive(path)
        archive.counts()
        archive.close()
        with self.assertRaises(Exception) as archive_caught:
            archive.counts()
        self.assertIn("closed", str(archive_caught.exception).lower())

        mirror_path = str(Path(folder.name) / "campaign.graph.sqlite")
        mirror = enedi_core.NativeGraphMirror(mirror_path)
        mirror.evidence("camp", "pc")
        mirror.close()
        with self.assertRaises(Exception) as mirror_caught:
            mirror.evidence("camp", "pc")
        self.assertIn("closed", str(mirror_caught.exception).lower())

        Path(path).unlink()
        Path(mirror_path).unlink()
        self.assertFalse(Path(path).exists())
        self.assertFalse(Path(mirror_path).exists())


if __name__ == "__main__":
    unittest.main()
