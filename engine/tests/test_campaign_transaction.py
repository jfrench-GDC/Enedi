"""A failed campaign write restores the previous campaign.

History that already committed still reloads. Another campaign in the same
store is a negative control and stays unchanged. This does not record a seated
command, and it does not change an executor pin.

A crash between the campaign write and the replay entry leaves the previous
campaign. A retry of that step commits once. A duplicate receipt is refused.
"""
import os
import sqlite3
import tempfile
import unittest

from dmcore.engine import Engine, EntityNotFoundError
from dmcore.state import Campaign, Entity, EventRecord, StateStore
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


class CampaignTransactionTests(unittest.TestCase):
    def test_a_failed_write_restores_the_previous_campaign_and_leaves_another(self):
        played = _campaign("played", 10, "kept-the-map")
        other = _campaign("other", 8, "kept-watch")
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "campaigns.sqlite")
            store = StateStore(path, enable_mirror=False)
            store.save(played)
            store.save(other)
            store.close()

            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            reloaded = store.load_campaign("played")
            self.assertEqual([event.type for event in reloaded.event_log], ["kept-the-map"])
            self.assertEqual(
                [event.type for event in store.load_campaign("other").event_log],
                ["kept-watch"],
            )
            self.assertNotIn("executor", reloaded.procedure_state)

            engine = Engine(reloaded, store=store)
            store.save(engine.campaign)
            before = signature(engine.campaign)
            other_before = signature(store.load_campaign("other"))
            self.assertEqual(engine.campaign.entities["pc"].hp, 10)

            engine.campaign.entities["pc"].data["hp"] = 1
            engine.campaign.current_location = "cellar"
            real_upsert = store._upsert_entities

            def upsert(campaign):
                real_upsert(campaign)
                if any(event.type == "wounded" for event in campaign.event_log):
                    raise OSError("disk full")

            store._upsert_entities = upsert
            try:
                with self.assertRaises(OSError):
                    engine.record_event("wounded", {"hp": 1})
            finally:
                store._upsert_entities = real_upsert

            self.assertEqual(signature(engine.campaign), before)
            self.assertEqual(engine.campaign.entities["pc"].hp, 10)
            self.assertEqual(engine.campaign.current_location, "square")
            self.assertEqual(
                [event.type for event in engine.campaign.event_log],
                ["kept-the-map"],
            )
            self.assertNotIn("executor", engine.campaign.procedure_state)
            self.assertEqual(signature(store.load_campaign("played")), before)
            self.assertEqual(signature(store.load_campaign("other")), other_before)
            self.assertEqual(
                [
                    row["type"]
                    for row in store.conn.execute(
                        "SELECT type FROM event_log WHERE campaign_id = ? ORDER BY type",
                        ("played",),
                    )
                ],
                ["kept-the-map"],
            )

            with self.assertRaises(EntityNotFoundError):
                engine.heal("nobody", 1)
            self.assertEqual(signature(engine.campaign), before)
            self.assertEqual(signature(store.load_campaign("other")), other_before)

            store.close()
            reopened = StateStore(path, enable_mirror=False)
            self.addCleanup(reopened.close)
            self.assertEqual(signature(reopened.load_campaign("played")), before)
            self.assertEqual(signature(reopened.load_campaign("other")), other_before)
            self.assertEqual(
                [event.type for event in reopened.load_campaign("played").event_log],
                ["kept-the-map"],
            )
            self.assertEqual(
                [event.type for event in reopened.load_campaign("other").event_log],
                ["kept-watch"],
            )

    def test_a_choice_its_receipt_and_its_replay_commit_or_roll_back_together(self):
        played = _campaign("played", 10, "kept-the-map")
        other = _campaign("other", 8, "kept-watch")
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "campaigns.sqlite")
            store = StateStore(path, enable_mirror=False)
            store.save(played)
            store.save(other)
            store.close()

            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            engine = Engine(store.load_campaign("played"), store=store)
            other_before = signature(store.load_campaign("other"))
            choice = {"decision": "decision-1", "actor": "pc", "name": "search"}
            engine.campaign.procedure_state = {"pending": choice}
            engine.campaign.entities["pc"].data["hp"] = 9
            engine.campaign.roller_state = {"seed": 3, "version": 3, "state": [1], "gauss": None}
            receipt = {"ok": True, "outcome": {"id": "waiting"}, "decision": "decision-1"}
            with store.transaction():
                store.save(engine.campaign)
                store.append_action(
                    engine.campaign.id,
                    {"type": "kernel_action", "action": "search"},
                    state={"pending": "decision-1"},
                    receipt=receipt,
                )

            kept = store.load_campaign("played")
            self.assertEqual(kept.entities["pc"].hp, 9)
            self.assertEqual(kept.procedure_state["pending"], choice)
            self.assertNotIn("executor", kept.procedure_state)
            self.assertEqual(kept.roller_state["seed"], 3)
            log = store.load_action_log("played")
            self.assertEqual(len(log), 1)
            self.assertTrue(log[0]["ok"])
            self.assertEqual(log[0]["receipt"], receipt)
            self.assertEqual(signature(store.load_campaign("other")), other_before)

            kept_signature = signature(kept)
            engine.campaign.procedure_state = {}
            engine.campaign.entities["pc"].data["hp"] = 1
            engine.campaign.roller_state = {"seed": 99, "version": 3, "state": [2], "gauss": None}
            real_append = store.append_action

            def append(*args, **kwargs):
                real_append(*args, **kwargs)
                raise OSError("disk full")

            store.append_action = append
            try:
                with self.assertRaises(OSError):
                    with store.transaction():
                        store.save(engine.campaign)
                        store.append_action(
                            engine.campaign.id,
                            {"type": "kernel_action", "action": "answer"},
                            receipt={"ok": True, "outcome": {"id": "resolved"}},
                        )
            finally:
                store.append_action = real_append

            restored = store.load_campaign("played")
            self.assertEqual(signature(restored), kept_signature)
            self.assertEqual(restored.procedure_state["pending"], choice)
            self.assertEqual(restored.roller_state["seed"], 3)
            self.assertNotIn("executor", restored.procedure_state)
            self.assertEqual(store.load_action_log("played"), log)
            self.assertEqual(signature(store.load_campaign("other")), other_before)

            with self.assertRaises(EntityNotFoundError):
                engine.heal("nobody", 1)
            self.assertEqual(signature(store.load_campaign("played")), kept_signature)
            self.assertEqual(signature(store.load_campaign("other")), other_before)

    def test_a_retry_commits_once_and_a_duplicate_receipt_is_refused(self):
        played = _campaign("played", 10, "kept-the-map")
        other = _campaign("other", 8, "kept-watch")
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "campaigns.sqlite")
            store = StateStore(path, enable_mirror=False)
            store.save(played)
            store.save(other)
            store.close()

            store = StateStore(path, enable_mirror=False)
            self.addCleanup(store.close)
            engine = Engine(store.load_campaign("played"), store=store)
            store.save(engine.campaign)
            before = signature(engine.campaign)
            other_before = signature(store.load_campaign("other"))
            choice = {"decision": "decision-1", "actor": "pc", "name": "search"}
            receipt = {
                "id": "rcpt-search",
                "ok": True,
                "outcome": {"id": "waiting"},
                "decision": "decision-1",
            }
            spec = {"type": "kernel_action", "action": "search"}

            engine.campaign.procedure_state = {"pending": choice}
            engine.campaign.entities["pc"].data["hp"] = 9
            engine.campaign.roller_state = {
                "seed": 3, "version": 3, "state": [1], "gauss": None,
            }
            real_append = store.append_action

            def crash_before_log(*_args, **_kwargs):
                raise OSError("crash between writes")

            store.append_action = crash_before_log
            try:
                with self.assertRaises(OSError):
                    store.commit_outcome(
                        engine.campaign, spec,
                        state={"pending": "decision-1"}, receipt=receipt,
                    )
            finally:
                store.append_action = real_append

            self.assertEqual(signature(store.load_campaign("played")), before)
            self.assertEqual(store.load_action_log("played"), [])
            self.assertEqual(signature(store.load_campaign("other")), other_before)
            self.assertNotIn("executor", store.load_campaign("played").procedure_state)

            restored = store.load_campaign("played")
            engine.campaign.__dict__.clear()
            engine.campaign.__dict__.update(restored.__dict__)
            engine.campaign.procedure_state = {"pending": choice}
            engine.campaign.entities["pc"].data["hp"] = 9
            engine.campaign.roller_state = {
                "seed": 3, "version": 3, "state": [1], "gauss": None,
            }
            store.commit_outcome(
                engine.campaign, spec,
                state={"pending": "decision-1"}, receipt=receipt,
            )

            kept = store.load_campaign("played")
            log = store.load_action_log("played")
            self.assertEqual(kept.entities["pc"].hp, 9)
            self.assertEqual(kept.procedure_state["pending"], choice)
            self.assertEqual(kept.roller_state["seed"], 3)
            self.assertEqual(len(log), 1)
            self.assertEqual(log[0]["receipt"], receipt)
            self.assertNotIn("executor", kept.procedure_state)
            kept_signature = signature(kept)

            engine.campaign.procedure_state = {}
            engine.campaign.entities["pc"].data["hp"] = 1
            engine.campaign.roller_state = {
                "seed": 99, "version": 3, "state": [2], "gauss": None,
            }
            with self.assertRaises(sqlite3.IntegrityError) as raised:
                store.commit_outcome(
                    engine.campaign, spec,
                    state={"pending": "again"},
                    receipt={
                        "id": "rcpt-search",
                        "ok": True,
                        "outcome": {"id": "waiting"},
                        "decision": "decision-1",
                    },
                )
            self.assertIn("duplicate receipt", str(raised.exception))
            self.assertEqual(signature(store.load_campaign("played")), kept_signature)
            self.assertEqual(store.load_action_log("played"), log)
            self.assertEqual(signature(store.load_campaign("other")), other_before)
            self.assertNotIn("executor", store.load_campaign("other").procedure_state)

            with self.assertRaises(EntityNotFoundError):
                engine.heal("nobody", 1)
            self.assertEqual(signature(store.load_campaign("played")), kept_signature)
            self.assertEqual(signature(store.load_campaign("other")), other_before)


if __name__ == "__main__":
    unittest.main()
