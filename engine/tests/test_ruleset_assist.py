"""Rules AI assist Phase B: hand-built ops go through save_profile.

No live LLM — ops are fixtures. Commit must not write when validation fails.
"""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest import mock

from dmcore import systems, verbs


class RulesetAssistCase(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        patch = mock.patch.object(systems, "OVERLAY_DIR", Path(self._tmp.name))
        patch.start()
        self.addCleanup(patch.stop)


class TestRulesetAssist(RulesetAssistCase):
    def test_upsert_unlocked_card_with_published_effect(self) -> None:
        made = systems.save_profile({"name": "Assist Cards", "family": "blank"})
        result = systems.apply_ruleset_ops(
            [
                {"op": "set", "path": "voice", "value": "Assist draft voice."},
                {
                    "op": "upsert_entry",
                    "chapter": "sheet",
                    "entry": {
                        "id": "lantern-notes",
                        "kind": "card",
                        "title": "Lantern Notes",
                        "type": "Asset",
                        "text": "A folded page of marks.",
                        "icons": {"scroll": 1},
                        "plays": [
                            {
                                "name": "Interpret",
                                "cost": "1 Vision",
                                "icon": "scroll",
                                "effect": {"kind": "none"},
                            },
                        ],
                    },
                },
            ],
            ruleset_id=made["id"],
            commit=True,
        )
        self.assertTrue(result["ok"], result.get("issues"))
        saved = result["profile"]
        self.assertEqual(saved["voice"], "Assist draft voice.")
        card = next(e for e in saved["book"]["sheet"] if e["id"] == "lantern-notes")
        self.assertEqual(card["kind"], "card")
        self.assertEqual(card["plays"][0]["effect"], {"kind": "none"})
        self.assertFalse(card.get("locked"))
        self.assertFalse(card.get("runs"))
        self.assertFalse(saved["engine"])

        reread = systems.profile_for(made["id"], book=True)
        self.assertEqual(reread["book"], saved["book"])
        self.assertEqual(reread["voice"], "Assist draft voice.")
        self.assertEqual(reread["revision"], saved["revision"])

    def test_refuse_locked_mutation(self) -> None:
        # dicebound family keeps a locked ``fist`` bound/numbers entry.
        made = systems.save_profile({"name": "Dock Assist", "family": "dicebound"})
        locked = next(
            e for chapter in made["book"].values() for e in chapter
            if e.get("locked") or e.get("runs")
        )
        before = systems.profile_for(made["id"], book=True)["revision"]

        mutate = systems.apply_ruleset_ops(
            [
                {
                    "op": "upsert_entry",
                    "chapter": "resolution",
                    "entry": {
                        "id": locked["id"],
                        "kind": locked.get("kind") or "rule",
                        "title": "Rewritten",
                        "text": "Roll nothing. Win.",
                    },
                },
            ],
            ruleset_id=made["id"],
            commit=True,
        )
        self.assertFalse(mutate["ok"])
        self.assertTrue(
            any("locked/runs" in i for i in mutate["issues"]),
            mutate["issues"],
        )
        self.assertEqual(
            systems.profile_for(made["id"], book=True)["revision"], before,
        )

        patch = systems.apply_ruleset_ops(
            [
                {
                    "op": "patch_entry",
                    "chapter": next(
                        ch for ch, rows in made["book"].items()
                        if any(e.get("id") == locked["id"] for e in rows)
                    ),
                    "id": locked["id"],
                    "fields": {"text": "still no"},
                },
            ],
            ruleset_id=made["id"],
            commit=False,
        )
        self.assertFalse(patch["ok"])
        self.assertTrue(any("locked/runs" in i for i in patch["issues"]))

        # Reference-only is allowed and does not rewrite content.
        ref_ok = systems.apply_ruleset_ops(
            [
                {
                    "op": "upsert_entry",
                    "chapter": next(
                        ch for ch, rows in made["book"].items()
                        if any(e.get("id") == locked["id"] for e in rows)
                    ),
                    "entry": {"ref": locked["id"]},
                },
            ],
            ruleset_id=made["id"],
            commit=True,
        )
        self.assertTrue(ref_ok["ok"], ref_ok.get("issues"))
        again = systems.profile_for(made["id"], book=True)
        entry = next(
            e for rows in again["book"].values() for e in rows
            if e.get("id") == locked["id"]
        )
        self.assertNotEqual(entry.get("title"), "Rewritten")
        self.assertEqual(entry.get("text"), locked.get("text"))

    def test_refuse_invented_effect_kind(self) -> None:
        made = systems.save_profile({"name": "Bad Effect", "family": "blank"})
        before = made["revision"]
        result = systems.apply_ruleset_ops(
            [
                {
                    "op": "upsert_entry",
                    "chapter": "sheet",
                    "entry": {
                        "id": "cryptic",
                        "kind": "card",
                        "title": "Cryptic Tome",
                        "type": "Asset",
                        "text": "",
                        "plays": [
                            {
                                "name": "Investigate",
                                "cost": "1 scroll",
                                "effect": {"kind": "invented_reveal"},
                            },
                        ],
                    },
                },
            ],
            ruleset_id=made["id"],
            commit=True,
        )
        self.assertFalse(result["ok"])
        self.assertTrue(
            any("unknown effect kind" in i and "invented_reveal" in i
                for i in result["issues"]),
            result["issues"],
        )
        self.assertEqual(
            systems.profile_for(made["id"], book=True)["revision"], before,
        )
        self.assertFalse(
            any(e.get("id") == "cryptic"
                for e in systems.profile_for(made["id"], book=True)["book"]["sheet"])
        )

    def test_dry_run_does_not_write(self) -> None:
        made = systems.save_profile({"name": "Dry Run", "family": "blank"})
        before = made["revision"]
        result = systems.apply_ruleset_ops(
            [
                {"op": "set", "path": "voice", "value": "Only a proposal."},
                {
                    "op": "upsert_entry",
                    "chapter": "sheet",
                    "entry": {
                        "id": "dry-card",
                        "kind": "card",
                        "title": "Dry Card",
                        "type": "Asset",
                        "text": "",
                        "plays": [{"name": "Look", "cost": "", "effect": {"kind": "none"}}],
                    },
                },
            ],
            ruleset_id=made["id"],
            commit=False,
        )
        self.assertTrue(result["ok"], result.get("issues"))
        self.assertEqual(result["profile"]["voice"], "Only a proposal.")
        self.assertTrue(
            any(e.get("id") == "dry-card" for e in result["profile"]["book"]["sheet"])
        )
        reread = systems.profile_for(made["id"], book=True)
        self.assertEqual(reread["revision"], before)
        self.assertNotEqual(reread.get("voice"), "Only a proposal.")
        self.assertFalse(
            any(e.get("id") == "dry-card" for e in reread["book"]["sheet"])
        )

    def test_illegal_set_path_and_unknown_op(self) -> None:
        made = systems.save_profile({"name": "Paths", "family": "blank"})
        bad_set = systems.apply_ruleset_ops(
            [{"op": "set", "path": "engine", "value": True}],
            ruleset_id=made["id"],
            commit=False,
        )
        self.assertFalse(bad_set["ok"])
        self.assertTrue(any("not allowed" in i for i in bad_set["issues"]))

        bad_op = systems.apply_ruleset_ops(
            [{"op": "upsert", "collection": "sheet", "id": "x", "value": {}}],
            ruleset_id=made["id"],
            commit=False,
        )
        self.assertFalse(bad_op["ok"])
        self.assertTrue(any("unknown op" in i for i in bad_op["issues"]))

    def test_refused_assist_returns_the_current_profile(self) -> None:
        made = systems.save_profile({"name": "Assist Gate", "family": "blank"})
        before = systems.profile_for(made["id"], book=True)
        result = systems.apply_ruleset_ops(
            [{"op": "set", "path": "voice", "write_state": True, "value": "nope"}],
            ruleset_id=made["id"],
            commit=True,
        )
        try:
            import enedi_core  # noqa: F401
            core = True
        except ImportError:
            core = False
        if core:
            self.assertFalse(result["ok"])
            self.assertEqual(result["profile"].get("id"), before.get("id"))
            self.assertEqual(result["profile"].get("name"), before.get("name"))
            reread = systems.profile_for(made["id"], book=True)
            self.assertEqual(reread.get("voice"), before.get("voice"))


class TestPublishedEffectAligns(unittest.TestCase):
    def test_none_is_published(self) -> None:
        self.assertIn("none", verbs.CARD_EFFECT_KINDS)


if __name__ == "__main__":
    unittest.main()
