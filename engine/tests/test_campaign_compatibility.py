"""M3 compatibility: unknown schemas stay closed, and rollback uses a copy.

An unknown newer schema is refused and the file is left alone. A current-schema
store beside it still opens. A verified backup restores onto a separate copy so
the live mutate stays put while the copy recovers RNG, the open choice, and the
receipt. A missing or failing graph mirror never changes the SQLite result.
This does not change an executor pin.
"""
from __future__ import annotations

import os
import sqlite3
import tempfile
import unittest

from dmcore.engine import Engine
from dmcore.state import SCHEMA_VERSION, Campaign, Entity, EventRecord, StateStore
from ._util import signature


def _campaign(campaign_id: str, hp: int, event_type: str) -> Campaign:
    campaign = Campaign(
        id=campaign_id,
        scenario_id="square",
        ruleset="ember-lite",
        current_location="square",
    )
    campaign.entities["pc"] = Entity(
        id="pc", kind="pc", name="Vessa", data={"hp": hp, "max_hp": 12},
    )
    campaign.event_log.append(EventRecord(
        id=f"ev-{campaign_id}",
        campaign_id=campaign_id,
        ts="2026-12-17T00:00:00Z",
        type=event_type,
        payload={"note": event_type},
    ))
    return campaign


class CampaignCompatibilityTests(unittest.TestCase):
    def test_an_unknown_schema_is_refused_and_leaves_the_file_alone(self):
        with tempfile.TemporaryDirectory() as folder:
            future_path = os.path.join(folder, "future.sqlite")
            current_path = os.path.join(folder, "current.sqlite")
            future = sqlite3.connect(future_path)
            future.executescript(
                f"""
                PRAGMA user_version={SCHEMA_VERSION + 1};
                CREATE TABLE campaigns (
                    id TEXT PRIMARY KEY,
                    scenario_id TEXT NOT NULL,
                    ruleset TEXT NOT NULL,
                    status TEXT NOT NULL DEFAULT 'active',
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    current_location TEXT,
                    objectives TEXT NOT NULL DEFAULT '{{}}'
                );
                INSERT INTO campaigns
                    (id, scenario_id, ruleset, created_at, updated_at, current_location)
                VALUES ('future', 'square', 'ember-lite', '2026', '2026', 'square');
                """
            )
            future.commit()
            before_rows = list(future.execute(
                "SELECT id, ruleset, current_location FROM campaigns ORDER BY id",
            ))
            before_version = future.execute("PRAGMA user_version").fetchone()[0]
            future.close()

            with self.assertRaises(RuntimeError) as raised:
                StateStore(future_path, enable_mirror=False)
            self.assertIn("newer than supported", str(raised.exception))
            self.assertIn(str(SCHEMA_VERSION + 1), str(raised.exception))

            probe = sqlite3.connect(future_path)
            self.addCleanup(probe.close)
            self.assertEqual(
                probe.execute("PRAGMA user_version").fetchone()[0],
                before_version,
            )
            self.assertEqual(
                list(probe.execute(
                    "SELECT id, ruleset, current_location FROM campaigns ORDER BY id",
                )),
                before_rows,
            )

            current = StateStore(current_path, enable_mirror=False)
            self.addCleanup(current.close)
            current.save(_campaign("kept", 8, "kept-watch"))
            self.assertEqual(current.schema_version(), SCHEMA_VERSION)
            self.assertEqual(
                [event.type for event in current.load_campaign("kept").event_log],
                ["kept-watch"],
            )
            self.assertNotIn(
                "executor",
                current.load_campaign("kept").procedure_state,
            )

    def test_a_backup_rolls_back_on_a_copy_and_leaves_the_live_mutate(self):
        with tempfile.TemporaryDirectory() as folder:
            live_path = os.path.join(folder, "live.sqlite")
            copy_path = os.path.join(folder, "copy.sqlite")
            backup_dir = os.path.join(folder, "backup")
            store = StateStore(live_path, enable_mirror=False)
            played = _campaign("played", 10, "kept-the-map")
            other = _campaign("other", 8, "kept-watch")
            store.save(played)
            store.save(other)
            engine = Engine(store.load_campaign("played"), store=store)
            store.save(engine.campaign)
            choice = {"decision": "decision-1", "actor": "pc", "name": "search"}
            receipt = {
                "id": "rcpt-search",
                "ok": True,
                "outcome": {"id": "waiting"},
                "decision": "decision-1",
            }
            engine.campaign.procedure_state = {"pending": choice}
            engine.campaign.entities["pc"].data["hp"] = 9
            engine.campaign.roller_state = {
                "seed": 3, "version": 3, "state": [1], "gauss": None,
            }
            store.commit_outcome(
                engine.campaign,
                {"type": "kernel_action", "action": "search"},
                state={"pending": "decision-1"},
                receipt=receipt,
            )
            kept = store.load_campaign("played")
            kept_signature = signature(kept)
            kept_log = store.load_action_log("played")
            other_before = signature(store.load_campaign("other"))
            self.assertEqual(kept.roller_state["seed"], 3)
            self.assertEqual(kept.procedure_state["pending"], choice)
            self.assertEqual(len(kept_log), 1)
            self.assertEqual(kept_log[0]["receipt"], receipt)
            self.assertNotIn("executor", kept.procedure_state)

            meta = store.backup(backup_dir)
            self.assertEqual(meta["schema_version"], SCHEMA_VERSION)
            store.close()

            live = StateStore(live_path, enable_mirror=False)
            self.addCleanup(live.close)
            mutated = live.load_campaign("played")
            mutated.procedure_state = {}
            mutated.entities["pc"].data["hp"] = 1
            mutated.roller_state = {
                "seed": 99, "version": 3, "state": [2], "gauss": None,
            }
            live.commit_outcome(
                mutated,
                {"type": "kernel_action", "action": "answer"},
                receipt={
                    "id": "rcpt-answer",
                    "ok": True,
                    "outcome": {"id": "resolved"},
                },
            )
            live_after = signature(live.load_campaign("played"))
            self.assertNotEqual(live_after, kept_signature)
            self.assertEqual(live.load_campaign("played").entities["pc"].hp, 1)
            self.assertEqual(live.load_campaign("played").roller_state["seed"], 99)
            self.assertEqual(
                [row["receipt"]["id"] for row in live.load_action_log("played")],
                ["rcpt-search", "rcpt-answer"],
            )
            self.assertEqual(signature(live.load_campaign("other")), other_before)

            restored = StateStore.restore_from_backup(
                backup_dir, copy_path, enable_mirror=False,
            )
            self.addCleanup(restored.close)
            copy = restored.load_campaign("played")
            self.assertEqual(signature(copy), kept_signature)
            self.assertEqual(copy.entities["pc"].hp, 9)
            self.assertEqual(copy.procedure_state["pending"], choice)
            self.assertEqual(copy.roller_state["seed"], 3)
            self.assertEqual(restored.load_action_log("played"), kept_log)
            self.assertEqual(signature(restored.load_campaign("other")), other_before)
            self.assertNotIn("executor", copy.procedure_state)
            self.assertNotIn(
                "executor",
                restored.load_campaign("other").procedure_state,
            )

            self.assertEqual(signature(live.load_campaign("played")), live_after)
            self.assertEqual(
                [row["receipt"]["id"] for row in live.load_action_log("played")],
                ["rcpt-search", "rcpt-answer"],
            )
            self.assertEqual(signature(live.load_campaign("other")), other_before)

    def test_one_writer_holds_the_store_while_a_second_connection_waits(self):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "campaigns.sqlite")
            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            store.save(_campaign("played", 10, "kept-the-map"))
            store.save(_campaign("other", 8, "kept-watch"))
            other_before = signature(store.load_campaign("other"))
            before = signature(store.load_campaign("played"))

            with store.transaction():
                second = sqlite3.connect(path, timeout=0.05)
                second.execute("PRAGMA busy_timeout=50")
                with self.assertRaises(sqlite3.OperationalError) as raised:
                    second.execute("BEGIN IMMEDIATE")
                self.assertIn("locked", str(raised.exception).lower())
                second.close()
                played = store.load_campaign("played")
                played.entities["pc"].data["hp"] = 9
                store.save(played)

            kept = store.load_campaign("played")
            self.assertEqual(kept.entities["pc"].hp, 9)
            self.assertEqual(signature(store.load_campaign("other")), other_before)
            self.assertNotEqual(signature(kept), before)
            self.assertNotIn("executor", kept.procedure_state)

            released = sqlite3.connect(path, timeout=1.0)
            self.addCleanup(released.close)
            released.execute("PRAGMA busy_timeout=1000")
            released.execute("BEGIN IMMEDIATE")
            released.rollback()
            played = store.load_campaign("played")
            played.status = "active"
            store.save(played)
            self.assertEqual(store.load_campaign("played").entities["pc"].hp, 9)
            self.assertEqual(signature(store.load_campaign("other")), other_before)

    def test_a_missing_or_failing_mirror_leaves_the_sqlite_result_alone(self):
        class BoomMirror:
            def __init__(self):
                self.calls = 0

            def sync_campaign(self, campaign):
                self.calls += 1
                raise RuntimeError("mirror offline")

        with tempfile.TemporaryDirectory() as folder:
            quiet_path = os.path.join(folder, "quiet.sqlite")
            boom_path = os.path.join(folder, "boom.sqlite")
            quiet = StateStore(quiet_path, enable_mirror=False)
            self.addCleanup(quiet.close)
            quiet.save(_campaign("played", 10, "kept-the-map"))
            quiet.save(_campaign("other", 8, "kept-watch"))
            played = quiet.load_campaign("played")
            played.entities["pc"].data["hp"] = 9
            played.procedure_state = {"pending": {"decision": "d1"}}
            played.roller_state = {"seed": 3, "version": 3, "state": [1], "gauss": None}
            quiet.commit_outcome(
                played,
                {"type": "kernel_action", "action": "search"},
                state={"pending": "d1"},
                receipt={"id": "rcpt-mirror", "ok": True},
            )
            quiet_sig = signature(quiet.load_campaign("played"))
            quiet_log = quiet.load_action_log("played")
            other_before = signature(quiet.load_campaign("other"))

            boom = StateStore(boom_path, enable_mirror=False)
            self.addCleanup(boom.close)
            boom.save(_campaign("played", 10, "kept-the-map"))
            boom.save(_campaign("other", 8, "kept-watch"))
            mirror = BoomMirror()
            boom.mirror = mirror
            played = boom.load_campaign("played")
            played.entities["pc"].data["hp"] = 9
            played.procedure_state = {"pending": {"decision": "d1"}}
            played.roller_state = {"seed": 3, "version": 3, "state": [1], "gauss": None}
            boom.commit_outcome(
                played,
                {"type": "kernel_action", "action": "search"},
                state={"pending": "d1"},
                receipt={"id": "rcpt-mirror", "ok": True},
            )
            self.assertEqual(mirror.calls, 1)
            self.assertEqual(signature(boom.load_campaign("played")), quiet_sig)
            self.assertEqual(
                [row["receipt"] for row in boom.load_action_log("played")],
                [row["receipt"] for row in quiet_log],
            )
            self.assertEqual(signature(boom.load_campaign("other")), other_before)
            self.assertNotIn("executor", boom.load_campaign("played").procedure_state)


if __name__ == "__main__":
    unittest.main()
