"""Shipped games rebuilt from the steps any book can use, played from their data.

The rulebook is saved, pinned and opened as a person's own book is. Python
gameplay is switched off, and results are compared with the game's earlier rules.
"""
import json
from copy import deepcopy
from itertools import combinations_with_replacement, product
from pathlib import Path
from unittest.mock import patch

from dmcore import engines, systems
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
        # The old table compiles the book again for every press, which no roll changes.
        read, kept = systems.profile_for, {}

        def once(*args, **how):
            key = repr((args, how))
            if key not in kept:
                kept[key] = read(*args, **how)
            return deepcopy(kept[key])

        patch.object(systems, "profile_for", once).start()
        self.addCleanup(patch.stopall)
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
                with self.refused(table, "Insufficient Attacks left this turn"):
                    table.play("ada", "attack-strike", target="thing")
                hp = table.engine.campaign.entities["ada"].data["hp"]
                table.engine.roller.queue = [natural, 3]
                table.play("ada", "foe-turn")
                hurt = 4 * engines.icrpg.attempt(natural, 2, 12).success
                self.assertEqual(hp - table.engine.campaign.entities["ada"].data["hp"], hurt)
                table.end_turn()


class OldSchool(Rebuilt):
    """THAC0 against falling armour class, saves, odds in six and percentages."""

    def test_every_roll_ends_as_it_did_before(self):
        party = [{"id": "ada", "name": "Ada", "hp": 900, "ac": 4, "to_hit": 2, "damage": "1d6+1", "thac0": 19,
                  "stats": {"Wands": 13}, "thief_skills": {"Climb Sheer Surfaces": 87, "Open Locks": 15}},
                 {"id": "bo", "name": "Bo", "hp": 5}]
        table = self.table("osr", rolls=[1], party=party, enemies=[_enemy(hp=900, ac=7, to_hit=1, damage="1d8")])
        old = engines.osr
        foe = lambda: table.panel("ada")["journey"]["foes"][0]["health"]["current"]
        hp = lambda: table.engine.campaign.entities["ada"].data["hp"]

        def ends(before, action, *answers, dice, output="success"):
            table.engine.roller.queue = list(dice)
            self.assertEqual(table.play("ada", action, *answers)["outputs"][output], before)

        for natural in range(1, 21):
            with self.subTest(natural=natural):
                ends(old.save(natural, 13).success, "save", "Wands", dice=[natural])
                held = foe(), hp()
                table.engine.roller.queue = [natural, 4]
                table.play("ada", "attack-strike", target="thing")
                self.assertEqual(held[0] - foe(), 5 * old.attack(natural, 2, 19 - 7).success)
                table.engine.roller.queue = [natural, 3]
                table.play("ada", "foe-turn")
                self.assertEqual(held[1] - hp(), 3 * old.attack(natural, 1, 19 - 4).success)
                table.end_turn()
        for face in range(1, 7):
            ends(old.chance(face).success, "chance", "1 in 6", dice=[face])
            ends(old.chance(face, 2).success, "chance", "2 in 6", dice=[face])
            for other in range(1, 7):
                ends(old.reaction(face + other).success, "reaction", dice=[face, other])
        for face in (1, 14, 15, 16, 87, 88, 100):
            ends(old.thief(face, 15).success, "thief", "Open Locks", dice=[face])
        with self.refused(table):
            table.play("bo", "thief")

    def test_light_rest_and_wandering_monsters_follow_the_turns(self):
        table = self.table("osr", rolls=[])
        held = lambda name: next(row["current"] for row in table.panel("ada")["resources"] if row["id"] == name)
        for turn in range(1, 7):
            due = engines.osr.wandering_due(turn)
            table.engine.roller.queue = [1 if turn == 4 else 2] if due else []
            self.assertEqual(table.play("ada", "explore")["outputs"]["appeared"], turn == 4)
            self.assertEqual(held("light"), engines.osr.torch_clock(turn).total)
        with self.refused(table):
            table.play("ada", "explore")
        self.assertTrue(engines.osr.exploration_turn(6).detail["rest_due"])
        table.play("ada", "rest")
        with self.refused(table):
            table.play("ada", "explore")
        table.play("ada", "torch")
        self.assertEqual((held("light"), held("torches"), held("unrested")), (6, 5, 0))


