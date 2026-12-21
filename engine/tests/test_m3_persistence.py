"""M3 persistence: Rust owns path-based store/Archive; host keeps one writer.

Requirement 26: Reduce Python gameplay integration to a thin host adapter.
Requirement 28: Consolidate saving, loading, importing, migration and version handling.
"""
from __future__ import annotations

import json
import os
import sqlite3
import tempfile
import unittest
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
