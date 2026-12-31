"""Requirement 50. CP-01 to CP-09 on installed projects.

Three original books (a dice game, a deck game and a joint crossing), every
shipped rulebook with a difficulty to choose, and the shipped Dicebound dock.
"""

import json
import shutil
import unittest
from contextlib import contextmanager
from copy import deepcopy
from pathlib import Path

import yaml

from tests import rust_table
from tests._m2_projects import published, refused_publication, seed_for
from tests._m2_regression_books import PARTS, SCENE, SECRET, project
from tests.rust_table import Refused
from tests.test_m2_journeys import Seated
from tests.test_shipped_matrix import FIRST, PLAYED


def cases(*choices):
    """Each original book, once for every authored choice."""
    return [(name, PARTS[name], choice) for name in PARTS for choice in choices or ({},)]


class Requirement50(unittest.TestCase):
    @contextmanager
    def table(self, name, choice, seed=1):
        with self.subTest(book=name, **choice), published(
            project(name, **choice), seed=seed, scene=SCENE,
        ) as table:
            yield table

    def test_requirement_50_cp01_difficulty_changes_outcome_reward_and_next_action(self):
        # One seed and one line of play. Only the authored difficulty differs.
        for name, n, choice in cases({"difficulty": 2}, {"difficulty": 5}):
            with self.table(name, choice, seed=seed_for(4, sides=6)) as table:
                if name == "almanac":
                    table.play("draw-card")
                    self.assertEqual(table.zone("hand"), ["comet"])
                table.play(n["work"])
                if name == "causeway":
                    table.play(n["work"], "bo")
                won = choice["difficulty"] == 2
                seat = "bo" if name == "causeway" else "ada"
                self.assertEqual(table.balance(n["reward"], seat), int(won))
                self.assertEqual(n["onward"] in table.offers(seat), won)
                if won:
                    table.play(n["onward"], seat)
                    self.assertEqual(table.balance(n["charted"], seat), 1)
                else:
                    table.refuse(n["onward"], seat)
                table.proof()

    def test_requirement_50_cp02_an_edited_face_changes_proficiency_and_spending(self):
        for name, n, choice in cases():
            with self.table(name, choice) as table:
                table.play(n["gather"])
                self.assertNotIn(n["spend"], table.offers())
                table.play(n["train"])
                self.assertEqual((table.balance(n["skill"]), table.balance(n["skill"], "bo")), (2, 0))
                table.play(n["gather"])
                self.assertIn(n["spend"], table.offers())
                table.play(n["spend"], target="bo")
                self.assertNotIn(n["spend"], table.offers())
                # The other seat's dice keep their blank faces.
                table.play(n["gather"], "bo")
                self.assertNotIn(n["spend"], table.offers("bo"))
                table.proof()

    def test_requirement_50_cp03_reaction_allowance_changes_the_responses(self):
        for name, n, choice in cases({"allowance": 0}, {"allowance": 1}, {"allowance": 2}):
            with self.table(name, choice) as table:
                left = choice["allowance"]
                for _ in range(3):
                    table.play(n["press"])
                    self.assertEqual(set(table.answers()), {"Respond", "Pass"} if left else {"Pass"})
                    table.reload()
                    table.answer("Respond" if left else "Pass")
                    left = max(0, left - 1)
                self.assertEqual(table.balance(n["harm"]), 2 * (3 - choice["allowance"]))
                table.proof()

    def test_requirement_50_cp04_equipment_changes_the_place_and_the_other_seat(self):
        for name, n, choice in cases():
            with self.table(name, choice, seed=seed_for(5)) as table:
                for seat in ("ada", "bo"):
                    self.assertNotIn(n["watch"], table.offers(seat))
                table.play(n["place"])
                self.assertEqual((table.zone(n["bag"]), table.zone(n["stand"])), ([], [n["tool"]]))
                self.assertIn(n["watch"], table.offers("bo"))
                table.play(n["watch"], "bo")
                self.assertEqual((table.balance(n["seen"], "bo"), table.balance(n["seen"])), (1, 0))
                # The tool is no longer in the bag, so it cannot be set out twice.
                table.refuse(n["place"])
                table.proof()

    def test_requirement_50_cp05_action_timing_moves_clocks_and_events(self):
        for name, n, choice in cases({"duration": 1}, {"duration": 2}):
            with self.table(name, choice) as table:
                for count in (1, 2):
                    table.play(n["wait"])
                    due = choice["duration"] * count >= 2
                    self.assertEqual(table.state().get("fired") or [], [n["bell"]] if due else [])
                    self.assertEqual(n["after"] in table.offers("bo"), due)
                table.proof()

    def test_requirement_50_cp06_injury_and_cure_change_the_bound_check(self):
        for name, n, choice in cases():
            with self.table(name, choice, seed=seed_for(4, 4, 4)) as table:
                table.play(n["place"])
                table.play(n["hurt"])
                table.play(n["watch"])
                self.assertEqual(table.balance(n["seen"]), 0)
                table.play(n["watch"], "bo")
                self.assertEqual(table.balance(n["seen"], "bo"), 1)
                table.play(n["cure"])
                table.play(n["watch"])
                self.assertEqual((table.balance(n["seen"]), table.rolls()), (1, [4, 4, 4]))
                table.proof()

    def test_requirement_50_cp07_a_grant_reaches_only_authorised_places(self):
        for name, n, choice in cases():
            with self.table(name, choice) as table:
                table.refuse(n["use"])
                table.play(n["learn"])
                table.reload()
                fact = next(row for row in table.engine.campaign.facts if row["id"] == SECRET)
                self.assertEqual(fact["known_by"], ["ada"])
                for seat, knows in (("ada", True), ("bo", False)):
                    self.assertEqual("second arch" in str(table.engine.journal_for(seat)), knows)
                    self.assertEqual(n["use"] in table.offers(seat), knows)
                    self.assertEqual(table.balance(n["clue"], seat), int(knows))
                table.play(n["use"])
                table.refuse(n["use"], "bo")
                table.proof()

    def test_requirement_50_cp08_one_procedure_serves_tools_symbols_and_a_crew(self):
        for name, n, choice in cases({"helper_gain": 1}, {"helper_gain": 2}):
            with self.table(name, choice, seed=seed_for(1, 2, sides=2)) as table:
                gain = choice["helper_gain"]
                table.play(n["place"])
                table.play(n["by_tool"])
                self.assertEqual(table.balance(n["stock"]), gain)
                table.play(n["by_symbol"])
                self.assertEqual(table.balance(n["stock"]), 2 * gain)
                table.play(n["by_symbol"])
                self.assertEqual(table.balance(n["stock"]), 2 * gain)
                table.play(n["by_crew"])
                table.play(n["by_crew"], "bo")
                self.assertEqual((table.balance(n["stock"]), table.balance(n["stock"], "bo")), (2 * gain, gain))
                table.proof()

    def test_requirement_50_cp09_broken_dependencies_never_reach_a_table(self):
        for name, n in PARTS.items():
            for drop, missing in (({"without_action": n["helper"]}, n["helper"]),
                                  ({"without_balance": n["guard"]}, n["guard"]),
                                  ({"without_balance": n["skill"]}, n["skill"])):
                with self.subTest(book=name, missing=missing):
                    found = refused_publication(project(name, **drop))
                    named = (f"missing reference {missing}", "the cost names a resource that does not exist")
                    self.assertTrue(any(row in named for row in found), found)
            # A fact no scene holds has no consumer, so the action is withheld and spends nothing.
            with self.subTest(book=name, missing="fact"), published(project(name)) as table:
                self.assertNotIn(n["learn"], table.offers())
                table.refuse(n["learn"])
                self.assertEqual(table.balance(n["clue"]), 0)


