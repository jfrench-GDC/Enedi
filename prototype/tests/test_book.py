"""The rulebook the rules editor shows: families, chapters, and what saving keeps."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest import mock

from dmcore import book, systems


def _entries(profile: dict) -> dict:
    return {entry["id"]: entry for rows in profile["book"].values() for entry in rows}


class BookCase(unittest.TestCase):
    """Saves go to a scratch folder, never to the repo's ``rulesets``."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        patch = mock.patch.object(systems, "OVERLAY_DIR", Path(self._tmp.name))
        patch.start()
        self.addCleanup(patch.stop)


class TestFamilies(unittest.TestCase):
    def test_every_family_has_a_book_the_page_can_draw(self) -> None:
        shapes = {shape["id"] for shape in book.SHAPES}
        self.assertEqual(len(book.CHAPTERS), 10)
        self.assertEqual(len(book.FAMILIES), 19)  # studied lines + Dicebound, pool, Quorum, blank
        for family in book.FAMILIES:
            composed = book.compose(family["id"], family["sheet"], False)
            self.assertEqual(set(composed), set(book.CHAPTER_IDS), family["id"])
            ids = [entry["id"] for rows in composed.values() for entry in rows]
            self.assertEqual(len(ids), len(set(ids)), family["id"])
            self.assertTrue(composed["play"], family["id"])
            self.assertTrue(composed["run"], family["id"])
            for rows in composed.values():
                for entry in rows:
                    self.assertIn(entry["kind"], book.KINDS)
                    self.assertFalse(entry["runs"], "nothing runs without an engine")
                    if entry["kind"] == "resolution":
                        self.assertIn(entry["shape"], shapes)
            if family["id"] != "blank":
                self.assertTrue(composed["sheet"], family["id"])
                self.assertTrue(composed["resolution"], family["id"])
        blank = book.compose("blank", "written", False)
        for chapter in book.CHAPTER_IDS:
            if chapter in ("play", "run"):
                self.assertTrue(blank[chapter], chapter)
            else:
                self.assertEqual(blank[chapter], [], chapter)

    def test_some_games_resolve_in_more_than_one_way(self) -> None:
        for family in ("dicebound", "fitd", "gumshoe", "osr"):
            composed = book.compose(family, book.family_sheet(family), False)
            rolls = [e for e in composed["resolution"] if e["kind"] == "resolution"]
            self.assertGreater(len(rolls), 1, family)

    def test_a_family_leaves_out_the_chapters_it_does_not_use(self) -> None:
        listed = {family["id"]: family for family in book.family_list()}
        self.assertNotIn("clocks", listed["amber"]["chapters"])
        self.assertNotIn("scene", listed["storyteller"]["chapters"])
        self.assertIn("clocks", listed["fitd"]["chapters"])
        self.assertEqual(listed["blank"]["chapters"], ["play", "run"])
        for family in book.FAMILIES:
            self.assertIn("play", listed[family["id"]]["chapters"], family["id"])
            self.assertIn("run", listed[family["id"]]["chapters"], family["id"])

    def test_a_name_becomes_an_id(self) -> None:
        self.assertEqual(book.slug("Night Shift!"), "night-shift")
        self.assertEqual(book.slug("13th Age"), "r-13th-age")
        self.assertEqual(book.slug("  "), "")


