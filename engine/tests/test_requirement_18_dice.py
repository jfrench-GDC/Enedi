"""Requirement 18. Dice and pools, one live case per clause."""

import unittest
from collections import Counter

from dmcore import core_bridge
from tests._m2_projects import (
    action, adjust, book, branch, calc, lit, published, ref, refused_publication, resource, roll,
    seed_for, total,
)


def die(name, *faces):
    """A named die. Each face is (value, weight); None is blank."""
    def value(face):
        return "blank" if face is None else {"symbol" if isinstance(face, str) else "number": face}
    return {"id": name, "label": name.capitalize(),
            "faces": [{"value": value(face), "weight": weight} for face, weight in faces]}


OMEN = die("omen", ("skull", 1), ("star", 1), (None, 1), (9, 1))


def shown(roll_name, symbol):
    return {"read": roll_name, "reading": "symbols", "at": lit(symbol)}


def game(name, steps, resources=("score",), dice=()):
    return book(name, [action("throw", steps)],
                resources=[resource(row, 0, maximum=99) for row in resources], instruments=list(dice))


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class Requirement18(unittest.TestCase):
    def test_requirement_18_standard_and_custom_dice(self):
        for sides in (4, 6, 20):
            authored = game("plain", [roll(sides=sides), adjust("score", total("die"))])
            with self.subTest(sides=sides), published(authored, seed=seed_for(sides, sides=sides)) as table:
                table.play("throw")
                self.assertEqual(table.balance("score"), sides)
                table.proof()
        authored = game("custom", [roll(instrument="odd"), adjust("score", total("die"))],
                        dice=[die("odd", (11, 1), (22, 1), (33, 1))])
        for ticket, face in ((1, 11), (2, 22), (3, 33)):
            with self.subTest(face=face), published(authored, seed=seed_for(ticket, sides=3)) as table:
                table.play("throw")
                self.assertEqual(table.balance("score"), face)
                table.proof()

    def test_requirement_18_weighted_faces(self):
        authored = game("loaded", [roll(instrument="loaded"), adjust("score", total("die"))],
                        dice=[die("loaded", (1, 3), (7, 1))])
        seen = []
        for ticket in (1, 2, 3, 4):
            with published(authored, seed=seed_for(ticket, sides=4)) as table:
                table.play("throw")
                seen.append(table.balance("score"))
                table.proof()
        self.assertEqual(seen, [1, 1, 1, 7])
        broken = game("loaded", [roll(instrument="loaded")], dice=[die("loaded", (1, 0))])
        with published(broken) as table:
            self.assertEqual(table.offers(), set())
            table.refuse("throw")

    def test_requirement_18_symbols_and_blanks(self):
        authored = game("omens", [
            roll(count=4, instrument="omen"),
            adjust("skulls", shown("die", "skull")), adjust("blanks", shown("die", "blank")),
            adjust("score", total("die")),
        ], resources=("skulls", "blanks", "score"), dice=[OMEN])
        with published(authored, seed=seed_for(1, 3, 1, 4, sides=4)) as table:
            table.play("throw")
            self.assertEqual([table.balance(n) for n in ("skulls", "blanks", "score")], [2, 1, 9])
            table.proof()
        nameless = game("omens", [roll(instrument="omen"), adjust("score", {"read": "die", "reading": "symbols"})],
                        dice=[OMEN])
        self.assertTrue(any("name the symbol" in row for row in refused_publication(nameless)))

    def test_requirement_18_multiple_dice_and_pools(self):
        authored = game("pool", [
            {**roll(count=1, mode="successes"), "count": ref("resource.might"), "success_at": lit(5)},
            adjust("hits", {"read": "die", "reading": "successes"}),
        ], resources=("might", "hits"))
        for might, hits in ((2, 1), (4, 3)):
            authored["procedures"]["resources"][0]["initial"] = might
            with self.subTest(might=might), published(authored, seed=seed_for(5, 2, 6, 5)) as table:
                table.play("throw")
                self.assertEqual((len(table.rolls()), table.balance("hits")), (might, hits))
                table.proof()

    def test_requirement_18_rerolls(self):
        authored = game("again", [
            roll(count=2), {"op": "reroll", "roll": "die", "indices": [0], "sides": 6}, adjust("score", total("die")),
        ])
        with published(authored, seed=seed_for(1, 4, 6)) as table:
            table.play("throw")
            self.assertEqual((table.rolls(), table.balance("score")), ([1, 4, 6], 10))
            table.proof()
        # A reroll that names no die would draw a ten-sided one, so it is not offered.
        nameless = game("again", [roll(count=2), {"op": "reroll", "roll": "die"}, adjust("score", total("die"))])
        with published(nameless) as table:
            self.assertEqual(table.offers(), set())
            table.refuse("throw")

    def test_requirement_18_keep_and_discard(self):
        for keep, count, score in (("highest", 2, 9), ("lowest", 1, 1)):
            authored = game("keep", [roll(count=3, keep=keep, keep_n=count), adjust("score", total("die"))])
            with self.subTest(keep=keep), published(authored, seed=seed_for(4, 1, 5)) as table:
                table.play("throw")
                self.assertEqual((table.rolls(), table.balance("score")), ([4, 1, 5], score))
                table.proof()

    def test_requirement_18_symbol_cancellation(self):
        net = calc("max", calc("sub", shown("die", "star"), shown("die", "skull")), 0)
        authored = game("cancel", [roll(count=3, instrument="omen"), adjust("score", net)], dice=[OMEN])
        for tickets, score in (((2, 2, 1), 1), ((2, 1, 1), 0), ((2, 2, 3), 2)):
            with self.subTest(tickets=tickets), published(authored, seed=seed_for(*tickets, sides=4)) as table:
                table.play("throw")
                self.assertEqual(table.balance("score"), score)
                table.proof()

    def test_requirement_18_derived_readings(self):
        kinds = ("highest", "lowest", "difference", "count", "width", "height")
        authored = game("read", [roll(count=4), *(
            adjust(kind, {"read": "die", "reading": kind}) for kind in kinds)], resources=kinds)
        with published(authored, seed=seed_for(3, 6, 3, 2)) as table:
            table.play("throw")
            self.assertEqual([table.balance(kind) for kind in kinds], [6, 2, 4, 4, 2, 3])
            self.assertEqual(len(table.rolls()), 4)
            table.proof()

    def test_requirement_18_tie_resolution(self):
        for tie_to, winner in (("gte", "mine"), ("gt", "theirs")):
            authored = game("tie", [
                roll("left"), roll("right"),
                branch(calc(tie_to, total("left"), total("right")), [adjust("mine", 1)], [adjust("theirs", 1)]),
            ], resources=("mine", "theirs"))
            with self.subTest(tie=tie_to), published(authored, seed=seed_for(4, 4)) as table:
                table.play("throw")
                self.assertEqual(table.balance(winner), 1)
                self.assertEqual(table.balance("mine") + table.balance("theirs"), 1)
                table.proof()

    def test_requirement_18_probability_verification(self):
        # Twelve dice a throw, seventy-five throws: the drawn share must match the weights.
        authored = game("odds", [
            roll(count=12, instrument="biased"),
            adjust("score", calc("sub", shown("die", "star"), ref("resource.score"))),
        ], dice=[die("biased", ("star", 1), ("skull", 2), (None, 3))])
        stars, tickets = 0, Counter()
        with published(authored, seed=11) as table:
            for _ in range(75):
                table.play("throw")
                stars += table.balance("score")
            tickets.update(table.rolls())
        self.assertEqual(sum(tickets.values()), 900)
        self.assertEqual(stars, tickets[1])
        spread = sum((tickets[face] - 150) ** 2 / 150 for face in range(1, 7))
        # 20.5 is the 0.1% bound for five degrees of freedom.
        self.assertLess(spread, 20.5)
        self.assertAlmostEqual(stars / 900, 1 / 6, delta=0.05)


if __name__ == "__main__":
    unittest.main()