ROOT = Path(__file__).resolve().parents[1]


# An easy and a hard answer to the question of how hard a try is, in each shipped book.
LADDER, TARGET, HELP = "How hard is it?", ("Easy (10)", "Hard (20)"), "Does anything help or get in the way?"
STORY = (LADDER, "Easy (3)", "Nearly impossible (10)")
RATING = (LADDER, "Regular: your rating or less", "Extreme: a fifth of your rating or less")
SHIPPED = {
    "amber": ("How good are they at it?", "Human", "The best there is (100)"),
    "brp": RATING, "coc7": RATING,
    "contextbound": (LADDER, "Mediocre (+0)", "Superb (+5)"), "fate": (LADDER, "Mediocre (+0)", "Superb (+5)"),
    "d20": (LADDER, "Easy (5)", "Heroic (30)"),
    "dicebound": (LADDER, "Simple (8)", "Desperate (17)"),
    "fifth": (LADDER, "Easy (10)", "Very hard (25)"),
    "fitd": ("How much can this do?", "Great effect", "Limited effect"),
    "fourth": (LADDER, "Easy (8)", "Very hard (25)"),
    "gumshoe": (LADDER, "Trivial (2)", "Hard (6)"),
    "gurps": (LADDER, "Easy (+4)", "Very hard (−6)"),
    "icrpg": (LADDER, "Easy: 3 less to reach", "Hard: 3 more to reach"),
    "ore": ("How high must the set be?", "Any set", "At least 9"),
    "osr": ("How likely?", "2 in 6", "1 in 6"),
    "quorum": (LADDER, *TARGET), "relay-compact": (LADDER, *TARGET),
    "storyteller": STORY, "vampire-masquerade": STORY, "world-of-darkness": STORY,
    "tiny": ("How do the odds stand?", "Advantage: three dice", "Disadvantage: one die"),
    "year-zero": (HELP, "Everything is on your side (+2 dice)", "Very hard (−2 dice)"),
}
# One tries against the rulebook's own number, and two spend cards or points in its place.
NO_CHOICE = {"ember-lite", "ash-ledger", "lantern-struggle"}


