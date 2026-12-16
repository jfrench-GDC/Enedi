"""Kit objects compile, and a versioned play keeps its amount when the target changes."""

import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

STUDIO = Path(__file__).resolve().parents[2] / "studio"
if str(STUDIO) not in sys.path:
    sys.path.insert(0, str(STUDIO))

from build_catalog import project, save_studio_book  # noqa: E402

from dmcore import systems  # noqa: E402
from dmcore.contract import compile_profile  # noqa: E402


SEND = {
    "name": "Send",
    "timing": "play",
    "target": "ally",
    "zone": "hand",
    "cost": {"resource": "action", "amount": 1},
    "effect": {
        "operation": "move",
        "target": "ally",
        "amount": 2,
        "parameters": {"what": "counters"},
    },
}

PROCEDURES = {
    "version": 1,
    "revision": "kit-1",
    "procedures": [{
        "id": "search",
        "label": "Search",
        "steps": [{"op": "set", "name": "total", "type": "number", "value": {"lit": 1}}],
    }],
}


def _kit():
    return {
        "items": {"lamp": {"id": "lamp", "name": "Lamp", "light": 1, "abilities": [dict(SEND, name="Shine")]}},
        "cards": {"gift": {"id": "gift", "name": "Gift", "plays": [SEND]}},
        "tokens": {"mark": {"id": "mark", "name": "Mark", "plays": [dict(SEND, name="Stamp")]}},
        "dice": {"d6": {"id": "d6", "name": "Six", "sides": 6}},
        "enemies": {"rat": {"id": "rat", "name": "Rat", "abilities": [dict(SEND, name="Bite")]}},
    }


class TestKitDefinitions(unittest.TestCase):
    def test_items_cards_tokens_dice_and_enemies_compile(self):
        compiled = compile_profile({
            "id": "kit-book",
            "name": "Kit Book",
            "family": "blank",
            "sheet": "written",
            "procedures": PROCEDURES,
            "kit": _kit(),
        })
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        resources = compiled["plan"]["document"]["resources"]
        self.assertTrue(any(row["id"] == "lamp.light" and row["initial"] == 1 for row in resources))
        self.assertTrue(any(row["id"] == "d6.sides" and row["initial"] == 6 for row in resources))
        procedures = compiled["plan"]["document"]["procedures"]
        for ident in ("items-lamp-shine", "cards-gift-send", "tokens-mark-stamp", "enemies-rat-bite"):
            self.assertTrue(any(row["id"] == ident for row in procedures), ident)
        self.assertNotIn("lamp", compiled["sources"])
        self.assertEqual(compiled["sources"]["lamp.light"], "kit.items.lamp.light")

    def test_reopening_twice_keeps_the_amount_when_the_target_changes(self):
        with TemporaryDirectory() as directory:
            with patch.object(systems, "OVERLAY_DIR", Path(directory)):
                made = systems.save_profile({"name": "Kit Book", "family": "blank"})
                draft = project(made, {})
                draft["world"] = {"climates": {"fog": {"label": "Fog", "severity": 1, "vision": 0, "sanity": 0}}}
                draft["kit"] = _kit()
                draft["mechanics"] = {**draft["mechanics"], "procedures": PROCEDURES}
                draft["procedures_intent"] = "replace"
                draft["chapters"].append({
                    "id": "sheet",
                    "entries": [{
                        "id": "gift",
                        "kind": "card",
                        "title": "Gift",
                        "text": "",
                        "type": "Item",
                        "plays": [SEND],
                    }],
                })
                first = save_studio_book(draft, {})
                second = save_studio_book(first, {})
                play = _play(second)
                self.assertEqual(play["effect"]["amount"], 2)
                play["target"] = "opponent"
                play["effect"]["target"] = "opponent"
                kit_play = second["kit"]["cards"]["gift"]["plays"][0]
                kit_play["target"] = "opponent"
                kit_play["effect"]["target"] = "opponent"
                saved = save_studio_book(second, {})
                again = _play(saved)
                self.assertEqual(again["target"], "opponent")
                self.assertEqual(again["effect"]["target"], "opponent")
                self.assertEqual(again["effect"]["amount"], 2)
                self.assertEqual(again["effect"]["parameters"], {"what": "counters"})
                live = systems.profile_for(saved["id"], book=True)
                compiled = compile_profile(live)
                self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
                play = next(
                    row for row in compiled["plan"]["document"]["procedures"]
                    if row["id"] == "cards-gift-send"
                )
                self.assertEqual(play["steps"][0]["amount"]["lit"], 2)
                self.assertEqual(again["effect"]["amount"], 2)

    def test_an_unsupported_effect_is_refused(self):
        broken = {
            "name": "Send",
            "cost": {"resource": "action", "amount": 1},
            "effect": {"nope": 1},
        }
        compiled = compile_profile({
            "id": "kit-book",
            "family": "blank",
            "sheet": "written",
            "procedures": PROCEDURES,
            "kit": {"cards": {"gift": {"id": "gift", "name": "Gift", "plays": [broken]}}},
        })
        self.assertFalse(compiled["ok"])
        self.assertTrue(any("unsupported effect" in row["message"] for row in compiled["diagnostics"]))
        with TemporaryDirectory() as directory:
            with patch.object(systems, "OVERLAY_DIR", Path(directory)):
                made = systems.save_profile({"name": "Kit Book", "family": "blank"})
                draft = project(made, {})
                draft["chapters"].append({
                    "id": "sheet",
                    "entries": [{
                        "id": "gift", "kind": "card", "title": "Gift", "text": "", "type": "Item",
                        "plays": [broken],
                    }],
                })
                with self.assertRaises(ValueError) as caught:
                    save_studio_book(draft, {})
                self.assertIn("unsupported effect", str(caught.exception))


def _play(saved: dict) -> dict:
    sheet = next(chapter for chapter in saved["chapters"] if chapter["id"] == "sheet")
    card = next(entry for entry in sheet["entries"] if entry["id"] == "gift")
    return card["plays"][0]
