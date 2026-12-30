"""M3 persistence: Rust owns path-based store/Archive; host keeps one writer.

Requirement 26: Reduce Python gameplay integration to a thin host adapter.
Requirement 28: Consolidate saving, loading, importing, migration and version handling.
"""
from __future__ import annotations

import json
import os
import resource
import signal
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge
from dmcore.runtime import Archive
from dmcore.state import SCHEMA_VERSION, Campaign, Entity, Fact, StateStore, _RustConn


class M3PersistenceHost(unittest.TestCase):
    def test_file_backed_versions_and_archive_commit_through_rust(self):
        """28. Save, load, migrate, and content versions go through the Rust store and Archive."""
        self.assertTrue(core_bridge.rust_available())
        self.assertTrue(hasattr(__import__("enedi_core"), "store_upsert_scenario_version"))
        self.assertTrue(hasattr(__import__("enedi_core"), "archive_commit_turn"))
        self.assertTrue(hasattr(__import__("enedi_core"), "replay_traverse"))

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "campaign.sqlite")
            # Seed schema via the host, then close so Rust is the only writer.
            seed = StateStore(path, enable_mirror=False)
            seed.close()

            document = {"id": "square", "title": "Square", "rooms": [{"id": "square"}]}
            revision = core_bridge.store_upsert_scenario_version(
                path, "square", document, source="save",
            )
            loaded = core_bridge.store_load_scenario_version(path, revision)
            self.assertIsNotNone(loaded)
            self.assertEqual(loaded["document"]["id"], "square")
            self.assertEqual(core_bridge.store_content_revision(document), revision)
            self.assertEqual(StateStore.content_revision(document), revision)

            archive_path = os.path.join(folder, "archive.sqlite")
            published = {
                "digest": "plan-28",
                "plan": {
                    "compiler": 1,
                    "catalogue_digest": "cat",
                    "document": {"procedures": []},
                    "source": {},
                    "operations": [],
                    "digest": "plan-28",
                },
            }
            core_bridge.archive_put_plan(archive_path, published)
            self.assertEqual(
                core_bridge.archive_plan_document(archive_path, "plan-28")["procedures"],
                [],
            )
            core_bridge.archive_commit_turn(
                archive_path,
                "camp",
                {
                    "digest": "plan-28",
                    "sequence": 1,
                    "phase": "completed",
                    "session": {"frames": []},
                    "random_state": {"seed": 1},
                    "budgets": {},
                    "executor": "rust",
                },
                {
                    "command_id": "cmd-28",
                    "kind": "start",
                    "request": "digest-28",
                    "stored": {"ok": True},
                    "receipt": "cmd-28",
                },
                [{"visibility": "public", "type": "note"}],
            )
            self.assertEqual(core_bridge.archive_session(archive_path, "camp")["executor"], "rust")
            self.assertEqual(
                core_bridge.archive_command(archive_path, "camp", "cmd-28")["receipt"],
                "cmd-28",
            )
            self.assertEqual(core_bridge.archive_counts(archive_path)["commands"], 1)

    def test_the_host_adapts_rust_persistence_without_owning_sql_writes(self):
        """26. File-backed scenario versions and seated command identity adapt through Rust."""
        self.assertTrue(core_bridge.persistence_available("/tmp/enedi-m3-probe.sqlite"))
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "adapt.sqlite")
            seed = StateStore(path, enable_mirror=False)
            campaign = Campaign(
                id="camp",
                scenario_id="square",
                ruleset="ember-lite",
                current_location="square",
            )
            campaign.entities["pc"] = Entity(
                id="pc", kind="pc", name="Ada", data={"hp": 10, "max_hp": 10},
            )
            seed.save(campaign)
            seed.close()

            core_bridge.store_remember_seated_command(
                path, "camp", "cmd-26", "play", "digest-26",
                {"ok": True, "status": "completed"},
            )
            via_rust = core_bridge.store_seated_command(path, "camp", "cmd-26")
            self.assertEqual(via_rust["digest"], "digest-26")
            self.assertEqual(via_rust["result"]["status"], "completed")

            # Host reopens on the same file and reads the Rust-written row.
            host = StateStore(path, enable_mirror=False)
            self.addCleanup(host.close)
            stored = host.seated_command("camp", "cmd-26")
            self.assertEqual(stored["digest"], "digest-26")

            steps = [{
                "seq": 1,
                "spec": {"type": "kernel_action", "action": "search"},
                "expect_ok": True,
                "error": None,
                "succeeded_unexpectedly": False,
                "seated": False,
                "actual": None,
                "recorded": None,
            }]
            verdict = core_bridge.replay_traverse(steps, {
                "final_location": "square",
                "expected_location": "square",
                "status": "active",
                "seated": False,
                "actual": None,
                "recorded": None,
            })
            self.assertTrue(verdict["ok"])
            self.assertEqual(verdict["divergences"], [])


class M3CompatibilityDepth(unittest.TestCase):
    def test_a_replaced_profile_backup_keeps_private_knowledge_rng_and_transcript(self):
        """Deleted authoring stays out of the recovered campaign copy."""
        with tempfile.TemporaryDirectory() as folder:
            live_path = os.path.join(folder, "live.sqlite")
            copy_path = os.path.join(folder, "copy.sqlite")
            backup_dir = os.path.join(folder, "backup")
            profile_path = os.path.join(folder, "profile.json")
            with open(profile_path, "w", encoding="utf-8") as handle:
                json.dump({"id": "ember-lite", "title": "Live profile"}, handle)

            store = StateStore(live_path, enable_mirror=False)
            campaign = Campaign(
                id="played",
                scenario_id="square",
                ruleset="ember-lite",
                current_location="square",
            )
            campaign.entities["pc"] = Entity(
                id="pc", kind="pc", name="Ada", data={"hp": 9, "max_hp": 12},
            )
            campaign.facts.append(Fact(
                id="secret",
                kind="gm_secret",
                text="Private map",
                known_by=["pc"],
            ))
            campaign.procedure_state = {
                "pending": {"decision": "d1", "name": "search", "actor": "pc"},
                "offers": {"pc": {"waiting": "", "actions": [{"id": "search-1"}]}},
            }
            campaign.roller_state = {"seed": 7, "version": 3, "state": [4], "gauss": None}
            store.create_campaign(campaign, transcript="Ada searches the square.")
            store.backup(backup_dir)
            store.close()

            os.remove(profile_path)
            with open(profile_path, "w", encoding="utf-8") as handle:
                json.dump({"id": "ember-lite", "title": "Replaced profile"}, handle)

            live = StateStore(live_path, enable_mirror=False)
            self.addCleanup(live.close)
            mutated = live.load_campaign("played")
            mutated.entities["pc"].data["hp"] = 1
            mutated.roller_state = {"seed": 99, "version": 3, "state": [1], "gauss": None}
            mutated.procedure_state = {}
            live.save(mutated)
            live.save_transcript("played", "Live mutate after backup.")

            restored = StateStore.restore_from_backup(
                backup_dir, copy_path, enable_mirror=False,
            )
            self.addCleanup(restored.close)
            copy = restored.load_campaign("played")
            self.assertEqual(copy.entities["pc"].hp, 9)
            self.assertEqual(copy.roller_state["seed"], 7)
            self.assertEqual(copy.procedure_state["pending"]["decision"], "d1")
            self.assertEqual(
                copy.procedure_state["offers"]["pc"]["actions"][0]["id"],
                "search-1",
            )
            self.assertEqual(
                [(fact.id, sorted(fact.known_by)) for fact in copy.facts],
                [("secret", ["pc"])],
            )
            transcript = restored.conn.execute(
                "SELECT contents FROM table_transcripts WHERE campaign_id=?",
                ("played",),
            ).fetchone()
            self.assertIsNotNone(transcript)
            self.assertEqual(transcript["contents"], "Ada searches the square.")
            self.assertEqual(live.load_campaign("played").entities["pc"].hp, 1)
            self.assertEqual(live.load_campaign("played").roller_state["seed"], 99)


def _played(campaign_id: str = "played", hp: int = 10) -> Campaign:
    campaign = Campaign(
        id=campaign_id,
        scenario_id="square",
        ruleset="ember-lite",
        current_location="square",
    )
    campaign.entities["pc"] = Entity(
        id="pc", kind="pc", name="Ada", data={"hp": hp, "max_hp": 12},
    )
    campaign.entities["ally"] = Entity(
        id="ally", kind="npc", name="Bo", data={"hp": 8, "max_hp": 8},
    )
    campaign.facts.append(Fact(
        id="secret",
        kind="gm_secret",
        text="Private map",
        known_by=["pc"],
    ))
    campaign.roller_state = {"seed": 7, "version": 3, "state": [4], "gauss": None}
    return campaign


