"""Dice, cards, symbols, travel, and a campaign handoff."""

import copy
import unittest

from dmcore.instruments import (
    advance, bag_view, bank, capture, check_deck, check_loadout, compile_symbols,
    contribute, draw_from, draw_many, engage, exchange, expend, keyword, launch_deck,
    numeric_roll, occupy, place_view, pool, proficiency, reachable, read_numeric,
    record_check, record_comparison, record_spend, reroll_face, resolve_symbol,
    seal, spend, transition,
)
from dmcore.procedures import ProcedureError


def _faces(spec):
    return [{"id": name, "faces": faces} for name, faces in spec]


class RollTests(unittest.TestCase):
    def test_switching_to_ada_changes_the_pool_and_not_the_die(self):
        """A test roll changes the points showing. Proficiency and the authored die stay."""
        import json
        from pathlib import Path

        import yaml

        root = Path(__file__).resolve().parents[2]
        cast = json.loads((root / "engine/dmcore/catalog_characters/dicebound.json").read_text())
        ada = next(row for row in cast if row["id"] == "ada-thorne")
        story = yaml.safe_load((root / "engine/scenarios/nightmare_dicebound.yaml").read_text())
        charles = next(row for row in story["party"] if row["id"] == "pc")
        self.assertEqual(charles["name"], "Charles Mayhew")
        self.assertEqual(ada["name"], "Ada Thorne")
        ada_dice = copy.deepcopy(ada["dice"])
        charles_dice = copy.deepcopy(charles["dice"])
        authored = copy.deepcopy(ada_dice)
        first = capture(ada_dice, [1, 1, 1, 1])
        second = capture(ada_dice, [2, 2, 2, 2])
        self.assertNotEqual(pool(first), pool(second))
        self.assertNotEqual(pool(first), pool(capture(charles_dice, [1, 1, 1, 1])))
        self.assertEqual(proficiency(ada_dice, "Vision"), 4)
        self.assertEqual(proficiency(authored, "Vision"), 4)
        self.assertEqual([die["id"] for die in ada_dice], ["lens", "shutter", "plate", "fog"])
        self.assertEqual(ada_dice, authored)
        self.assertEqual(charles_dice[0]["id"], "iron")
        with self.assertRaises(ProcedureError):
            capture(ada_dice, [5, 1, 1, 1])
        self.assertEqual(ada_dice, authored)

    def test_the_four_shown_faces_and_the_proficiency_are_different(self):
        dice = _faces([
            ("iron", [{"Brawn": 1}, {}, {}, {}]),
            ("glass", [{}, {"Vision": 1}, {}, {"Brawn": 1}]),
            ("bone", [{"Insight": 1}, {}, {}, {"Brawn": 1}]),
            ("ash", [{"Brawn": 1}, {}, {}, {}]),
        ])
        shown = capture(dice, [1, 2, 1, 4], roll_id="opening")
        self.assertEqual(pool(shown), {"Brawn": 1, "Vision": 1, "Insight": 1})
        self.assertNotIn("Finesse", pool(shown))
        self.assertTrue(shown["faces"][3]["blank"])
        self.assertEqual(proficiency(dice, "Brawn"), 4)
        left = spend(pool(shown), "Brawn", 1)
        self.assertNotIn("Brawn", left)
        self.assertEqual(proficiency(dice, "Brawn"), 4)
        self.assertEqual(shown["original"][0]["face"], {"Brawn": 1})

    def test_a_missing_die_is_not_a_blank_face(self):
        rolled = capture([{"id": "iron", "faces": [{}, {"Brawn": 1}]}], [1])
        self.assertTrue(rolled["faces"][0]["blank"])
        self.assertEqual(pool(rolled), {})
        with self.assertRaises(ProcedureError) as missing:
            capture([{"id": "gone", "faces": []}], [1])
        self.assertIn("missing die", str(missing.exception))
        with self.assertRaises(ProcedureError):
            capture([{"id": "iron", "faces": [{}]}], [2])

    def test_a_locked_face_does_not_count_as_proficiency(self):
        dice = [{"id": "iron", "faces": [{"Brawn": 1}, {"Brawn": 1}], "locked": [2]}]
        self.assertEqual(proficiency(dice, "Brawn"), 1)

    def test_a_spend_that_is_not_there_is_refused(self):
        with self.assertRaises(ProcedureError) as refused:
            spend({"Vision": 1}, "Brawn", 1)
        self.assertEqual(str(refused.exception), "UNAFFORDABLE")

    def test_two_readings_share_one_roll_and_a_reroll_retires_both(self):
        roll = numeric_roll([8, 15])
        high = read_numeric(roll, "highest", bonus=2)
        total = read_numeric(roll, "sum")
        self.assertEqual(high["value"], 17)
        self.assertEqual(total["value"], 23)
        self.assertEqual(roll["faces"], roll["original"])
        reroll_face(roll, 2, 9)
        self.assertEqual(roll["original"][1]["raw"], 15)
        self.assertEqual(roll["faces"][1]["raw"], 9)
        self.assertEqual(roll["readings"], {})
        self.assertEqual(read_numeric(roll, "highest", bonus=2)["value"], 11)
        self.assertEqual(read_numeric(roll, "sum")["value"], 17)

    def test_a_check_a_spend_and_a_comparison_keep_their_operands(self):
        roll = numeric_roll([8, 15])
        checked = record_check(roll, [{"index": 2, "raw": 17, "source": "aid"}], "success")
        self.assertEqual(checked["raw"][1]["raw"], 15)
        self.assertEqual(checked["modified"][1]["raw"], 17)
        self.assertEqual(checked["ruling"], "success")
        self.assertEqual(checked["sources"], ["aid"])
        spent = record_spend({"Brawn": 3, "Vision": 1}, {"Brawn": 1})
        self.assertEqual(spent["spent"], {"Brawn": 1})
        self.assertEqual(spent["excess"]["Brawn"], 2)
        self.assertEqual(spent["remaining"], {"Brawn": 2, "Vision": 1})
        higher = record_comparison(17, 15, "higher")
        self.assertEqual(higher["margin"], 2)
        self.assertTrue(higher["success"])
        tied = record_comparison(15, 15, "higher", equality="fail")
        self.assertEqual(tied["margin"], 0)
        self.assertFalse(tied["success"])
        kept = bank(roll, "ada", "end of round")
        self.assertEqual(kept["owner"], "ada")
        self.assertEqual(kept["expiry"], "end of round")
        die = {"id": "iron"}
        expend(die)
        with self.assertRaises(ProcedureError) as twice:
            expend(die)
        self.assertEqual(str(twice.exception), "UNAFFORDABLE")


