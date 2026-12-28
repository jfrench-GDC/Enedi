"""Live play loads the campaign package pin, not a later file on disk."""

from __future__ import annotations

import json
import os
import shutil
import sqlite3
import tempfile
import unittest

from dmcore.serve import build_app


HERE = os.path.dirname(__file__)
DOCK = os.path.join(HERE, "..", "scenarios", "nightmare_dicebound.yaml")
JOURNAL = os.path.join(HERE, "..", "scenarios", "minster_journal.yaml")


class CampaignPinPlay(unittest.TestCase):
    def test_a_pinned_campaign_keeps_the_kept_copy_after_the_live_file_changes(self):
        with tempfile.TemporaryDirectory() as folder:
            live = os.path.join(folder, "nightmare_dicebound.yaml")
            shutil.copy(DOCK, live)
            shutil.copy(JOURNAL, os.path.join(folder, "minster_journal.yaml"))
            db = os.path.join(folder, "studio.sqlite")
            first = build_app(live, db=db, campaign_id="solo", seed=1, token="pin-token")
            title = first.scenario.title
            campaign_id = first.engine.campaign.id
            first.store.close()

            copy = os.path.join(folder, "community-packages", "listing_scenario_dock", "2")
            os.makedirs(copy)
            shutil.copy(live, os.path.join(copy, "nightmare_dicebound.yaml"))
            shutil.copy(JOURNAL, os.path.join(copy, "minster_journal.yaml"))
            with open(os.path.join(copy, "installed.json"), "w", encoding="utf-8") as handle:
                json.dump(
                    {
                        "file": "nightmare_dicebound.yaml",
                        "kind": "scenario",
                        "item_id": first.scenario.id,
                        "version": 2,
                        "listing_key": "listing/scenario/dock",
                        "local_id": first.scenario.id,
                    },
                    handle,
                )
            pin = {
                "campaign_id": campaign_id,
                "scenario": {
                    "kind": "scenario",
                    "item_id": first.scenario.id,
                    "version": 2,
                    "sha256": "scenario-2",
                    "listing_key": "listing/scenario/dock",
                },
                "ruleset": {
                    "kind": "ruleset",
                    "item_id": first.scenario.ruleset,
                    "version": 0,
                    "sha256": "",
                    "listing_key": f"catalog:ruleset:{first.scenario.ruleset}",
                },
            }
            conn = sqlite3.connect(db)
            conn.execute(
                "INSERT INTO campaign_package_pins (campaign_id, pin, previous) VALUES (?, ?, NULL)",
                (campaign_id, json.dumps(pin)),
            )
            conn.commit()
            conn.close()

            with open(live, encoding="utf-8") as handle:
                changed = handle.read().replace(f"title: {title}", "title: Changed Dock", 1)
            with open(live, "w", encoding="utf-8") as handle:
                handle.write(changed)

            resumed = build_app(live, db=db, campaign_id="solo", seed=1, token="pin-token")
            try:
                self.assertEqual(resumed.scenario.title, title)
                self.assertNotEqual(resumed.scenario.title, "Changed Dock")
            finally:
                resumed.store.close()
