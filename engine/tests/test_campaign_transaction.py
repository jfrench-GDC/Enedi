"""A failed campaign write restores the previous campaign.

History that already committed still reloads. Another campaign in the same
store is a negative control and stays unchanged. This does not record a seated
command, and it does not change an executor pin.
"""
import os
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


if __name__ == "__main__":
    unittest.main()
