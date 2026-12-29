"""Shipped games rebuilt from the steps any book can use, played from their data.

The rulebook is saved, pinned and opened as a person's own book is. Python
gameplay is switched off, and results are compared with the game's earlier rules.
"""
import json
from itertools import combinations_with_replacement, product
from pathlib import Path

from dmcore import engines
from dmcore.engine import attack_hits
from dmcore.rules import resolve_check
from tests._util import FakeRoller
from tests.test_m2_journeys import Seated, Table

BOOKS = Path(__file__).resolve().parents[1] / "rulesets" / "rebuilt"
ODDS = {"Even: two dice": 2, "Advantage: three dice": 3, "Disadvantage: one die": 1}


class Rebuilt(Seated):
    def book(self, game):
        return json.loads((BOOKS / f"{game}.json").read_text(encoding="utf-8"))

    def table(self, game, rolls=None, enemies=(), **scene):
        name = self.publish(self.book(game)["procedures"], name=f"{game}-rebuilt")
        fight = [{"id": "fight", "name": "A fight", "location": "quay", "enemies": list(enemies)}]
        return Table(name, rolls=rolls, scene={"encounters": fight if enemies else [], **scene})


def _enemy(name="thing", **card):
    return {"id": name, "name": name.title(), "hp": 2, "ac": 10, "damage": "1d6", **card}


class TinyD6(Rebuilt):
    def held(self, table, actor="ada"):
        return {row["id"]: row["current"] for row in table.panel(actor)["resources"]}

    def test_every_roll_ends_as_it_did_before(self):
        table = self.table("tiny", rolls=[1])
        for label, count in ODDS.items():
            faces = combinations_with_replacement((1, 3, 4, 5, 6), count)
            for dice, focused in product(faces, (False, True)):
                with self.subTest(label, dice=dice, focused=focused):
                    if focused:
                        table.play("ada", "focus")
                    table.engine.roller.queue = list(dice)
                    result = table.play("ada", "test", label)
                    before = engines.tiny.test(list(dice), focus=focused)
                    self.assertEqual(result["outputs"]["success"], before.success)
                    self.assertEqual(self.held(table)["focus"], 0)
                    if focused:
                        table.end_turn()

    def test_a_fight_is_won_lost_refused_paused_and_reopened(self):
        table = self.table("tiny", rolls=[5, 1], enemies=[_enemy()])
        foe = lambda: table.panel("ada")["journey"]["foes"][0]["health"]["current"]
        self.assertEqual(foe(), 2, "its hit points come from the scenario")
        table.play("ada", "attack-strike", "Even: two dice", target="thing")
        self.assertEqual((foe(), self.held(table)["actions"]), (1, 1))
        table.engine.roller.queue = [4, 3]
        table.play("ada", "attack-strike", "Even: two dice", target="thing")
        self.assertEqual((foe(), self.held(table)["actions"]), (1, 0))
        with self.refused(table, "Insufficient Actions"):
            table.play("ada", "attack-strike", target="thing")
        with self.refused(table, "A foe has not acted yet"):
            table.end_turn()
        # A foe rolls too. Its miss harms nobody.
        table.engine.roller.queue = [2, 4]
        table.play("bo", "foe-turn", command_id="miss")
        self.assertEqual(self.held(table, "bo")["hp"], 10)
        table.play("bo", "foe-turn", command_id="miss")
        table.end_turn()
        # Evading is a test against each hit, until the turn ends.
        table.play("ada", "evade")
        table.engine.roller.queue = [6, 1]
        table.play("ada", "foe-turn")
        shown = table.panel("ada")
        self.assertIn("Try to evade", [row["label"] for row in shown["actions"]])
        table.reload()
        self.assertEqual(table.panel("ada"), shown, "the open question is still open")
        table.engine.roller = FakeRoller([3, 5])
        answer = next(row for row in shown["actions"] if row["label"] == "Try to evade")
        table.play("ada", answer["id"])
        self.assertEqual(self.held(table)["hp"], 10)
        table.end_turn()
        self.assertEqual((self.held(table)["evading"], self.held(table)["actions"]), (0, 2))
        # An unanswered hit takes one hit point from the sheet itself.
        table.engine.roller.queue = [5, 1]
        table.play("ada", "foe-turn")
        self.assertEqual(table.engine.campaign.entities["ada"].data["hp"], 9)
        table.engine.roller.queue = [6, 6]
        table.play("bo", "attack-strike", "Even: two dice", target="thing")
        self.assertFalse(table.panel("ada")["journey"].get("foes"), "it is down")

    def test_a_fallen_hero_holds_on_with_one_die(self):
        table = self.table("tiny", party=[{"id": "ada", "name": "Ada", "hp": 1}, {"id": "bo", "name": "Bo", "hp": 5}],
                           enemies=[_enemy()], rolls=[5, 5])
        with self.refused(table):
            table.play("ada", "hold-on")
        table.play("ada", "foe-turn")
        self.assertEqual(self.held(table)["hp"], 0)
        with self.refused(table):
            table.play("ada", "attack-strike", target="thing")
        table.engine.roller.queue = [4]
        table.play("ada", "hold-on")
        self.assertEqual(self.held(table)["hp"], 0)
        table.engine.roller.queue = [5]
        table.play("ada", "hold-on")
        self.assertEqual(self.held(table)["hp"], 1)