class Swords(Rebuilt):
    """What the three d20 books share: one blow each way, then a new turn."""

    def fight(self, game, **ada):
        party = [{"id": "ada", "name": "Ada", "hp": 900, "max_hp": 900, "ac": 15, "to_hit": 4, "damage": "2d6+3", **ada},
                 {"id": "bo", "name": "Bo", "hp": 5, "max_hp": 9}]
        self.live = self.table(game, rolls=[1], party=party,
                               enemies=[_enemy(hp=990, ac=16, to_hit=2, damage="1d8+1")])
        self.live.engine.campaign.entities["ada"].data.update(ada)
        return self.live

    def foe(self):
        return self.live.panel("ada")["journey"]["foes"][0]["health"]["current"]

    def sheet(self, name, actor="ada"):
        return self.live.engine.campaign.entities[actor].data[name]

    def ends(self, action, *answers, dice=()):
        self.live.engine.roller.queue = list(dice)
        return self.live.play("ada", action, *answers)["outputs"]

    def blow(self, dice, *answers):
        """The harm one attack does, with both damage dice showing 2 and 5."""
        held = self.foe()
        self.live.engine.roller.queue = [*dice, 2, 5]
        self.live.play("ada", "attack-strike", *answers, target="thing")
        return held - self.foe()

    def struck(self, dice):
        """The harm the foe does back, with its die showing 6. A new turn follows."""
        held = self.sheet("hp")
        self.live.engine.roller.queue = [*dice, 6]
        self.live.play("ada", "foe-turn")
        self.live.end_turn()
        return held - self.sheet("hp")


class FifthEdition(Swords):
    ODDS = {"Neither, or both": {}, "Advantage: keep the higher of two dice": {"advantage": True},
            "Disadvantage: keep the lower of two dice": {"disadvantage": True}}

    def test_every_roll_ends_as_it_did_before(self):
        table, old = self.fight("fifth", skills={"Stealth": 5}, saves={"Constitution save": 3}), engines.fifth
        # Each target is just missed and just met, and both ends of the die are here.
        for natural in (1, 8, 9, 10, 11, 12, 13, 20):
            for odds, how in self.ODDS.items():
                for other in (11,) if how else (None,):
                    dice = [natural] + [other] * bool(how)
                    with self.subTest(odds, natural=natural, other=other):
                        before = old.check(natural, 5, 15, other=other, **how)
                        self.assertEqual(self.ends("check", "Stealth", "Moderate (15)", odds, dice=dice),
                                         {"success": before.success, "total": before.total})
                        before = old.concentration(natural, 3, 24, other=other, **how)
                        self.assertEqual(self.ends("concentrate", "24 or 25", odds, dice=dice)["success"], before.success)
                        before = old.attack(natural, 4, 16, other=other, **how)
                        harm = old.damage(7, modifier=3, critical=before.level == "critical").total
                        self.assertEqual(self.blow(dice, odds), harm * before.success)
                        before = old.attack(natural, 2, 15)
                        harm = old.damage(6, modifier=1, critical=before.level == "critical").total
                        self.assertEqual(self.struck([natural]), harm * before.success)
        with self.refused(table):
            table.play("ada", "death-save")

    def test_the_fallen_hold_on_or_slip_away(self):
        self.fight("fifth", hp=0)
        held = lambda name: next(row["current"] for row in self.live.panel("ada")["resources"] if row["id"] == name)
        with self.refused(self.live):
            self.live.play("ada", "attack-strike", target="thing")
        with self.refused(self.live):
            self.live.play("ada", "revive")
        for natural in (10, 1, 20):
            before = engines.fifth.death_save(natural)
            was = held("death-saves"), held("death-fails")
            self.assertEqual(self.ends("death-save", dice=[natural])["success"], before.success)
            if natural < 20:
                now = held("death-saves") - was[0], held("death-fails") - was[1]
                self.assertEqual(now, (before.detail["successes"], before.detail["failures"]))
        self.assertEqual((held("hp"), held("death-saves"), held("death-fails")), (1, 0, 0))


