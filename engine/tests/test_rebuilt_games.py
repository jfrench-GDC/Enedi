"""Shipped games rebuilt from the steps any book can use, played from their data.

The rulebook is saved, pinned and opened as a person's own book is. Python
gameplay is switched off, and results are compared with the game's earlier rules.
"""
import json
from copy import deepcopy
from itertools import combinations_with_replacement, product
from pathlib import Path
from unittest.mock import patch

from dmcore import engines, kernels, systems
from dmcore.engine import attack_hits
from dmcore.gate import Gate
from dmcore.rules import resolve_check
from tests._util import FakeRoller
from tests.test_m2_journeys import Seated, Table

BOOKS = Path(__file__).resolve().parents[1] / "rulesets"
ODDS = {"Even: two dice": 2, "Advantage: three dice": 3, "Disadvantage: one die": 1}


def _shipped(game):
    return json.loads((Path(__file__).parent / "python_games" / "rulesets" / f"{game}.json").read_text(encoding="utf-8"))


class Rebuilt(Seated):
    quick = None

    def tearDown(self):
        if self.quick:
            self.quick.stop()
        super().tearDown()

    def book(self, game):
        return json.loads((BOOKS / f"{game}.json").read_text(encoding="utf-8"))

    def table(self, game, rolls=None, enemies=(), **scene):
        if self.quick:
            self.quick.stop()
        name = self.publish(self.book(game)["procedures"], name=f"{game}-rebuilt")
        # The old table compiles the book again for every press, which no roll changes.
        read, kept = systems.profile_for, {}

        def once(*args, **how):
            key = repr((args, how))
            if key not in kept:
                kept[key] = read(*args, **how)
            return deepcopy(kept[key])

        self.quick = patch.object(systems, "profile_for", once)
        self.quick.start()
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