class ShippedBooks(Seated):
    def attempt(self, game, sheet, seed, answer):
        """The book's own try, with this answer and the first button for every other question."""
        table = rust_table.Table(rust_table.shelf(), {
            "id": "hall", "title": "Hall", "ruleset": game, "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}], "party": [{**sheet, "id": "ada", "name": "Ada"}],
        }, seed=seed)
        for action in (*FIRST.get(game, ()), PLAYED[game]):
            if table.offer("ada", action)["blocked"]:
                return None  # these dice pay for nothing
            table.play("ada", action)
            asked = False
            while table.session.get("pause"):
                labels = [row["label"] for row in table.panel("ada")["actions"] if row["id"].startswith("answer-")]
                pick = answer if answer in labels else labels[0]
                asked = asked or pick == answer
                table.play("ada", next(row["id"] for row in table.panel("ada")["actions"] if row["label"] == pick))
        self.assertTrue(asked, (game, answer))
        told = table.told(PLAYED[game])["outputs"]
        table.close()
        return told

    def test_requirement_50_cp01_every_shipped_ruleset_has_a_harder_try(self):
        """The same dice succeed, or do more, when the try is easy."""
        self.assertEqual(set(SHIPPED) | NO_CHOICE, set(PLAYED))
        books = Path(rust_table.shelf()) / "rulesets"
        books.mkdir()
        for game, (_, easy, hard) in SHIPPED.items():
            shutil.copy(ROOT / "rulesets" / f"{game}.json", books)
            with self.subTest(game):
                for seed in range(1, 40):
                    first, second = (self.attempt(game, rust_table.cast(game)[0]["draft"], seed, answer) for answer in (easy, hard))
                    if first and first["success"] and (game == "fitd" or not second["success"]):
                        break
                else:
                    self.fail("no dice tell the easy try from the hard one")
                self.assertNotEqual(first, second)


