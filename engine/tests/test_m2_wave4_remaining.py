"""Seated remaining wave 4 documents: push die, trauma, clocks, harm, spends, auction, stuff, hunger."""

import unittest

from dmcore import procedures
from dmcore.blank_play import (
    amber_auction_document, amber_stuff_document, fitd_clock_document,
    fitd_harm_document, fitd_push_die_document, fitd_trauma_document,
    gumshoe_spend_two_document, gumshoe_test_document, hunger_document,
)
from dmcore.procedures import run


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class SeatedRemainingWave4(unittest.TestCase):
    def test_push_pays_stress_and_rolls_the_extra_die(self):
        doc = fitd_push_die_document(rating=2, stress=1)
        self.assertEqual(procedures.diagnose(doc), [])
        made = run(doc, "push", {}, force={"die": [3, 6, 2]}, actor="ada")
        self.assertEqual(made["outputs"]["face"], 6)
        self.assertEqual(made["outputs"]["stress"], 3)
        self.assertEqual(_kept(made, "mark"), 1)
        refused = run(fitd_push_die_document(stress=8), "push", {}, actor="ada")
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(_kept(refused, "stress"), 8)

    def test_trauma_harm_and_clock_write_their_tracks(self):
        trauma = run(fitd_trauma_document(stress=9, trauma=0), "trauma", {}, actor="ada")
        self.assertEqual(trauma["outputs"]["trauma"], 1)
        self.assertEqual(trauma["outputs"]["stress"], 0)
        harm = run(fitd_harm_document(level=2), "harm", {}, actor="ada")
        self.assertEqual(harm["outputs"]["harm"], 2)
        clock = run(fitd_clock_document(ticks=2), "clock", {}, actor="ada")
        self.assertEqual(clock["outputs"]["clock"], 2)

    def test_gumshoe_spend_two_and_general_test(self):
        spent = run(gumshoe_spend_two_document(rating=3), "spend", {}, actor="ada")
        self.assertEqual(spent["status"], "completed")
        self.assertEqual(_kept(spent, "rating"), 1)
        refused = run(gumshoe_spend_two_document(rating=1), "spend", {}, actor="ada")
        self.assertEqual(refused["status"], "refused")
        tested = run(
            gumshoe_test_document(rating=4, difficulty=4), "test", {},
            force={"die": [4]}, actor="ada",
        )
        self.assertEqual(tested["outputs"]["total"], 5)
        self.assertTrue(tested["outputs"]["success"])

    def test_amber_auction_and_stuff_and_hunger_pool(self):
        auction = run(amber_auction_document(bid=2), "auction", {}, actor="ada")
        self.assertEqual(auction["outputs"]["rank"], 2)
        stuff = run(amber_stuff_document(stuff=1), "stuff", {}, actor="ada")
        self.assertEqual(stuff["outputs"]["stuff"], 1)
        hungry = run(
            hunger_document(dice=3, hunger=1, difficulty=8), "hunger", {},
            force={"die": [2, 3], "blood": [6]}, actor="ada",
        )
        self.assertEqual(hungry["captures"]["die"]["faces"], [2, 3])
        self.assertEqual(hungry["captures"]["blood"]["faces"], [6])
        self.assertTrue(hungry["outputs"]["success"])
        self.assertEqual(hungry["outputs"]["successes"], 1)
        self.assertEqual(_kept(hungry, "hunger"), 1)
        calm = run(
            hunger_document(dice=3, hunger=0, difficulty=8), "hunger", {},
            force={"die": [2, 3, 6]}, actor="ada",
        )
        self.assertFalse(calm["outputs"]["success"])
        overflow = run(
            hunger_document(dice=3, hunger=5, difficulty=8), "hunger", {},
            force={"blood": [6, 6, 6, 6, 6]}, actor="ada",
        )
        self.assertEqual(overflow["captures"]["blood"]["faces"], [6, 6, 6])
        self.assertNotIn("die", overflow["captures"])
        self.assertEqual(overflow["outputs"]["successes"], 3)