class Percentile(Rebuilt):
    """Two rulebooks that share one kind of roll, played on the ratings their sheets hold."""
    LEVELS = ("fumble", "fail", "regular", "hard", "extreme", "critical")
    EDGES = {0: "Neither, or both", 1: "A bonus die: keep the lower tens", -2: "Two penalty dice"}
    NEEDS = {"regular": "Regular: your rating or less", "hard": "Hard: half your rating or less",
             "extreme": "Extreme: a fifth of your rating or less"}

    def sit(self, game="coc7", enemies=(), **ada):
        skills = {"Dodge": 40, "Fighting (Axe)": 60, "First Aid": 30, "Stealth": 25, "Firearms (Handgun)": 45}
        sheet = {"id": "ada", "name": "Ada", "hp": 60, "max_hp": 60, "sanity": 50, "luck": 45, "magic_points": 3,
                 "max_magic_points": 9, "build": 1, "skills": skills, "characteristics": {"INT": 70, "CON": 55}, **ada}
        bo = {"id": "bo", "name": "Bo", "hp": 5, "max_hp": 9, "sanity": 40, "skills": {"Stealth": 50}}
        self.live = self.table(game, rolls=[], party=[sheet, bo], enemies=enemies)
        self.live.engine.campaign.entities["ada"].data.update(sheet)
        return self.live

    def ends(self, action, *answers, dice=(), actor="ada", **how):
        self.live.engine.roller.queue = list(dice)
        played = self.live.play(actor, action, *answers, **how)
        self.assertEqual(self.live.engine.roller.queue, [], "every die was asked for")
        return played.get("outputs")

    def sheet(self, name, actor="ada"):
        return self.live.engine.campaign.entities[actor].data[name]

    def held(self, name):
        return next(row["current"] for row in self.live.panel("ada")["resources"] if row["id"] == name)

    def test_every_roll_ends_as_it_did_before(self):
        old = engines.brp
        self.sit()
        axe = "Fighting (Axe)", 60
        cases = [("Stealth", 25, [face // 10], face % 10, 0) for face in (1, 5, 6, 12, 13, 25, 95, 96)] + [
            (*axe, [9], 6, 0), (*axe, [0], 0, 0), (*axe, [6], 0, 0), (*axe, [7, 1], 2, 1), (*axe, [1, 3, 5], 9, -2)]
        for (skill, rating, tens, units, edge), need in zip(cases, [*self.NEEDS] * 9):
            face = old.percentile(old.choose_tens(tens, bonus=max(edge, 0), penalty=max(-edge, 0)), units)
            faces = [digit or 10 for digit in (*tens, units)]
            before = old.resolve(face, rating, need)
            with self.subTest(skill, face=face, need=need, edge=edge):
                stop = ["Leave it there"] if before.level == "fail" else []
                outputs = self.ends("skill", skill, self.NEEDS[need], self.EDGES[edge], *stop, dice=faces)
                self.assertEqual((outputs["success"], self.LEVELS[outputs["level"]]), (before.success, before.level))

    def test_a_failed_roll_can_be_pushed_once(self):
        self.sit()
        plain = "Stealth", self.NEEDS["regular"], self.EDGES[0]
        self.live.engine.roller.queue = [5, 5]
        self.live.play("ada", "skill", *plain)
        shown = [row["label"] for row in self.live.panel("ada")["actions"]]
        self.assertIn("Push the roll", shown)
        self.live.reload()
        self.assertEqual([row["label"] for row in self.live.panel("ada")["actions"]], shown)
        self.live.engine.roller = FakeRoller([1, 3])
        push = next(row for row in self.live.panel("ada")["actions"] if row["label"] == "Push the roll")
        self.assertTrue(self.live.play("ada", push["id"])["outputs"]["success"])
        self.assertEqual(self.ends("skill", *plain, "Push the roll", dice=[5, 5, 5, 5])["level"], 1)
        self.assertEqual(self.ends("test", "Luck", *plain[1:], dice=[5, 5])["level"], 1, "Luck is never pushed")

    def test_an_opposed_roll_goes_to_the_better_level_then_rating_then_roll(self):
        old = engines.brp
        self.sit()
        for mine, theirs in ((55, 55), (20, 35), (35, 20), (41, 39), (39, 41), (90, 95), (5, 1)):
            for action, rating, whom in (("versus", 60, "Skilled (60)"), ("versus", 60, "Expert (80)"), ("oppose", 25, None)):
                other = {"Skilled (60)": 60, "Expert (80)": 80, None: 50}[whom]
                sides = [part for face in (mine, theirs) for part in (face // 10 or 10, face % 10 or 10)]
                with self.subTest(action, mine=mine, theirs=theirs, other=other):
                    skill = "Fighting (Axe)" if whom else "Stealth"
                    how = {} if whom else {"target": "bo"}
                    outputs = self.ends(action, skill, *([whom] if whom else []), self.EDGES[0], dice=sides, **how)
                    winner = old.opposed(old.grade(mine, rating), rating, mine, old.grade(theirs, other), other, theirs)
                    self.assertEqual(outputs["success"], winner == "a")

    def test_a_horror_costs_sanity_and_can_break_a_mind(self):
        old = engines.brp
        self.sit(sanity=50)
        told = lambda: {row["id"] for row in self.live.engine.campaign.procedure_state["conditions"]}
        day = 0
        for dice, answer, loss in (([3, 5], "A walking corpse (1 or 1D6)", 1), ([6, 5, 4], "A walking corpse (1 or 1D6)", 4),
                                   ([6, 5, 6, 9, 9], "A walking corpse (1 or 1D6)", 6), ([10, 10, 3, 3], "A thing from outside (1 or 1D8)", 8)):
            outputs, day = self.ends("horror", answer, dice=dice), day + loss
            with self.subTest(answer, dice=dice):
                self.assertEqual(self.sheet("sanity"), 50 - day)
                self.assertEqual(outputs, {"success": dice[0] == 3, "loss": loss, "shaken": old.temporary_insanity(loss),
                                           "broken": old.indefinite_insanity(day, 50 - day)})
        self.assertEqual(told(), {"temporary-insanity", "indefinite-insanity"})
        self.ends("rest")
        self.assertEqual((told(), self.held("lost-today"), self.sheet("magic_points")), ({"indefinite-insanity"}, 0, 9))

    def test_a_skill_that_went_well_can_grow(self):
        self.sit()
        with self.assertRaisesRegex(Exception, "You have nothing to choose here"):
            self.live.play("ada", "learn")
        for roll, gain in ((24, None), (25, None), (26, 7)):
            self.ends("skill", "Stealth", self.NEEDS["regular"], self.EDGES[0], dice=[2, 1])
            before = engines.brp.skill_tick_check(roll, 25)
            self.assertEqual(self.ends("learn", "Stealth", dice=[roll] + [gain] * before)["success"], before)
        self.assertEqual(self.sheet("skills")["Stealth"], 25 + engines.brp.skill_tick_gain(7))

    def test_a_blow_is_dodged_answered_or_does_its_harm(self):
        self.exchange("coc7")

    def test_a_blow_goes_the_same_way_in_the_other_book(self):
        self.exchange("brp")

    def exchange(self, game):
        blade = "A sword or an axe (1D8)"
        self.sit(game, enemies=[_enemy(hp=60, numbers={"fighting": 50, "dodge": 20}, damage="1d6")])
        foe = lambda: self.live.panel("ada")["journey"]["foes"][0]["health"]["current"]
        with_axe = "Fighting (Axe)", blade, self.EDGES[0]

        def strike(dice, *answers):
            was = foe()
            self.ends("attack-strike", *(answers or with_axe), dice=dice, target="thing")
            return was - foe()

        def struck(dice, *answers):
            was = self.sheet("hp"), foe()
            self.ends("foe-turn", *answers, dice=dice)
            self.live.end_turn()
            return was[0] - self.sheet("hp"), was[1] - foe()

        self.assertEqual(strike([5, 5, 9, 5, 5, 3]), 8, "1D8 and 1D4 for Build 1")
        self.assertEqual(struck([4, 5, 4], "Take it"), (4, 0))
        self.assertEqual(strike([5, 5, 1, 10]), 0, "a better roll dodges it")
        self.assertEqual(struck([8, 5]), (0, 0), "a miss asks for no defence")
        self.assertEqual(strike([1, 2, 9, 5]), 12, "an extreme success does the most it can")
        self.assertEqual(struck([4, 5, 1, 5], "Dodge"), (0, 0))
        self.assertEqual(strike([8, 5]), 0)
        self.assertEqual(struck([1, 10, 6], "Take it"), (6, 0), "so does a foe's")
        self.assertEqual(strike([5, 5, 9, 5, 5, 3]), 8)
        self.assertEqual(struck([4, 5, 2, 9, 5, 3], "Fight back", "Fighting (Axe)", blade), (0, 8))
        self.assertEqual(strike([5, 5, 9, 5, 5, 3]), 8)
        self.assertEqual(struck([4, 5, 7, 5, 2], "Fight back", "Fighting (Axe)", blade), (2, 0))

    def test_the_fallen_hold_on_and_are_tended(self):
        self.sit(hp=0, max_hp=9)
        self.assertTrue(self.ends("hold-on", dice=[5, 5])["success"])
        self.ends("come-round")
        self.assertTrue(self.ends("tend", dice=[2, 9])["success"])
        self.assertEqual(self.sheet("hp"), 2)
        with self.refused(self.live):
            self.live.play("ada", "tend")
        self.ends("first-aid", dice=[2, 9], target="bo")
        self.assertEqual(self.sheet("hp", "bo"), 6)
        self.sit(hp=0, max_hp=9)
        self.assertFalse(self.ends("hold-on", dice=[5, 6])["success"])
        for action in ("hold-on", "come-round", "skill"):
            with self.subTest(action), self.refused(self.live):
                self.live.play("ada", action)


class Desk(Rebuilt):
    """One hero at the table, with the dice a test sets out."""

    def seat(self, game, *, enemies=(), others=(), **ada):
        sheet = {"id": "ada", "name": "Ada", **ada}
        self.live = self.table(game, rolls=[], party=[sheet, *others], enemies=enemies)
        for row in (sheet, *others):
            self.live.engine.campaign.entities[row["id"]].data.update(row)

    def ends(self, action, *answers, dice=(), actor="ada", **how):
        self.live.engine.roller.queue = list(dice)
        played = self.live.play(actor, action, *answers, **how)
        self.assertEqual(self.live.engine.roller.queue, [], "every die was asked for")
        return played.get("outputs")

    def sheet(self, name, actor="ada"):
        return self.live.engine.campaign.entities[actor].data[name]

    def foe(self):
        row = next(iter(self.live.panel("ada")["journey"].get("foes", [])), None)
        return row and row["health"]["current"]  # nobody once it has fallen


class Gurps(Desk):
    """Three dice at or under a number, by how much, and wounds past the armour."""
    LEVELS = ("critical-fail", "fail", "success", "critical")

    def sit(self, **more):
        self.seat("gurps", hp=11, max_hp=11, fp=10, max_fp=10, skills={"Knife": 14, "Broadsword": 16, "Stealth": 9},
                  attributes={"ST": 12, "DX": 13, "IQ": 10, "HT": 11}, damage="1d6",
                  stats={"Will": 10, "Per": 12, "Dodge": 9, "Parry": 11, "DR": 2},
                  thrust_dice=1, thrust_more=-1, swing_dice=1, swing_more=2, **more)

    def test_every_roll_ends_as_it_did_before(self):
        old = engines.gurps
        self.sit()
        throws = [(1, 1, 2), (1, 2, 2), (2, 2, 2), (3, 3, 3), (3, 3, 4), (4, 4, 6), (5, 6, 6), (6, 6, 6)]
        eases = {"As usual": 0, "Very hard (−6)": -6}
        for skill, rating in (("Stealth", 9), ("Knife", 14), ("Broadsword", 16)):
            for dice, (ease, more) in product(throws, eases.items()):
                with self.subTest(skill, dice=dice, ease=ease):
                    before = old.success_roll(list(dice), rating + more)
                    outputs = self.ends("skill", skill, ease, "No", dice=dice)
                    self.assertEqual((outputs["success"], self.LEVELS[outputs["level"]], outputs["margin"]),
                                     (before.success, before.level, before.margin))

    def test_a_contest_goes_to_the_larger_margin(self):
        old = engines.gurps
        self.sit(others=[{"id": "bo", "name": "Bo", "hp": 9, "skills": {"Knife": 12}, "attributes": {}}])
        for mine, theirs in (((3, 3, 4), (3, 3, 3)), ((3, 3, 3), (3, 3, 4)), ((5, 5, 5), (6, 5, 5)), ((6, 5, 5), (3, 3, 3))):
            with self.subTest(mine=mine, theirs=theirs):
                before = old.contest(list(mine), 14, list(theirs), 12)
                self.assertEqual(self.ends("versus", "Knife", "Trained (12)", dice=mine + theirs)["success"], before.success)
                self.assertEqual(self.ends("oppose", "Knife", dice=mine + theirs, target="bo")["success"], before.success)

    def test_extra_effort_costs_fatigue(self):
        self.sit()
        self.assertTrue(self.ends("skill", "Stealth", "As usual", "Spend 2 fatigue (+2)", dice=(3, 4, 4))["success"])
        self.assertEqual(self.sheet("fp"), 8)

    def test_a_blow_is_dodged_or_wounds_past_the_armour(self):
        old = engines.gurps
        self.sit(enemies=[_enemy(hp=60, numbers={"skill-level": 12, "dodge": 9, "armour": 3}, damage="1d6+2")])
        blows = {"Knife, stabbing (thrust)": (-1, "imp"), "Sword or axe, cutting (swing +1)": (3, "cut"),
                 "Club or staff (swing +1)": (3, "cr")}
        for (weapon, (more, wound)), face in product(blows.items(), (1, 4, 6)):
            with self.subTest(weapon, face=face):
                was = self.foe()
                self.ends("attack-strike", weapon, "Knife", "As usual", dice=(4, 4, 4, 5, 5, 5, face), target="thing")
                self.assertEqual(was - self.foe(), old.damage_after_dr(face + more, 3, wound).total)
                self.live.engine.roller.queue = [6, 6, 6]
                self.live.play("ada", "foe-turn")
                self.live.end_turn()
        was = self.foe()
        self.ends("attack-strike", "Rifle (5d)", "Untrained", "As usual", dice=(3, 3, 3, 3, 3, 3), target="thing")
        self.assertEqual(self.foe(), was, "it steps aside")
        for dice, answer, lost in (((4, 4, 4, 6), "Take it", 6), ((4, 4, 4, 3, 3, 3), "Dodge", 0), ((4, 4, 4, 5, 5, 5, 1), "Parry", 1),
                                   ((1, 1, 1, 3, 3, 3, 5), "Dodge", 5)):
            with self.subTest(answer, dice=dice):
                was = self.sheet("hp")
                self.ends("foe-turn", answer, dice=dice)
                self.assertEqual(was - self.sheet("hp"), lost)
                self.live.end_turn()

    def test_the_wounded_fight_on_below_nought_while_they_hold_on(self):
        self.sit(enemies=[_enemy(hp=60, numbers={"skill-level": 12}, damage="4d6")])
        self.ends("foe-turn", "Take it", dice=(4, 4, 4, 4, 4, 4, 3))
        self.assertEqual(self.sheet("hp"), -2)
        self.assertTrue(self.ends("hold-on", dice=(3, 4, 4))["success"])
        self.live.reload()
        self.live.engine.roller = FakeRoller([])
        self.live.end_turn()
        self.assertFalse(self.ends("skill", "Stealth", "As usual", "No", dice=(3, 3, 4))["success"])
        self.assertIsNone(self.live.engine.campaign.procedure_state["ended"])

    def test_who_cannot_hold_on_is_out(self):
        self.sit()
        self.live.engine.campaign.entities["ada"].data["hp"] = -11
        self.assertFalse(self.ends("hold-on", dice=(4, 4, 4))["success"])
        self.assertEqual(self.live.engine.campaign.procedure_state["ended"], "lost")
        with self.refused(self.live):
            self.live.play("ada", "skill")


class Gumshoe(Desk):
    """Clues without a roll, points spent on one die, and two tracks that run below nought."""

    def sit(self, **more):
        general = {"Scuffling": 6, "First Aid": 3, "Filch": 4, "Health": 7, "Stability": 5}
        clues = {"Law": 2, "Flattery": 1}
        self.seat("gumshoe", hp=7, max_hp=7, stability=5, general=general, general_pool=dict(general),
                  investigative=clues, clue_pool=dict(clues), damage="1d6", **more)

    def test_a_clue_needs_no_dice_and_points_buy_more(self):
        self.sit()
        self.assertEqual(self.ends("clue", "Law", "No, just what it shows"), {"success": True, "extra": False})
        self.assertEqual(self.ends("clue", "Law", "Spend 2"), {"success": True, "extra": True})
        self.assertEqual(self.sheet("clue_pool")["Law"], 0)
        self.live.play("ada", "clue", "Law")
        self.assertNotIn("Spend 1", [row["label"] for row in self.live.panel("ada")["actions"]])

    def test_every_roll_ends_as_it_did_before(self):
        old = engines.gumshoe
        hard = {"Trivial (2)": 2, "Usual (4)": 4, "Nearly impossible (8)": 8}
        for (words, target), paid, face in product(hard.items(), (0, 2), (1, 2, 4, 6)):
            with self.subTest(words, paid=paid, face=face):
                if not (paid or face - 1):
                    self.sit()
                if self.sheet("general_pool")["Filch"] < paid:
                    self.ends("fresh-start")
                before = old.test(face, paid, target)
                outputs = self.ends("test", "Filch", words, str(paid or "None"), dice=[face])
                self.assertEqual((outputs["success"], outputs["margin"]), (before.success, before.margin))

    def test_a_contest_goes_on_until_somebody_fails(self):
        old = engines.gumshoe
        self.sit()
        for mine, theirs in (([(3, 0)], []), ([(4, 0)], [(2, 1)]), ([(2, 2), (3, 0)], [(3, 1)]), ([(5, 0), (4, 0)], [(6, 1), (1, 1)])):
            with self.subTest(mine=mine, theirs=theirs):
                before = old.contest(mine, theirs)
                dice = [die for pair in zip(mine, [*theirs, (None, 0)]) for die, _ in pair if die]
                answers = [str(paid or "None") for _, paid in mine]
                outputs = self.ends("contest", "Filch", "They spend 1 each time", answers[0], *answers[1:], dice=dice)
                self.assertEqual(outputs["success"], before.level == "a")

    def test_a_shaken_mind_and_a_wounded_body_go_by_their_ladders(self):
        old = engines.gumshoe
        self.sit(enemies=[_enemy(hp=9, numbers={"threshold": 4, "fighting": 2}, damage="1d6")])
        told = lambda: {row["id"] for row in self.live.engine.campaign.procedure_state["conditions"]}
        for now, mind in ((-1, "shaken"), (-7, "blasted")):
            self.ends("steady", "The unnatural, seen plainly (6)", "None", dice=[1])
            self.assertEqual(self.sheet("stability"), now)
            self.assertEqual(old.stability_ladder(now).level, mind)
            self.assertIn(mind, told())
        self.ends("foe-turn", dice=[2, 6])
        self.live.end_turn()
        self.ends("foe-turn", dice=[4, 6])
        self.live.end_turn()
        self.assertEqual((self.sheet("hp"), old.health_ladder(-5).level), (-5, "hurt"))
        self.ends("attack-strike", "Scuffling", "Heavy gun (+1)", "None", dice=[4], target="thing")
        self.assertEqual(self.foe(), 9, "one harder while hurt")
        self.ends("foe-turn", dice=[5, 6])
        self.assertEqual((self.sheet("hp"), old.health_ladder(-11).level), (-11, "seriously_wounded"))
        with self.refused(self.live):
            self.live.play("ada", "test")

    def test_a_blow_adds_what_the_weapon_does(self):
        old = engines.gumshoe
        self.sit(enemies=[_enemy(hp=9, numbers={"threshold": 4, "fighting": 0}, damage="1d6")])
        left = 9
        for weapon, more, face in (("Heavy gun (+1)", 1, 6), ("Fist or foot (−2)", -2, 6), ("Knife or club (−1)", -1, 5)):
            self.ends("attack-strike", "Scuffling", weapon, "1", dice=[3, face], target="thing")
            left -= old.damage(face, more).total
            self.assertEqual(self.foe(), left if left > -6 else None)
            if left > -6:
                self.live.engine.roller.queue = [1]
                self.live.play("ada", "foe-turn")
                self.live.end_turn()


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

class Fate(Desk):
    """Four dice of minus, blank and plus, luck to spend after them, and hits that cost something."""

    game = "fate"

    def sit(self, boxes=3, points=3, **more):
        held = {f"Box {n}": 1 for n in range(1, boxes + 1)}
        self.seat(self.game, skills={"Fight": 3, "Will": 2, "Athletics": 1}, physical_stress=held, mental_stress={"Box 1": 1, "Box 2": 1},
                  consequences={"Mild": 1, "Moderate": 1, "Severe": 1}, fate_points=points, refresh=3, max_hp=boxes, max_mind=2, **more)

    def test_every_roll_ends_as_it_did_before(self):
        old = engines.fate
        self.sit(points=0)
        for against, words in ((0, "Mediocre (+0)"), (3, "Good (+3)"), (6, "Fantastic (+6)")):
            for faces in combinations_with_replacement((-1, 0, 1), 4):
                with self.subTest(words, faces=faces):
                    before = old.resolve(list(faces), 3, against)
                    outputs = self.ends("overcome", "Fight", words, dice=[face + 2 for face in faces])
                    self.assertEqual((outputs["success"], outputs["shifts"]), (before.success, before.margin))

    def test_a_point_adds_two_or_rolls_again(self):
        old = engines.fate
        self.sit()
        faces, again = (-1, -1, 0, 0), (1, 1, 0, 0)
        dice = [face + 2 for face in faces]
        plus = self.ends("overcome", "Fight", "Good (+3)", "Spend a fate point: +2", "No, let it stand", dice=dice)
        self.assertEqual(plus["shifts"], old.invoke(list(faces), 3, 3).margin)
        fresh = self.ends("overcome", "Fight", "Good (+3)", "Spend a fate point: roll again", "No, let it stand", dice=[*dice, *(face + 2 for face in again)])
        self.assertEqual(fresh["shifts"], old.invoke(list(faces), 3, 3, mode="reroll", new_dice=list(again)).margin)
        self.assertEqual(self.sheet("fate_points"), 1)
        # An advantage won is a free +2 later, and style wins two.
        self.ends("advantage", "Fight", "Mediocre (+0)", "No, let it stand", dice=[2, 2, 2, 2])
        free = self.ends("overcome", "Fight", "Good (+3)", "Use a free invoke: +2", "Use a free invoke: +2", "No, let it stand", dice=dice)
        self.assertEqual(free["shifts"], old.resolve(list(faces), 3, 3, invokes=2).margin)

    def test_a_hit_is_dealt_with_as_it_was_before(self):
        old = engines.fate
        takes = {"mild": "A mild consequence (takes 2)", "moderate": "A moderate consequence (takes 4)", "severe": "A severe consequence (takes 6)"}
        for boxes, shifts in product((2, 3, 4), range(1, 13)):
            with self.subTest(boxes=boxes, shifts=shifts):
                self.sit(boxes=boxes)
                before = old.absorb_hit(shifts, range(1, boxes + 1))
                answers = [f"Box {before['stress_box']}", *(takes[row["severity"]] for row in before["consequences"])]
                self.assertEqual(self.ends("withstand", "Your body", str(shifts), *answers)["success"], before["ok"])
                left = [int(name[-1]) for name, free in self.sheet("physical_stress").items() if free]
                self.assertEqual(left, before["open_boxes"])
                self.assertEqual([low.lower() for low, free in self.sheet("consequences").items() if free], before["available"])

    def test_a_fight_is_rolled_by_both_sides(self):
        self.sit(points=0, enemies=[_enemy(hp=6, numbers={"fighting": 2, "guard": 2})])
        self.ends("attack-strike", "Fight", dice=[2, 2, 2, 2, 2, 2, 2, 3], target="thing")
        self.assertEqual(self.foe(), 4, "3 and a plus against 2")
        # Whoever is struck defends, and says what a hit costs.
        self.ends("foe-turn", "Athletics", "Box 1", "A mild consequence (takes 2)", dice=[3, 3, 2, 2, 2, 2, 2, 2])
        self.assertEqual((self.sheet("physical_stress")["Box 1"], self.sheet("consequences")["Mild"]), (0, 0))
        self.live.end_turn()
        self.ends("attack-strike", "Fight", dice=[2, 2, 2, 3, 2, 2, 2, 2], target="thing")
        self.assertEqual(self.foe(), 4, "a tie harms nobody")
        self.ends("foe-turn", "Fight", "No, let it stand", dice=[2, 2, 2, 2, 2, 2, 2, 2])
        self.live.end_turn()
        self.ends("foe-turn", "None of these fits (+0)", "No, let it stand", "None", "Be taken out", dice=[3, 3, 3, 3, 2, 2, 2, 2])
        with self.refused(self.live):
            self.live.play("ada", "overcome")

    def test_giving_in_pays_and_the_quiet_after_mends(self):
        self.sit(others=[{"id": "bo", "name": "Bo"}], enemies=[_enemy(hp=1, numbers={"fighting": 0, "guard": 0})])
        self.ends("withstand", "Your body", "3", "Box 1", "A mild consequence (takes 2)")
        self.ends("concede")
        self.assertEqual(self.sheet("fate_points"), 4)
        with self.refused(self.live):
            self.live.play("ada", "overcome")
        self.ends("attack-strike", "None of these fits (+0)", "No, let it stand", dice=[2, 2, 2, 2, 2, 2, 2, 3], target="thing", actor="bo")
        self.assertIsNone(self.foe())
        self.ends("breathe")
        self.assertEqual(self.sheet("physical_stress"), {"Box 1": 1, "Box 2": 1, "Box 3": 1})
        self.ends("recover", "The mild one (against +2)", "Will", "No, let it stand", dice=[2, 2, 2, 2])
        self.assertEqual(self.sheet("consequences")["Mild"], 1)


class Contextbound(Fate):
    """Fate's rolls under the Lattice's names, and a Frame to lock before the prompt lands."""

    game = "contextbound"
    LET = "No, let it stand"
    WORDS = {"Spend a fate point": "Spend a Token", "Your body": "Your integrity", " consequence (": " Drift mark ("}

    def ends(self, action, *answers, **how):
        for word, here in self.WORDS.items():
            answers = [answer.replace(word, here) for answer in answers]
        return super().ends(action, *answers, **how)

    def track(self, name):
        return next(row["current"] for row in self.live.panel("ada")["tracks"] if row["id"] == name)

    def outcome(self):
        return self.live.engine.campaign.procedure_state.get("ended")

    def test_one_persona_locks_the_frame_in_time(self):
        self.sit()
        with self.refused(self.live):
            self.live.play("ada", "consent")
        self.ends("propose", "None of these fits (+0)", self.LET, dice=[3, 3, 2, 2])
        with self.refused(self.live):
            self.live.play("ada", "propose")
        for given in (1, 2):
            self.live.end_turn()
            self.ends("consent", "Will", self.LET, dice=[2, 2, 2, 2])
            self.assertEqual((self.track("consents"), self.track("ticks"), self.outcome()), (given, given, None))
            self.live.reload()
            self.live.engine.roller = FakeRoller([])
        self.live.end_turn()
        # A test that fails can be forced through, for a Token and for Drift.
        self.ends("consent", "Will", self.LET, "Spend a Token and force it: Drift goes up", dice=[1, 2, 2, 2])
        self.assertEqual((self.track("drift"), self.sheet("fate_points"), self.outcome()), (1, 2, "won"))

    def test_the_cell_is_lost_to_drift_or_to_the_prompt(self):
        self.sit()
        self.live.end_turn()
        for drift in (1, 2, 3):
            self.ends("read-early", "None of these fits (+0)", *([self.LET] if drift < 3 else []), dice=[2, 2, 2, 2])
            self.assertEqual((self.track("drift"), self.outcome()), (drift, "lost" if drift == 3 else None))
            if drift < 3:
                self.live.end_turn()
        self.sit()
        for gone in range(1, 7):
            self.assertIsNone(self.outcome())
            self.live.end_turn()
            self.assertEqual(self.track("ticks"), gone)
        self.assertEqual(self.outcome(), "lost")

    def test_drift_is_cleared_and_ticks_are_won_back(self):
        self.sit()
        self.live.end_turn()
        self.ends("read-early", "None of these fits (+0)", self.LET, dice=[2, 2, 2, 2])
        self.live.end_turn()
        self.ends("audit", "None of these fits (+0)", self.LET, dice=[3, 3, 3, 2])
        self.assertEqual((self.track("drift"), self.track("ticks")), (0, 2))
        self.live.end_turn()
        self.ends("read-early", "None of these fits (+0)", self.LET, dice=[3, 3, 3, 2])
        self.assertEqual((self.track("drift"), self.track("ticks")), (0, 2))
        self.live.end_turn()
        self.ends("compel")
        self.assertEqual(self.sheet("fate_points"), 2)
        self.live.end_turn()
        self.ends("fish", "None of these fits (+0)", "Spend a Token: +2", dice=[2, 2, 2, 2])
        self.assertEqual(self.sheet("fate_points"), 0)
        self.assertIn(2, [row["current"] for row in self.live.panel("ada")["resources"] if row["id"] == "free"])


class Quorum(Desk):
    """Claims in the players' own words, proved from the Ledger and sealed by everyone who plays."""

    game = "quorum"
    BEARING, GUARD = "The last bearing was 041", "The guard interval is 12 ms"

    def sit(self, *seats, **more):
        roles = seats or ("composer", "critic", "scout")
        seat = lambda role: {"attention": 3, "abilities": {"WIS": 2}, **{name: int(name == role) for name in ("composer", "critic", "scout")}}
        others = [{"id": role, "name": role.title(), **seat(role)} for role in roles[1:]]
        self.seat(self.game, others=others, **seat(roles[0]), **more)

    def book(self, game):
        """The book with an adventure's cards in its piles."""
        book = super().book(game)
        piles = {"ledger": {"carrier": "The carrier holds at 19.2 kHz"}, "cache": {"bearing": self.BEARING, "guard": self.GUARD}}
        for zone in book["procedures"]["zones"]:
            zone["initial"] = list(piles.get(zone["id"], {}))
        book["procedures"]["cards"] = [{"id": id, "label": label} for cards in piles.values() for id, label in cards.items()]
        return book

    def pile(self, name, actor="ada"):
        row = next(row for row in self.live.panel(actor)["zones"] if row["id"] == name)
        return [card["label"] for card in row["cards"]] if "cards" in row else row["count"]

    def track(self, name):
        return next(row["current"] for row in self.live.panel("ada")["tracks"] if row["id"] == name)

    def outcome(self):
        return self.live.engine.campaign.procedure_state.get("ended")

    def test_every_retrieve_ends_as_it_did_before(self):
        for role, face in product(("composer", "scout"), range(1, 7)):
            with self.subTest(role, face=face):
                self.sit(role)
                before = engines.quorum.retrieve(face, 4, bonus=engines.quorum.retrieve_bonus(role))
                outputs = self.ends("retrieve", dice=[face])
                self.assertEqual((outputs["success"], outputs["margin"]), (before.success, before.margin))
                self.assertEqual((self.sheet("attention"), self.pile("cache")), (2, 1 if before.success else 2))
                self.assertEqual(self.BEARING in self.pile("ledger"), before.success)

    def test_everyone_seals_the_same_frame(self):
        self.sit()
        self.ends("propose", "The carrier still holds", "Cite a fact on the Ledger", "The carrier holds at 19.2 kHz")
        self.assertEqual((self.pile("frame"), self.sheet("attention")), (["The carrier still holds"], 3), "free for the Composer")
        with self.refused(self.live, "Insufficient Moves left this Pulse"):
            self.live.play("ada", "pass")
        self.ends("propose", "The rest is static", "Nothing yet: Drift goes up", actor="critic")
        self.assertEqual((self.track("drift"), self.sheet("attention", "critic")), (1, 2))
        with self.refused(self.live):
            self.live.play("scout", "seal")
        self.ends("cite", "The rest is static", "The carrier holds at 19.2 kHz", actor="scout")
        self.assertEqual(self.track("drift"), 0)
        self.live.end_turn()
        self.ends("seal")
        self.ends("seal", actor="critic")
        self.live.reload()
        self.live.engine.roller = FakeRoller([])
        self.assertEqual((self.track("seals"), self.outcome()), (2, None))
        # A change to the Frame leaves the earlier seals on a Frame that is gone.
        self.ends("revise", "The rest is static", "Strike it out", actor="scout")
        self.assertEqual(self.track("seals"), 0)
        self.live.end_turn()
        for seat in ("ada", "critic", "scout"):
            self.assertIsNone(self.outcome())
            self.ends("seal", actor=seat)
        self.assertEqual(self.outcome(), "won")

    def test_a_challenge_is_answered_or_the_claim_is_struck(self):
        self.sit()
        self.ends("propose", "A", "Call it an honest gap")
        self.ends("propose", "B", "Call it an honest gap", actor="scout")
        self.ends("challenge", "A", actor="critic")
        self.assertEqual((self.pile("frame"), self.pile("challenged"), self.sheet("attention", "critic")), (["B"], ["A"], 3), "free for the Critic")
        self.live.end_turn()
        self.ends("revise", "A", "Write it again", "A, as far as anybody knows", "Call it an honest gap")
        self.assertEqual(self.pile("frame"), ["B", "A, as far as anybody knows"])
        self.ends("challenge", "B", actor="critic")
        self.live.end_turn()
        self.assertEqual((self.pile("answering"), self.pile("struck")), (["B"], []))
        self.live.end_turn()
        self.assertEqual((self.pile("answering"), self.pile("struck")), ([], ["B"]))

    def test_one_seat_can_play_alone_and_lose_to_drift_or_silence(self):
        self.sit()
        self.ends("propose", "The carrier still holds", "Call it an honest gap")
        self.live.end_turn()
        self.ends("seal")
        self.assertEqual(self.outcome(), "won", "nobody else has taken a move")
        self.sit("scout")
        self.ends("peek")
        self.assertEqual((self.track("drift"), self.pile("cache"), self.outcome()), (2, 0, None))
        self.live.end_turn()
        self.ends("propose", "It was never here", "Nothing yet: Drift goes up")
        self.assertEqual((self.track("drift"), self.outcome()), (3, "lost"))
        self.sit()
        for gone in range(1, 7):
            self.assertIsNone(self.outcome())
            self.live.end_turn()
        self.assertEqual(self.outcome(), "lost")

    def test_words_are_asked_for_kept_and_measured(self):
        self.sit()
        self.live.play("ada", "propose")
        asked = next(row for row in self.live.panel("ada")["actions"] if row.get("write"))
        self.assertEqual((asked["label"], asked["write"]), ("What do you claim?", 200))
        self.assertFalse([row for row in self.live.panel("critic")["actions"] if row.get("write")])
        self.live.reload()
        send = lambda words: self.live.engine.kernel_action("ada", asked["id"], text=words)
        for words, reason in ((None, "Write something first"), ("  ", "Write something first"), ("x" * 201, "Write at most 200 characters")):
            with self.subTest(words), self.refused(self.live, reason):
                send(words)
        send("  <b>Tide & time</b> ")
        self.live.engine.kernel_action("ada", next(row["id"] for row in self.live.panel("ada")["actions"] if row["label"] == "Call it an honest gap"))
        self.assertEqual(self.pile("frame"), ["<b>Tide & time</b>"])


class RelayCompact(Quorum):
    """The same moves with other prices, one seal to win, and nothing left open."""

    game = "relay-compact"
    test_every_retrieve_ends_as_it_did_before = test_everyone_seals_the_same_frame = None
    test_a_challenge_is_answered_or_the_claim_is_struck = test_words_are_asked_for_kept_and_measured = None
    test_one_seat_can_play_alone_and_lose_to_drift_or_silence = None

    def test_prices_seals_and_limits_are_its_own(self):
        self.sit("scout", "critic")
        self.ends("propose", "The bearing holds", "Call it an honest gap")
        self.assertEqual(self.sheet("attention"), 2, "3, and 2 less for the Scout")
        with self.refused(self.live):
            self.live.play("ada", "retrieve")
        self.live.end_turn()
        self.ends("retrieve", dice=[2])
        self.assertEqual((self.sheet("attention"), self.pile("cache")), (0, 1))
        self.ends("challenge", "The bearing holds", actor="critic")
        self.live.end_turn()
        self.ends("propose", "Nothing else is certain", "Call it an honest gap", actor="critic")
        with self.refused(self.live):
            self.live.play("ada", "seal")
        self.ends("cite", "The bearing holds", self.BEARING)
        self.live.end_turn()
        self.ends("seal")
        self.assertEqual((self.track("pulses"), self.outcome()), (3, "won"))

    def test_two_points_of_drift_or_four_pulses_lose(self):
        self.sit("scout")
        self.ends("peek")
        self.assertEqual(self.outcome(), "lost")
        self.sit("scout")
        for _ in range(4):
            self.assertIsNone(self.outcome())
            self.live.end_turn()
        self.assertEqual(self.outcome(), "lost")


LANTERN = _shipped("lantern-struggle")["kernels"]


def _before(action, target, face=None):
    """The card game's earlier answer, for a new table."""
    seats = {"ada": kernels.initial_actor_state(LANTERN), "mark": kernels.initial_actor_state(LANTERN, opposition=True)}
    held = lambda name: {seat: state[f"kernel_{name}"] for seat, state in seats.items()}
    return kernels.resolve(LANTERN, action, "ada", target, held("resources"), lambda _sides: face, tracks=held("tracks"), hands=held("hand"))


class LanternStruggle(Desk):
    """A card whose symbols are set against the mark's, a survey with three ends, and a foe to strike."""

    def track(self, name):
        return next(row["current"] for row in self.live.panel("ada")["tracks"] if row["id"] == name)

    def held(self, name):
        return self.live.value("ada", name)

    def outcome(self):
        return self.live.engine.campaign.procedure_state.get("ended")

    def test_the_card_settles_the_mark_and_is_spent(self):
        self.seat("lantern-struggle")
        before = _before("interpret", "mark")
        outputs = self.ends("interpret")
        self.assertEqual((outputs["success"], outputs["margin"]), (True, before["struggle"]["strength"] - before["struggle"]["opposition"]))
        self.assertEqual((before["outcome"]["id"], self.outcome(), self.held("effort")), ("win", "won", before["balances"]["ada"]["effort"]))
        self.seat("lantern-struggle")
        before = _before("unravel", "mark")
        self.assertFalse(self.ends("unravel")["success"])
        self.assertEqual((before["outcome"]["id"], self.track("alarm")), ("loss", before["tracks"]["mark"]["alarm"]))
        self.live.end_turn()
        with self.refused(self.live):
            self.live.play("ada", "interpret")

    def test_every_survey_ends_as_it_did_before(self):
        for face in range(1, 7):
            with self.subTest(face=face):
                self.seat("lantern-struggle")
                before = _before("survey", "ada", face)["tracks"]["ada"]
                self.ends("survey", dice=[face])
                self.assertEqual((self.track("alarm"), self.held("resolve")), (before["alarm"], before["resolve"]))

    def test_a_full_alarm_loses(self):
        self.seat("lantern-struggle")
        for alarm in (2, 4):
            self.ends("survey", dice=[1])
            self.assertEqual((self.track("alarm"), self.outcome()), (alarm, "lost" if alarm == 4 else None))
            if alarm < 4:
                self.live.end_turn()

    def test_a_strike_costs_effort_and_refreshing_brings_it_back(self):
        self.seat("lantern-struggle", enemies=[_enemy()])
        for face, guard in ((9, 5), (10, 3)):
            self.ends("attack-strike", dice=[face], target="thing")
            self.assertEqual(self.foe(), guard)
            self.ends("foe-turn", dice=[face])
            self.assertEqual(self.held("guard"), guard)
            self.live.end_turn()
        with self.refused(self.live, "Insufficient Effort"):
            self.live.play("ada", "attack-strike", target="thing")
        self.ends("refresh")
        self.assertEqual(self.held("effort"), 3)


class AshLedger(Desk):
    def test_the_bell_sounds_at_fifteen(self):
        self.seat("ash-ledger")
        for face in range(1, 21):
            with self.subTest(face=face):
                self.assertEqual(self.ends("check-1", dice=[face])["success"], face >= 15)


class Dicebound(Desk):
    """Forged dice rolled for a pool, points spent for good, and a price for every wound."""

    DICE = [{"id": "iron", "faces": [{"Brawn": 1}, {"Brawn": 1}, {"Finesse": 1}, {}]},
            {"id": "glass", "faces": [{"Finesse": 1}, {"Vision": 1}, {}, {}]},
            {"id": "bone", "faces": [{"Vision": 1}, {"Insight": 1}, {}, {}]},
            {"id": "ash", "faces": [{"Insight": 1}, {"Brawn": 1}, {}, {}]}]
    HAS = {"Brawn": 3, "Finesse": 2, "Vision": 2, "Insight": 2}

    def sit(self, **more):
        self.seat("dicebound", **{"hp": 12, "sanity": 13, "dice": deepcopy(self.DICE), "proficiency": dict(self.HAS), **more})

    def held(self, name):
        return self.live.value("ada", name)

    def pool(self):
        return tuple(self.held(name) for name in ("brawn", "finesse", "vision", "insight"))

    def next_round(self, *dice, answers=()):
        self.live.end_turn()
        self.ends("round", *answers, dice=dice)

    def test_the_round_counts_the_faces_of_your_own_dice(self):
        self.sit()
        for faces, pool in (((1, 1, 1, 1), (1, 1, 1, 1)), ((3, 2, 2, 2), (1, 1, 1, 1)), ((4, 4, 4, 4), (0, 0, 0, 0)), ((1, 2, 1, 2), (2, 0, 2, 0))):
            with self.subTest(faces=faces):
                self.next_round(*faces)
                self.assertEqual(self.pool(), pool)
        with self.refused(self.live):
            self.live.play("ada", "round")

    def test_every_check_ends_as_it_did_before(self):
        self.sit()
        for natural, (words, dc), extra in product((4, 5, 7, 8, 16, 20), (("Fair (11)", 11), ("Simple (8)", 8)), (0, 1)):
            with self.subTest(natural=natural, dc=dc, extra=extra):
                self.next_round(1, 1, 1, 2)
                before = Gate(base=dc, proficiency=3, excess=extra, partial=3).resolve(natural)
                outputs = self.ends("attempt", "Brawn", f"{extra} more" if extra else "No more", words, dice=[natural])
                self.assertEqual((outputs["success"], outputs["partial"]), (before.outcome in ("success", "crit"), before.outcome == "partial"), before)
                self.assertEqual(self.held("brawn"), 1 - extra)

    def test_a_fist_and_the_blow_that_answers(self):
        self.sit(enemies=[_enemy(hp=1, ac=8, to_hit=2)])
        with self.refused(self.live, "Insufficient Brawn to spend"):
            self.live.play("ada", "attack-fist-brawn", target="thing")
        self.ends("round", dice=(1, 1, 1, 2))
        self.ends("attack-fist-brawn", dice=[7], target="thing")
        self.assertEqual(self.foe(), 1)
        # Dodging a 13 takes a 13, and Armour 12 would not have turned it.
        self.ends("foe-turn", "Dodge, with Finesse", dice=(11, 20, 4))
        self.assertEqual((self.sheet("hp"), self.held("finesse")), (8, 0))
        self.next_round(16, 1, 1, 1, 2)
        self.ends("foe-turn", "Dodge, with Finesse", dice=(9, 9))
        self.assertEqual(self.sheet("hp"), 8, "an 11 is matched, and Armour 12 turns it")
        self.assertEqual(self.held("finesse"), 0)
        self.next_round(1, 1, 1, 2)
        self.ends("attack-fist-brawn", dice=[8], target="thing")
        self.assertEqual((self.foe(), self.held("face_points")), (None, 1))

    def test_a_face_point_writes_a_blank_face_for_good(self):
        self.sit(enemies=[_enemy(hp=1, ac=8)])
        self.ends("round", dice=(1, 1, 1, 2))
        self.ends("attack-fist-brawn", dice=[20], target="thing")
        self.ends("improve", "Vision", "Iron, face 4: blank")
        self.live.reload()
        self.live.engine.roller = FakeRoller([])
        self.assertEqual((self.sheet("dice")[0]["faces"][3], self.sheet("proficiency")["Vision"]), ({"Vision": 1}, 3))
        self.next_round(4, 4, 4, 4)
        self.assertEqual(self.pool(), (0, 0, 1, 0))
        with self.refused(self.live, "Insufficient Face points"):
            self.live.play("ada", "improve")

    def test_a_wound_may_crack_a_face_and_it_can_be_mended(self):
        self.sit(enemies=[_enemy(hp=9, ac=30)])
        self.ends("round", dice=(4, 4, 4, 4))
        self.ends("foe-turn", dice=(15, 2))
        self.next_round(9, 1, 2, 3, 2, answers=("Brawn", "Iron, face 1: Brawn"))
        self.assertEqual((self.pool(), self.sheet("proficiency")["Brawn"], self.sheet("dice")[0]["faces"][0]), ((1, 0, 1, 0), 2, {}))
        with self.refused(self.live, "Insufficient Brawn to spend"):
            self.live.play("ada", "mend-body")
        self.ends("foe-turn", dice=[2])
        self.next_round(2, 1, 1, 2)
        self.ends("mend-body", "Brawn", "Iron, face 1: blank")
        self.assertEqual((self.sheet("dice"), self.sheet("proficiency")), (self.DICE, self.HAS))

    def test_lost_sanity_shakes_you_and_the_last_of_it_ends_you(self):
        self.sit()
        self.ends("round", dice=(4, 4, 4, 4))
        self.live.engine.campaign.entities["ada"].data["sanity"] = 11
        self.next_round(13, 1, 1, 1, 1)
        self.assertEqual(self.held("shakes"), 1)
        self.assertEqual(self.ends("attempt", "Insight", "No more", "Fair (11)", dice=[9])["total"], 10)
        self.ends("steady", "Vision")
        self.assertEqual(self.held("shakes"), 0)
        self.live.engine.campaign.entities["ada"].data["sanity"] = 0
        self.live.end_turn()
        with self.refused(self.live):
            self.live.play("ada", "attempt")
        self.ends("round")
        self.assertEqual(self.live.engine.campaign.procedure_state.get("ended"), "lost")


class YearZero(Desk):
    """Attribute and skill in six-sided dice, sixes counted, one push."""

    def sit(self, **more):
        self.seat("year-zero", hp=4, max_hp=4, attributes={"Strength": 3, "Agility": 2, "Wits": 3, "Empathy": 2},
                  skills={"Fight": 2, "Move": 1, "Heal": 1, "Scout": 0}, **more)

    def test_every_roll_ends_as_it_did_before(self):
        old = engines.pool
        self.sit()
        for faces, (words, need) in product(combinations_with_replacement((1, 5, 6), 3), (("One", 1), ("Two", 2), ("Three", 3))):
            with self.subTest(faces=faces, need=need):
                before = old.roll(list(faces), need=need)
                left = () if set(faces) == {6} else ("No, let it stand",)
                outputs = self.ends("test", "Move", "Agility", "Neither", words, *left, dice=faces)
                self.assertEqual((outputs["success"], outputs["hits"]), (before.success, before.total))

    def test_a_push_keeps_every_six_and_rolls_the_rest(self):
        old = engines.pool
        self.sit()
        for faces, again in (((6, 2, 3), (6, 1)), ((1, 2, 3), (1, 2, 4)), ((6, 6, 1), (6,))):
            with self.subTest(faces=faces, again=again):
                before = old.roll([6] * faces.count(6) + list(again), need=2)
                outputs = self.ends("test", "Move", "Agility", "Neither", "Two", "Yes, roll every die that is not a 6 again", dice=faces + again)
                self.assertEqual((outputs["success"], outputs["hits"]), (before.success, before.total))
        # Two dice taken from a pool of two leave nothing to roll, which is a failure.
        self.assertFalse(self.ends("test", "No skill fits", "Agility", "Very hard (−2 dice)", "One")["success"])

    def test_a_fight_is_dodged_pushed_and_tended(self):
        self.sit(others=[{"id": "bo", "name": "Bo", "hp": 4, "max_hp": 4}], enemies=[_enemy(hp=4, numbers={"dice": 3})])
        self.ends("attack-strike", "Up close: Strength and Fight", "A heavy weapon (2 harm)", "Yes, roll every die that is not a 6 again",
                  dice=(1, 2, 3, 4, 6, 6, 1, 1, 1), target="thing")
        self.assertEqual(self.foe(), 1, "two sixes and a heavy weapon")
        self.ends("foe-turn", "Take it", dice=(6, 6, 1))
        self.assertEqual(self.sheet("hp"), 2)
        self.live.end_turn()
        self.ends("foe-turn", "Dodge", "No, let it stand", dice=(6, 1, 1, 6, 2, 3))
        self.assertEqual(self.sheet("hp"), 2, "as many sixes as the blow")
        self.live.end_turn()
        self.ends("foe-turn", "Dodge", "No, let it stand", dice=(6, 6, 1, 6, 2, 3))
        self.assertEqual(self.sheet("hp"), 0)
        with self.refused(self.live):
            self.live.play("ada", "test")

    def test_wounds_are_tended_but_never_past_whole(self):
        self.sit(others=[{"id": "bo", "name": "Bo", "hp": 3, "max_hp": 4, "attributes": {"Empathy": 2}, "skills": {}}])
        self.ends("tend", "Neither", dice=(6, 6, 6), target="bo")
        self.assertEqual(self.sheet("hp", "bo"), 4)


class Forged(Desk):
    """The best die of a few, position and effect, and stress that buys nearly everything."""
    LEVELS = ("failure", "partial", "success", "critical")
    EFFECTS = {"Limited effect": "limited", "Standard effect": "standard", "Great effect": "great"}

    def sit(self, **more):
        self.seat("fitd", actions={"Skirmish": 2, "Hunt": 1, "Prowl": 1, "Sway": 0}, attributes={"Insight": 1, "Prowess": 2, "Resolve": 0},
                  **{"stress": 0, "trauma": 0, "harm": {f"Level {n}": 0 for n in (1, 2, 3)}, **more})

    def test_every_roll_ends_as_it_did_before(self):
        old = engines.fitd
        self.sit()
        for (skill, dots), (words, effect) in product((("Skirmish", 2), ("Hunt", 1), ("Sway", 0)), self.EFFECTS.items()):
            for faces in combinations_with_replacement((1, 3, 4, 6), dots or 2):
                with self.subTest(skill, faces=faces, effect=effect):
                    before = old.action_roll(list(faces), rating=dots, effect=effect)
                    tick = ("No, something else",) if before.success else ()
                    outputs = self.ends("act", skill, "Risky", words, "No", *tick, dice=faces)
                    self.assertEqual((outputs["success"], self.LEVELS[outputs["level"]]), (before.success, before.level))
                    if before.success:
                        self.assertEqual(outputs["ticks"], before.detail["clock_ticks"])

    def test_resisting_and_pushing_cost_stress_until_a_trauma(self):
        old = engines.fitd
        self.sit(stress=6, others=[{"id": "bo", "name": "Bo"}])
        stress = 6
        for name, rating, faces in (("Prowess", 2, (6, 6)), ("Prowess", 2, (2, 5)), ("Insight", 1, (6,)), ("Resolve", 0, (5, 4))):
            with self.subTest(name, faces=faces):
                before = old.resistance_roll(list(faces), rating=rating).detail
                after = old.apply_stress(stress, before["stress"] or -before["clear"])
                self.ends("resist", name, dice=faces)
                self.assertEqual((self.sheet("stress"), self.sheet("trauma")), (after["stress"], after["trauma"]))
                stress = after["stress"]
        self.ends("act", "Hunt", "Desperate (you mark experience)", "Standard effect", "Push yourself (2 stress)", dice=(1, 2))
        after = old.apply_stress(stress, old.stress_cost("push"))
        self.assertEqual((self.sheet("stress"), self.sheet("trauma")), (after["stress"], after["trauma"]))
        self.assertEqual(self.sheet("trauma"), 1)
        with self.refused(self.live):
            self.live.play("ada", "act")
        self.ends("return")
        self.ends("fortune", "No dice", dice=(4, 6))

    def test_harm_is_marked_at_its_level_or_worse(self):
        self.sit(enemies=[_enemy(hp=9, numbers={"hurts": 2})])
        self.ends("attack-strike", "Skirmish", "Risky", "Great effect", "No", dice=(6, 6), target="thing")
        self.assertEqual(self.foe(), 5, "a critical great effect fills four")
        for answer, dice, held in (("Take it", (), (0, 1, 0)), ("Resist", (6, 2), (1, 1, 0)), ("Take it", (), (1, 2, 0)), ("Take it", (), (1, 2, 1))):
            more = ("Prowess",) if dice else ()
            self.ends("foe-turn", "Resist: the harm is one level less, for stress" if dice else answer, *more, dice=dice)
            self.assertEqual(tuple(self.sheet("harm").values()), held)
            self.live.end_turn()
        # Harm takes a die and a step of effect, and the third level needs help.
        self.ends("attack-strike", "Skirmish", "Risky", "Standard effect", "A friend helps you", dice=(4, 1), target="thing")
        self.assertEqual(self.foe(), 4)
        self.live.play("ada", "foe-turn", "Take it")
        self.assertEqual(self.live.engine.campaign.procedure_state["ended"], "lost")


class OneRoll(Desk):
    """Matching dice: how many is how hard, how high is where."""
    BOXES = {"Head (10)": 4, "Torso (7–9)": 10, "Right arm (5–6)": 5, "Left arm (3–4)": 5, "Right leg (2)": 5, "Left leg (1)": 5}

    def sit(self, **more):
        self.seat("ore", hp=34, max_hp=34, skills={"Fight": 5, "Parry": 4, "Sight": 1}, stats={"Body": 3, "Coordination": 2}, locations=dict(self.BOXES), **more)

    def kept(self, table, place="Left leg (1)"):
        return self.live.engine.campaign.procedure_state["values"].get(json.dumps(["ada", f"{table}.{place}"]), 0)

    def test_every_roll_ends_as_it_did_before(self):
        old = engines.ore
        self.sit()
        for faces in ((1, 1, 1, 9, 9), (2, 2, 9, 9, 5), (1, 2, 3, 4, 5), (10, 10, 10, 10, 10), (3, 3, 5, 5, 5)):
            for words, need in (("Any set", 0), ("At least 5", 5), ("At least 9", 9)):
                with self.subTest(faces=faces, need=need):
                    before = old.resolve(list(faces), difficulty=need)
                    outputs = self.ends("test", "Fight", words, "No", dice=faces)
                    self.assertEqual((outputs["success"], outputs["width"], outputs["height"]), (before.success, before.total, before.natural))
        self.assertFalse(self.ends("test", "Sight", "Any set", "Badly (three dice less)")["success"])

    def test_wounds_fill_boxes_as_they_did_before(self):
        old = engines.ore
        for blows in product((("Shock", 3), ("Killing", 2), ("Shock", 7)), repeat=2):
            with self.subTest(blows=blows):
                self.sit()
                map_ = old.empty_locations()
                for kind, amount in blows:
                    map_ = getattr(old, f"apply_{kind.lower()}")(map_, "Left leg", amount)
                    words = "Shock: bruises and lost breath" if kind == "Shock" else "Killing: blood and broken bones"
                    self.ends("wound", "Left leg", words, str(amount))
                leg = map_["Left leg"]
                self.assertEqual(34 - self.sheet("hp"), leg["shock"] + leg["killing"])
                self.assertEqual((self.kept("shock"), self.kept("killing")), (leg["shock"], leg["killing"]))

    def test_a_parry_takes_dice_out_of_the_blow(self):
        old = engines.ore
        self.sit(enemies=[_enemy(hp=6, numbers={"dice": 4, "deadly": 1})])
        self.ends("attack-strike", "Fight", "A blade or a bow (+1 harm)", "No", dice=(4, 4, 4, 1, 2), target="thing")
        self.assertEqual(self.foe(), 2)
        for parry in ((8, 8, 1, 2), (7, 7, 1, 2), (9, 9, 9, 9)):
            with self.subTest(parry=parry):
                left = self.sheet("hp")
                known = next((w for w, h in old.sets_from(list(parry)) if h >= 8), 0)
                after = old.knock_die([(3, 8)], 8, count=known)
                self.ends("foe-turn", "Parry or dodge", "Parry", dice=(8, 8, 8, 1, *parry))
                self.assertEqual(left - self.sheet("hp"), after[0][0] if after else 0)
                self.live.end_turn()
        self.ends("foe-turn", "Take it", dice=(10, 10, 10, 10))
        self.assertEqual(self.live.engine.campaign.procedure_state["ended"], "lost", "a head has four boxes")


class Amber(Desk):
    """Nobody rolls. The better rank wins unless the contest becomes another one."""

    def sit(self, **more):
        self.seat("amber", hp=10, max_hp=10, stuff=-3, ranks={"Psyche": 40, "Strength": -10, "Endurance": 0, "Warfare": 5}, **more)

    def test_the_better_rank_wins_and_the_other_moves_the_ground(self):
        self.sit(others=[{"id": "bo", "name": "Bo", "hp": 10, "ranks": {"Psyche": 5, "Warfare": 5, "Strength": 20}}])
        ask = lambda *answers: tuple(self.ends("contest", *answers).values())
        self.assertEqual(ask("Psyche", "Among the best (25)"), (True, 2))
        self.assertEqual(ask("Endurance", "Of Amber"), (True, 1))
        self.assertEqual(ask("Warfare", "Above Amber (10)", "Lose, and live with it"), (False, 0))
        self.assertEqual(ask("Warfare", "Above Amber (10)", "Make it about something else", "Psyche", "Of Amber"), (True, 2))
        self.assertEqual(ask("Warfare", "Above Amber (10)", "Get help, or cheat, if the table agrees that it works"), (True, 2))
        self.assertEqual(ask("Warfare", "Above Amber (10)", "Leave before it is settled"), (True, 3))
        self.assertEqual([self.ends("versus", name, target="bo")["result"] for name in ("Psyche", "Warfare", "Strength")], [2, 1, 0])
        self.assertEqual(self.ends("luck"), {"success": False, "lean": -1})

    def test_a_fight_is_won_by_finding_the_weak_side(self):
        self.sit(enemies=[_enemy(hp=6, numbers={"warfare": 30, "strength": 0, "psyche": 0})])
        self.ends("attack-strike", "With a blade: Warfare", target="thing")
        self.assertEqual(self.foe(), 6)
        self.ends("foe-turn", "Take it")
        self.assertEqual(self.sheet("hp"), 7, "25 better or more")
        self.live.end_turn()
        self.ends("attack-strike", "Mind to mind: Psyche", target="thing")
        self.assertEqual(self.foe(), 3)
        self.ends("foe-turn", "Change the footing", "Meet their mind: Psyche")
        self.assertEqual(self.sheet("hp"), 7)
        self.live.end_turn()
        self.ends("attack-strike", "Mind to mind: Psyche", target="thing")
        self.assertIsNone(self.foe())
        self.ends("rest")
        self.assertEqual(self.sheet("hp"), 10)


class Storyteller(Desk):
    """Ten-sided pools in three books. Ones cancel, wounds take dice, and only the vampire has blood."""
    LEVELS = ("botch", "fail", "marginal", "complete", "exceptional")
    BOOKS = ("storyteller", "world-of-darkness", "vampire-masquerade")

    def sit(self, game="storyteller", **more):
        blood = {"blood": 9, "max_blood": 10, "disciplines": {"Fortitude": 1}} if game == "vampire-masquerade" else {}
        self.seat(game, **{"hp": 7, "max_hp": 7, "willpower": 5, "max_willpower": 5, "humanity": 7, "virtues": {"Courage": 2},
                  "attributes": {"Strength": 3, "Dexterity": 2, "Stamina": 2, "Wits": 2}, "skills": {"Athletics": 1, "Brawl": 1, "Firearms": 3}, **blood, **more})

    def test_every_roll_ends_as_it_did_before(self):
        old = engines.storyteller
        for game in self.BOOKS:
            self.sit(game, willpower=0)
            for faces, (words, hard) in product(((1, 1, 5), (1, 6, 10), (2, 3, 5), (6, 7, 8), (1, 1, 10)), (("Standard (6)", 6), ("Difficult (8)", 8))):
                with self.subTest(game, faces=faces, hard=hard):
                    before = old.roll(list(faces), difficulty=hard)
                    outputs = self.ends("test", "Dexterity", "Athletics", words, dice=faces)
                    self.assertEqual((outputs["success"], self.LEVELS[outputs["level"]], outputs["net"]), (before.success, before.level, before.total))

    def test_willpower_and_wounds_change_a_roll_as_before(self):
        old = engines.storyteller
        for marked, faces in ((0, (1, 1, 5, 3)), (2, (6, 6, 1)), (4, (1, 7)), (6, ())):
            with self.subTest(marked=marked):
                self.sit(hp=7 - marked)
                self.assertEqual(max(0, 4 + old.health_penalty(marked)), len(faces))
                before = old.roll(list(faces), extra_successes=1)
                outputs = self.ends("test", "Strength", "Athletics", "Standard (6)", "Yes", dice=faces)
                self.assertEqual((self.LEVELS[outputs["level"]], outputs["net"]), (before.level, before.total))
                self.assertEqual(self.sheet("willpower"), 4)
        self.sit()
        self.assertEqual(self.ends("initiative", dice=(7,))["total"], old.initiative(7, 2, 2))

    def test_a_fight_is_soaked_and_dodged(self):
        self.sit("vampire-masquerade", willpower=0, enemies=[_enemy(hp=9, numbers={"dice": 3, "soak": 1})])
        # Five dice hit twice; a pistol's four and one more do three; the hunter soaks one.
        self.ends("attack-strike", "From a distance: Dexterity and Firearms", "A pistol (4 dice)", dice=(6, 6, 2, 3, 4, 7, 7, 7, 2, 2, 9), target="thing")
        self.assertEqual(self.foe(), 7)
        self.ends("foe-turn", "Soak it: Stamina", dice=(6, 7, 8, 6, 2, 3))
        self.assertEqual(self.sheet("hp"), 5, "three less the one that Stamina and Fortitude take")
        self.live.end_turn()
        self.ends("foe-turn", "Take it", dice=(6, 2, 2))
        self.assertEqual(self.sheet("hp"), 4, "the last soak is spent")
        self.live.end_turn()
        self.ends("foe-turn", "Dodge: Dexterity and Athletics", dice=(6, 2, 2, 8, 9))
        self.assertEqual(self.sheet("hp"), 4)
        self.ends("mend")
        self.assertEqual((self.sheet("hp"), self.sheet("blood")), (5, 8))

    def test_blood_is_only_in_the_vampires_book(self):
        for game in self.BOOKS:
            self.sit(game, hp=5)
            offered = {row["id"] for row in self.live.panel("ada")["actions"]}
            self.assertEqual("feed" in offered, game == "vampire-masquerade")
            self.ends("mend")
            self.assertEqual(self.sheet("hp"), 6)
        self.ends("feed", "7")
        self.assertEqual(self.sheet("blood"), 10)