class Dock(Seated):
    """The shipped dock with one authored choice changed, for Charles and a second seat."""

    def dock(self, scene=None, book=None):
        doc = yaml.safe_load((ROOT / "scenarios" / "nightmare_dicebound.yaml").read_text(encoding="utf-8"))
        doc["party"].append({**deepcopy(doc["party"][0]), "id": "bo", "name": "Bo"})
        rules = json.loads((ROOT / "rulesets" / "dicebound.json").read_text(encoding="utf-8"))
        for change, whole in ((scene, doc), (book, rules)):
            if change:
                change(whole)
        folder = Path(rust_table.shelf())
        rust_table.save_book(folder, rules)
        (folder / "scenarios").mkdir(exist_ok=True)
        shutil.copy(ROOT / "scenarios" / doc["journal_file"], folder / "scenarios")
        self.table = rust_table.Table(folder, doc, rolls=[])
        return self.table

    def play(self, action, *answers, dice=(), who="pc", **more):
        """One press on known dice, then the table is opened again from its file."""
        self.table.dice.queue = list(dice)
        told = self.table.play(who, action, *answers, **more)
        self.assertEqual(self.table.dice.queue, [], "every die was asked for")
        self.table.reload()
        return told

    def round(self, *dice):
        self.table.play("pc", "end-turn")
        self.play("round", dice=dice)

    def held(self, name, who="pc"):
        return self.table.value(who, name)

    def open(self, action, who="pc"):
        """Whether the seat may press this now."""
        row = self.table.offer(who, action)
        return row is not None and not row["blocked"]

    def blow(self, wound=1):
        """What Charles may do about an enemy's blow that would land. He takes it."""
        self.table.dice.queue = [19, wound]
        self.table.play("pc", "foe-turn")
        open_ = {row["label"]: row["id"] for row in self.table.panel("pc")["actions"] if not row["blocked"]}
        if "Take it" in open_:
            self.table.play("pc", open_["Take it"])
        return set(open_)

    def refuse(self, action, who="pc", **more):
        with self.refused(self.table):
            self.table.play(who, action, **more)

    def test_requirement_50_cp01_dock_difficulty_changes_the_look_and_the_next_one(self):
        for target, seen in (("Simple (8)", True), ("Fair (11)", True), ("Hard (14)", False)):
            def wax(scene, target=target):
                row = next(row for row in scene["play"]["doings"] if row["id"] == "read-the-wax")
                row["check"]["settled"]["target"] = target
            with self.subTest(target=target):
                self.dock(wax)
                self.play("round", dice=(1, 2, 1, 1))
                sanity = self.held("sanity")
                told = self.play("do-read-the-wax", "No more", dice=[9])
                self.assertEqual(told["outputs"]["success"], seen)
                self.assertEqual(self.held("sanity") - sanity, 1 if seen else -1)
                self.replayed(self.table)
                # A round after a fright throws one die more, for what the fright does.
                self.round(*([] if seen else [16]), 1, 2, 1, 1)
                self.assertEqual(self.open("do-read-the-wax"), not seen, "a mark is read once")

    def test_requirement_50_cp02_dock_an_edited_face_changes_proficiency_and_spending(self):
        for edited in (True, False):
            with self.subTest(edited=edited):
                self.dock(book=lambda book: change_row(book, "resources", "face_points", initial=1))
                before = self.held("vision-faces")
                if edited:
                    self.play("improve", "Vision", "Iron, face 4: blank")
                self.assertEqual(self.held("vision-faces") - before, int(edited))
                self.play("round", dice=(4, 4, 4, 4))
                self.assertEqual(self.held("vision"), int(edited))
                if edited:
                    self.play("do-read-the-wax", "No more", dice=[20])
                else:
                    self.refuse("do-read-the-wax")
                self.assertEqual(self.table.value("bo", "vision-faces"), before)

    def test_requirement_50_cp03_dock_reaction_allowance_changes_the_responses(self):
        for allowance in (1, 2):
            def allow(book, allowance=allowance):
                change_row(book, "resources", "reactions", initial=allowance, max=allowance)
            with self.subTest(allowance=allowance):
                self.dock(lambda scene: meet(scene, 2), allow)
                # Two of Finesse pay for two dodges. There are two enemies to dodge.
                self.play("round", dice=(3, 1, 1, 1))
                self.play("foe-turn", "Dodge, with Finesse", dice=[19, 20])
                self.assertEqual(self.held("finesse"), 1)
                self.assertEqual("Dodge, with Finesse" in self.blow(), allowance == 2)

    def test_requirement_50_cp04_dock_a_lantern_in_hand_holds_back_the_fog(self):
        def fog(scene):
            scene["party"][0]["inventory"].append("lantern")
            next(row for row in scene["play"]["beats"] if row["id"] == "red-fog")["turns"] = 1
        for lit in (True, False):
            with self.subTest(lit=lit):
                self.dock(fog)
                if lit:
                    self.play("equip-lantern")
                self.round(1, 2, 1, 1)
                self.assertEqual(self.table.panel("pc")["journey"]["climate"]["label"], "Red fog")
                self.assertEqual(self.play("do-read-the-wax", "No more", dice=[9])["outputs"]["success"], lit)

    def test_requirement_50_cp05_dock_rounds_move_the_captain_and_a_delay_holds_him(self):
        for turns in (2, 5):
            def cast_off(scene, turns=turns):
                next(row for row in scene["play"]["beats"] if row["id"] == "cast-off")["turns"] = turns
            with self.subTest(turns=turns):
                self.dock(cast_off)
                for done in range(1, 4):
                    self.table.play("pc", "end-turn")
                    self.table.reload()
                    self.assertEqual(self.open("talk-send-him-away"), done < turns)

    def test_requirement_50_cp06_dock_an_injury_stops_a_hand_and_a_cure_returns_it(self):
        self.dock(meet)
        self.play("round", dice=(1, 1, 1, 1))
        self.assertIn("Block, with Brawn", self.blow(4))
        # The wound costs an arm, and one arm is too few to block with.
        self.round(1, 1, 2, 1, 1)
        self.assertEqual(self.held("hands"), 1)
        self.assertNotIn("Block, with Brawn", self.blow(4))
        self.play("set-arm")
        self.assertEqual(self.held("hands"), 2)
        self.round(16, 1, 2, 1, 1)
        self.assertIn("Block, with Brawn", self.blow(4))

    def test_requirement_50_cp07_dock_what_one_seat_reads_reaches_only_that_seat(self):
        self.dock()
        self.play("round", dice=(1, 2, 1, 1))
        self.play("do-read-the-wax", "No more", dice=[20])
        fact = next(row for row in self.table.campaign["facts"] if row["id"] == "sigil-true")
        self.assertEqual(fact["known_by"], ["pc"])
        self.play("round", dice=(1, 2, 1, 1), who="bo")
        self.assertIn("already know", self.table.offer("pc", "do-read-the-wax")["blocked"])
        self.assertTrue(self.open("do-read-the-wax", "bo"))
        self.assertNotEqual(*(str(self.table.ask(seat, "/api/state")["journal"]) for seat in ("pc", "bo")))

    def test_requirement_50_cp08_dock_one_attempt_serves_tools_symbols_and_both_seats(self):
        self.dock(lambda scene: scene["party"][0]["inventory"].append("knife"))
        for seat in ("pc", "bo"):
            self.play("round", dice=(3, 2, 1, 1), who=seat)
        # The knife opens the crate and a trained eye reads the wax, by the one procedure.
        self.play("do-open-the-crate", "No more", dice=[20])
        self.play("do-read-the-wax", "No more", dice=[20])
        self.assertEqual((self.held("finesse"), self.held("vision")), (0, 0))
        self.assertIn("crowbar", {row["item"] for row in self.table.panel("pc")["journey"]["items"]})
        self.refuse("do-open-the-crate", who="bo")
        self.play("do-read-the-wax", "No more", dice=[20], who="bo")
        self.assertEqual((self.held("finesse", "bo"), self.held("vision", "bo")), (1, 0))

    def test_requirement_50_cp09_dock_a_book_without_its_procedure_is_never_published(self):
        for part, gone in (("procedures", "fist-brawn"), ("resources", "brawn")):
            def drop(book, part=part, gone=gone):
                book["procedures"][part] = [row for row in book["procedures"][part] if row["id"] != gone]
            with self.subTest(gone=gone), self.assertRaises(Refused) as caught:
                self.dock(book=drop)
            self.assertTrue(caught.exception.said)


def change_row(book, part, name, **values):
    next(row for row in book["procedures"][part] if row["id"] == name).update(values)


def meet(scene, number=1):
    """Red Townsmen are on the dock from the first round, and take some killing."""
    fight = next(row for row in scene["encounters"] if row["id"] == "red-procession")
    fight["location"] = "the-dock"
    fight["enemies"] = [{**fight["enemies"][0], "id": f"townsman-{at}", "hp": 40} for at in range(number)]


if __name__ == "__main__":
    unittest.main()