class FourthEdition(Swords):
    def test_every_roll_ends_as_it_did_before(self):
        self.fight("fourth", skills={"Arcana": 6})
        old = engines.fourth
        for natural in range(1, 21):
            with self.subTest(natural=natural):
                before = old.skill(natural, 6, 15)
                self.assertEqual(self.ends("skill", "Arcana", "Tricky (15)", dice=[natural]),
                                 {"success": before.success, "critical": before.level == "critical"})
                # A critical hit does the most its dice can.
                before = old.attack(natural, 4, 16)
                self.assertEqual(self.blow([natural]), (12 if before.level == "critical" else 7) + 3 if before.success else 0)
                before = old.attack(natural, 2, 15)
                self.assertEqual(self.struck([natural]), (8 if before.level == "critical" else 6) + 1 if before.success else 0)

    def test_a_surge_heals_a_quarter_and_runs_out(self):
        self.fight("fourth", hp=5, max_hp=30, surge_value=7, surges=2, max_surges=2)
        before = engines.fourth.spend_surge(5, 30, 2)
        self.ends("second-wind")
        self.assertEqual((self.sheet("hp"), self.sheet("surges")), (before.detail["hp"], before.detail["surges"]))
        for action in ("second-wind", "breather", "camp"):
            with self.subTest(action), self.refused(self.live):
                self.live.play("ada", action)


class SystemD20(Swords):
    def test_every_roll_ends_as_it_did_before(self):
        table = self.fight("d20", skills={"Climb": 5}, saves={"Will": 2}, threat=19, multiplier=3)
        old = engines.d20sys
        for natural in (1, 2, 9, 10, 11, 12, 13, 18, 19, 20):
            with self.subTest(natural=natural):
                self.assertEqual(self.ends("check", "Climb", "Tough (15)", dice=[natural])["success"], old.check(natural, 5, 15).success)
                self.assertEqual(self.ends("save", "Will", "Tough (15)", dice=[natural])["success"], old.save(natural, 2, 15).success)
            for again in (1, 11, 12, 20):
                with self.subTest(natural=natural, again=again):
                    before = old.attack(natural, 4, 16, confirm=again, threat=19)
                    threat = [again] * (before.success and before.detail["threat"])
                    harm = old.damage(7, 3, multiply=3 if before.level == "critical" else 1).total
                    self.assertEqual(self.blow([natural, *threat]), harm * before.success)
                    before = old.attack(natural, 2, 15, confirm=again)
                    threat = [again] * (before.success and before.detail["threat"])
                    harm = old.damage(6, 1, multiply=2 if before.level == "critical" else 1).total
                    self.assertEqual(self.struck([natural, *threat]), harm * before.success)
        for steady, words in ((10, "Take 10: nobody is rushing you"), (20, "Take 20: you try until it works")):
            self.assertEqual(self.ends("take", "Climb", words, "Challenging (20)")["success"], old.take(steady, 5, 20).success)
        # Nobody tries a trained skill they never learned.
        table.play("ada", "check")
        offered = [row["label"] for row in table.panel("ada")["actions"]]
        self.assertIn("Hide", offered)
        self.assertNotIn("Tumble", offered)

    def test_only_a_quiet_night_heals(self):
        self.fight("d20", hp=5, max_hp=9, level=3)
        with self.refused(self.live):
            self.live.play("ada", "rest")
        self.live = self.table("d20", rolls=[], party=[{"id": "ada", "name": "Ada", "hp": 5, "max_hp": 9, "level": 3}])
        for hp in (8, 9):
            self.ends("rest")
            self.assertEqual(self.sheet("hp"), hp)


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