class CardTests(unittest.TestCase):
    def test_an_exchange_moves_both_cards_or_neither(self):
        zones = {
            "hand": {"members": ["spark", "hush"], "allow": ["spark", "hush", "ash"]},
            "play": {"members": ["ash"], "allow": ["spark", "hush", "ash"]},
        }
        before = copy.deepcopy(zones)
        with self.assertRaises(ProcedureError):
            exchange(zones, "spark", "missing")
        self.assertEqual(zones, before)
        play = {"hand": {"members": ["spark"]}, "play": {"members": ["ash"], "allow": ["ash"]}}
        before = copy.deepcopy(play)
        with self.assertRaises(ProcedureError) as kind:
            exchange(play, "spark", "ash")
        self.assertEqual(str(kind.exception), "WRONG_KIND")
        self.assertEqual(play, before)
        exchange(zones, "spark", "ash")
        self.assertEqual(zones["hand"]["members"], ["ash", "hush"])
        self.assertEqual(zones["play"]["members"], ["spark"])

    def test_an_empty_discard_does_not_refill_the_supply(self):
        stopped = draw_from([], [], policy="stop")
        self.assertIsNone(stopped["drawn"])
        self.assertEqual(stopped["reason"], "empty_supply")
        once = draw_from([], ["spark"], policy="reshuffle")
        self.assertEqual(once["drawn"], "spark")
        self.assertTrue(once["reshuffled"])
        again = draw_from(once["supply"], once["discard"], policy="reshuffle")
        self.assertIsNone(again["drawn"])
        self.assertEqual(again["reason"], "empty_supply")
        short = draw_many(["spark"], [], 3, policy="remainder")
        self.assertEqual(short["drawn"], ["spark"])
        self.assertEqual(short["reason"], "remainder")
        ended = draw_many([], [], 1, policy="end")
        self.assertEqual(ended["reason"], "end_scenario")
        icon = contribute({"id": "spark", "icons": ["flame", "eye"], "cost": 2}, ["flame"])
        self.assertEqual(icon["count"], 1)
        self.assertEqual(icon["paid"], 0)


