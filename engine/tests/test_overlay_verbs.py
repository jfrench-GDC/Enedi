"""Overlay save refuses unknown effect/icon/clock verbs (platform P1)."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest import mock

from dmcore import kernels, systems, verbs
from dmcore.scenario import Scenario


class OverlayVerbCase(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        patch = mock.patch.object(systems, "OVERLAY_DIR", Path(self._tmp.name))
        patch.start()
        self.addCleanup(patch.stop)


class TestPublishedVocab(unittest.TestCase):
    def test_clock_verbs_align_with_scenario(self) -> None:
        self.assertEqual(verbs.CLOCK_VERBS, Scenario.CLOCK_VERBS)
        self.assertEqual(verbs.CARD_EFFECT_KINDS, frozenset(kernels.EFFECTS))
        self.assertEqual(verbs.CARD_ICONS, frozenset(kernels.ICONS))
        published = verbs.published()
        self.assertEqual(set(published["clock_verbs"]), verbs.CLOCK_VERBS)
        self.assertEqual(set(published["effect_kinds"]), verbs.CARD_EFFECT_KINDS)
        self.assertEqual(set(published["icons"]), verbs.CARD_ICONS)


class TestOverlayRefuse(OverlayVerbCase):
    def test_invented_effect_kind_is_rejected(self) -> None:
        made = systems.save_profile({"name": "Bad Card", "family": "blank"})
        made["book"]["sheet"] = [
            {"kind": "card", "title": "Cryptic Tome", "type": "Asset", "text": "",
             "plays": [{"name": "Investigate", "cost": "1 scroll",
                        "effect": {"kind": "invented_reveal"}}]},
        ]
        with self.assertRaises(ValueError) as raised:
            systems.save_profile(made)
        self.assertIn("unknown effect kind", str(raised.exception))
        self.assertIn("invented_reveal", str(raised.exception))
        # Nothing written for the bad save; the blank overlay stays as first save.
        reread = systems.profile_for(made["id"], book=True)
        self.assertEqual(reread["revision"], made["revision"])

    def test_unknown_icon_and_clock_verb_are_rejected(self) -> None:
        made = systems.save_profile({"name": "Icon Scratch", "family": "blank"})
        made["book"]["sheet"] = [
            {"kind": "card", "title": "Sigil", "type": "Asset", "text": "",
             "icons": ["not_an_icon"],
             "plays": [{"name": "Ward", "cost": "", "icon": "skull",
                        "effect": {"kind": "none"}}]},
        ]
        with self.assertRaises(ValueError) as raised:
            systems.save_profile(made)
        self.assertIn("unknown icon", str(raised.exception))

        made["book"]["sheet"] = []
        made["book"]["clocks"] = [
            {"kind": "clock", "title": "Pressure", "size": 4, "text": "",
             "do": "omen_meter"},
        ]
        with self.assertRaises(ValueError) as raised:
            systems.save_profile(made)
        self.assertIn("clock verb", str(raised.exception))
        self.assertIn("omen_meter", str(raised.exception))

    def test_dicebound_shaped_card_overlay_validates(self) -> None:
        made = systems.save_profile({"name": "Lantern Notes", "family": "dicebound"})
        made["book"]["sheet"] = [
            {"kind": "card", "title": "Lantern Notes", "type": "Asset",
             "text": "A folded page of marks.",
             "icons": {"scroll": 2, "tentacle": 1},
             "plays": [
                 {"name": "Interpret", "cost": "1 Vision", "icon": "scroll",
                  "effect": {"kind": "none"}},
                 {"name": "Unravel", "cost": "1 Resolve", "icon": "tentacle",
                  "effect": {"kind": "adjust"}},
             ]},
        ]
        saved = systems.save_profile(made)
        self.assertFalse(saved["engine"], "custom overlay is book-only without kernels")
        self.assertEqual(saved["runtime_status"], "book_only")
        card = next(e for e in saved["book"]["sheet"] if e["title"] == "Lantern Notes")
        self.assertEqual(card["icons"], {"scroll": 2, "tentacle": 1})
        self.assertEqual(card["plays"][0]["effect"], {"kind": "none"})
        self.assertEqual(card["plays"][0]["icon"], "scroll")
        self.assertEqual(card["plays"][1]["effect"], {"kind": "adjust"})

    def test_book_only_cannot_claim_engine_true(self) -> None:
        saved = systems.save_profile({
            "name": "Prose Only", "family": "blank", "engine": True,
        })
        self.assertNotIn(saved["id"], systems.PROFILES)
        self.assertFalse(saved["engine"])
        self.assertEqual(saved["runtime_status"], "book_only")

    def test_builtin_profiles_still_validate_on_save(self) -> None:
        for ruleset_id in ("dicebound", "quorum"):
            profile = systems.profile_for(ruleset_id, book=True)
            verbs.check_book(profile["book"])
            saved = systems.save_profile({
                "id": ruleset_id,
                "name": profile["name"],
                "notes": profile.get("notes") or "",
            })
            self.assertTrue(saved["engine"])
            self.assertEqual(saved["runtime_status"], "builtin")


class TestScenarioClockHardError(unittest.TestCase):
    def test_unknown_do_is_a_hard_issue(self) -> None:
        from dmcore.author import check_document

        sc = Scenario.from_dict({
            "id": "clock-check",
            "ruleset": "ember-lite",
            "starting_location": "a",
            "locations": [
                {"id": "a", "name": "A", "exits": ["b"],
                 "clock": [{"after_round": 1, "do": "invented_tick"}]},
                {"id": "b", "name": "B", "exits": ["a"]},
            ],
        })
        issues = sc.validate()
        hard = [i for i in issues if not str(i).startswith("warning:")]
        self.assertTrue(
            any("invented_tick" in i and "not supported" in i for i in hard),
            issues,
        )
        checked = check_document({
            "id": "clock-check",
            "ruleset": "ember-lite",
            "starting_location": "a",
            "locations": [
                {"id": "a", "name": "A", "exits": ["b"],
                 "clock": [{"after_round": 1, "do": "invented_tick"}]},
                {"id": "b", "name": "B", "exits": ["a"]},
            ],
            "objectives": [{"name": "Stay"}],
        })
        self.assertFalse(checked["ok"])
        self.assertTrue(any("invented_tick" in i for i in checked["issues"]))


if __name__ == "__main__":
    unittest.main()
