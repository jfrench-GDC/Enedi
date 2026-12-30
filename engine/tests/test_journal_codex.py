"""Journal codex: locations, evidence, enemies, gear, and review state."""
from __future__ import annotations

import os
import unittest

from dmcore.serve import build_app
from dmcore.provider import ScriptedProvider

from ._util import make_campaign

HERE = os.path.dirname(__file__)
DOCK = os.path.join(HERE, "python_games", "scenarios", "nightmare_dicebound.yaml")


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
        self.assertNotIn("Harbour Inn", row["page"])
        self.assertIn("find me on the island", row["page"])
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
        row = next(e for e in self.eng.journal_codex("pc")["enemies"]
                   if e["id"].startswith("enemy:"))
        self.assertIn("Corrupt townsfolk", row["text"])
        self.assertFalse(row.get("expansions"))

    def test_drawing_a_threat_adds_enemies_entry(self) -> None:
        pc = self.eng._resolve("pc")
        self.eng._raise_threat(self.eng._scene(pc, create=True))
        self.eng._draw_threat()
        enemies = {e["id"] for e in self.eng.journal_codex("pc")["enemies"]}
        self.assertIn("enemy:red-townsman", enemies)

    def test_enemy_attack_and_defeat_expand_the_enemies_card(self) -> None:
        from tests._util import FakeRoller
        pc = self.eng._resolve("pc")
        here = self.eng.campaign.current_location
        foe = self.eng.campaign.entities["enemy-Red Townsman"]
        foe.data["location"] = here
        self.eng._raise_threat(self.eng._scene(pc, create=True))
        self.eng._journal_see_enemies_here(pc)
        self.eng.roller = FakeRoller([10])
        pending = self.eng.begin_pending_attack(pc, foe.id)
        self.assertIsNotNone(pending)
        row = next(e for e in self.eng.journal_codex("pc")["enemies"]
                   if e["id"] == "enemy:red-townsman")
        attacks = [x.get("text") for x in (row.get("expansions") or [])]
        self.assertIn("Attack: 1d4", attacks)
        self.assertFalse(any("Total health" in (t or "") for t in attacks))
        # Put them down — max HP is learned only then.
        self.eng.apply_damage(foe.id, 99, source="test")
        row = next(e for e in self.eng.journal_codex("pc")["enemies"]
                   if e["id"] == "enemy:red-townsman")
        lines = [x.get("text") for x in (row.get("expansions") or [])]
        self.assertIn("Attack: 1d4", lines)
        self.assertIn("Total health: 3", lines)

    def test_enemy_row_carries_card_fields_without_spoilers(self) -> None:
        pc = self.eng._resolve("pc")
        here = self.eng.campaign.current_location
        foe = self.eng.campaign.entities["enemy-Red Townsman"]
        foe.data["location"] = here
        self.eng._raise_threat(self.eng._scene(pc, create=True))
        row = next(e for e in self.eng.journal_codex("pc")["enemies"]
                   if e["title"] == "Red Townsman")
        self.assertEqual(row["name"], "Red Townsman")
        self.assertNotIn("hp", row)
        self.assertNotIn("damage", row)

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


class TestEnemiesCodexEveryRuleset(unittest.TestCase):
    """A foe the desk shows in a fight is in the Enemies tab, whatever the system."""

    def test_foes_in_a_fight_reach_the_enemies_tab(self) -> None:
        import glob
        checked = 0
        for path in sorted(glob.glob(os.path.join(HERE, "python_games", "scenarios", "*.yaml"))):
            if path.endswith("_journal.yaml"):
                continue
            app = build_app(
                path, db=":memory:", campaign_id="codex-all",
                provider=ScriptedProvider(["ok"]), seed=1, token="t",
            )
            try:
                eng = app.engine
                pcs = [e for e in eng.campaign.entities.values() if e.kind == "pc"]
                placed = sorted({
                    str(e.data.get("location")) for e in eng.campaign.entities.values()
                    if e.kind == "enemy" and e.data.get("location")
                })
                if not pcs or not placed:
                    continue
                eng.campaign.current_location = placed[0]
                eng._raise_threat(eng._scene(pcs[0], create=True))
                payload = app.state_payload()
                shown = {e["name"] for e in payload["enemies"]}
                filed = {e["name"] for e in payload["journal_codex"]["enemies"]}
                self.assertTrue(shown, path)
                self.assertLessEqual(shown, filed, path)
                seen = eng._resolve(pcs[0].id).data.get("seen_enemies") or []
                self.assertTrue(seen, path)
                checked += 1
            finally:
                app.store.close()
        self.assertGreaterEqual(checked, 4)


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
