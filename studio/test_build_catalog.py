"""Verify Studio's rules adapter without writing to the author's rules folder."""

import gzip
import json
import unittest
import zipfile
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from dmcore import book, kernels, systems
from dmcore.book_plan import compile as compile_book
from studio.build_catalog import (
    light_reading, preview_quorum, project, project_chapters, reset_studio_book, runtime_dump,
    save_studio_book, table_rules, written_book,
)


def saved_copy(source: str = "dicebound", copy: str = "bell-copy") -> dict:
    """Studio's Make a copy, then Save: the editable ruleset the tests work on."""
    draft = {**project(systems.profile_for(source, book=True), {}), "id": copy,
             "name": f"{source} copy", "revision": "", "built_in": False, "forked_from": source}
    return save_studio_book(draft, {})


class TestLightReading(unittest.TestCase):
    """The World page's test panel asks the engine; Studio carries no fog arithmetic."""

    def world(self):
        return systems.profile_for("dicebound", book=True).get("world") or {}

    def test_weather_over_darkness_is_pitch_black_and_a_held_light_lifts_it(self):
        world = self.world()
        bare = light_reading({"world": world, "status": "darkness", "weather": ["fog"]})
        self.assertEqual(bare["level"], "pitch")
        self.assertEqual(bare["place"], -3)
        self.assertEqual(bare["raw"]["vision"], 2)
        self.assertEqual(bare["effective"]["vision"], 3)
        lit = light_reading({"world": world, "status": "darkness", "weather": ["fog"], "held": 2})
        self.assertEqual(lit["level"], "fog")
        self.assertEqual(lit["added"], 2)
        self.assertEqual([p["label"] for p in lit["parts"]], ["darkness", "fog", "Held light"])

    def test_the_raw_climate_is_reported_apart_from_the_effective_one(self):
        reading = light_reading({"world": self.world(), "status": "lit", "weather": ["fog"]})
        self.assertEqual(reading["raw"]["entry_heal"], 1)
        self.assertEqual(reading["level"], "fog")
        self.assertEqual(reading["effective"]["entry_heal"], 0)

    def test_an_unknown_climate_is_refused_by_name(self):
        with self.assertRaisesRegex(ValueError, "Choose a climate"):
            light_reading({"world": self.world(), "status": "mist"})