class EmberLite(Rebuilt):
    """Each blow lands, misses, doubles and is answered as `attack_hits` says."""

    def test_every_roll_ends_as_it_did_before(self):
        party = [{"id": "ada", "name": "Ada", "hp": 900, "ac": 12, "to_hit": 2, "damage": "1d6+1",
                  "abilities": {"WIS": 3}}]
        table = self.table("ember-lite", rolls=[1], party=party,
                           enemies=[_enemy(hp=900, ac=13, to_hit=4, damage="1d8")])
        # The old Python table renames the sheet's abilities. The live one keeps them.
        table.engine.campaign.entities["ada"].data["abilities"] = {"WIS": 3}
        foe = lambda: table.panel("ada")["journey"]["foes"][0]["health"]["current"]
        hp = lambda: table.engine.campaign.entities["ada"].data["hp"]
        for natural in range(1, 21):
            for back in (1, 7, 8, 20):
                with self.subTest(natural=natural, back=back):
                    lands = attack_hits(natural, 2, 13)
                    held = foe(), hp()
                    table.engine.roller.queue = [natural] + ([4] if lands else []) + [back, 3]
                    result = table.play("ada", "attack-strike", target="thing")
                    self.assertEqual(result["outputs"]["success"], lands)
                    self.assertEqual(held[0] - foe(), 5 * (2 if natural == 20 else 1) * lands)
                    answered = lands and attack_hits(back, 4, 12)
                    self.assertEqual(held[1] - hp(), 3 * (2 if back == 20 else 1) * answered)
            table.engine.roller.queue = [natural]
            tested = table.play("ada", "test", "Wisdom")
            self.assertEqual(tested["outputs"]["success"], resolve_check(natural, 3, 15).success)


