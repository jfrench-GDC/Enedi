"""Shipped games whose character creation is written in their own rulebook.

Each rebuilt rulebook is read by Rust from its ``creation`` section alone. Its
answers are compared with the game's earlier rules for the shipped characters
and for drafts with a mistake in each part.
"""
import json
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, creation, systems

BOOKS = Path(__file__).resolve().parents[1] / "rulesets" / "rebuilt"


def _plan(game):
    return json.loads((BOOKS / f"{game}.json").read_text(encoding="utf-8"))["creation"]


def _held(new, old):
    """What the new sheet has under the old one's names. A rating nobody raised
    is written as nought, where the old sheet could leave it out. Boxes to mark
    are numbers a rule can use, and a labelled line is kept as what it says."""
    def trim(value, before):
        if isinstance(before, list) and isinstance(value, dict):
            return [int(name[-1]) for name, free in value.items() if free]
        if isinstance(before, list) and all(isinstance(row, dict) and len(row) == 1 for row in before):
            return [{label: text} for row, text in zip(before, value) for label in row]
        if before == "" and value == 1:
            return ""  # an empty line to write on is a box that is free
        if isinstance(before, dict) and "boxes" in before:
            return {"boxes": value, "shock": 0, "killing": 0}  # nobody starts hurt
        if isinstance(before, list) and isinstance(value, list):
            # A power keeps the price it was bought for beside it.
            return [row.split(" (")[0] if row not in before else row for row in value]
        if isinstance(before, float) and isinstance(value, str):
            return float(value)  # quarters are written out, such as 5.25
        if not isinstance(value, dict) or not isinstance(before, dict):
            return value
        return {name: trim(held, before.get(name)) for name, held in value.items() if name in before or held}

    return {key: trim(new.get(key), before) for key, before in old.items()}


def _mistakes(draft):
    """The draft with one thing wrong or missing at a time."""
    yield {}
    for key, value in draft.items():
        if key != "id":
            yield {k: v for k, v in draft.items() if k != key}
        if isinstance(value, str):
            yield {**draft, key: "Nobody wrote this"}
        if isinstance(value, list) and value:
            yield {**draft, key: value[1:]}
            yield {**draft, key: [*value, value[-1]]}
            yield {**draft, key: [*value, "Nobody wrote this"]}


def _others(plan, draft):
    """The draft with every other answer to each choice, and each rating moved."""
    for section in plan["sections"]:
        for field in section.get("fields", []):
            for option in field.get("options", []):
                yield {**draft, field["key"]: option["id"]}
        held = draft.get(section.get("key"))
        if section["kind"] == "ratings" and isinstance(held, dict):
            for name, by in ((name, by) for name in held for by in (-2, -1, 1, 2)):
                yield {**draft, section["key"]: {**held, name: held[name] + by}}


# Answers the old rules let pass: a word nobody offers read as "none", and a
# skill picked twice counted once. A merit without its cost was free. The form
# now says what is wrong.
REFUSED_NOW = {
    "osr": ("shield",), "fifth": ("shield", "class_skills", "expertise"),
    "fourth": ("shield", "weapon_ability", "alignment", "trained"),
    "coc7": ("method",), "brp": ("method",),
    **{game: ("merits", "flaws") for game in ("storyteller", "world-of-darkness", "vampire-masquerade")},
    "amber": ("rank_strength", "rank_warfare", "powers"),
}


def _let_pass(game, draft):
    for value in (draft.get(key) for key in REFUSED_NOW.get(game, ())):
        if value == "Nobody wrote this":
            return True
        if isinstance(value, list) and ("Nobody wrote this" in value or len(set(value)) < len(value)):
            return True
    return False


class RebuiltCreation(unittest.TestCase):
    def test_every_rebuilt_book_has_nothing_to_repair(self):
        for path in sorted(BOOKS.glob("*.json")):
            with self.subTest(path.stem):
                self.assertEqual(core_bridge.creation_plan("faults", _plan(path.stem)), [])

    def test_a_character_adds_up_as_it_did_before(self):
        for path in sorted(BOOKS.glob("*.json")):
            plan = _plan(path.stem)
            # Ash Ledger shipped no characters. Its form is the other written book's.
            drafts = creation.catalog_drafts({"ash-ledger": "lantern-struggle"}.get(path.stem, path.stem))
            self.assertTrue(drafts, path.stem)
            for draft in [row for whole in drafts for row in (whole, *_mistakes(whole), *_others(plan, whole))]:
                if _let_pass(path.stem, draft):
                    self.assertFalse(core_bridge.creation_plan("check", plan, draft)["ok"])
                    continue
                with self.subTest(path.stem, draft=draft):
                    old = creation.check(path.stem, deepcopy(draft))
                    new = core_bridge.creation_plan("check", plan, draft)
                    self.assertEqual(new["ok"], old["ok"], (new["issues"], old["issues"]))
                    if not old["ok"]:
                        continue
                    self.assertEqual(_held(new["sheet"], old["sheet"]), old["sheet"])
                    # A finished sheet is read again whenever the player comes back to it.
                    again = core_bridge.creation_plan("check", plan, new["sheet"])
                    self.assertEqual(again, new)

    def test_a_saved_book_makes_characters_by_its_own_form(self):
        plan = _plan("tiny")
        cast = [{k: v for k, v in creation.catalog_drafts("tiny")[0].items() if k != "id"}]
        with tempfile.TemporaryDirectory() as folder, patch.object(systems, "OVERLAY_DIR", Path(folder)):
            book = {"id": "my-own-game", "name": "My own game", "family": "blank", "sheet": "written",
                    "creation": plan, "characters": cast}
            systems.save_profile(book)
            saved = systems.profile_for("my-own-game")
            self.assertEqual(saved["creation"], plan)
            self.assertEqual(creation.schema("my-own-game")["title"], plan["title"])
            self.assertEqual(creation.check("my-own-game", {})["issues"][0], "Name your adventurer.")
            self.assertEqual(creation.premades("my-own-game")[0]["sheet"]["max_hp"], 6)
            broken = deepcopy(plan)
            broken["sections"][0]["fields"][1]["type"] = "riddle"
            with self.assertRaisesRegex(ValueError, "sections.0.fields.1.type"):
                systems.save_profile({**book, "creation": broken})
            self.assertEqual(systems.profile_for("my-own-game")["creation"], plan)


if __name__ == "__main__":
    unittest.main()
