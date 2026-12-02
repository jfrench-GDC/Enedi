"""Journal codex: locations, evidence, enemies, gear, and review state."""
from __future__ import annotations

import os
import unittest

from dmcore.serve import build_app
from dmcore.provider import ScriptedProvider

from ._util import make_campaign

HERE = os.path.dirname(__file__)
DOCK = os.path.join(HERE, "..", "scenarios", "nightmare_dicebound.yaml")


class TestJournalCodex(unittest.TestCase):
    def setUp(self) -> None:
        self.sc, self.eng, self.store = make_campaign(DOCK)

    def tearDown(self) -> None:
        self.store.close()

    def test_starting_location_is_in_locations_codex(self) -> None:
        codex = self.eng.journal_codex("pc")
        ids = [e["id"] for e in codex["locations"]]
        self.assertIn("location:the-dock", ids)
        dock = next(e for e in codex["locations"] if e["id"] == "location:the-dock")
        self.assertEqual(dock["status"], "new")
        self.assertTrue(dock["title"])

    def test_move_adds_a_location_entry(self) -> None:
        self.eng.set_location("the-causeway")
        codex = self.eng.journal_codex("pc")
        ids = [e["id"] for e in codex["locations"]]
        self.assertIn("location:the-causeway", ids)

    def test_reading_the_letter_adds_evidence(self) -> None:
        before = {e["id"] for e in self.eng.journal_codex("pc")["evidence"]}
        self.assertNotIn("evidence:jamersons-letter", before)
        self.eng.read("pc", "jamersons-letter")
        after = {e["id"] for e in self.eng.journal_codex("pc")["evidence"]}
        self.assertIn("evidence:jamersons-letter", after)
        row = next(e for e in self.eng.journal_codex("pc")["evidence"]
                   if e["id"] == "evidence:jamersons-letter")
        self.assertIn("Minster-on-Sea", row["text"] + row["title"])

    def test_inspectors_letter_entry_embeds_the_page(self) -> None:
        self.eng.read("pc", "jamersons-letter")
        row = next(
            e for e in self.eng.journal_codex("pc")["scenario"]
            if e["id"] == "scenario:jamerson-letter"
        )
        self.assertEqual(row["page_name"], "Jamerson's Letter")
        self.assertIn("Harbour Inn", row["page"])
        self.assertIn("warm from my coat", row["text"])

    def test_taking_the_lantern_adds_gear(self) -> None:
        self.eng.glance("pc")
        self.eng.take("pc", "lantern")
        gear = {e["id"] for e in self.eng.journal_codex("pc")["gear"]}
        self.assertIn("gear:lantern", gear)

    def test_seeing_an_enemy_adds_enemies_entry(self) -> None:
        pc = self.eng._resolve("pc")
        self.eng._scene(pc, create=True)["threat"] = True
        here = self.eng.campaign.current_location
        for e in self.eng.campaign.entities.values():
            if e.kind == "enemy" and e.data.get("encounter") == "red-procession":
                e.data["location"] = here
        self.eng._journal_see_enemies_here(pc)
        enemies = {e["id"] for e in self.eng.journal_codex("pc")["enemies"]}
        self.assertTrue(any(i.startswith("enemy:") for i in enemies), enemies)

    def test_review_marks_entry_reviewed(self) -> None:
        codex = self.eng.journal_codex("pc")
        eid = codex["locations"][0]["id"]
        self.assertEqual(codex["locations"][0]["status"], "new")
        self.eng.review_journal_entry("pc", eid)
        again = self.eng.journal_codex("pc")
        row = next(e for e in again["locations"] if e["id"] == eid)
        self.assertEqual(row["status"], "reviewed")

    def test_scenario_entries_still_surface(self) -> None:
        codex = self.eng.journal_codex("pc")
        self.assertTrue(codex["scenario"] or self.eng.journal_for("pc"))


class TestJournalCodexServer(unittest.TestCase):
    def setUp(self) -> None:
        self.app = build_app(
            DOCK, db=":memory:", campaign_id="codex-srv",
            provider=ScriptedProvider(["The fog holds."]),
            seed=1, token="codex-token",
        )

    def tearDown(self) -> None:
        self.app.store.close()

    def test_state_includes_journal_codex(self) -> None:
        payload = self.app.state_payload()
        self.assertIn("journal_codex", payload)
        self.assertIn("locations", payload["journal_codex"])
        self.assertIn("evidence", payload["journal_codex"])
        self.assertIn("enemies", payload["journal_codex"])
        self.assertIn("gear", payload["journal_codex"])
        self.assertIn("scenario", payload["journal_codex"])

    def test_review_endpoint_persists(self) -> None:
        payload = self.app.state_payload()
        loc = payload["journal_codex"]["locations"][0]
        self.assertEqual(loc["status"], "new")
        ok, err = self.app.review_journal(loc["id"])
        self.assertTrue(ok, err)
        again = self.app.state_payload()
        row = next(e for e in again["journal_codex"]["locations"] if e["id"] == loc["id"])
        self.assertEqual(row["status"], "reviewed")


if __name__ == "__main__":
    unittest.main()