class TestStudioRules(unittest.TestCase):
    def test_browser_and_studio_share_order_and_empty_chapters(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            original = systems.save_profile({"name": "Ordered", "family": "blank"})
            draft = project(original, {})
            draft["chapters"].insert(0, {"id": "scene", "entries": []})
            saved = save_studio_book(draft, {})
            browser = systems.profile_for(original["id"], book=True)
            self.assertEqual(browser["chapter_order"], ["scene", *original["chapter_order"]])
            self.assertEqual(browser["book"]["scene"], [])
            self.assertEqual(saved, project(browser, {}))

            # Browser posts the whole merged profile. Reordering alone changes the revision.
            order = browser["chapter_order"][::-1]
            browser_save = systems.save_profile({**browser, "chapter_order": order})
            self.assertNotEqual(browser_save["revision"], browser["revision"])
            self.assertEqual(browser_save["book"], browser["book"])
            with self.assertRaisesRegex(ValueError, "changed on disk"):
                save_studio_book(saved, {})
            partial = systems.save_profile({"id": original["id"], "voice": "Keep the order"})
            self.assertEqual(partial["chapter_order"], order)
            studio = project(partial, {})
            self.assertEqual([ch["id"] for ch in studio["chapters"]], order)
            self.assertEqual(studio["chapters"][-1]["entries"], [])
            studio["chapters"].pop()
            without_empty = save_studio_book(studio, {})
            self.assertEqual([ch["id"] for ch in without_empty["chapters"]], order[:-1])
            self.assertNotIn("scene", systems.profile_for(original["id"], book=True)["chapter_order"])

    def test_legacy_overlay_defaults_and_protected_chapters_survive_order_changes(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            (Path(directory) / "legacy.json").write_text(json.dumps({
                "family": "blank", "sheet": "written", "book": {"scene": []},
            }))
            legacy = systems.profile_for("legacy", book=True)
            self.assertEqual(legacy["chapter_order"], ["play", "run"])
            self.assertEqual([ch["id"] for ch in project(legacy, {})["chapters"]], ["play", "run"])

            path = Path(directory) / "dicebound.json"
            builtin = systems.profile_for("dicebound", book=True)
            default_order = [ch for ch in book.CHAPTER_IDS if builtin["book"][ch]]
            self.assertEqual(builtin["chapter_order"], default_order)

            # Even a minimal explicit order cannot suppress any composed entries.
            saved = systems.save_profile({**builtin, "chapter_order": ["scene"]})
            self.assertEqual(saved["chapter_order"], ["scene", *(ch for ch in default_order if ch != "scene")])
            self.assertEqual(saved["book"], builtin["book"])
            before = path.read_bytes()
            for invalid in ("scene", ["screens"], ["scene", "scene"]):
                with self.assertRaisesRegex(ValueError, "known chapters without duplicates"):
                    systems.save_profile({**saved, "chapter_order": invalid})
                self.assertEqual(path.read_bytes(), before)

    def test_typed_book_round_trips_with_order_removal_and_raw_prose(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            original = systems.save_profile({"name": "Typed", "family": "blank", "voice": "Keep this voice"})
            draft = project(original, {})
            typed = [
                {"id": "plain", "kind": "rule", "title": "Plain", "text": "Just prose."},
                {"id": "roll", "kind": "resolution", "title": "Check", "text": "Raw prose.", "shape": "under",
                 "dice": "2d6", "job": "Resolve a check"},
                {"id": "groups", "kind": "stats", "title": "Stats", "rating": "dots", "names": ["Body", "Mind"]},
                {"id": "track", "kind": "track", "size": 0},
                {"id": "clock", "kind": "clock", "size": 8},
                {"id": "card", "kind": "card", "type": "Ailment", "cure": "Rest",
                 "plays": [{"name": "Push", "cost": "2", "effect": "Take a chance."}]},
                {"id": "table", "kind": "table", "die": "d12", "when": "When hurt", "ailments": True,
                 "rows": [{"band": "1", "name": "Bump", "effect": "Bruise", "to": "A hand", "cure": "Sleep",
                           "line": "It stings", "tier": "Sign", "does": "none", "cost": {"Resolve": 1}}]},
            ]
            draft["chapters"] += [{"id": "sheet", "entries": typed},
                                  {"id": "scene", "entries": [{"id": "delete-me", "kind": "rule"}]}]
            first = save_studio_book(draft, {})
            sheet = next(chapter for chapter in first["chapters"] if chapter["id"] == "sheet")
            for expected, actual in zip(typed, sheet["entries"], strict=True):
                self.assertEqual(expected, {key: actual[key] for key in expected})
            sheet["entries"].reverse()
            sheet["entries"].pop()
            first["chapters"] = [chapter for chapter in first["chapters"] if chapter["id"] != "scene"]
            second = save_studio_book(first, {})
            reopened = systems.profile_for(original["id"], book=True)
            self.assertEqual(reopened["voice"], "Keep this voice")
            self.assertEqual(reopened["book"]["scene"], [])
            self.assertEqual([entry["id"] for entry in reopened["book"]["sheet"]],
                             [entry["id"] for entry in reversed(typed[1:])])
            self.assertEqual(second, project(reopened, {}))

    def test_locked_rows_can_reorder_but_cannot_be_removed_moved_or_forged(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            save_studio_book({
                "id": "bell-copy", "name": "Custom", "family": "ember", "revision": "",
                "screens": {"player": [], "gm": []},
                "chapters": project_chapters(book.compose("ember", "d20", False), "ember"),
            }, {})
            make_draft = lambda: project(systems.profile_for("bell-copy", book=True), {})
            draft = make_draft()
            chapter = next(chapter for chapter in draft["chapters"] if chapter["id"] == "resolution")
            refs = [row["id"] for row in chapter["entries"]]
            chapter["entries"].reverse()
            saved = save_studio_book(draft, {})
            self.assertEqual([row["id"] for row in next(ch for ch in saved["chapters"]
                            if ch["id"] == "resolution")["entries"]], refs[::-1])
            path = Path(directory) / "bell-copy.json"
            before = path.read_bytes()
            for change, error in (("remove", "Cannot remove"), ("move", "Cannot move"),
                                  ("forge", "Unknown or protected"), ("duplicate", "repeated entry")):
                draft = make_draft()
                chapter = next(chapter for chapter in draft["chapters"] if chapter["id"] == "resolution")
                if change == "remove":
                    chapter["entries"].pop()
                elif change == "move":
                    draft["chapters"][0]["entries"].append(chapter["entries"].pop())
                elif change == "forge":
                    chapter["entries"].append({"id": "fake-ref", "kind": "bound", "section": "dice"})
                else:
                    chapter["entries"].append(dict(chapter["entries"][-1]))
                with self.assertRaisesRegex(ValueError, error):
                    save_studio_book(draft, {})
                self.assertEqual(path.read_bytes(), before)

    def test_validation_and_core_revision_recheck_leave_latest_file_intact(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            profile = systems.save_profile({"name": "Stale", "family": "blank"})
            draft = project(profile, {})
            draft["chapters"].append({"id": "sheet", "entries": [{"id": "clock", "kind": "clock", "size": True}]})
            path = Path(directory) / f"{profile['id']}.json"
            before = path.read_bytes()
            with self.assertRaisesRegex(ValueError, "Incorrect rulebook field type: size"):
                save_studio_book(draft, {})
            self.assertEqual(path.read_bytes(), before)
            draft["chapters"][-1]["entries"][0]["size"] = 6

            def browser_saves_first(posted):
                systems.save_profile({"id": profile["id"], "revision": profile["revision"],
                                      "voice": "New browser draft"})
                return systems.save_profile(posted)

            with patch("studio.build_catalog.save_profile", side_effect=browser_saves_first):
                with self.assertRaisesRegex(ValueError, "changed on disk"):
                    save_studio_book(draft, {})
            self.assertEqual(systems.profile_for(profile["id"], book=True)["voice"], "New browser draft")

    def test_round_trip_preserves_profile_and_rejects_stale_draft(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            saved_copy()
            original = systems.profile_for("bell-copy", book=True)
            draft = project(original, {})
            action = next(zone for zone in draft["screens"]["player"] if any(
                block["id"] == "actions" for block in zone["blocks"]
            ))
            action["blocks"] = [block for block in action["blocks"] if block["id"] != "actions"]
            off = next(zone for zone in draft["screens"]["player"] if zone["id"] == "off")
            off["blocks"].append({"id": "actions", "title": "Actions"})
            next(tab for tab in draft["screens"]["rail"] if tab["id"] == "play")["label"] = "At the table"
            draft["flags"]["improvised"] = False
            locked = next((chapter["id"], entry["id"]) for chapter in draft["chapters"]
                          for entry in chapter["entries"] if entry["locked"])
            next(entry for chapter in draft["chapters"] if chapter["id"] == locked[0]
                 for entry in chapter["entries"] if entry["id"] == locked[1])["title"] = "Unsafe override"

            saved = save_studio_book(draft, {})
            reopened = systems.profile_for("bell-copy", book=True)
            self.assertEqual(saved, project(reopened, {}))
            self.assertIn("actions", reopened["layout"]["player"]["off"])
            self.assertEqual(reopened["rail"]["play"], "At the table")
            self.assertFalse(reopened["improvised"])
            for key, value in original["rules"].items():
                if key == "labels":
                    self.assertEqual({name: reopened["rules"]["labels"][name] for name in value}, value)
                else:
                    self.assertEqual(reopened["rules"][key], value)
            self.assertEqual(reopened["book"], original["book"])
            with self.assertRaisesRegex(ValueError, "changed on disk"):
                save_studio_book(draft, {})

    def test_new_rules_book_remains_reference_only(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            draft = {
                "id": "studio-fixture", "name": "Studio Fixture", "family": "ember",
                "revision": "", "screens": {"player": [], "gm": []},
                "chapters": project_chapters(book.compose("ember", "d20", False), "ember"),
            }
            chapter = next(chapter for chapter in draft["chapters"] if chapter["id"] == "resolution")
            chapter["entries"].append(
                {"id": "plain-rule", "kind": "rule", "title": "Plain rule", "text": "Roll and compare."})
            saved = save_studio_book(draft, {})
            self.assertFalse(saved["runs"])
            self.assertTrue(saved["revision"])
            self.assertIn("plain-rule", {
                entry["id"] for chapter in saved["chapters"] for entry in chapter["entries"]
            })
            self.assertTrue(any(entry["locked"] and not entry["runs"]
                                for chapter in saved["chapters"] for entry in chapter["entries"]))

    def test_typed_mechanics_and_wait_lines_are_shared_and_validated(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            saved_copy()
            path = Path(directory) / "bell-copy.json"
            before = path.read_bytes()
            draft = project(systems.profile_for("bell-copy", book=True), {})
            wait_key = next(iter(draft["wait_lines"]))
            draft["mechanics"] = {**draft["mechanics"], "prof_divisor": "4"}
            with self.assertRaisesRegex(ValueError, "incorrectly typed"):
                save_studio_book(draft, {})
            self.assertEqual(path.read_bytes(), before)
            draft["mechanics"]["prof_divisor"] = 4
            draft["wait_lines"] = {**draft["wait_lines"], wait_key: "Listening for the bell."}
            result = save_studio_book(draft, {})
            live = systems.profile_for("bell-copy")
            self.assertEqual(live["rules"]["prof_divisor"], 4)
            self.assertEqual(live["wait"][wait_key], "Listening for the bell.")
            knobs = {key: value for key, value in result["mechanics"].items() if key != "procedures"}
            self.assertEqual(knobs, live["rules"])
            self.assertEqual(result["mechanics"]["procedures"]["revision"], live["procedures"]["revision"])
            with self.assertRaisesRegex(ValueError, "Only built-in"):
                reset_studio_book(result, {})

    def test_the_shipped_catalogue_matches_the_rules_it_was_made_from(self):
        """Studio reads this file, not Python. Refresh it with --write-shipped."""
        def settled(node):
            # Citations move with every edit to the cited file, and so do revisions.
            if isinstance(node, dict):
                return {key: settled(value) for key, value in node.items()
                        if key not in ("line", "end", "revision", "procedures_revision")}
            return [settled(value) for value in node] if isinstance(node, list) else node

        path = Path(__file__).resolve().parent / "catalog" / "catalog_runtime.json.gz"
        shipped = json.loads(gzip.decompress(path.read_bytes()))
        made = json.loads(json.dumps(runtime_dump()))
        self.assertEqual(set(shipped), set(made))
        for key in made:
            self.assertTrue(settled(shipped[key]) == settled(made[key]), f"{key} is out of date")
        with zipfile.ZipFile(path.parents[2] / "core" / "data" / "table_rules.zip") as shelf:
            held = {Path(name).stem: json.loads(shelf.read(name)) for name in shelf.namelist()}
        made = json.loads(json.dumps(table_rules()))
        self.assertEqual(settled(held), settled(made), "the table rules are out of date")

    def test_pinned_check_and_card_piles_survive_save_and_reopen(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            systems.save_profile({"name": "Pile House", "family": "blank", "id": "pile-house"})
            draft = project(systems.profile_for("pile-house", book=True), {})
            draft["mechanics"] = {
                **draft.get("mechanics", {}),
                "pinned_check": {
                    "version": 1,
                    "setup": [["target", 4]],
                    "draws": [{"count": 1, "sides": 6}],
                    "resolve": [["rolled", ["sum", "$faces"]], ["margin", ["sub", "$rolled", "$target"]]],
                    "report": {
                        "success": ["gte", "$margin", 0], "natural": "$rolled", "total": "$rolled",
                        "modifier": 0, "difficulty": "$target", "margin": "$margin", "dice": "$faces",
                        "level": ["if", ["gte", "$margin", 0], "Success", "Miss"], "detail": {},
                    },
                },
                "procedures": {
                    "version": 1, "revision": "studio-1",
                    "zones": [{"id": "warrants", "initial": ["sealed"], "owner": "personal", "visibility": "owner"}],
                    "cards": [{"id": "sealed", "label": "Sealed warrant", "icons": {"seal": 1}, "cites": [], "gap": False, "text": "Held."}],
                    "procedures": [{
                        "id": "read-pile", "label": "Read pile",
                        "steps": [{"op": "set", "name": "held", "type": "number",
                                   "value": {"ref": "zone.warrants", "reading": "count"}}],
                        "outputs": [{"name": "held", "type": "number"}],
                    }],
                },
            }
            draft["procedures_intent"] = "replace"
            saved = save_studio_book(draft, {})
            self.assertEqual(saved["mechanics"]["pinned_check"]["setup"][0][1], 4)
            self.assertEqual(saved["mechanics"]["procedures"]["zones"][0]["visibility"], "owner")
            self.assertEqual(saved["mechanics"]["procedures"]["cards"][0]["icons"]["seal"], 1)
            reopened = project(systems.profile_for("pile-house", book=True), {})
            self.assertEqual(reopened["mechanics"]["pinned_check"], saved["mechanics"]["pinned_check"])
            self.assertEqual(reopened["mechanics"]["procedures"]["zones"][0]["owner"], "personal")
            pin = systems.check_snapshot("pile-house")
            self.assertEqual(pin["kind"], "checks")
            self.assertEqual(pin["spec"]["program"]["setup"][0][1], 4)
            self.assertEqual(systems.resolve_runtime("pile-house")["kind"], "procedures")
            self.assertEqual(systems.profile_for("dicebound")["check_program"], "addition")

    def test_an_authored_pin_makes_a_blank_book_runnable(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            systems.save_profile({"name": "Pin House", "family": "blank", "id": "pin-house"})
            draft = project(systems.profile_for("pin-house", book=True), {})
            self.assertEqual(draft["runtime_status"], "book_only")
            self.assertFalse(draft["runs"])
            draft["mechanics"] = {
                **draft.get("mechanics", {}),
                "pinned_check": {
                    "version": 1,
                    "setup": [["target", 4]],
                    "draws": [{"count": 1, "sides": 6}],
                    "resolve": [["rolled", ["sum", "$faces"]], ["margin", ["sub", "$rolled", "$target"]]],
                    "report": {
                        "success": ["gte", "$margin", 0], "natural": "$rolled", "total": "$rolled",
                        "modifier": 0, "difficulty": "$target", "margin": "$margin", "dice": "$faces",
                        "level": ["if", ["gte", "$margin", 0], "Success", "Miss"], "detail": {},
                    },
                },
            }
            saved = save_studio_book(draft, {})
            self.assertEqual(saved["runtime_status"], "authored")
            self.assertTrue(saved["runs"])
            self.assertEqual(systems.resolve_runtime("pin-house")["kind"], "authored")
            pin = systems.check_snapshot("pin-house")
            self.assertEqual(pin["spec"]["program"]["setup"][0][1], 4)
            reopened = project(systems.profile_for("pin-house", book=True), {})
            self.assertEqual(reopened["mechanics"]["pinned_check"], saved["mechanics"]["pinned_check"])
            self.assertEqual(systems.profile_for("dicebound")["check_program"], "addition")

    def test_combined_dice_faces_survive_save_and_reopen(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            systems.save_profile({"name": "Dice House", "family": "blank", "id": "dice-house"})
            draft = project(systems.profile_for("dice-house", book=True), {})
            draft["mechanics"] = {
                **draft.get("mechanics", {}),
                "procedures": {
                    "version": 1, "revision": "studio-1",
                    "dice": [{
                        "id": "iron", "cap": 3,
                        "faces": [{"Brawn": 2, "Insight": 1}, {}],
                    }],
                    "procedures": [{
                        "id": "open-pool", "label": "Open the pool",
                        "steps": [{"op": "pool"}],
                    }],
                },
            }
            draft["procedures_intent"] = "replace"
            saved = save_studio_book(draft, {})
            self.assertEqual(saved["mechanics"]["procedures"]["dice"][0]["faces"][0]["Brawn"], 2)
            reopened = project(systems.profile_for("dice-house", book=True), {})
            self.assertEqual(
                reopened["mechanics"]["procedures"]["dice"][0]["faces"][0],
                {"Brawn": 2, "Insight": 1},
            )
            self.assertEqual(reopened["mechanics"]["procedures"]["dice"][0]["cap"], 3)

    def test_authored_procedures_survive_a_second_unchanged_save(self):
        """TDD p.6/43: the first save stores the document; saving again must not drop it."""
        fixture = {
            "version": 1, "revision": "sample-1",
            "procedures": [
                {"id": "pair", "label": "Read a pair",
                 "outputs": [{"name": "high", "type": "number"}, {"name": "sum", "type": "number"}],
                 "steps": [
                     {"op": "roll", "as": "dice", "count": {"lit": 2}, "sides": 20},
                     {"op": "set", "name": "high", "type": "number",
                      "value": {"read": "dice", "reading": "highest"}},
                     {"op": "set", "name": "sum", "type": "number",
                      "value": {"read": "dice", "reading": "sum"}},
                 ]},
                {"id": "gap", "label": "Read the gap",
                 "inputs": [{"name": "left", "type": "number"}, {"name": "right", "type": "number"}],
                 "outputs": [{"name": "difference", "type": "number"}],
                 "steps": [
                     {"op": "set", "name": "difference", "type": "number",
                      "value": {"calc": "sub", "of": [{"ref": "input.left"}, {"ref": "input.right"}]}},
                 ]},
            ],
        }
        for source in ("blank", "dicebound"):
            with self.subTest(source=source), TemporaryDirectory() as directory, \
                    patch.object(systems, "OVERLAY_DIR", Path(directory)):
                if source == "blank":
                    draft = project(systems.save_profile({"name": "Test book", "family": "blank"}), {})
                else:
                    draft = saved_copy()
                draft["mechanics"] = {**draft["mechanics"], "procedures": fixture}
                for attempt in (1, 2, 3):
                    draft = save_studio_book(draft, {})
                    stored = json.loads((Path(directory) / f"{draft['id']}.json").read_text("utf-8"))
                    self.assertEqual(stored.get("procedures"), fixture, (source, attempt))
                    self.assertEqual(draft["mechanics"]["procedures"], fixture, (source, attempt))
                    self.assertEqual(systems.resolve_runtime(draft["id"])["kind"], "procedures")
                # Changing only a chapter does not touch the authored rules either.
                draft["chapters"][0]["title"] = draft["chapters"][0].get("title", "") + " "
                draft = save_studio_book(draft, {})
                stored = json.loads((Path(directory) / f"{draft['id']}.json").read_text("utf-8"))
                self.assertEqual(stored.get("procedures"), fixture)

    def test_an_untouched_generated_book_stays_book_only_across_saves(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            profile = systems.save_profile({"name": "Preview", "family": "dicebound"})
            saved = systems.save_profile(profile)
            stored = json.loads((Path(directory) / f"{saved['id']}.json").read_text("utf-8"))
            self.assertNotIn("procedures", stored)
            self.assertEqual(saved["runtime_status"], "book_only")

    def test_the_reaction_limit_is_a_typed_engine_value_that_round_trips(self):
        """D-038: Studio's Engine number box saves `reactions_per_round` like any other."""
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            saved_copy()
            draft = project(systems.profile_for("bell-copy", book=True), {})
            self.assertEqual(draft["mechanics"]["reactions_per_round"], 1)
            self.assertIs(draft["mechanics"]["failed_counter_resolves"], True)
            self.assertIn("reaction_failed", draft["mechanics"]["labels"])
            draft["mechanics"] = {**draft["mechanics"], "reactions_per_round": "2"}
            with self.assertRaisesRegex(ValueError, "incorrectly typed"):
                save_studio_book(draft, {})
            draft["mechanics"]["reactions_per_round"] = 2
            draft["mechanics"]["failed_counter_resolves"] = False
            result = save_studio_book(draft, {})
            self.assertIs(systems.profile_for("bell-copy")["rules"]["failed_counter_resolves"], False)
            self.assertEqual(systems.profile_for("bell-copy")["rules"]["reactions_per_round"], 2)
            self.assertEqual(result["mechanics"]["reactions_per_round"], 2)

    def test_catalog_rulesets_are_read_only_and_every_copy_saves(self):
        from dmcore import creation

        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            with self.assertRaisesRegex(ValueError, "read-only"):
                save_studio_book(project(systems.profile_for("dicebound", book=True), {}), {})
            self.assertFalse(list(Path(directory).iterdir()))
            for source in systems.PROFILES:
                with self.subTest(source=source):
                    original = project(systems.profile_for(source, book=True), {})
                    saved = saved_copy(source, f"{source}-copy")
                    again = save_studio_book({**saved, "name": "Renamed"}, {})
                    self.assertEqual(again["forked_from"], source)
                    content = lambda book_: [[(e["id"], e["kind"], e["title"], e["text"])
                                              for e in ch["entries"]] for ch in book_["chapters"]]
                    self.assertEqual(content(saved), content(original))
                    self.assertEqual(creation.schema(f"{source}-copy")["title"],
                                     creation.schema(source)["title"])
                    copied = creation.premades(f"{source}-copy", systems.profile_for(f"{source}-copy"))
                    self.assertTrue(all(not row["issues"] for row in copied))

    def test_the_builder_saves_a_catalog_ruleset_in_place(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            owned = project(systems.profile_for("dicebound", book=True), {})
            owned["name"] = "Dicebound, edited"
            owned["as_owner"] = True
            names = list(owned["mechanics"]["attributes"])
            names.append("Grit")
            owned["mechanics"]["attributes"] = names
            owned["mechanics"]["labels"] = {**owned["mechanics"].get("labels", {}), "pool": "The new pool"}
            saved = save_studio_book(owned, {})
            self.assertEqual(saved["name"], "Dicebound, edited")
            self.assertTrue(saved["built_in"])
            self.assertIn("Grit", saved["mechanics"]["attributes"])
            self.assertEqual(saved["mechanics"]["labels"]["pool"], "The new pool")
            again = systems.profile_for("dicebound")
            self.assertEqual(again["name"], "Dicebound, edited")
            self.assertIn("Grit", again["rules"]["attributes"])
            self.assertEqual(again["rules"]["labels"]["pool"], "The new pool")
            self.assertFalse((Path(directory) / "dicebound.json").read_text().find('"as_owner"') >= 0)

    def test_an_author_renames_an_engine_value_group_and_keeps_it(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            owned = project(systems.profile_for("dicebound", book=True), {})
            self.assertFalse(owned["ruling_custom"])
            self.assertEqual(owned["ruling_sections"][0]["title"], "Dice mechanics")
            owned["as_owner"] = True
            owned["ruling_custom"] = True
            owned["ruling_sections"][0]["title"] = "The dice"
            saved = save_studio_book(owned, {})
            self.assertEqual(saved["ruling_sections"][0]["title"], "The dice")
            self.assertTrue(saved["ruling_custom"])
            again = project(systems.profile_for("dicebound", book=True), {})
            self.assertEqual(again["ruling_sections"][0]["title"], "The dice")
            self.assertEqual(again["mechanics"]["die_count"], owned["mechanics"]["die_count"])

    def test_a_ruleset_copy_keeps_and_rule_checks_its_own_characters(self):
        from dmcore import creation
        from studio.build_catalog import check_character

        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            source = project(systems.profile_for("coc7", book=True), {})
            self.assertEqual(len(source["character_library"]["shipped"]), 3)
            self.assertEqual(source["character_library"]["schema"]["title"], "Investigator")
            draft = {**source, "id": "coc-copy", "name": "CoC copy", "revision": "", "built_in": False,
                     "chapters": [], "screens": {"player": [], "gm": []}, "mechanics": {},
                     "wait_lines": {},
                     "characters": [{"id": row["id"], **row["draft"]}
                                    for row in source["character_library"]["shipped"]]}
            broken = json.loads(json.dumps(draft))
            broken["characters"][0]["characteristics"]["STR"] = 90
            with self.assertRaisesRegex(ValueError, "Dr. Eleanor Vance"):
                save_studio_book(broken, {})
            saved = save_studio_book(draft, {})
            self.assertEqual([row["id"] for row in saved["characters"]],
                             ["eleanor-vance", "tom-brennan", "miriam-hale"])
            self.assertEqual(saved["character_library"]["shipped"], [])
            self.assertEqual(len(saved["character_library"]["own"]), 3)
            offered = creation.premades("coc-copy", systems.profile_for("coc-copy"))
            self.assertEqual([row["name"] for row in offered][0], "Dr. Eleanor Vance")
            self.assertTrue(all(not row["issues"] for row in offered))

            rolled = check_character({"id": "coc-copy", "sheet": {}, "roll": "characteristics", "rev": 4})
            self.assertEqual((rolled["rev"], rolled["rolled"]), (4, True))
            self.assertEqual(len(rolled["sheet"]["characteristics"]), 8)
            with self.assertRaisesRegex(ValueError, "Save this ruleset"):
                check_character({"id": "never-saved", "sheet": {}})

    def test_authored_components_save_and_project_as_independent_slots(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            rule = systems.save_profile({
                "name": "Custom test", "family": "blank", "kernels": kernels.starter(),
                "layout": {"player": {"hero": ["actions"]}},
            })
            self.assertEqual(rule["layout"]["player"]["hero"][:3], [
                "actions", "authored_resources", "authored_actions",
            ])
            draft = project(rule, {})
            draft["chapters"].insert(0, {"id": "scene", "entries": []})
            hero = next(z["blocks"] for z in draft["screens"]["player"] if z["id"] == "hero")
            resources = next(b for b in hero if b["id"] == "authored_resources")
            self.assertEqual(resources["group"], "authored")
            self.assertNotIn("hands", resources["zones"])
            hero.remove(resources)
            next(z["blocks"] for z in draft["screens"]["player"] if z["id"] == "off").append(resources)
            gm_off = next(z["blocks"] for z in draft["screens"]["gm"] if z["id"] == "off")
            gm_resources = next(b for b in gm_off if b["id"] == "authored_resources")
            gm_off.remove(gm_resources)
            next(z["blocks"] for z in draft["screens"]["gm"] if z["id"] == "scene").insert(0, gm_resources)
            save_studio_book(draft, {})
            live = systems.profile_for(rule["id"], book=True)
            self.assertEqual(live["chapter_order"], ["scene", *rule["chapter_order"]])
            self.assertEqual(live["kernels"], rule["kernels"])
            self.assertIn("authored_resources", live["layout"]["player"]["off"])
            self.assertIn("authored_actions", live["layout"]["player"]["hero"])
            self.assertEqual(live["layout"]["gm"]["scene"][0], "authored_resources")

    def test_quorum_preview_runs_one_move_on_a_sample_pulse(self):
        template = kernels.vocabulary()["templates"]["quorum_v1"]
        preview = preview_quorum({"kernels": template, "action": "propose", "role": "composer"})
        self.assertIsNone(preview["blocked"])
        self.assertEqual(preview["after"]["ticks"], preview["before"]["ticks"] - 1)
        with self.assertRaisesRegex(ValueError, "Quorum move and role"):
            preview_quorum({"kernels": template, "action": "shout", "role": "composer"})
        renamed = json.loads(json.dumps(template))
        self.assertTrue(all(row.get("op") for row in renamed["protocol"]["moves"]))
        for row in renamed["protocol"]["moves"]:
            if row["id"] == "propose":
                row["id"] = "lodge"
        lodged = preview_quorum({"kernels": renamed, "action": "lodge", "role": "composer"})
        self.assertIsNone(lodged["blocked"])
        self.assertEqual(lodged["after"]["ticks"], lodged["before"]["ticks"] - 1)


PROCEDURES = {
    "version": 1, "revision": "sample-1",
    "procedures": [
        {"id": "pair", "label": "Read a pair",
         "outputs": [{"name": "high", "type": "number"}, {"name": "sum", "type": "number"}],
         "steps": [
             {"op": "roll", "as": "dice", "count": {"lit": 2}, "sides": 20},
             {"op": "set", "name": "high", "type": "number",
              "value": {"read": "dice", "reading": "highest"}},
             {"op": "set", "name": "sum", "type": "number",
              "value": {"read": "dice", "reading": "sum"}},
         ]},
    ],
}


class TestProcedureIntent(unittest.TestCase):
    """Page 6: keep, replace, and clear are explicit. A chapter edit does not switch the document."""

    def test_a_different_post_keeps_the_stored_document_until_replace(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            draft = project(systems.save_profile({"name": "Kept", "family": "blank"}), {})
            draft["mechanics"] = {**draft["mechanics"], "procedures": json.loads(json.dumps(PROCEDURES))}
            draft = save_studio_book(draft, {})
            self.assertEqual(draft["procedures_origin"], "authored")
            self.assertEqual(draft["procedures_revision"], "sample-1")
            path = Path(directory) / f"{draft['id']}.json"
            stored = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(stored["procedures"]["procedures"][0]["label"], "Read a pair")

            changed = json.loads(json.dumps(PROCEDURES))
            changed["procedures"][0]["label"] = "Read it differently"
            draft["mechanics"] = {**draft["mechanics"], "procedures": changed}
            draft["chapters"][0]["entries"].append({
                "id": "margin-note", "kind": "rule", "title": "Margin", "text": "A chapter edit.",
            })
            kept = save_studio_book(draft, {})
            stored = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(stored["procedures"]["procedures"][0]["label"], "Read a pair")
            self.assertEqual(kept["procedures_origin"], "authored")
            self.assertEqual(kept["runtime_status"], "procedures")
            self.assertTrue(any(
                entry.get("text") == "A chapter edit."
                for chapter in kept["chapters"] for entry in chapter["entries"]
            ))

            draft = kept
            draft["mechanics"] = {**draft["mechanics"], "procedures": changed}
            draft["procedures_intent"] = "replace"
            replaced = save_studio_book(draft, {})
            stored = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(stored["procedures"]["procedures"][0]["label"], "Read it differently")
            self.assertEqual(replaced["procedures_revision"], "sample-1")

    def test_replace_adopts_the_generated_preview_and_clear_keeps_a_copy(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            draft = saved_copy()
            path = Path(directory) / f"{draft['id']}.json"
            self.assertNotIn("procedures", json.loads(path.read_text(encoding="utf-8")))
            self.assertEqual(draft["procedures_origin"], "generated")
            generated = draft["mechanics"]["procedures"]
            draft["procedures_intent"] = "replace"
            adopted = save_studio_book(draft, {})
            stored = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(stored["procedures"], generated)
            self.assertEqual(adopted["procedures_origin"], "authored")

            adopted["procedures_intent"] = "clear"
            cleared = save_studio_book(adopted, {})
            stored = json.loads(path.read_text(encoding="utf-8"))
            self.assertNotIn("procedures", stored)
            self.assertEqual(stored["procedures_history"][-1]["document"], generated)
            self.assertEqual(cleared["procedures_origin"], "generated")

            cleared.pop("procedures_intent", None)
            again = save_studio_book(cleared, {})
            stored = json.loads(path.read_text(encoding="utf-8"))
            self.assertNotIn("procedures", stored)
            self.assertEqual(stored["procedures_history"][-1]["document"], generated)
            self.assertEqual(again["procedures_origin"], "generated")

    def test_a_compiled_book_names_its_origin(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            made = systems.save_profile({"name": "Reached", "family": "blank"})
            made["book"]["sheet"] = [{
                "id": "might", "kind": "stats", "title": "Might",
                "fields": [{
                    "name": "might", "type": "number", "owner": "personal",
                    "default": 1, "min": 0, "max": 5, "readers": ["check"],
                }],
            }]
            made["book"]["resolution"] = [{
                "id": "check", "kind": "resolution", "title": "Check", "shape": "over",
                "dice": {"die": 20, "count": 1, "rating": "might"}, "target": 10,
                "bands": [{"name": "hit", "min": 1, "max": 25, "consumer": "hold"}],
            }]
            made["book"]["reading"] = [{
                "id": "hold", "kind": "rule", "title": "Hold", "text": "Keep the result.",
                "procedure": {"steps": [{
                    "op": "set", "name": "held", "type": "boolean",
                    "value": {"lit": True, "type": "boolean"},
                }], "outputs": [{"name": "held", "type": "boolean"}]},
            }]
            saved = systems.save_profile(made)
            projected = project(saved, {})
            self.assertEqual(projected["procedures_origin"], "none")
            self.assertEqual(projected["procedures_revision"], "")
            self.assertTrue(saved["book_plan"]["complete"])
            self.assertTrue(str(saved["book_plan"]["document"]["revision"]).startswith("book-plan"))
            pinned = systems.save_profile({
                "id": saved["id"],
                "name": saved["name"],
                "procedures_intent": "replace",
                "procedures": saved["book_plan"]["document"],
            })
            projected = project(pinned, {})
            self.assertEqual(projected["procedures_origin"], "book")
            self.assertTrue(projected["procedures_revision"].startswith("book-plan"))
            edited = pinned["book"]
            edited["reading"][-1]["text"] = "A different teaspoon."
            kept = systems.save_profile({"id": saved["id"], "name": saved["name"], "book": edited})
            self.assertEqual(kept["procedures"], pinned["procedures"])
            self.assertEqual(project(kept, {})["procedures_origin"], "book")

    def test_replace_rejects_a_stale_revision_and_an_unknown_intent(self):
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            draft = project(systems.save_profile({"name": "Stale intent", "family": "blank"}), {})
            draft["mechanics"] = {**draft["mechanics"], "procedures": json.loads(json.dumps(PROCEDURES))}
            draft = save_studio_book(draft, {})
            stale = {**draft, "revision": "not-the-revision", "procedures_intent": "replace"}
            with self.assertRaisesRegex(ValueError, "changed on disk"):
                save_studio_book(stale, {})
            draft["procedures_intent"] = "adopt"
            with self.assertRaisesRegex(ValueError, "keep, replace, or clear"):
                save_studio_book(draft, {})


class TestResolutionDice(unittest.TestCase):
    def test_die_count_and_rating_replace_an_ambiguous_phrase(self):
        chapters = [{
            "id": "resolution",
            "entries": [{
                "id": "check", "kind": "resolution", "title": "Check", "text": "",
                "shape": "over", "dice": "1d20+Insight vs 14",
                "die_sides": "20", "die_count": "1", "rating": "Insight", "target": "14",
                "bands": [{"name": "hit", "min": "1", "max": "25", "consumer": "hold"}],
            }],
        }]
        written = written_book(chapters, {}, fresh=True)
        row = written["resolution"][0]
        self.assertEqual(row["dice"], {"die": 20, "count": 1, "rating": "insight"})
        self.assertEqual(row["target"], 14)
        self.assertNotIn("die_sides", row)
        shown = next(chapter["entries"][0] for chapter in project_chapters(written, "blank")
                     if chapter["id"] == "resolution")
        self.assertEqual(shown["die_sides"], "20")
        self.assertEqual(shown["die_count"], "1")
        self.assertEqual(shown["rating"], "Insight")
        self.assertEqual(shown["dice"], "")
        kept = written_book([{
            "id": "resolution",
            "entries": [{
                "id": "check", "kind": "resolution", "title": "Check", "text": "",
                "shape": "over", "dice": "roll something",
            }],
        }], {}, fresh=True)
        self.assertEqual(kept["resolution"][0]["dice"], "roll something")
        book = {
            "sheet": [{
                "id": "insight", "kind": "stats", "title": "Insight",
                "fields": [{
                    "name": "Insight", "type": "number", "owner": "personal",
                    "default": 1, "min": 0, "max": 5, "readers": ["check"],
                }],
            }],
            "resolution": written["resolution"],
            "reading": [{
                "id": "hold", "kind": "rule", "title": "Hold", "text": "Keep the result.",
                "procedure": {"steps": [{
                    "op": "set", "name": "held", "type": "boolean",
                    "value": {"lit": True, "type": "boolean"},
                }], "outputs": [{"name": "held", "type": "boolean"}]},
            }],
        }
        plan = compile_book(book)
        self.assertTrue(plan["complete"], plan["diagnostics"])