@contextmanager
def _disk_write_limit(path: str):
    """Refuse further file growth so the next SQLite write fails for real."""
    soft, hard = resource.getrlimit(resource.RLIMIT_FSIZE)
    wal = path + "-wal"
    limit = os.path.getsize(wal) if os.path.exists(wal) else os.path.getsize(path)
    resource.setrlimit(resource.RLIMIT_FSIZE, (limit, hard))
    try:
        yield
    finally:
        resource.setrlimit(resource.RLIMIT_FSIZE, (soft, hard))


class M3LiveHostPersistence(unittest.TestCase):
    def test_live_host_saves_and_reopens_without_python_sql_writers(self):
        """26. Live save and reopen stay on the Rust connection with Python writers disabled."""
        self.assertTrue(core_bridge.rust_available())
        writes = []

        def refuse_python_sqlite(*_args, **_kwargs):
            raise AssertionError("Python sqlite3.connect is disabled for live campaign persistence")

        original_execute = _RustConn.execute

        def guarded_execute(self, sql, params=()):
            head = str(sql).lstrip().split(None, 1)[0].upper()
            if head in {"INSERT", "UPDATE", "DELETE", "REPLACE", "ALTER", "CREATE", "DROP"}:
                writes.append(sql)
                raise AssertionError(f"Python SQL writer is disabled: {sql}")
            return original_execute(self, sql, params)

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            with patch("sqlite3.connect", side_effect=refuse_python_sqlite), patch.object(
                _RustConn, "execute", guarded_execute,
            ):
                store = StateStore(path, enable_mirror=False)
                self.assertIsNotNone(store._native)
                campaign = _played()
                store.create_campaign(campaign, transcript="Ada searches the square.")
                revision = store.upsert_scenario_version(
                    "square", {"id": "square", "title": "Square"}, source="save",
                )
                store.append_action(
                    "played",
                    {"type": "kernel_action", "action": "search"},
                    receipt={"id": "rcpt-live"},
                )
                store.close()

                reopened = StateStore(path, enable_mirror=False)
                loaded = reopened.load_campaign("played")
                self.assertEqual(loaded.entities["pc"].hp, 10)
                self.assertEqual(loaded.roller_state["seed"], 7)
                self.assertEqual(reopened.read_transcript("played"), "Ada searches the square.")
                self.assertEqual(
                    reopened.load_scenario_version(revision)["document"]["id"],
                    "square",
                )
                self.assertEqual(reopened.load_action_log("played")[0]["receipt"]["id"], "rcpt-live")
                archive = Archive.on(reopened.conn)
                published = {
                    "digest": "plan-live",
                    "plan": {
                        "compiler": 1,
                        "catalogue_digest": "cat",
                        "document": {"procedures": []},
                        "source": {},
                        "operations": [],
                        "digest": "plan-live",
                    },
                }
                archive.put_plan(published)
                archive.commit_turn(
                    "played",
                    {
                        "digest": "plan-live",
                        "sequence": 1,
                        "phase": "completed",
                        "session": {"frames": []},
                        "random_state": {"seed": 1},
                        "budgets": {},
                        "executor": "rust",
                    },
                    {
                        "command_id": "cmd-live",
                        "kind": "start",
                        "request": "digest-live",
                        "stored": {"ok": True},
                        "receipt": "cmd-live",
                    },
                    [{"visibility": "public", "type": "note"}],
                )
                self.assertEqual(archive.session("played")["executor"], "rust")
                self.assertEqual(archive.command("played", "cmd-live")["receipt"], "cmd-live")
                reopened.close()
            self.assertEqual(writes, [])

    def test_live_save_drops_removed_graph_rows_and_keeps_the_other_campaign(self):
        """26. A live save deletes removed entities and facts. Another campaign stays put."""
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "graph.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            played = _played()
            other = _played("other", hp=4)
            store.save(played)
            store.save(other)
            played.entities.pop("ally")
            played.facts.clear()
            store.save(played)
            store.close()

            reopened = StateStore(path, enable_mirror=False)
            self.addCleanup(reopened.close)
            kept = reopened.load_campaign("played")
            self.assertEqual(sorted(kept.entities), ["pc"])
            self.assertEqual(kept.facts, [])
            neighbour = reopened.load_campaign("other")
            self.assertEqual(sorted(neighbour.entities), ["ally", "pc"])
            self.assertEqual([fact.id for fact in neighbour.facts], ["secret"])

    def test_live_host_migrates_an_older_file_and_missing_columns(self):
        """28. Live open migrates a v1 file and restores missing action and roller columns."""
        with tempfile.TemporaryDirectory() as folder:
            v1_path = os.path.join(folder, "v1.sqlite")
            old = sqlite3.connect(v1_path)
            old.executescript(
                """
                PRAGMA user_version=1;
                CREATE TABLE campaigns (
                    id TEXT PRIMARY KEY, scenario_id TEXT NOT NULL, ruleset TEXT NOT NULL,
                    status TEXT NOT NULL DEFAULT 'active', created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL, current_location TEXT,
                    objectives TEXT NOT NULL DEFAULT '{}'
                );
                INSERT INTO campaigns (id, scenario_id, ruleset, created_at, updated_at, current_location)
                VALUES ('legacy', 'square', 'ember-lite', '2020', '2020', 'square');
                """
            )
            old.close()
            migrated = StateStore(v1_path, enable_mirror=False)
            self.addCleanup(migrated.close)
            self.assertEqual(migrated.schema_version(), SCHEMA_VERSION)
            loaded = migrated.load_campaign("legacy")
            self.assertEqual(loaded.current_location, "square")
            loaded.roller_state = {"seed": 3, "version": 3, "state": [1], "gauss": None}
            migrated.save(loaded)
            migrated.append_action("legacy", {"type": "kernel_action", "action": "search"})
            self.assertEqual(migrated.load_campaign("legacy").roller_state["seed"], 3)
            self.assertEqual(len(migrated.load_action_log("legacy")), 1)

            missing_path = os.path.join(folder, "missing.sqlite")
            seed = StateStore(missing_path, enable_mirror=False)
            seed.save(_played("kept"))
            seed.close()
            stripped = sqlite3.connect(missing_path)
            stripped.execute("ALTER TABLE campaigns DROP COLUMN roller_state")
            stripped.execute("CREATE TABLE action_log_old AS SELECT campaign_id, seq, ts, spec, ok, error, chooser FROM action_log")
            stripped.execute("DROP TABLE action_log")
            stripped.execute("ALTER TABLE action_log_old RENAME TO action_log")
            stripped.commit()
            stripped.close()

            repaired = StateStore(missing_path, enable_mirror=False)
            self.addCleanup(repaired.close)
            kept = repaired.load_campaign("kept")
            kept.roller_state = {"seed": 11, "version": 3, "state": [2], "gauss": None}
            repaired.save(kept)
            repaired.append_action(
                "kept",
                {"type": "kernel_action", "action": "search"},
                state={"hp": 10},
                receipt={"id": "rcpt-missing"},
            )
            self.assertEqual(repaired.load_campaign("kept").roller_state["seed"], 11)
            self.assertEqual(repaired.load_action_log("kept")[0]["receipt"]["id"], "rcpt-missing")

    def test_backup_does_not_commit_an_open_turn(self):
        """28. Backup copies the last committed campaign and leaves an open turn uncommitted."""
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            backup_dir = os.path.join(folder, "backup")
            copy_path = os.path.join(folder, "copy.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.save(_played(hp=10))
            with self.assertRaises(RuntimeError):
                with store.transaction():
                    mutated = store.load_campaign("played")
                    mutated.entities["pc"].data["hp"] = 1
                    store.save(mutated)
                    store.backup(backup_dir)
                    raise RuntimeError("rollback open turn")
            self.assertEqual(store.load_campaign("played").entities["pc"].hp, 10)

            restored = StateStore.restore_from_backup(
                backup_dir, copy_path, enable_mirror=False,
            )
            self.addCleanup(restored.close)
            self.assertEqual(restored.load_campaign("played").entities["pc"].hp, 10)


class M3LiveTableLog(unittest.TestCase):
    def test_a_long_live_game_keeps_each_logged_step_small_and_replays(self) -> None:
        """Each row holds only its own rolls. The replay close compares them all."""
        from dmcore.playtest_stats import replay_playthrough
        from dmcore.serve import App, build_app

        scenario = Path(__file__).resolve().parent / "python_games" / "scenarios" / "ember_hollow.yaml"
        with tempfile.TemporaryDirectory() as folder:
            app = build_app(
                str(scenario), db=os.path.join(folder, "t.sqlite"), campaign_id="long",
                seed=7, token="host", manual=True, reset=True,
            )
            self.addCleanup(app.store.close)
            for turn in range(24):
                for body in (
                    {"type": "check", "ability": "WIS", "dc": 10, "purpose": "look",
                     "command_id": f"look-{turn}"},
                    {"type": "continue_roll"},
                ):
                    if body["type"] == "check" or app.engine.campaign.procedure_state.get("pending"):
                        ok, error, _state = app.commit_action(App.run_act, body)
                        self.assertTrue(ok, error)
            campaign_id = app.engine.campaign.id
            log = app.store.load_action_log(campaign_id)
            self.assertEqual(len(log), 24)
            self.assertEqual(sum(len(row["state"]["rolls"]) for row in log), 24)
            self.assertEqual(log[-1]["state"]["rolls_before"], 23)
            early, late = (len(json.dumps(log[turn]["state"])) for turn in (2, 23))
            self.assertLess(late, early * 1.1)
            replayed = replay_playthrough(app.store, campaign_id)
            self.assertTrue(replayed["ok"], replayed)


class M3RemainingGaps(unittest.TestCase):
    def test_historical_revision_encoding_and_timestamp_order(self):
        """28. A historical Unicode revision still names the same document, and versions list newest first."""
        import hashlib
        from datetime import datetime, timezone

        document = {"id": "cafe", "title": "Café", "note": "naïve"}
        historical = hashlib.sha256(
            json.dumps(document, sort_keys=True, default=str, separators=(",", ":")).encode("utf-8")
        ).hexdigest()
        self.assertEqual(StateStore.content_revision(document), historical)
        self.assertEqual(core_bridge.store_content_revision(document), historical)

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "versions.sqlite")
            store = StateStore(path, enable_mirror=False)
            first = store.upsert_scenario_version("cafe", document, source="save")
            self.assertEqual(first, historical)
            loaded = store.load_scenario_version(historical)
            self.assertEqual(loaded["document"]["title"], "Café")
            store.close()

            raw = sqlite3.connect(path)
            raw.execute(
                "UPDATE scenario_versions SET captured_at=? WHERE revision=?",
                ("1700000000", historical),
            )
            raw.commit()
            raw.close()

            reopened = StateStore(path, enable_mirror=False)
            self.addCleanup(reopened.close)
            converted = reopened.load_scenario_version(historical)
            self.assertEqual(converted["captured_at"], "2023-11-14T22:13:20Z")
            later = {"id": "cafe", "title": "Café", "note": "later"}
            reopened.upsert_scenario_version("cafe", later, source="play")
            listed = reopened.list_scenario_versions("cafe")
            self.assertEqual(len(listed), 2)
            self.assertGreaterEqual(listed[0]["captured_at"], listed[1]["captured_at"])
            for row in listed:
                self.assertIn("T", row["captured_at"])
                self.assertTrue(row["captured_at"].endswith("Z"))
            datetime.strptime(listed[0]["captured_at"], "%Y-%m-%dT%H:%M:%SZ").replace(
                tzinfo=timezone.utc
            )

    def test_backup_integrity_is_checked(self):
        """28. A verified backup passes integrity_check, and a corrupt copy is refused."""
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            backup_dir = os.path.join(folder, "backup")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.save(_played())
            meta = store.backup(backup_dir)
            probed = json.loads(__import__("enedi_core").store_probe_sqlite(meta["sqlite"]))
            self.assertEqual(probed["integrity"], "ok")
            self.assertEqual(probed["schema_version"], SCHEMA_VERSION)
            with open(meta["sqlite"], "r+b") as handle:
                handle.seek(0)
                handle.write(b"CORRUPT")
            with self.assertRaises(Exception):
                StateStore.restore_from_backup(
                    backup_dir, os.path.join(folder, "copy.sqlite"), enable_mirror=False,
                )

    def test_backup_and_restore_stay_on_the_native_probe(self):
        """28. Live backup and restore probe the copy in Rust, not through Python sqlite3."""
        def refuse_python_sqlite(*_args, **_kwargs):
            raise AssertionError("Python sqlite3.connect is disabled for live backup integrity")

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            backup_dir = os.path.join(folder, "backup")
            copy_path = os.path.join(folder, "copy.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.save(_played())
            with patch("sqlite3.connect", side_effect=refuse_python_sqlite):
                meta = store.backup(backup_dir)
                restored = StateStore.restore_from_backup(
                    backup_dir, copy_path, enable_mirror=False,
                )
                self.addCleanup(restored.close)
                self.assertEqual(restored.load_campaign("played").entities["pc"].hp, 10)
            self.assertEqual(meta["schema_version"], SCHEMA_VERSION)

    def test_restore_reprobes_the_destination_copy(self):
        """28. Restore probes the destination file after the copy."""
        from dmcore import state as state_mod

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            backup_dir = os.path.join(folder, "backup")
            copy_path = os.path.join(folder, "copy.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.save(_played())
            store.backup(backup_dir)
            real_copy = state_mod._copy_sqlite_tree

            def corrupt_destination(src, dest):
                real_copy(src, dest)
                with open(dest, "r+b") as handle:
                    handle.seek(0)
                    handle.write(b"CORRUPT")

            with patch.object(state_mod, "_copy_sqlite_tree", side_effect=corrupt_destination):
                with self.assertRaises(Exception):
                    StateStore.restore_from_backup(
                        backup_dir, copy_path, enable_mirror=False,
                    )

    def test_backup_and_restore_probe_the_mnestic_sidecar(self):
        """28. Backup and restore probe the Mnestic sidecar with the native SQLite check."""
        from dmcore import state as state_mod
        from dmcore.mnestic_store import mnestic_available
        from dmcore.state import mirror_sidecar_path

        self.assertTrue(mnestic_available(), "Mnestic is required to write the sidecar this test probes")
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            backup_dir = os.path.join(folder, "backup")
            copy_path = os.path.join(folder, "copy.sqlite")
            store = StateStore(path)
            self.addCleanup(store.close)
            self.assertTrue(store.mirror.ok)
            store.save(_played())
            sidecar = mirror_sidecar_path(path)
            self.assertTrue(sidecar and os.path.isfile(sidecar))
            meta = store.backup(backup_dir)
            self.assertTrue(meta["mnestic"] and os.path.isfile(meta["mnestic"]))
            probed = json.loads(__import__("enedi_core").store_probe_sqlite(meta["mnestic"]))
            self.assertEqual(probed["integrity"], "ok")
            restored = StateStore.restore_from_backup(backup_dir, copy_path)
            self.addCleanup(restored.close)
            self.assertEqual(restored.load_campaign("played").entities["pc"].hp, 10)
            restored_sidecar = mirror_sidecar_path(copy_path)
            self.assertTrue(restored_sidecar and os.path.isfile(restored_sidecar))
            probed_dest = json.loads(
                __import__("enedi_core").store_probe_sqlite(restored_sidecar)
            )
            self.assertEqual(probed_dest["integrity"], "ok")
            with open(meta["mnestic"], "r+b") as handle:
                handle.seek(0)
                handle.write(b"CORRUPT")
            with self.assertRaisesRegex(RuntimeError, "Backup integrity check failed"):
                StateStore.restore_from_backup(
                    backup_dir, os.path.join(folder, "corrupt-copy.sqlite"),
                )
            with open(meta["mnestic"], "wb") as handle:
                handle.write(open(sidecar, "rb").read())
            real_copy = state_mod._copy_sqlite_tree

            def copy_then_corrupt_dest(src, dest):
                real_copy(src, dest)
                if str(dest).endswith(".mnestic.db"):
                    with open(dest, "r+b") as handle:
                        handle.seek(0)
                        handle.write(b"CORRUPT")

            with patch.object(state_mod, "_copy_sqlite_tree", copy_then_corrupt_dest):
                with self.assertRaisesRegex(RuntimeError, "Backup integrity check failed"):
                    StateStore.restore_from_backup(
                        backup_dir, os.path.join(folder, "corrupt-dest.sqlite"),
                    )

    def test_archive_refuses_a_future_schema_without_changing_the_file(self):
        from pathlib import Path

        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "future.sqlite"
            db = sqlite3.connect(path)
            try:
                db.executescript(
                    f"PRAGMA user_version={SCHEMA_VERSION + 1};"
                    "CREATE TABLE campaigns(id TEXT PRIMARY KEY);"
                    "INSERT INTO campaigns VALUES ('untouched');"
                )
            finally:
                db.close()
            before = path.read_bytes()
            with self.assertRaisesRegex(ValueError, "newer than supported"):
                Archive(str(path)).close()
            self.assertEqual(path.read_bytes(), before)

            db = sqlite3.connect(path)
            try:
                db.execute(f"PRAGMA user_version={SCHEMA_VERSION}")
            finally:
                db.close()
            Archive(str(path)).close()
            db = sqlite3.connect(path)
            try:
                self.assertEqual(db.execute("SELECT id FROM campaigns").fetchall(), [("untouched",)])
                self.assertEqual(db.execute("SELECT * FROM procedure_commands").fetchall(), [])
            finally:
                db.close()

    def test_a_concurrent_success_survives_another_requests_rollback(self):
        from concurrent.futures import ThreadPoolExecutor
        from threading import Event, RLock

        from dmcore.dice import Roller
        from dmcore.engine import Engine
        from dmcore.session import execute_action

        # Release the failing writer only once its peer has either encountered
        # the lock or finished (the old bug). No sleep or scheduling assumption.
        attempted = Event()
        lock = RLock()

        class ObservedLock:
            def __enter__(self):
                if not lock.acquire(blocking=False):
                    attempted.set()
                    lock.acquire()

            def __exit__(self, *exc):
                lock.release()

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.save(_played(hp=4))
            store.save(_played("other", hp=8))
            engine = Engine(store.load_campaign("played"), store=store, roller=Roller(seed=3))
            spec = {"type": "heal", "target": "pc", "amount": 1, "command_id": "second"}
            store._writer = ObservedLock()
            with ThreadPoolExecutor(max_workers=1) as pool:
                with self.assertRaisesRegex(OSError, "first failed"):
                    with store.transaction():
                        store.save(_played(hp=2))
                        store.save(_played("other", hp=2))
                        second = pool.submit(execute_action, spec, engine)
                        second.add_done_callback(lambda _: attempted.set())
                        self.assertTrue(attempted.wait(5))
                        raise OSError("first failed")
                self.assertEqual(second.result(timeout=5)["new_hp"], 5)
            store.close()

            reopened = StateStore(path, enable_mirror=False)
            self.addCleanup(reopened.close)
            self.assertEqual(reopened.load_campaign("other").entities["pc"].hp, 8)
            played = reopened.load_campaign("played")
            self.assertEqual(played.entities["pc"].hp, 5)
            self.assertEqual(reopened.seated_command("played", "second")["result"]["new_hp"], 5)
            retry = execute_action(spec, Engine(played, store=reopened))
            self.assertTrue(retry["duplicate"])
            self.assertEqual(played.entities["pc"].hp, 5)
            self.assertEqual([row["receipt"]["id"] for row in reopened.load_action_log("played")],
                             ["second"])

    def test_a_native_transaction_rejects_another_threads_access(self):
        from concurrent.futures import ThreadPoolExecutor

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            with StateStore(path, enable_mirror=False) as store, ThreadPoolExecutor(1) as pool:
                store.create_campaign(_played(), transcript="Committed")
                native = store._native
                with store.transaction():
                    store.save_transcript("played", "Pending")
                    for call, args in (
                        (native.read_transcript, ("played",)),
                        (native.save_transcript, ("played", "Foreign")),
                        (native.begin_immediate, ()),
                        (native.commit, ()),
                        (native.rollback, ()),
                        (native.close, ()),
                    ):
                        with self.subTest(call=call.__name__):
                            with self.assertRaisesRegex(ValueError, "another thread"):
                                pool.submit(call, *args).result(timeout=5)
                    self.assertEqual(store.read_transcript("played"), "Pending")
                self.assertEqual(pool.submit(native.read_transcript, "played").result(timeout=5),
                                 "Pending")

    def test_native_refusal_command_identity_stale_pin_and_race(self):
        """Native refusals, command identity, stale sequences, changed pins, and raced retries."""
        from dmcore.contract import publish
        from dmcore.dice import Roller
        from dmcore.engine import Engine, EngineError
        from dmcore.procedures import ProcedureError, construct, document
        from dmcore.runtime import Archive, Host
        from dmcore.session import execute_action

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            campaign = _played()
            store.create_campaign(campaign, transcript="Ada waits.")
            engine = Engine(store.load_campaign("played"), store=store, roller=Roller(seed=3))
            before_hp = engine.campaign.entities["pc"].hp
            before_roller = engine.roller.capture()
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "heal", "target": "nobody", "amount": 1, "command_id": "refuse-1"},
                    engine,
                )
            self.assertEqual(engine.campaign.entities["pc"].hp, before_hp)
            self.assertEqual(store.load_campaign("played").entities["pc"].hp, before_hp)
            self.assertEqual(engine.roller.capture(), before_roller)
            stored = store.seated_command("played", "refuse-1")
            self.assertIsNotNone(stored)
            self.assertFalse(stored["result"]["ok"])
            log = store.load_action_log("played")
            self.assertEqual(len(log), 1)
            self.assertFalse(log[0]["ok"])
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "heal", "target": "nobody", "amount": 1, "command_id": "refuse-1"},
                    engine,
                )
            self.assertEqual(len(store.load_action_log("played")), 1)

            engine.campaign.entities["pc"].data["hp"] = 4
            before_log = store.load_action_log("played")
            store.crash_after = "identity"
            try:
                with self.assertRaises(OSError):
                    execute_action(
                        {"type": "heal", "target": "pc", "amount": 1, "command_id": "glance-1"},
                        engine,
                    )
            finally:
                store.crash_after = None
            self.assertIsNone(store.seated_command("played", "glance-1"))
            self.assertEqual(store.load_campaign("played").entities["pc"].hp, before_hp)
            self.assertEqual(store.load_action_log("played"), before_log)
            self.assertEqual(engine.campaign.entities["pc"].hp, 4)

            look = construct(
                "look", "Look",
                [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
                outputs=[{"name": "n", "type": "number"}],
            )
            published = publish(document([look], revision="m3-pin"), ruleset_id="m3-pin")
            archive = Archive.on(store.conn)
            host = Host(archive, published, campaign_id="played")
            started = host.accept_offer({
                "command_id": "c-start", "campaign_id": "played", "kind": "start",
                "procedure": "look", "seen_sequence": 0,
            }, seat="gm")
            self.assertEqual(started["outputs"]["n"], 1)
            with self.assertRaises(ProcedureError) as stale:
                host.accept_offer({
                    "command_id": "c-stale", "campaign_id": "played", "kind": "start",
                    "procedure": "look", "seen_sequence": 0,
                }, seat="gm")
            self.assertEqual(str(stale.exception), "revalidate")
            changed = dict(published)
            changed["digest"] = "changed-pin"
            with self.assertRaises(ProcedureError) as refused_pin:
                Host(archive, changed, campaign_id="played")
            self.assertIn("PLAN_UNAVAILABLE", str(refused_pin.exception))
            unknown = Campaign(
                id="unknown-pin", scenario_id="square", ruleset="ember-lite",
                current_location="square",
            )
            unknown.entities["pc"] = campaign.entities["pc"]
            unknown.procedure_state = {"executor": "rust-9"}
            store.save(unknown)
            from dmcore import procedure_play
            stranger = Engine(store.load_campaign("unknown-pin"), store=store)
            with self.assertRaises(EngineError) as unknown_pin:
                procedure_play.panel(stranger, stranger.campaign.entities["pc"])
            self.assertIn("EXECUTOR_INCOMPATIBLE", str(unknown_pin.exception))

            raced = []

            def retry():
                local = Engine(store.load_campaign("played"), store=store, roller=Roller(seed=3))
                try:
                    raced.append(execute_action(
                        {"type": "heal", "target": "pc", "amount": 1, "command_id": "race-1"},
                        local,
                    ))
                except Exception as exc:
                    raced.append(exc)

            import threading
            workers = [threading.Thread(target=retry) for _ in range(2)]
            for worker in workers:
                worker.start()
            for worker in workers:
                worker.join()
            successes = [row for row in raced if isinstance(row, dict)]
            self.assertTrue(successes)
            self.assertEqual(
                len([row for row in store.load_action_log("played") if row["spec"].get("command_id") == "race-1"]),
                1,
            )
            self.assertIsNotNone(store.seated_command("played", "race-1"))

    def test_direct_save_failure_restores_the_live_roller(self):
        """A direct save failure puts the live roller and unpublished results back."""
        from dmcore.dice import Roller
        from dmcore.engine import Engine

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "roller.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            campaign = _played()
            store.save(campaign)
            engine = Engine(store.load_campaign("played"), store=store, roller=Roller(seed=11))
            before = engine.roller.capture()
            engine.roller.roll("1d6")
            rolled = engine.roller.capture()
            self.assertNotEqual(rolled, before)
            with _disk_write_limit(path):
                with self.assertRaises(ValueError) as failed:
                    engine.record_event("noted", {"n": 1})
            self.assertIn("disk I/O error", str(failed.exception))
            self.assertEqual(engine.roller.capture(), rolled)
            self.assertEqual(store.load_campaign("played").entities["pc"].hp, 10)

    def test_multi_seat_recovery_through_both_readers(self):
        """28. Both readers recover the same multi-seat history after the profile is replaced."""
        from pathlib import Path

        from dmcore import gm_desk, procedure_play, systems
        from dmcore.dice import Roller
        from dmcore.engine import Engine
        from dmcore.procedure_play import panel
        from dmcore.runtime import Archive
        from dmcore.scenario import Scenario
        from dmcore.session import execute_action
        from tests.test_procedure_play import search_book

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)

        live_path = os.path.join(folder.name, "live.sqlite")
        copy_path = os.path.join(folder.name, "copy.sqlite")
        backup_dir = os.path.join(folder.name, "backup")
        store = StateStore(live_path)
        self.addCleanup(store.close)

        doc = search_book(1)
        doc["procedures"][0]["automation_level"] = "assisted"
        follow = doc["procedures"][2]
        follow["automation_level"] = "adjudicated"
        follow["steps"] = [
            {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6, "against": {"lit": 1}},
            {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
        ]
        systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                              "procedures": doc, "procedures_intent": "replace"})
        document = {
            "id": "room", "title": "Room", "ruleset": "my-test", "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
            "facts": [{"id": "map", "text": "A map", "known_by": ["ada"]}],
        }
        scenario = Scenario.from_dict(document)
        campaign = scenario.build_campaign("seated-recover", seed=42)
        campaign.seed = 42
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = store.upsert_scenario_version("room", document, source="play")
        store.create_campaign(campaign, transcript="Ada searches. Bo follows.")
        engine = Engine(campaign, store=store, roller=Roller(seed=42))

        def play(current, actor, action):
            return execute_action(
                {"type": "kernel_action", "actor": actor, "action": action},
                current, chooser=actor,
            )

        started = play(engine, "ada", "search")
        self.assertEqual(started["outcome"]["id"], "waiting")
        engine = Engine(store.load_campaign(campaign.id), store=store, roller=Roller(seed=42))
        resume = next(
            row["id"] for row in panel(engine, engine.campaign.entities["ada"])["actions"]
            if str(row["id"]).startswith("answer-")
        )
        play(engine, "ada", resume)
        engine = Engine(store.load_campaign(campaign.id), store=store, roller=Roller(seed=42))
        play(engine, "bo", "follow")
        engine = Engine(store.load_campaign(campaign.id), store=store, roller=Roller(seed=42))
        kept = store.load_campaign(campaign.id)
        kept_offers = panel(engine, kept.entities["ada"])
        kept_pending = dict(kept.procedure_state.get("pending") or {})
        kept_next = Roller(seed=42)
        kept_next.restore(kept.roller_state)
        next_face = kept_next.roll("1d6").total
        transcript = store.read_transcript(campaign.id)
        archive = Archive.on(store.conn)
        session_before = archive.session(campaign.id)

        store.backup(backup_dir)
        store.close()

        profile = Path(folder.name) / "my-test.json"
        if profile.exists():
            profile.unlink()
        systems.save_profile({"id": "my-test", "name": "Replacement", "family": "blank",
                              "procedures": search_book(99), "procedures_intent": "replace"})
        live = StateStore(live_path, enable_mirror=False)
        self.addCleanup(live.close)
        mutated = live.load_campaign(campaign.id)
        mutated.entities["ada"].data["hp"] = 1
        live.save(mutated)

        restored = StateStore.restore_from_backup(backup_dir, copy_path)
        self.addCleanup(restored.close)
        via_store = restored.load_campaign(campaign.id)
        via_archive = Archive.on(restored.conn)
        self.assertEqual(via_store.entities["ada"].hp, 10)
        self.assertEqual(via_store.entities["bo"].hp, 10)
        self.assertEqual(
            [(fact.id, sorted(fact.known_by)) for fact in via_store.facts],
            [("map", ["ada"])],
        )
        self.assertEqual(via_store.procedure_state.get("pending") or {}, kept_pending)
        self.assertEqual(restored.read_transcript(campaign.id), transcript)
        recovered = Engine(via_store, store=restored, roller=Roller(seed=42))
        recovered.roller.restore(via_store.roller_state)
        self.assertEqual(panel(recovered, via_store.entities["ada"])["actions"], kept_offers["actions"])
        rolled = recovered.roller.roll("1d6").total
        self.assertEqual(rolled, next_face)
        self.assertIsNotNone(session_before)
        self.assertEqual(via_archive.session(campaign.id)["digest"], session_before["digest"])
        ask = procedure_play.gm_prompt(recovered.campaign)
        self.assertEqual(ask["actor"], "bo")
        from unittest.mock import Mock
        gm_desk.act(Mock(engine=recovered), {
            "op": "procedure_answer", "decision": ask["decision"], "value": "Approve",
        })
        continued = restored.load_campaign(campaign.id)
        self.assertEqual(len(continued.roll_log), 2)
        self.assertEqual(live.load_campaign(campaign.id).entities["ada"].hp, 1)

    def test_production_graph_mirror_absent_failing_and_recovered(self):
        """A missing, failing, or recovered production mirror leaves the SQLite history alone."""
        from dmcore.state import open_graph_mirror

        class FailingMirror:
            ok = True

            def sync_campaign(self, campaign, *, force=False):
                raise RuntimeError("mirror offline")

            def replace_campaign(self, campaign):
                raise RuntimeError("mirror offline")

            def close(self):
                return None

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "graph.sqlite")
            absent = StateStore(path, enable_mirror=False)
            played = _played()
            absent.save(played)
            without = absent.load_campaign("played")
            absent.close()

            failing = StateStore(path, mirror=FailingMirror())
            failing.save(failing.load_campaign("played"))
            self.assertEqual(failing.load_campaign("played").entities["pc"].hp, without.entities["pc"].hp)
            failing.close()

            live = StateStore(path)
            self.addCleanup(live.close)
            self.assertTrue(live.mirror.ok)
            campaign = live.load_campaign("played")
            live.save(campaign)
            self.assertIn("ally", live.mirror.entity_ids_by_kind("played", "npc"))
            campaign.entities.pop("ally")
            campaign.facts[0].known_by = ["pc", "ally"]
            live.save(campaign)
            self.assertNotIn("ally", live.mirror.entity_ids_by_kind("played", "npc"))
            self.assertEqual(live.load_campaign("played").entities["pc"].hp, 10)
            sidecar = path + ".mnestic.db"
            live.close()
            recovered = open_graph_mirror(sidecar)
            self.addCleanup(recovered.close)
            self.assertTrue(recovered.ok)
            self.assertNotIn("ally", recovered.entity_ids_by_kind("played", "npc"))
            self.assertIn("secret", recovered.evidence("played", "pc"))

    def test_play_evidence_walks_the_committed_campaign_in_rust(self):
        """M3 memory integration reads the committed campaign without a Python walk."""
        from dmcore.graph import evidence

        self.assertTrue(hasattr(__import__("enedi_core"), "campaign_evidence"))
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "evidence.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            campaign = _played()
            store.save(campaign)

            class Behind:
                ok = True

                def evidence(self, campaign_id, knower):
                    return set()

            with patch("dmcore.graph._python_evidence", side_effect=AssertionError("python walk")):
                reached = evidence(campaign, "pc", mirror=Behind())
            self.assertIn("secret", reached)
            self.assertIn("pc", reached)
            stored = set(store._native.campaign_evidence("played", "pc"))
            self.assertEqual(stored, reached)

    def test_playtest_inspection_reads_stay_on_the_rust_store(self):
        """26. Dashboard inspection reads the live store without Python SQL."""
        from dmcore.playtest_stats import scenario_dashboard

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "stats.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.upsert_scenario_version("square", {"id": "square", "locations": [{"id": "square"}]})
            campaign = _played()
            campaign.scenario_id = "square"
            campaign.scenario_revision = store.upsert_scenario_version(
                "square", {"id": "square", "locations": [{"id": "square"}]},
            )
            store.save(campaign)
            statements = []
            store.conn.set_trace_callback(statements.append)
            with patch.object(store.conn, "execute", side_effect=AssertionError("python sql")):
                dashboard = scenario_dashboard(store, "square")
            self.assertEqual(dashboard["kpi"]["runs"], 1)
            self.assertTrue(any(sql.lstrip().upper().startswith(("SELECT", "WITH")) for sql in statements))

    def test_a_crash_at_each_write_boundary_leaves_state_unchanged(self):
        """A crash after the campaign, receipt, or identity write leaves the previous state."""
        from dmcore.dice import Roller
        from dmcore.engine import Engine
        from dmcore.session import execute_action

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "crash.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            campaign = _played()
            store.create_campaign(campaign, transcript="Ada waits.")
            engine = Engine(store.load_campaign("played"), store=store, roller=Roller(seed=3))
            before_hp = engine.campaign.entities["pc"].hp
            before_roller = engine.roller.capture()
            before_log = store.load_action_log("played")
            spec = {"type": "heal", "target": "pc", "amount": 1, "command_id": "crash-1"}

            for boundary in ("campaign", "receipt", "identity"):
                store.crash_after = boundary
                try:
                    with self.assertRaises(OSError):
                        execute_action(spec, engine)
                finally:
                    store.crash_after = None
                self.assertEqual(store.load_campaign("played").entities["pc"].hp, before_hp)
                self.assertEqual(engine.campaign.entities["pc"].hp, before_hp)
                self.assertEqual(engine.roller.capture(), before_roller)
                self.assertEqual(store.load_action_log("played"), before_log)
                self.assertIsNone(store.seated_command("played", "crash-1"))

            played = store.load_campaign("played")
            played.entities["pc"].data["hp"] = 8
            with self.assertRaises(OSError):
                store.commit_outcome(
                    played,
                    spec,
                    receipt={"id": "crash-1", "ok": True},
                    command_id="crash-1",
                    kind="heal",
                    digest="digest-crash-1",
                    result={"ok": True},
                    crash_after="receipt",
                )
            self.assertEqual(store.load_campaign("played").entities["pc"].hp, before_hp)
            self.assertEqual(store.load_action_log("played"), before_log)
            self.assertIsNone(store.seated_command("played", "crash-1"))

            result = execute_action(spec, engine)
            self.assertTrue(result.get("ok", True))
            self.assertEqual(len(store.load_action_log("played")), len(before_log) + 1)
            self.assertIsNotNone(store.seated_command("played", "crash-1"))
            retry = execute_action(spec, engine)
            self.assertTrue(retry.get("duplicate"))
            self.assertEqual(len(store.load_action_log("played")), len(before_log) + 1)

            real_transcript = store._write_transcript

            def boom_transcript(*_args, **_kwargs):
                raise OSError("transcript write failed")

            store._write_transcript = boom_transcript
            other = _played()
            other.id = "transcript-crash"
            try:
                with self.assertRaises(OSError):
                    store.create_campaign(other, transcript="should not stick")
            finally:
                store._write_transcript = real_transcript
            with self.assertRaises(KeyError):
                store.load_campaign("transcript-crash")
            self.assertEqual(store.load_campaign("played").entities["pc"].hp, engine.campaign.entities["pc"].hp)

            real_version = store.upsert_scenario_version

            def boom_version(*_args, **_kwargs):
                raise OSError("version write failed")

            store.upsert_scenario_version = boom_version
            try:
                with self.assertRaises(OSError):
                    store.upsert_scenario_version("square", {"id": "square", "title": "crash"})
            finally:
                store.upsert_scenario_version = real_version
            self.assertIsNone(store.load_scenario_version(store.content_revision({"id": "square", "title": "crash"})))

    def test_a_crash_while_finishing_a_waiting_step_leaves_the_parked_row(self):
        """A crash after the waiting-row update or the identity write keeps the parked command."""
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "waiting.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.create_campaign(_played())
            seq = store.append_action(
                "played",
                {"type": "kernel_action", "action": "search", "command_id": "wait-1"},
                receipt={"id": "wait-1", "status": "waiting_roll"},
            )
            finished = {"type": "kernel_action", "action": "search", "command_id": "wait-1"}
            receipt = {"id": "wait-1", "ok": True, "status": "completed"}
            for boundary in ("waiting", "identity"):
                with self.assertRaises(OSError):
                    store.finish_waiting_step(
                        "played", seq, finished,
                        receipt=receipt,
                        command_id="wait-1",
                        kind="kernel_action",
                        digest="digest-wait-1",
                        result={"ok": True, "status": "completed"},
                        crash_after=boundary,
                    )
                parked = store.load_action_log("played")[0]
                self.assertEqual(parked["receipt"]["status"], "waiting_roll")
                self.assertIsNone(store.seated_command("played", "wait-1"))
            store.finish_waiting_step(
                "played", seq, finished,
                receipt=receipt,
                command_id="wait-1",
                kind="kernel_action",
                digest="digest-wait-1",
                result={"ok": True, "status": "completed"},
            )
            done = store.load_action_log("played")[0]
            self.assertEqual(done["receipt"]["status"], "completed")
            self.assertEqual(store.seated_command("played", "wait-1")["digest"], "digest-wait-1")

    def test_a_live_parked_command_crash_inside_atomic_play_keeps_the_waiting_row(self):
        """A crash while finishing a parked roll inside atomic_play keeps the waiting command."""
        from pathlib import Path

        from dmcore import procedures, systems
        from dmcore.dice import Roller
        from dmcore.engine import Engine
        from dmcore.scenario import Scenario
        from dmcore.session import execute_action

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        cast = procedures.construct("cast", "Cast", [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
            {"op": "set", "name": "face", "type": "number", "value": {"read": "die", "reading": "sum"}},
        ])
        cast["player_action"] = True
        systems.save_profile({
            "id": "parked", "name": "Parked", "family": "blank",
            "procedures": procedures.document([cast], revision="parked"),
            "procedures_intent": "replace",
        })
        path = os.path.join(folder.name, "parked.sqlite")
        store = StateStore(path, enable_mirror=False)
        self.addCleanup(store.close)
        document = {
            "id": "parked-room", "title": "Room", "ruleset": "parked",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Ada", "hp": 10}],
            "facts": [],
        }
        built = Scenario.from_dict(document).build_campaign("parked-room", seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = store.upsert_scenario_version(
            "parked-room", document, source="play",
        )
        store.create_campaign(built)
        engine = Engine(built, store=store, roller=Roller(seed=7))
        spec = {"type": "kernel_action", "actor": "pc", "action": "cast", "command_id": "cast-1"}
        with core_bridge.python_gameplay_disabled():
            engine.stop_at_roll_pause = True
            paused = execute_action(spec, engine)
            self.assertEqual(paused.get("outcome", {}).get("id"), "waiting")
            self.assertEqual(
                (paused.get("receipt") or {}).get("status")
                or store.load_action_log("parked-room")[-1]["receipt"]["status"],
                "waiting_roll",
            )
            engine.stop_at_roll_pause = False
            before_log = store.load_action_log("parked-room")
            self.assertEqual(before_log[-1]["receipt"]["status"], "waiting_roll")
            self.assertEqual(
                (store.load_campaign("parked-room").procedure_state or {}).get("pending", {}).get("kind"),
                "waiting_roll",
            )
            for boundary in ("waiting", "identity"):
                store.crash_after = boundary
                try:
                    with self.assertRaises(OSError):
                        execute_action(spec, engine)
                finally:
                    store.crash_after = None
                parked = store.load_action_log("parked-room")[-1]
                self.assertEqual(parked["receipt"]["status"], "waiting_roll")
                self.assertIsNone(store.seated_command("parked-room", "cast-1"))
                self.assertEqual(
                    (store.load_campaign("parked-room").procedure_state or {}).get("pending", {}).get("kind"),
                    "waiting_roll",
                )
                self.assertEqual(store.load_action_log("parked-room"), before_log)
            finished = execute_action(spec, engine)
            self.assertNotEqual(finished.get("status"), "waiting_roll")
            self.assertEqual(store.seated_command("parked-room", "cast-1")["digest"] is not None, True)
            self.assertNotEqual(
                store.load_action_log("parked-room")[-1]["receipt"].get("status"),
                "waiting_roll",
            )

    def _kill_held_writer(self, path, marker, child, boundary):
        env = os.environ.copy()
        env["ENEDI_CRASH_HOLD"] = marker
        env["ENEDI_KILL_DB"] = path
        env["ENEDI_KILL_BOUNDARY"] = boundary
        engine_root = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
        env["PYTHONPATH"] = engine_root + os.pathsep + env.get("PYTHONPATH", "")
        proc = subprocess.Popen(
            [sys.executable, "-c", child],
            cwd=engine_root,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        self.addCleanup(lambda: proc.poll() is None and proc.kill())
        deadline = time.time() + 20
        while time.time() < deadline and not os.path.exists(marker):
            if proc.poll() is not None:
                _out, err = proc.communicate()
                self.fail(f"writer exited before the {boundary} crash hold: {err.decode()}")
            time.sleep(0.05)
        self.assertTrue(os.path.exists(marker), f"writer never reached the {boundary} crash hold")
        self.assertEqual(open(marker, encoding="utf-8").read(), boundary)
        os.kill(proc.pid, signal.SIGKILL)
        proc.wait(timeout=10)
        self.assertEqual(proc.returncode, -signal.SIGKILL)

    def test_a_killed_process_crash_leaves_the_previous_campaign(self):
        """A killed writer cannot commit a partial campaign, receipt, or identity."""
        from dmcore.dice import Roller
        from dmcore.engine import Engine
        from dmcore.session import execute_action

        child = r"""
import os
from dmcore.dice import Roller
from dmcore.engine import Engine
from dmcore.session import execute_action
from dmcore.state import StateStore

path = os.environ["ENEDI_KILL_DB"]
store = StateStore(path, enable_mirror=False)
store.crash_after = os.environ["ENEDI_KILL_BOUNDARY"]
engine = Engine(store.load_campaign("played"), store=store, roller=Roller(seed=3))
execute_action(
    {"type": "heal", "target": "pc", "amount": 1, "command_id": "kill-1"},
    engine,
)
"""
        for boundary in ("campaign", "receipt", "identity"):
            with self.subTest(boundary=boundary):
                with tempfile.TemporaryDirectory() as folder:
                    path = os.path.join(folder, "killed.sqlite")
                    marker = os.path.join(folder, "crash-hold")
                    store = StateStore(path, enable_mirror=False)
                    campaign = _played()
                    store.create_campaign(campaign, transcript="Ada waits.")
                    store.close()
                    self._kill_held_writer(path, marker, child, boundary)

                    recovered = StateStore(path, enable_mirror=False)
                    self.addCleanup(recovered.close)
                    self.assertEqual(recovered.load_campaign("played").entities["pc"].hp, 10)
                    self.assertEqual(recovered.load_action_log("played"), [])
                    self.assertIsNone(recovered.seated_command("played", "kill-1"))
                    engine = Engine(
                        recovered.load_campaign("played"), store=recovered, roller=Roller(seed=3),
                    )
                    played = execute_action(
                        {"type": "heal", "target": "pc", "amount": 1, "command_id": "kill-1"},
                        engine,
                    )
                    self.assertTrue(played.get("ok", True))
                    self.assertEqual(recovered.load_campaign("played").entities["pc"].hp, 11)
                    self.assertIsNotNone(recovered.seated_command("played", "kill-1"))
                    retry = execute_action(
                        {"type": "heal", "target": "pc", "amount": 1, "command_id": "kill-1"},
                        engine,
                    )
                    self.assertTrue(retry.get("duplicate"))
                    self.assertEqual(recovered.load_campaign("played").entities["pc"].hp, 11)

    def test_a_killed_parked_finish_keeps_the_waiting_row(self):
        """A killed writer at the waiting boundary leaves the parked roll."""
        from pathlib import Path

        from dmcore import procedures, systems
        from dmcore.dice import Roller, roller_from_campaign
        from dmcore.engine import Engine
        from dmcore.scenario import Scenario
        from dmcore.session import execute_action

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        cast = procedures.construct("cast", "Cast", [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
            {"op": "set", "name": "face", "type": "number", "value": {"read": "die", "reading": "sum"}},
        ])
        cast["player_action"] = True
        systems.save_profile({
            "id": "parked", "name": "Parked", "family": "blank",
            "procedures": procedures.document([cast], revision="parked"),
            "procedures_intent": "replace",
        })
        path = os.path.join(folder.name, "parked-kill.sqlite")
        store = StateStore(path, enable_mirror=False)
        document = {
            "id": "parked-room", "title": "Room", "ruleset": "parked",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Ada", "hp": 10}],
            "facts": [],
        }
        built = Scenario.from_dict(document).build_campaign("parked-room", seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = store.upsert_scenario_version(
            "parked-room", document, source="play",
        )
        store.create_campaign(built)
        engine = Engine(built, store=store, roller=Roller(seed=7))
        spec = {"type": "kernel_action", "actor": "pc", "action": "cast", "command_id": "cast-1"}
        with core_bridge.python_gameplay_disabled():
            engine.stop_at_roll_pause = True
            paused = execute_action(spec, engine)
            self.assertEqual(paused.get("outcome", {}).get("id"), "waiting")
        before_log = store.load_action_log("parked-room")
        store.close()
        marker = os.path.join(folder.name, "crash-hold")
        child = r"""
import os
from dmcore import core_bridge
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine
from dmcore.session import execute_action
from dmcore.state import StateStore

path = os.environ["ENEDI_KILL_DB"]
store = StateStore(path, enable_mirror=False)
store.crash_after = os.environ["ENEDI_KILL_BOUNDARY"]
campaign = store.load_campaign("parked-room")
engine = Engine(campaign, store=store, roller=roller_from_campaign(campaign))
with core_bridge.python_gameplay_disabled():
    execute_action(
        {"type": "kernel_action", "actor": "pc", "action": "cast", "command_id": "cast-1"},
        engine,
    )
"""
        self._kill_held_writer(path, marker, child, "waiting")
        recovered = StateStore(path, enable_mirror=False)
        self.addCleanup(recovered.close)
        parked = recovered.load_action_log("parked-room")
        self.assertEqual(parked, before_log)
        self.assertEqual(parked[-1]["receipt"]["status"], "waiting_roll")
        self.assertIsNone(recovered.seated_command("parked-room", "cast-1"))
        self.assertEqual(
            (recovered.load_campaign("parked-room").procedure_state or {}).get("pending", {}).get("kind"),
            "waiting_roll",
        )
        campaign = recovered.load_campaign("parked-room")
        engine = Engine(campaign, store=recovered, roller=roller_from_campaign(campaign))
        with core_bridge.python_gameplay_disabled():
            finished = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "cast", "command_id": "cast-1"},
                engine,
            )
            self.assertNotEqual(finished.get("status"), "waiting_roll")
            self.assertIsNotNone(recovered.seated_command("parked-room", "cast-1"))
            self.assertNotEqual(
                recovered.load_action_log("parked-room")[-1]["receipt"].get("status"),
                "waiting_roll",
            )
            retry = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "cast", "command_id": "cast-1"},
                engine,
            )
            self.assertTrue(retry.get("duplicate"))

    def test_an_unheld_kill_of_an_open_write_leaves_the_previous_campaign(self):
        """A kill with no crash hold still leaves the last committed campaign."""
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "unheld.sqlite")
            marker = os.path.join(folder, "write-open")
            store = StateStore(path, enable_mirror=False)
            store.create_campaign(_played(), transcript="Ada waits.")
            store.close()
            child = r"""
import os
import time
from dmcore.state import StateStore

path = os.environ["ENEDI_KILL_DB"]
marker = os.environ["ENEDI_KILL_MARKER"]
store = StateStore(path, enable_mirror=False)
with store.transaction():
    campaign = store.load_campaign("played")
    campaign.entities["pc"].data["hp"] = 1
    store.save(campaign)
    with open(marker, "w", encoding="utf-8") as handle:
        handle.write("open")
    time.sleep(3600)
"""
            env = os.environ.copy()
            env.pop("ENEDI_CRASH_HOLD", None)
            env["ENEDI_KILL_DB"] = path
            env["ENEDI_KILL_MARKER"] = marker
            engine_root = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
            env["PYTHONPATH"] = engine_root + os.pathsep + env.get("PYTHONPATH", "")
            proc = subprocess.Popen(
                [sys.executable, "-c", child],
                cwd=engine_root,
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            self.addCleanup(lambda: proc.poll() is None and proc.kill())
            deadline = time.time() + 20
            while time.time() < deadline and not os.path.exists(marker):
                if proc.poll() is not None:
                    _out, err = proc.communicate()
                    self.fail(f"writer exited before the open write: {err.decode()}")
                time.sleep(0.05)
            self.assertTrue(os.path.exists(marker), "writer never opened the write")
            self.assertNotIn("ENEDI_CRASH_HOLD", env)
            os.kill(proc.pid, signal.SIGKILL)
            proc.wait(timeout=10)
            self.assertEqual(proc.returncode, -signal.SIGKILL)
            recovered = StateStore(path, enable_mirror=False)
            self.addCleanup(recovered.close)
            self.assertEqual(recovered.load_campaign("played").entities["pc"].hp, 10)
            self.assertEqual(recovered.load_action_log("played"), [])

    def test_a_random_kill_during_writes_leaves_a_consistent_campaign(self):
        """A kill with no named boundary holds the native transaction and leaves the previous campaign."""
        from dmcore.dice import Roller
        from dmcore.engine import Engine
        from dmcore.session import execute_action

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "random-kill.sqlite")
            marker = os.path.join(folder, "write-started")
            store = StateStore(path, enable_mirror=False)
            campaign = _played()
            campaign.entities["pc"].data["max_hp"] = 100000
            store.create_campaign(campaign, transcript="Ada waits.")
            store.close()
            child = r"""
import os
from dmcore.dice import Roller
from dmcore.engine import Engine
from dmcore.session import execute_action
from dmcore.state import StateStore

path = os.environ["ENEDI_KILL_DB"]
store = StateStore(path, enable_mirror=False)
engine = Engine(store.load_campaign("played"), store=store, roller=Roller(seed=3))
index = 0
while True:
    execute_action(
        {"type": "heal", "target": "pc", "amount": 1, "command_id": f"rand-{index}"},
        engine,
    )
    index += 1
"""
            env = os.environ.copy()
            env.pop("ENEDI_CRASH_HOLD", None)
            env["ENEDI_KILL_DB"] = path
            env["ENEDI_KILL_MARKER"] = marker
            env["ENEDI_WRITE_MARKER"] = marker
            env["ENEDI_WRITE_HOLD"] = marker
            engine_root = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
            env["PYTHONPATH"] = engine_root + os.pathsep + env.get("PYTHONPATH", "")
            proc = subprocess.Popen(
                [sys.executable, "-c", child],
                cwd=engine_root,
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            self.addCleanup(lambda: proc.poll() is None and proc.kill())
            deadline = time.time() + 20
            while time.time() < deadline and not os.path.exists(marker):
                if proc.poll() is not None:
                    _out, err = proc.communicate()
                    self.fail(f"writer exited before a write started: {err.decode()}")
                time.sleep(0.02)
            self.assertTrue(os.path.exists(marker), "writer never entered a native write")
            with open(marker, encoding="utf-8") as handle:
                started = handle.read()
            self.assertEqual(started, "in-write")
            self.assertIsNone(proc.poll(), "writer finished before the unheld kill")
            self.assertNotIn("ENEDI_CRASH_HOLD", env)
            self.assertEqual(env.get("ENEDI_WRITE_HOLD"), marker)
            os.kill(proc.pid, signal.SIGKILL)
            proc.wait(timeout=10)
            self.assertEqual(proc.returncode, -signal.SIGKILL)
            recovered = StateStore(path, enable_mirror=False)
            self.addCleanup(recovered.close)
            self.assertEqual(recovered.load_campaign("played").entities["pc"].hp, 10)
            self.assertEqual(recovered.load_action_log("played"), [])
            self.assertIsNone(recovered.seated_command("played", "rand-0"))

    def test_a_killed_session_host_write_keeps_the_previous_presence(self):
        """A killed writer at the session boundary leaves the last committed presence."""
        from dmcore.session_host import SessionHost

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "presence-kill.sqlite")
            marker = os.path.join(folder, "crash-hold")
            store = StateStore(path, enable_mirror=False)
            store.create_campaign(_played())
            host = SessionHost(store=store, path=path, campaign_id="played")
            host.save("played", {"id": "played", "hp": 10})
            host.attach("ada", "played")
            store.close()
            child = r"""
import os
from dmcore.session_host import SessionHost
from dmcore.state import StateStore

path = os.environ["ENEDI_KILL_DB"]
store = StateStore(path, enable_mirror=False)
store.crash_after = os.environ["ENEDI_KILL_BOUNDARY"]
host = SessionHost(store=store, path=path, campaign_id="played")
host.restore("played")
host.attach("bo", "played")
"""
            self._kill_held_writer(path, marker, child, "session")
            recovered = StateStore(path, enable_mirror=False)
            self.addCleanup(recovered.close)
            restored = SessionHost(store=recovered, path=path, campaign_id="played")
            restored.restore("played")
            self.assertEqual(restored.state["connections"].get("ada"), "played")
            self.assertNotIn("bo", restored.state.get("connections") or {})

    def test_a_crash_while_saving_session_host_keeps_the_previous_presence(self):
        """A crash after the session_host write leaves the last committed presence."""
        from dmcore.session_host import SessionHost

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "presence.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.create_campaign(_played())
            host = SessionHost(store=store, path=path, campaign_id="played")
            host.save("played", {"id": "played", "hp": 10})
            host.attach("ada", "played")
            store.crash_after = "session"
            try:
                with self.assertRaises(OSError):
                    host.attach("bo", "played")
            finally:
                store.crash_after = None
            restored = SessionHost(store=store, path=path, campaign_id="played")
            restored.restore("played")
            self.assertEqual(restored.state["connections"].get("ada"), "played")
            self.assertNotIn("bo", restored.state.get("connections") or {})
            host.attach("bo", "played")
            again = SessionHost(store=store, path=path, campaign_id="played")
            again.restore("played")
            self.assertEqual(again.state["connections"].get("bo"), "played")

    def test_a_schema_3_file_migrates_and_keeps_the_campaign(self):
        """28. A schema 3 campaign that already has session_host stays readable."""
        from dmcore.session_host import SessionHost

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "schema3.sqlite")
            seed = StateStore(path, enable_mirror=False)
            seed.save(_played())
            host = SessionHost(store=seed, path=path, campaign_id="played")
            host.save("played", {"id": "played", "hp": 10})
            host.attach("ada", "played")
            seed.close()
            old = sqlite3.connect(path)
            try:
                tables = {
                    row[0] for row in old.execute(
                        "SELECT name FROM sqlite_master WHERE type='table'"
                    )
                }
                self.assertIn("session_host", tables)
                old.execute("PRAGMA user_version=3")
                old.commit()
                self.assertEqual(old.execute("PRAGMA user_version").fetchone()[0], 3)
            finally:
                old.close()
            migrated = StateStore(path, enable_mirror=False)
            self.addCleanup(migrated.close)
            self.assertEqual(migrated.schema_version(), SCHEMA_VERSION)
            self.assertEqual(migrated.load_campaign("played").entities["pc"].hp, 10)
            restored = SessionHost(store=migrated, path=path, campaign_id="played")
            restored.restore("played")
            self.assertEqual(restored.state["connections"].get("ada"), "played")

    def test_a_missing_native_store_cannot_write_a_live_campaign_file(self):
        """26. A missing native store cannot silently write a live campaign through Python."""
        import builtins
        import sys

        removed = {}
        for name in list(sys.modules):
            if name == "enedi_core" or name.startswith("enedi_core."):
                removed[name] = sys.modules.pop(name)
        real_import = builtins.__import__

        def guarded(name, globals=None, locals=None, fromlist=(), level=0):
            if str(name).split(".", 1)[0] == "enedi_core":
                raise ImportError("enedi_core is not installed")
            return real_import(name, globals, locals, fromlist, level)

        builtins.__import__ = guarded
        try:
            with tempfile.TemporaryDirectory() as folder:
                path = os.path.join(folder, "live.sqlite")
                with self.assertRaises(RuntimeError) as store_err:
                    StateStore(path, enable_mirror=False)
                self.assertIn("native store", str(store_err.exception))
                with self.assertRaises(RuntimeError) as archive_err:
                    Archive(path)
                self.assertIn("native store", str(archive_err.exception))
                self.assertFalse(os.path.exists(path))
                memory = StateStore(":memory:", enable_mirror=False)
                self.addCleanup(memory.close)
                memory.save(_played())
                self.assertEqual(memory.load_campaign("played").entities["pc"].hp, 10)
                archive = Archive(":memory:")
                self.addCleanup(archive.conn.close)
        finally:
            builtins.__import__ = real_import
            sys.modules.update(removed)

    def test_a_live_native_campaign_refuses_python_sql_writes(self):
        """26. A live native campaign refuses Python SQL writes on the Rust connection."""
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "live.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.save(_played())
            with self.assertRaises(sqlite3.OperationalError) as refused:
                store.conn.execute(
                    "UPDATE campaigns SET status=? WHERE id=?",
                    ("probed", "played"),
                )
            self.assertIn("cannot write", str(refused.exception))
            with self.assertRaises(Exception) as native:
                store._native.execute(
                    "UPDATE campaigns SET status=? WHERE id=?",
                    json.dumps(["probed", "played"]),
                )
            self.assertIn("cannot write", str(native.exception))
            self.assertEqual(store.load_campaign("played").status, "active")

    def test_campaign_import_writes_through_the_rust_store(self):
        """28. Importing a campaign document writes through the live Rust store."""
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "import.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            source = _played()
            imported = store.import_campaign(source.to_dict())
            self.assertEqual(imported.entities["pc"].hp, 10)
            store.close()
            reopened = StateStore(path, enable_mirror=False)
            self.addCleanup(reopened.close)
            self.assertEqual(reopened.load_campaign("played").entities["pc"].name, "Ada")
            self.assertIsNotNone(reopened._native)

    def test_native_revision_evidence_and_mirror_do_not_fall_back_to_python(self):
        """A native revision, evidence walk, or mirror failure does not use Python."""
        from dmcore.graph import evidence
        from dmcore.state import open_graph_mirror

        document = {"id": "square", "title": "Square"}
        with patch("dmcore.core_bridge.store_content_revision", side_effect=RuntimeError("native digest failed")):
            with self.assertRaises(RuntimeError):
                StateStore.content_revision(document)
        campaign = _played()
        with patch("enedi_core.campaign_evidence", side_effect=RuntimeError("native walk failed")):
            with self.assertRaises(RuntimeError):
                evidence(campaign, "pc")
        with patch("enedi_core.NativeGraphMirror", side_effect=RuntimeError("native mirror failed")):
            with self.assertRaises(RuntimeError):
                open_graph_mirror(":memory:")

    def test_pinned_runtime_replay_and_seated_replay_run_on_a_live_file(self):
        """03 and 08 persistence evidence on a live file-backed campaign."""
        from tests.test_procedure_play import ProcedurePlay

        case = ProcedurePlay("test_replay_uses_the_pinned_runtime_when_the_profile_is_gone")
        case.setUp()
        self.addCleanup(case.doCleanups)
        self.assertNotEqual(case.store.path, ":memory:")
        self.assertTrue(os.path.isfile(case.store.path))
        self.assertIsNotNone(case.store._native)
        case.test_replay_uses_the_pinned_runtime_when_the_profile_is_gone()
        case.test_seated_replay_keeps_both_players_the_gm_and_a_reload()