class TestBuiltInBooks(BookCase):
    def test_dicebound_runs_its_pool_and_writes_down_its_omens(self) -> None:
        profile = systems.profile_for("dicebound", book=True)
        self.assertEqual(profile["family"], "dicebound")
        entries = _entries(profile)
        for entry_id in ("pool", "check", "outcome", "round", "swing-back", "dice", "vitals", "hands", "world"):
            self.assertTrue(entries[entry_id]["locked"], entry_id)
            self.assertTrue(entries[entry_id]["runs"], entry_id)
        self.assertEqual(entries["pool"]["shape"], "spend")
        self.assertEqual(entries["check"]["shape"], "over")
        for entry_id in ("omen-physical", "omen-sanity"):
            self.assertEqual(entries[entry_id]["kind"], "table")
            self.assertEqual(entries[entry_id]["die"], "d20")
            self.assertFalse(entries[entry_id]["locked"])
            self.assertFalse(entries[entry_id]["runs"], "the engine does not roll omens")
        elbow = next(r for r in entries["omen-physical"]["rows"] if r["name"] == "Dislocated Elbow")
        self.assertEqual(elbow["to"], "A hand")
        self.assertIn("2 Brawn", elbow["cure"])
        self.assertEqual(elbow["band"], "2")
        physical = entries["omen-physical"]["rows"]
        self.assertEqual(len(physical), 20)
        self.assertEqual(physical[0]["band"], "20")
        self.assertEqual({r["band"] for r in physical}, {str(n) for n in range(1, 21)})
        worse = next(r for r in entries["omen-sanity"]["rows"] if r["name"] == "The Worse Roll")
        self.assertEqual(worse["band"], "10")
        self.assertEqual(worse["does"], "d20-lowest")
        spawn = next(r for r in entries["omen-sanity"]["rows"] if r["name"] == "Spawn Maggot")
        self.assertEqual(spawn["band"], "3")
        self.assertEqual(spawn["does"], "spawn-enemy")
        sanity = entries["omen-sanity"]["rows"]
        self.assertEqual(len(sanity), 20)
        self.assertEqual({r["band"] for r in sanity}, {str(n) for n in range(1, 21)})

    def test_call_of_cthulhu_says_which_rules_are_only_written(self) -> None:
        entries = _entries(systems.profile_for("coc7", book=True))
        self.assertTrue(entries["percentile"]["runs"])
        self.assertTrue(entries["bonus"]["locked"])
        self.assertFalse(entries["bonus"]["runs"], "the bands are stored, not applied")
        for entry_id in ("opposed", "madness", "dodge", "tick", "chase"):
            self.assertFalse(entries[entry_id]["runs"], entry_id)
            self.assertFalse(entries[entry_id]["locked"], entry_id)

    def test_the_table_is_not_sent_the_book(self) -> None:
        profile = systems.profile_for("dicebound")
        self.assertNotIn("book", profile)
        self.assertEqual(profile["family"], "dicebound")
        self.assertTrue(profile["help"]["play"])
        self.assertTrue(profile["help"]["run"])

    def test_every_profile_carries_play_and_run_help(self) -> None:
        from dmcore import guides
        self.assertEqual(set(guides.GUIDES), {family["id"] for family in book.FAMILIES})
        for family in book.FAMILIES:
            pack = guides.for_family(family["id"])
            self.assertGreaterEqual(len(pack["play"]), 4, family["id"])
            self.assertGreaterEqual(len(pack["run"]), 4, family["id"])
        for ruleset in ("dicebound", "coc7", "ember-lite", "fitd", "amber", "brp"):
            help_pack = systems.profile_for(ruleset)["help"]
            self.assertTrue(help_pack["play"], ruleset)
            self.assertTrue(help_pack["run"], ruleset)
            with_book = systems.profile_for(ruleset, book=True)
            self.assertTrue(with_book["book"]["play"], ruleset)
            self.assertTrue(with_book["book"]["run"], ruleset)


