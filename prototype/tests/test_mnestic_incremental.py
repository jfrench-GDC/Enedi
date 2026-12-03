"""O-012: incremental Mnestic dual-write keeps warrants across propose → save → propose."""
from __future__ import annotations

import os
import tempfile
import unittest

from dmcore.engine import Engine
from dmcore.graph import protocol_pack, sync_quorum
from dmcore.mnestic_store import mnestic_available, open_mirror
from dmcore.scenario import load_scenario
from dmcore.state import StateStore
from tests._util import FakeRoller

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "..", "scenarios", "fixtures", "quorum_minimal.yaml")


@unittest.skipUnless(mnestic_available(), "mnestic not installed")
class TestMnesticIncremental(unittest.TestCase):
    def test_second_save_is_incremental_and_keeps_prior_warrants(self) -> None:
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        self.assertTrue(store.mirror.ok)
        camp = scenario.build_campaign("inc-warrants")
        eng = Engine(camp, store=store, roller=FakeRoller([6, 6]), persist=True)

        eng.quorum_move(
            "pc", "propose",
            text="First warrant holds",
            cites=["seed-carrier"],
            id="w-first",
        )
        # quorum_move → record_event._save + quorum_move._save: first replace, then incremental.
        self.assertGreaterEqual(store.mirror.replace_count, 1)
        self.assertEqual(store.mirror.last_sync_mode, "incremental")
        first_ids = store.mirror.entity_ids_by_kind(camp.id, "warrant")
        self.assertIn("qwarrant:w-first", first_ids)
        replaces_after_first = store.mirror.replace_count
        incr_after_first = store.mirror.incremental_count

        # Close pulse so a second propose is legal, then sync again.
        eng.quorum_move("pc", "pass")
        eng.quorum_move(
            "pc", "propose",
            text="Second warrant holds",
            cites=["seed-carrier"],
            id="w-second",
        )
        sync_quorum(camp)
        store.save(camp)
        self.assertEqual(store.mirror.last_sync_mode, "incremental")
        self.assertEqual(store.mirror.replace_count, replaces_after_first)
        self.assertGreater(store.mirror.incremental_count, incr_after_first)

        after_ids = store.mirror.entity_ids_by_kind(camp.id, "warrant")
        self.assertIn("qwarrant:w-first", after_ids)
        self.assertIn("qwarrant:w-second", after_ids)

        pack = protocol_pack(camp, "pc", mirror=store.mirror)
        pack_ids = {w["id"] for w in pack["frame"]}
        self.assertTrue(pack_ids)
        self.assertTrue(pack_ids <= after_ids)
        store.close()

    def test_force_replace_and_reopen_parity(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            db = os.path.join(tmp, "inc.sqlite")
            store = StateStore(db)
            scenario = load_scenario(FIXTURE)
            camp = scenario.build_campaign("inc-reopen")
            eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
            eng.quorum_move(
                "pc", "propose",
                text="Reopen warrant",
                cites=["seed-carrier"],
                id="w-reopen",
            )
            self.assertGreaterEqual(store.mirror.replace_count, 1)
            self.assertEqual(store.mirror.last_sync_mode, "incremental")

            mode = store.mirror.sync_campaign(camp)  # already present → incremental
            self.assertEqual(mode, "incremental")
            forced = store.mirror.sync_campaign(camp, force=True)
            self.assertEqual(forced, "replace")
            self.assertEqual(store.mirror.last_sync_mode, "replace")

            before = store.mirror.entity_ids_by_kind(camp.id, "warrant")
            self.assertIn("qwarrant:w-reopen", before)
            cid = camp.id
            mpath = store.path + ".mnestic.db"
            store.close()

            again = open_mirror(mpath)
            try:
                self.assertTrue(again.ok)
                after = again.entity_ids_by_kind(cid, "warrant")
                self.assertEqual(before, after)
            finally:
                again.close()

    def test_removed_entity_deleted_on_incremental(self) -> None:
        scenario = load_scenario(FIXTURE)
        store = StateStore(":memory:")
        camp = scenario.build_campaign("inc-delete")
        eng = Engine(camp, store=store, roller=FakeRoller([6]), persist=True)
        eng.quorum_move(
            "pc", "propose",
            text="Transient warrant",
            cites=["seed-carrier"],
            id="w-gone",
        )
        self.assertIn("qwarrant:w-gone", store.mirror.entity_ids_by_kind(camp.id, "warrant"))

        # Drop the projected warrant entity from the live campaign and re-sync.
        camp.entities.pop("qwarrant:w-gone", None)
        camp.edges = [
            e for e in camp.edges
            if e.src != "qwarrant:w-gone" and e.dst != "qwarrant:w-gone"
        ]
        mode = store.mirror.sync_campaign(camp)
        self.assertEqual(mode, "incremental")
        self.assertNotIn(
            "qwarrant:w-gone",
            store.mirror.entity_ids_by_kind(camp.id, "warrant"),
        )
        store.close()


if __name__ == "__main__":
    unittest.main()
