"""M3 persistence host: Rust owns versions, Archive, and replay traversal.

Requirement 26: Reduce Python gameplay integration to a thin host adapter.
Requirement 28: Consolidate saving, loading, importing, migration and version handling.
"""
from __future__ import annotations

import json
import os
import tempfile
import unittest

from dmcore import core_bridge
from dmcore.runtime import Archive
from dmcore.state import Campaign, Entity, Fact, StateStore


class M3PersistenceHost(unittest.TestCase):
    def test_file_backed_versions_and_archive_commit_through_rust(self):
        """28. Save, load, migrate, and content versions go through the Rust store and Archive."""
        self.assertTrue(core_bridge.rust_available())
        self.assertTrue(hasattr(__import__("enedi_core"), "store_upsert_scenario_version"))
        self.assertTrue(hasattr(__import__("enedi_core"), "archive_commit_turn"))
        self.assertTrue(hasattr(__import__("enedi_core"), "replay_traverse"))

        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "campaign.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            document = {"id": "square", "title": "Square", "rooms": [{"id": "square"}]}
            revision = store.upsert_scenario_version("square", document, source="save")
            loaded = store.load_scenario_version(revision)
            self.assertIsNotNone(loaded)
            self.assertEqual(loaded["document"]["id"], "square")
            self.assertEqual(store.content_revision(document), revision)

            rust_rev = core_bridge.store_content_revision(document)
            self.assertEqual(rust_rev, revision)
            again = core_bridge.store_load_scenario_version(path, revision)
            self.assertEqual(again["scenario_id"], "square")

            archive = Archive(os.path.join(folder, "archive.sqlite"))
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
            archive.put_plan(published)
            self.assertEqual(archive.plan_document("plan-28")["procedures"], [])
            archive.commit_turn(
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
            self.assertEqual(archive.session("camp")["executor"], "rust")
            self.assertEqual(archive.command("camp", "cmd-28")["receipt"], "cmd-28")
            self.assertEqual(archive.counts()["commands"], 1)

    def test_the_host_adapts_rust_persistence_without_owning_sql_writes(self):
        """26. File-backed scenario versions and seated command identity adapt through Rust."""
        self.assertTrue(core_bridge.persistence_available("/tmp/enedi-m3-probe.sqlite"))
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "adapt.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            campaign = Campaign(
                id="camp",
                scenario_id="square",
                ruleset="ember-lite",
                current_location="square",
            )
            campaign.entities["pc"] = Entity(
                id="pc", kind="pc", name="Ada", data={"hp": 10, "max_hp": 10},
            )
            store.save(campaign)
            store.remember_seated_command(
                "camp", "cmd-26", "play", "digest-26", {"ok": True, "status": "completed"},
            )
            stored = store.seated_command("camp", "cmd-26")
            self.assertEqual(stored["digest"], "digest-26")
            self.assertEqual(stored["result"]["status"], "completed")
            via_rust = core_bridge.store_seated_command(path, "camp", "cmd-26")
            self.assertEqual(via_rust["digest"], "digest-26")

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