class TestSavingABook(BookCase):
    def test_new_starts_from_a_name_and_a_family(self) -> None:
        made = systems.save_profile({"name": "Night Shift", "family": "fitd"})
        self.assertEqual(made["id"], "night-shift")
        self.assertEqual(made["family"], "fitd")
        self.assertEqual(made["sheet"], "highest")
        self.assertNotIn("night-shift", systems.PROFILES, "a custom overlay is not a built-in engine id")
        self.assertEqual(made["runtime_status"], "authored", "it runs on its family's engine")
        self.assertEqual(made["rules"].get("stress_max"), 9)
        entries = _entries(made)
        self.assertEqual(entries["stress"]["size"], 9)
        self.assertFalse(any(entry["locked"] for entry in entries.values()))
        again = systems.save_profile({"name": "Night Shift", "family": "fitd"})
        self.assertEqual(again["id"], "night-shift-2")
        self.assertIn("night-shift", [p["id"] for p in systems.list_profiles()])

    def test_new_refuses_a_missing_name_or_family(self) -> None:
        with self.assertRaises(ValueError):
            systems.save_profile({"name": "", "family": "fate"})
        with self.assertRaises(ValueError):
            systems.save_profile({"name": "Loose"})
        with self.assertRaises(ValueError):
            systems.save_profile({"name": "Loose", "family": "monopoly"})
        self.assertEqual(list(Path(self._tmp.name).iterdir()), [])

    def test_a_family_with_numbers_brings_them_but_not_an_engine(self) -> None:
        made = systems.save_profile({"name": "Dock Rules", "family": "dicebound"})
        self.assertEqual(made["sheet"], "dice")
        self.assertFalse(made["engine"])
        self.assertEqual(made["rules"]["fist_damage"], 1)
        entries = _entries(made)
        self.assertTrue(entries["fist"]["locked"], "a numbers entry stays in the book")
        self.assertFalse(entries["fist"]["runs"])
        self.assertFalse(entries["pool"]["locked"], "its prose is the author's to rewrite")

    def test_a_written_book_keeps_resolutions_cards_and_omen_rows(self) -> None:
        made = systems.save_profile({"name": "Lantern", "family": "blank"})
        self.assertTrue(made["book"]["play"])
        self.assertTrue(made["book"]["run"])
        self.assertEqual(
            sum(len(rows) for chapter, rows in made["book"].items()
                if chapter not in ("play", "run")),
            0)
        made["book"]["resolution"] = [
            {"kind": "resolution", "title": "The draw", "shape": "table", "dice": "A card", "job": "Fate", "text": "Turn one."},
            {"kind": "resolution", "title": "The push", "shape": "nonsense", "dice": "2d6", "job": "Force", "text": ""},
        ]
        made["book"]["sheet"] = [
            {"id": "knife", "kind": "card", "title": "Knife", "type": "Weapon", "text": "",
             "plays": [{"name": "Quick slash", "cost": "1 Finesse", "effect": "2 damage"}]},
            {"id": "knife", "kind": "card", "title": "Shoulder", "type": "Ailment", "text": "One arm is out.",
             "cure": "Spend 2 Brawn."},
        ]
        made["book"]["price"] = [
            {"id": "omen", "kind": "table", "title": "Omen", "die": "d20", "when": "Hit points are lost",
             "rows": [{"band": "16–20", "name": "", "effect": "Nothing more."},
                      {"band": "1–15", "name": "Shoulder", "to": "A hand", "effect": "One arm is out.", "cure": "Spend 2 Brawn."},
                      {"band": "x", "to": "The moon", "effect": "?"}]},
            {"kind": "spell", "title": "Not a kind"},
        ]
        saved = systems.save_profile(made)
        self.assertFalse(saved["engine"])
        rolls = saved["book"]["resolution"]
        self.assertEqual([r["title"] for r in rolls], ["The draw", "The push"])
        self.assertEqual(rolls[1]["shape"], "over", "an unknown shape falls back")
        cards = saved["book"]["sheet"]
        self.assertEqual(len({c["id"] for c in cards}), 2, "ids are made unique")
        self.assertEqual(cards[0]["plays"][0]["cost"], "1 Finesse")
        self.assertEqual(cards[1]["cure"], "Spend 2 Brawn.")
        self.assertEqual(len(saved["book"]["price"]), 1)
        rows = saved["book"]["price"][0]["rows"]
        self.assertEqual(rows[1]["to"], "A hand")
        self.assertEqual(rows[2]["to"], "")
        reread = systems.profile_for(saved["id"], book=True)
        self.assertEqual(reread["book"], saved["book"])

    def test_what_the_engine_runs_cannot_be_rewritten_or_dropped(self) -> None:
        profile = systems.profile_for("dicebound", book=True)
        for entry in profile["book"]["resolution"]:
            if entry["id"] == "pool":
                entry["text"] = "Roll nothing. Win."
        profile["book"]["turn"] = []
        profile["book"]["price"] = [e for e in profile["book"]["price"] if e["id"] != "omen-sanity"]
        physical = next(e for e in profile["book"]["price"] if e["id"] == "omen-physical")
        physical["rows"][0]["band"] = "19"
        profile["rules"]["fist_damage"] = 3
        saved = systems.save_profile(profile)
        entries = _entries(saved)
        self.assertTrue(saved["engine"])
        self.assertIn("faces that come up", entries["pool"]["text"])
        self.assertIn("round", entries)
        self.assertIn("swing-back", entries)
        self.assertNotIn("omen-sanity", entries, "an unrun entry can be taken out")
        self.assertEqual(entries["omen-physical"]["rows"][0]["band"], "19")
        self.assertEqual(saved["rules"]["fist_damage"], 3)
        # A later save that does not send the book keeps it.
        kept = systems.save_profile({"id": "dicebound", "name": "Dicebound"})
        self.assertEqual(_entries(kept)["omen-physical"]["rows"][0]["band"], "19")
        self.assertNotIn("omen-sanity", _entries(kept))

    def test_delete_removes_a_made_ruleset_and_resets_a_built_in(self) -> None:
        made = systems.save_profile({"name": "Scratch", "family": "tiny"})
        self.assertTrue(systems.delete_profile(made["id"]))
        self.assertNotIn(made["id"], [p["id"] for p in systems.list_profiles()])
        with self.assertRaises(ValueError):
            systems.delete_profile(made["id"])
        with self.assertRaises(ValueError):
            systems.delete_profile("../serve")
        profile = systems.profile_for("dicebound", book=True)
        profile["book"]["price"] = []
        systems.save_profile(profile)
        self.assertNotIn("omen-physical", _entries(systems.profile_for("dicebound", book=True)))
        self.assertTrue(systems.delete_profile("dicebound"))
        self.assertIn("omen-physical", _entries(systems.profile_for("dicebound", book=True)))
        self.assertFalse(systems.delete_profile("dicebound"), "nothing saved, nothing to reset")

    def test_an_older_overlay_without_a_family_still_opens(self) -> None:
        saved = systems.save_profile({"id": "table-scratch", "name": "Table scratch", "sheet": "percentile"})
        self.assertEqual(saved["family"], "brp")
        self.assertIn("percentile", _entries(saved))
        self.assertFalse(_entries(saved)["percentile"]["runs"])


if __name__ == "__main__":
    unittest.main()
