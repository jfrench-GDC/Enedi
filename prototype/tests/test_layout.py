"""The screen builder follows the mechanics, and a saved arrangement round-trips."""
from __future__ import annotations

import unittest

from dmcore.systems import default_layout, normalize_layout, profile_for


class TestScreenLayout(unittest.TestCase):
    def test_each_ruleset_starts_with_only_its_own_blocks(self) -> None:
        dice = profile_for("dicebound")
        play = dice["layout"]["player"]["play"]
        self.assertEqual(play[:2], ["scene", "seen"])
        self.assertIn("improvised", play)
        self.assertIn("reactions", play)
        self.assertNotIn("hands", play)
        self.assertEqual(dice["layout"]["player"]["hands"], ["hands"])
        self.assertEqual(dice["layout"]["player"]["journal"], ["journal"])
        self.assertEqual(dice["layout"]["player"]["hero"], ["sheet", "conditions"])
        self.assertEqual(dice["layout"]["gm"]["scene"], ["narration", "advance"])
        self.assertEqual(dice["layout"]["gm"]["table"][:1], ["sheet"])

        coc = profile_for("coc7")["layout"]["player"]
        flat = [block for zone in coc.values() for block in zone]
        self.assertNotIn("hands", flat)
        self.assertNotIn("improvised", flat)
        self.assertNotIn("reactions", flat)
        self.assertIn("sheet", coc["hero"])
        self.assertIn("journal", coc["journal"])
        self.assertEqual(coc["hands"], [])
        self.assertIsNone(profile_for("coc7")["rail"]["hands"])
        self.assertEqual(default_layout(profile_for("coc7")), profile_for("coc7")["layout"])

    def test_a_saved_arrangement_keeps_order_and_drops_unknown_blocks(self) -> None:
        profile = profile_for("dicebound")
        laid = normalize_layout(profile, {
            "player": {"hero": ["hands", "sheet"], "play": ["not-a-block", "scene"], "off": ["pack"]},
            "gm": {"table": ["narration"]},
        })
        self.assertEqual(laid["player"]["hero"][:2], ["hands", "sheet"])
        self.assertEqual(laid["player"]["play"][0], "scene")
        self.assertNotIn("not-a-block", laid["player"]["play"])
        self.assertNotIn("hands", laid["player"]["play"])
        self.assertEqual(laid["player"]["off"], ["pack"])
        self.assertNotIn("pack", laid["player"]["pack"])
        self.assertEqual(laid["gm"]["table"][0], "narration")
        self.assertIn("advance", laid["gm"]["scene"])
        self.assertIn("combatants", laid["gm"]["table"])

    def test_legacy_play_hands_migrates_to_hands_zone(self) -> None:
        profile = profile_for("dicebound")
        laid = normalize_layout(profile, {
            "player": {
                "play": ["scene", "seen", "hands", "actions"],
                "hero": ["sheet"],
                "pack": ["pack"],
            },
            "gm": {},
        })
        self.assertNotIn("hands", laid["player"]["play"])
        self.assertEqual(laid["player"]["hands"], ["hands"])
        self.assertIn("journal", laid["player"]["journal"])

    def test_turning_a_mechanic_off_removes_its_block(self) -> None:
        profile = dict(profile_for("dicebound"))
        profile["hands"] = False
        profile["reactions"] = False
        laid = normalize_layout(profile, profile_for("dicebound")["layout"])
        flat = [block for zone in laid["player"].values() for block in zone]
        self.assertNotIn("hands", flat)
        self.assertNotIn("reactions", flat)
        self.assertIn("scene", laid["player"]["play"])
        self.assertEqual(laid["player"]["hands"], [])
