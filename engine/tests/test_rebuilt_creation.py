"""Shipped games whose character creation is written in their own rulebook.

Each rebuilt rulebook is read by Rust from its ``creation`` section alone. Its
answers are compared with those kept from the game's earlier rules, for the shipped
characters and for drafts with a mistake in each part.
"""
import json
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path

from tests.rust_table import Refused, call, cast, save_book

# What the game's earlier rules and the new form agreed on, draft by draft: the
# changes from the finished character, or the first thing that is wrong.
CHECKED = Path(__file__).parent / "fixtures" / "creation_checked.json"

BOOKS = {path.stem: book for path in sorted((Path(__file__).resolve().parents[1] / "rulesets").glob("*.json"))
         if "procedures" in (book := json.loads(path.read_text(encoding="utf-8")))}


def _plan(game):
    return BOOKS[game]["creation"]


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


class RebuiltCreation(unittest.TestCase):
    def test_every_rebuilt_book_has_nothing_to_repair(self):
        for game in BOOKS:
            with self.subTest(game):
                self.assertEqual(call("creation", "faults", _plan(game)), [])

    def test_a_character_adds_up_as_it_did_before(self):
        for game, answers in json.loads(CHECKED.read_text(encoding="utf-8")).items():
            plan, answers = _plan(game), iter(answers)
            # Ash Ledger shipped no characters. Its form is the other written book's.
            for whole in (row["draft"] for row in cast({"ash-ledger": "lantern-struggle"}.get(game, game))):
                before = call("creation", "check", plan, whole)["sheet"]
                for draft in (whole, *_mistakes(whole), *_others(plan, whole)):
                    with self.subTest(game, draft=draft):
                        new, answer = call("creation", "check", plan, draft), next(answers)
                        self.assertEqual(new["ok"], isinstance(answer, dict), new["issues"])
                        if not new["ok"]:
                            self.assertEqual(new["issues"][0], answer)
                            continue
                        gone = ("-", *answer.get("-", ()))
                        known = {key: value for key, value in {**before, **answer}.items() if key not in gone}
                        self.assertEqual(new["sheet"], known)
                        # A finished sheet is read again whenever the player comes back to it.
                        self.assertEqual(call("creation", "check", plan, new["sheet"]), new)
            self.assertEqual(list(answers), [], game)

    def test_a_saved_book_makes_characters_by_its_own_form(self):
        plan = _plan("tiny")
        book = {"id": "my-own-game", "name": "My own game", "family": "blank", "sheet": "written",
                "creation": plan, "characters": [cast("tiny")[0]["draft"]]}
        shelf = tempfile.TemporaryDirectory()
        self.addCleanup(shelf.cleanup)
        folder = shelf.name
        save_book(folder, book)
        saved = json.loads((Path(folder) / "rulesets" / "my-own-game.json").read_text(encoding="utf-8"))
        self.assertEqual(saved["creation"], plan)
        self.assertEqual(call("creation", "form", saved["creation"], {})["title"], plan["title"])
        self.assertEqual(call("creation", "check", saved["creation"], {})["issues"][0], "Name your adventurer.")
        self.assertEqual(call("creation", "check", saved["creation"], saved["characters"][0])["sheet"]["max_hp"], 6)
        broken = deepcopy(plan)
        broken["sections"][0]["fields"][1]["type"] = "riddle"
        with self.assertRaisesRegex(Refused, "sections.0.fields.1.type"):
            save_book(folder, {**book, "creation": broken})
        self.assertEqual(json.loads((Path(folder) / "rulesets" / "my-own-game.json").read_text(encoding="utf-8")), saved)


if __name__ == "__main__":
    unittest.main()