class SymbolTests(unittest.TestCase):
    def test_a_symbol_uses_the_scenario_binding_and_rejects_a_tie(self):
        bindings = [
            {"symbol": "again", "priority": 1, "value": 1, "again": True},
            {"symbol": "blank", "priority": 0, "value": 0},
        ]
        self.assertTrue(resolve_symbol("again", bindings)["again"])
        tied = bindings + [{"symbol": "again", "priority": 1, "value": 4}]
        with self.assertRaises(ProcedureError) as tie:
            resolve_symbol("again", tied)
        self.assertIn("duplicate", str(tie.exception))
        combined = resolve_symbol("again", tied, policy="combine")
        self.assertEqual(combined["value"], 5)
        with self.assertRaises(ProcedureError):
            resolve_symbol("omen", bindings)
        issues = compile_symbols(["again", "omen"], bindings)
        self.assertEqual([row["symbol"] for row in issues], ["omen"])
        self.assertEqual(bag_view(["ash", "bone"], "player"), {"count": 2})
        self.assertEqual(bag_view(["ash", "bone"], "gm")["order"], ["ash", "bone"])
        self.assertEqual(seal("omen", "hush")["zone"], "unavailable")


class DeckTests(unittest.TestCase):
    def test_a_ban_wins_unless_the_exception_names_the_card(self):
        cards = [{"id": "spark"}, {"id": "spark"}, {"id": "hush"}]
        issues = check_deck(cards, {"ban": ["spark"], "exception": ["hush"], "copies": 1, "size": 2, "require": ["omen"]})
        rules = {row["rule"] for row in issues}
        self.assertIn("ban", rules)
        self.assertIn("copies", rules)
        self.assertIn("size", rules)
        self.assertIn("require", rules)
        self.assertEqual(check_deck([{"id": "spark"}], {"ban": ["spark"], "exception": ["spark"]}), [])

    def test_a_legal_card_can_still_be_illegal_to_equip(self):
        self.assertEqual(check_deck([{"id": "blade"}], {"ban": []}), [])
        issues = check_loadout({"id": "blade", "slots": ["hand"]}, {"slots": {"hand": 0}})
        self.assertEqual(issues[0]["rule"], "slot")
        draft = launch_deck([{"id": "blade"}], {"size": 2, "require": ["omen"]})
        self.assertFalse(draft["launched"])
        self.assertTrue(draft["issues"])
        self.assertTrue(launch_deck([{"id": "blade"}], {})["launched"])


class TravelTests(unittest.TestCase):
    def test_travel_lists_reachable_places_and_hides_the_rest(self):
        places = {
            "gate": {"id": "gate", "name": "Gate", "edges": [
                {"to": "hall", "movement": "walk"},
                {"to": "vault", "movement": "walk", "blocked": True},
            ], "hidden": {"omen": 4}},
            "hall": {"id": "hall", "name": "Hall", "edges": [{"to": "yard", "movement": "walk"}]},
            "yard": {"id": "yard", "name": "Yard", "edges": []},
            "vault": {"id": "vault", "name": "Vault", "edges": []},
        }
        self.assertEqual(reachable(places, "gate"), ["hall", "yard"])
        ordered = {
            "gate": {"id": "gate", "edges": [
                {"to": "yard", "movement": "walk"},
                {"to": "hall", "movement": "walk"},
            ]},
            "hall": {"id": "hall", "edges": []},
            "yard": {"id": "yard", "edges": []},
        }
        self.assertEqual(reachable(ordered, "gate"), ["yard", "hall"])
        self.assertIsNone(occupy("ada", "hall")["engaged"])
        self.assertEqual(engage("ada", "hound")["enemy"], "hound")
        self.assertFalse(keyword("Pursuit")["executes"])
        clock = {"id": "pressure", "current": "calm", "receipts": {}}
        advance(clock, "storm", "storm-1")
        advance(clock, "storm", "storm-1")
        self.assertEqual(list(clock["receipts"]), ["storm-1"])
        shown = place_view(places["gate"], "player")
        self.assertEqual(shown["name"], "Gate")
        self.assertNotIn("hidden", shown)
        self.assertEqual(place_view(places["gate"], "gm")["hidden"]["omen"], 4)
        with self.assertRaises(ProcedureError):
            reachable(places, "nowhere")


class CampaignTests(unittest.TestCase):
    def test_a_rejected_roster_leaves_the_campaign_and_a_receipt_pays_once(self):
        campaign = {"scenario": "archive", "roster": ["ada"], "receipts": {}}
        before = copy.deepcopy(campaign)
        refused = transition(campaign, {"roster": ["ada", "bo"], "issues": ["bo has no seat"]}, "move-1")
        self.assertFalse(refused["ok"])
        self.assertEqual(campaign["roster"], before["roster"])
        self.assertEqual(campaign["receipts"], {})
        done = transition(campaign, {"roster": ["ada", "bo"], "scenario": "archive"}, "move-2")
        self.assertEqual(done["campaign"]["roster"], ["ada", "bo"])
        again = transition(done["campaign"], {"roster": ["ada", "bo", "cy"]}, "move-2")
        self.assertEqual(again["campaign"]["roster"], ["ada", "bo"])


if __name__ == "__main__":
    unittest.main()