class IndexCard(Rebuilt):
    """One number for the whole room, and effort that wears a heart down."""

    def test_every_roll_ends_as_it_did_before(self):
        party = [{"id": "ada", "name": "Ada", "hp": 900, "ac": 12, "stats": {"DEX": 3},
                  "effort_bonus": {"Guns": 1, "Ultimate": 2}}]
        table = self.table("icrpg", rolls=[1], party=party,
                           enemies=[_enemy(hp=900, ac=14, to_hit=2, damage="1d4+1")])
        foe = lambda: table.panel("ada")["journey"]["foes"][0]["health"]["current"]
        for natural in range(1, 21):
            for odds, how in {"As hard as the room": {}, "Easy: 3 less to reach": {"easy": True},
                              "Hard: 3 more to reach": {"hard": True}}.items():
                with self.subTest(odds, natural=natural):
                    table.engine.roller.queue = [natural]
                    outputs = table.play("ada", "attempt", "Dexterity", odds)["outputs"]
                    before = engines.icrpg.attempt(natural, 3, 12, **how)
                    self.assertEqual(outputs, {"success": before.success, "ultimate": before.detail["ultimate"]})
            with self.subTest("attack", natural=natural):
                before = engines.icrpg.attempt(natural, 3, 14)
                ultimate = before.detail["ultimate"]
                work = engines.icrpg.effort(5, 1, ultimate=ultimate, ultimate_die=7 + 2).total * before.success
                held = foe()
                table.engine.roller.queue = [natural, 5, 7]
                table.play("ada", "attack-strike", "Dexterity", "A gun (d8)", target="thing")
                self.assertEqual(held - foe(), work)
        table.engine.roller.queue = [10, 3]
        table.play("ada", "foe-turn")
        self.assertEqual(table.engine.campaign.entities["ada"].data["hp"], 896)
        table.end_turn()
        table.engine.roller.queue = [9]
        table.play("ada", "foe-turn")
        self.assertEqual(table.engine.campaign.entities["ada"].data["hp"], 896)


class ScenarioEnemies(Rebuilt):
    """Any book can let one foe entry stand for the enemies a scenario brings."""

    def test_an_enemy_fights_with_the_numbers_on_its_own_card(self):
        number = lambda name, **more: {"id": name, "label": name.title(), "min": 0, "max": 99,
                                       "initial": 0, "owner": "personal", **more}
        blow = {"resource": "vigour", "amount": 0, "own": True}
        document = {
            "version": 1, "revision": "1", "binding_version": 2, "procedures": [],
            "resources": [number("vigour", sheet={"entry": "hp"}, read="linked"),
                          number("guard", sheet={"entry": "ac"}, read="linked"), number("aim")],
            "journeys": {"version": 1, "fight": {
                "attacks": [{"id": "hit", "label": "Hit", "harm": blow, "check": {
                    "dice": {"count": 1, "sides": 20}, "against": 0, "opposed": "guard"}}],
                "foes": [
                    {"id": "any", "label": "Any", "others": True, "health": "vigour",
                     "starts": {"vigour": 1}, "reads": {"vigour": "hp", "guard": "ac", "aim": "to_hit"},
                     "moves": [{"id": "bite", "label": "Bites", "harm": blow, "check": {
                         "dice": {"count": 1, "sides": 20}, "plus": ["aim"], "against": 1, "opposed": "guard"}}]},
                    {"id": "rat", "label": "Rat", "health": "vigour", "starts": {"vigour": 2}}]}},
        }
        name = self.publish(document, name="cards")
        party = [{"id": "ada", "name": "Ada", "hp": 20, "ac": 12, "damage": "2d4+1"}]
        table = Table(name, rolls=[13], scene={"party": party, "encounters": [
            {"id": "f", "name": "F", "location": "quay", "enemies": [
                _enemy("wolf", hp=9, ac=14, to_hit=3, damage="1d8+2"),
                _enemy("mouse", template_id="rat", hp=9)]}]})
        foes = lambda: {row["id"]: row["health"]["current"] for row in table.panel("ada")["journey"]["foes"]}
        self.assertEqual(foes(), {"wolf": 9, "mouse": 2}, "a foe's own entry comes first")
        table.play("ada", "attack-hit", target="wolf")
        self.assertEqual(foes()["wolf"], 9, "13 misses 14")
        table.engine.roller.queue = [14, 2, 3]
        table.play("ada", "attack-hit", target="wolf")
        self.assertEqual(foes()["wolf"], 3, "2d4+1 from the attacker")
        hp = lambda: table.engine.campaign.entities["ada"].data["hp"]
        table.engine.roller.queue = [9]
        table.play("ada", "foe-turn")
        self.assertEqual(hp(), 20, "9 and 3 miss 13")
        table.end_turn()
        table.engine.roller.queue = [10, 5]
        table.play("ada", "foe-turn")
        self.assertEqual(hp(), 13, "1d8+2 from the wolf")


if __name__ == "__main__":
    import unittest

    unittest.main()
