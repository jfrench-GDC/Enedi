"""A ruleset written as a book: chapters, and the entries on each page.

The rules editor shows a ruleset the way a rulebook is read. Ten chapters cover
what every family of tabletop game has to say: what a character is, how an
attempt is rolled, how the result is read, what it costs, who acts, what else is
counting, how a character grows, what a room is made of, how to play at this
table, and how to run the session.

A book is written down. Each family also has a runnable engine in
``dmcore.engines`` (decision D-022). An entry the engine runs for a built-in
ruleset is fixed here and marked ``runs``; its numbers live in the profile's
``rules`` and are edited through a ``bound`` entry. Everything else is the
author's text, stored as given. Play and run chapters come from ``guides``.
"""
from __future__ import annotations

import copy
import re

from .rulings import CATALOG

CHAPTERS = [
    {"id": "sheet", "title": "Sheet", "about": "What a character is made of."},
    {"id": "resolution", "title": "Resolution", "about": "How an attempt is rolled."},
    {"id": "reading", "title": "Reading", "about": "What the result means."},
    {"id": "price", "title": "Price", "about": "What it costs, and what gets hurt."},
    {"id": "turn", "title": "Turn", "about": "Who acts, and how much they get."},
    {"id": "clocks", "title": "Other clocks", "about": "What else is counting."},
    {"id": "growth", "title": "Growth", "about": "How a character changes."},
    {"id": "scene", "title": "Scene", "about": "What a room is made of."},
    {"id": "play", "title": "How to play", "about": "Sitting at this table as a player."},
    {"id": "run", "title": "How to run", "about": "Preparing and running the session."},
]
CHAPTER_IDS = tuple(chapter["id"] for chapter in CHAPTERS)

SHAPES = [
    {"id": "over", "title": "Roll over"},
    {"id": "under", "title": "Roll under"},
    {"id": "hits", "title": "Count hits"},
    {"id": "set", "title": "Read a set"},
    {"id": "highest", "title": "Keep the highest"},
    {"id": "spend", "title": "Spend, then roll"},
    {"id": "rank", "title": "Compare a rank"},
    {"id": "table", "title": "Read a table"},
    {"id": "amount", "title": "Roll an amount"},
    {"id": "none", "title": "No roll"},
]
_SHAPE_IDS = {shape["id"] for shape in SHAPES}

# Where an omen, a wound, or a power lands. The engine does not read this yet.
LANDS_ON = ["", "A die face", "The d20", "A hand", "The room", "Hit points", "Sanity"]

KINDS = ("rule", "resolution", "stats", "track", "clock", "card", "table", "bound")

# The chapter each tunable section sits in when a template does not place it.
_HOME = {
    "dice": "sheet", "bonus": "sheet", "pool": "resolution",
    "fist": "resolution", "attack": "resolution", "percentile": "resolution", "d20": "resolution",
    "vitals": "price",
    "hands": "scene", "world": "scene",
}
_ENTRY_ID = re.compile(r"^[a-z0-9][a-z0-9-]{0,39}$")
_MAX_ENTRIES = 60


# -- entry constructors, used by the family templates ------------------------

def rule(id, title, text, runs=False):
    return {"id": id, "kind": "rule", "title": title, "text": text, "runs": runs}


def resolution(id, title, shape, dice, job, text, runs=False):
    return {"id": id, "kind": "resolution", "title": title, "shape": shape,
            "dice": dice, "job": job, "text": text, "runs": runs}


def stats(id, title, rating, names, text="", runs=False):
    return {"id": id, "kind": "stats", "title": title, "rating": rating,
            "names": list(names), "text": text, "runs": runs}


def track(id, title, size, text, runs=False):
    return {"id": id, "kind": "track", "title": title, "size": size, "text": text, "runs": runs}


def clock(id, title, size, text, runs=False):
    return {"id": id, "kind": "clock", "title": title, "size": size, "text": text, "runs": runs}


def play(name, cost, effect):
    return {"name": name, "cost": cost, "effect": effect}


def card(id, title, type, text, plays=(), cure="", runs=False):
    return {"id": id, "kind": "card", "title": title, "type": type, "text": text,
            "plays": [dict(p) for p in plays], "cure": cure, "runs": runs}


def row(band, name, effect, cure="", to="", does="", line="", cost=None, tier=""):
    out = {"band": band, "name": name, "to": to, "effect": effect, "cure": cure,
           "does": does, "line": line}
    if cost:
        out["cost"] = dict(cost)
    if tier:
        out["tier"] = tier
    return out


def table(id, title, die, when, rows, text="", runs=False, ailments=False):
    """``ailments`` means each result is a card that stays in play and names its cure."""
    return {"id": id, "kind": "table", "title": title, "die": die, "when": when,
            "text": text, "ailments": ailments, "rows": [dict(r) for r in rows], "runs": runs}


def bound(section):
    return {"id": section, "kind": "bound", "section": section}


_SIX = ["STR", "DEX", "CON", "INT", "WIS", "CHA"]

# -- the families -------------------------------------------------------------
# ``says`` is the rule as it is said at the table. ``sheet`` is the resolution
# model the engine would need: dice, percentile, d20, or ``written`` for a
# family this project does not roll.

FAMILIES = [
    {
        "id": "dicebound", "name": "Dicebound", "games": "Nightmare: Dicebound",
        "says": "Roll your dice for a pool, spend it on a card, then roll a d20 against the room.",
        "shape": "spend", "sheet": "dice",
        "book": {
            "sheet": [bound("dice")],
            "resolution": [
                resolution("pool", "The pool", "spend", "Your dice", "What you may attempt",
                           "Each round, roll your dice. The faces that come up are the round's pool. "
                           "A play spends points of its attribute from the pool. "
                           "Spent points are gone whatever happens.", runs=True),
                resolution("check", "The check", "over", "d20 + proficiency", "How it goes",
                           "When a play calls for a check, roll a d20 and add proficiency. "
                           "The number to meet is the play's base, plus the room, plus the target's resistance. "
                           "Each point spent above the cost adds 1 to the roll, up to 3.", runs=True),
                bound("fist"),
                bound("attack"),
            ],
            "reading": [
                table("outcome", "Outcome", "d20 + proficiency", "A play calls for a check", [
                    row("Meets the number", "Success", "The play's effect."),
                    row("Short by the play's margin", "Partial", "The play's partial effect."),
                    row("Lower", "Fail", "The play's fail effect."),
                    row("Natural 20, or a total of 20", "Critical", "The damage, plus the points committed to the check."),
                ], runs=True),
            ],
            "price": [
                bound("vitals"),
                table("omen-physical", "Physical omen", "d20", "A character loses hit points", [
                    # Master List Trauma/Jinx/Curse (body). Red Die 1d20; pins:
                    # 18 Sign/none; 10 Fractured Shin damage-face; 6 Stiff Achilles d20-1;
                    # 2 Dislocated Elbow disable-hand.
                    row("20", "Bruised Muscles",
                        "No effect beyond the hit points lost.",
                        does="none", tier="Sign",
                        line="The bruise settles, and nothing further takes hold."),
                    row("19", "Haggard Breath",
                        "No effect beyond the hit points lost.",
                        does="none", tier="Sign",
                        line="Breath rasps once, then steadies, and nothing further takes hold."),
                    row("18", "Twisted Ankle",
                        "No effect beyond the hit points lost.",
                        does="none", tier="Sign",
                        line="The ankle turns and catches, and nothing further takes hold."),
                    row("17", "Numbed Fingers",
                        "No effect beyond the hit points lost.",
                        does="none", tier="Sign",
                        line="Fingers go numb for a breath, and nothing further takes hold."),
                    row("16", "Contorted Joint",
                        "No effect beyond the hit points lost.",
                        does="none", tier="Sign",
                        line="A joint twists wrong and then eases, and nothing further takes hold."),
                    row("15", "Tremors",
                        "Later throws are short by 1.",
                        cure="Spend 1 Brawn to still the shake.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="The hands tremble. The next throws come up short.",
                        cost={"Brawn": 1}),
                    row("14", "Jitters",
                        "Later throws are short by 1.",
                        cure="Spend 1 Finesse to settle the nerves.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="A nervous jitter spoils aim. The next throws come up short.",
                        cost={"Finesse": 1}),
                    row("13", "Queasy",
                        "Later throws are short by 1.",
                        cure="Spend 1 Brawn to swallow it down.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="The gut turns. The next throws come up short.",
                        cost={"Brawn": 1}),
                    row("12", "Leadend Legs",
                        "Later throws are short by 1.",
                        cure="Spend 1 Finesse to lift the feet.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="Legs feel poured of lead. The next throws come up short.",
                        cost={"Finesse": 1}),
                    row("11", "Scratched Body",
                        "Later throws are short by 1.",
                        cure="Spend 1 Finesse to ignore the sting.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="Scratches burn. The next throws come up short.",
                        cost={"Finesse": 1}),
                    row("10", "Fractured Shin",
                        "A Brawn or Finesse face cracks and will not show.",
                        cure="Spend 2 Brawn to set the face.", to="A die face",
                        does="damage-face:Brawn,Finesse", tier="Trauma",
                        line="The shin gives. Strength and quickness thin out of that limb.",
                        cost={"Brawn": 2}),
                    row("9", "Dislocated Thumb",
                        "A Brawn or Finesse face cracks and will not show.",
                        cure="Spend 2 Brawn to seat the thumb.", to="A die face",
                        does="damage-face:Brawn,Finesse", tier="Trauma",
                        line="The thumb pops wrong. Grip and force will not answer there.",
                        cost={"Brawn": 2}),
                    row("8", "Hand Spasms",
                        "A Brawn or Finesse face cracks and will not show.",
                        cure="Spend 1 Brawn to unclench the hand.", to="A die face",
                        does="damage-face:Brawn,Finesse", tier="Jinx",
                        line="The hand spasms shut. Strength and quickness dull in the fingers.",
                        cost={"Brawn": 1}),
                    row("7", "Nausea",
                        "A Brawn or Finesse face cracks and will not show.",
                        cure="Spend 1 Brawn to ride it out.", to="A die face",
                        does="damage-face:Brawn,Finesse", tier="Jinx",
                        line="Nausea hollows the gut. Strength and quickness will not rise.",
                        cost={"Brawn": 1}),
                    row("6", "Stiff Achilles",
                        "Later throws are short by 1.",
                        cure="Spend 1 Finesse to work the tendon.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="The Achilles locks stiff. The next throws come up short.",
                        cost={"Finesse": 1}),
                    row("5", "Chilled Bones",
                        "A Brawn or Finesse face cracks and will not show.",
                        cure="Spend 1 Finesse to warm the joints.", to="A die face",
                        does="damage-face:Brawn,Finesse", tier="Jinx",
                        line="Cold settles in the bones. Strength and quickness will not answer.",
                        cost={"Finesse": 1}),
                    row("4", "Photemortis",
                        "A blank face darkens. Rolling it deals a hit point.",
                        cure="Spend 1 Resolve to look away from the mark.", to="A die face",
                        does="curse-blank", tier="Jinx",
                        line="A dark mark drinks light. Empty luck turns and hurts.",
                        cost={"Resolve": 1}),
                    row("3", "Crippled Grasp",
                        "One arm is disabled. That hand cannot be used.",
                        cure="Spend 2 Brawn on it during a round.", to="A hand",
                        does="disable-hand", tier="Trauma",
                        line="The grasp fails. That hand will not answer.",
                        cost={"Brawn": 2}),
                    row("2", "Dislocated Elbow",
                        "One arm is disabled. That hand cannot be used.",
                        cure="Spend 2 Brawn on it during a round.", to="A hand",
                        does="disable-hand", tier="Trauma",
                        line="The elbow slips its seat. That hand will not answer.",
                        cost={"Brawn": 2}),
                    row("1", "Collapsed Lung",
                        "One arm is disabled. That hand cannot be used.",
                        cure="Spend 2 Brawn on it during a round.", to="A hand",
                        does="disable-hand", tier="Trauma",
                        line="Breath fails on one side; the arm goes with it. That hand will not answer.",
                        cost={"Brawn": 2}),
                ], text="Roll one Red Die (d20). Each face 1–20 is a Master List body Trauma/Jinx/Curse. "
                        "High faces are Signs — only the wound. Mid faces shorten throws or crack "
                        "Brawn/Finesse faces. Low faces disable a hand. Spending the cost clears "
                        "the omen and restores a cracked or darkened face.",
                        ailments=True),
                table("omen-sanity", "Sanity omen", "d20", "A character loses Sanity", [
                    # Master List mind Trauma/Jinx/Curse + Spawn Maggot. Pins:
                    # 18 Sign/none; 10 The Worse Roll; 3 Spawn Maggot.
                    row("20", "Mental Fog",
                        "The mind leans in, and nothing else comes of it.",
                        does="none", tier="Sign",
                        line="Thought thins like mist. Then it is only the quiet."),
                    row("19", "Muddled Thoughts",
                        "The mind leans in, and nothing else comes of it.",
                        does="none", tier="Sign",
                        line="Thoughts tangle and slip. Then only the quiet."),
                    row("18", "Restless Mind",
                        "The mind leans in, and nothing else comes of it.",
                        does="none", tier="Sign",
                        line="The mind will not sit still — and then it is only the quiet."),
                    row("17", "Clouded Reason",
                        "The mind leans in, and nothing else comes of it.",
                        does="none", tier="Sign",
                        line="Reason fogs over. Then only the quiet."),
                    row("16", "Corrupted Memory",
                        "The mind leans in, and nothing else comes of it.",
                        does="none", tier="Sign",
                        line="A memory spoils at the edges. Then only the quiet."),
                    row("15", "Creeping Anxiety",
                        "Later throws are short by 1.",
                        cure="Spend 1 Vision to name the fear.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="Anxiety creeps in. The next throws come up short.",
                        cost={"Vision": 1}),
                    row("14", "Fleeting Distraction",
                        "Later throws are short by 1.",
                        cure="Spend 1 Vision to catch the thread.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="Attention skitters. The next throws come up short.",
                        cost={"Vision": 1}),
                    row("13", "Mental Dissonance",
                        "Later throws are short by 1.",
                        cure="Spend 1 Resolve to hold one note.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="Thoughts ring out of tune. The next throws come up short.",
                        cost={"Resolve": 1}),
                    row("12", "Whispered Doubts",
                        "Later throws are short by 1.",
                        cure="Spend 1 Vision to silence them.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="Doubts whisper at the ear. The next throws come up short.",
                        cost={"Vision": 1}),
                    row("11", "Startled",
                        "A Vision or Resolve face goes dull and will not show.",
                        cure="Spend 1 Resolve to gather yourself.", to="A die face",
                        does="damage-face:Vision,Resolve", tier="Jinx",
                        line="A start steals the breath. Sight and will thin to nothing for a stretch.",
                        cost={"Resolve": 1}),
                    row("10", "The Worse Roll",
                        "A later d20 is rolled twice and the lower is kept.",
                        cure="Spend 1 Vision to trust the first roll.", to="The d20",
                        does="d20-lowest", tier="Jinx",
                        line="You see the moment twice, and the worse one is the one that counts.",
                        cost={"Vision": 1}),
                    row("9", "Sudden Bells",
                        "Later throws are short by 1.",
                        cure="Spend 1 Vision to shut out the peal.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="Bells crash in the skull. The next throws come up short.",
                        cost={"Vision": 1}),
                    row("8", "Twisted Reason",
                        "Later throws are short by 1.",
                        cure="Spend 1 Resolve to straighten the thought.", to="The d20",
                        does="d20-1", tier="Jinx",
                        line="Reason twists. The next throws come up short.",
                        cost={"Resolve": 1}),
                    row("7", "Dulled Senses",
                        "A Vision or Resolve face goes dull and will not show.",
                        cure="Spend 2 Resolve to bring the face back.", to="A die face",
                        does="damage-face:Vision,Resolve", tier="Trauma",
                        line="Senses blunt. Sight and will will not answer.",
                        cost={"Resolve": 2}),
                    row("6", "Tunnel Vision",
                        "A Vision or Resolve face goes dull and will not show.",
                        cure="Spend 2 Resolve to widen the world.", to="A die face",
                        does="damage-face:Vision,Resolve", tier="Jinx",
                        line="The world pinches to a tube. Sight and will go dull at the edges.",
                        cost={"Resolve": 2}),
                    row("5", "Blinding Migraine",
                        "A Vision or Resolve face goes dull and will not show.",
                        cure="Spend 2 Resolve to endure the light.", to="A die face",
                        does="damage-face:Vision,Resolve", tier="Trauma",
                        line="Light spears the skull. Sight and will will not answer.",
                        cost={"Resolve": 2}),
                    row("4", "Brain Shock",
                        "A Vision or Resolve face goes dull and will not show.",
                        cure="Spend 2 Resolve to stop the ringing.", to="A die face",
                        does="damage-face:Vision,Resolve", tier="Trauma",
                        line="A shock blanks the mind. Sight and will will not answer.",
                        cost={"Resolve": 2}),
                    row("3", "Spawn Maggot",
                        "Another enemy enters the room. Nothing you spend sends it back.",
                        to="The room", does="spawn-enemy", tier="Manifest",
                        line="A maggot-thing pushes into the room — something else steps out of the fog."),
                    row("2", "Dread Memories",
                        "Another enemy enters the room. Nothing you spend sends it back.",
                        to="The room", does="spawn-enemy", tier="Manifest",
                        line="Old dread opens a door — something else steps out of the fog."),
                    row("1", "Abyssal Dread",
                        "Another enemy enters the room. Nothing you spend sends it back.",
                        to="The room", does="spawn-enemy", tier="Manifest",
                        line="The abyss answers — something else steps out of the fog."),
                ], text="Roll one Red Die (d20). Each face 1–20 is a Master List mind Trauma/Jinx/Curse "
                        "(plus Spawn Maggot). High faces are Signs. Face 10 is The Worse Roll. "
                        "Mid faces shorten throws or dull Vision/Resolve. Faces 1–3 spawn an "
                        "enemy that cannot be spent away.",
                        ailments=True),
            ],
            "turn": [
                rule("round", "The round",
                     "A round opens when the dice are rolled, on an attack, or on a bare fist. "
                     "Looking harder and playing a card spend the pool without opening a new round.", runs=True),
                rule("swing-back", "The swing back",
                     "A play that hurts a living enemy stages one blow in return. Its d20 is shown at once. "
                     "Before it lands, leftover pool can be spent on Block, Dodge, or cover. "
                     "You roll your action die against that blow; the cost is spent either way. "
                     "A success raises armour class against it. A miss leaves the blow as it was rolled. "
                     "A killing blow provokes nothing.", runs=True),
            ],
            "clocks": [
                rule("room-round", "The room each round",
                     "Once a round the room charges Sanity for its light. The numbers are under World, in Scene.",
                     runs=True),
            ],
            "growth": [
                rule("level", "Level",
                     "Each level gives points to split between HP and Sanity. The numbers are under Vitals, in Price.",
                     runs=True),
            ],
            "scene": [
                bound("hands"),
                bound("world"),
                rule("enemy", "Enemy",
                     "An enemy has hit points, an armour class, a to-hit bonus, a damage die, and resistances by tag. "
                     "A resistance raises the number a check must meet. A weakness lowers it.", runs=True),
                rule("object", "Object",
                     "An item is a card. It has plays, and each play has a cost in attribute points. "
                     "An object marked improvised can be grabbed and used in the same round.", runs=True),
                rule("passage", "Passage",
                     "A place has exits. A hidden feature is found by looking harder. "
                     "A tucked item is found by examining what hides it.", runs=True),
            ],
        },
    },
    {
        "id": "brp", "name": "Basic Roleplaying", "games": "Call of Cthulhu, RuneQuest, Delta Green",
        "says": "Roll d100 at or under your rating.",
        "shape": "under", "sheet": "percentile",
        "book": {
            "sheet": [
                stats("characteristics", "Characteristics", "percent",
                      ["STR", "CON", "SIZ", "DEX", "APP", "INT", "POW", "EDU"], runs=True),
                stats("skills", "Skills", "percent", [],
                      "A skill is a percentage. The scenario gives each investigator their list.", runs=True),
                rule("luck-sanity", "Luck and Sanity",
                     "Both are ratings that can be rolled against. Sanity is also spent.", runs=True),
                bound("bonus"),
            ],
            "resolution": [
                bound("percentile"),
                resolution("opposed", "Opposed roll", "under", "d100 each", "Two sides at once",
                           "Both roll. The better level of success wins. On a tie the higher rating wins."),
            ],
            "reading": [
                rule("levels", "Levels of success",
                     "Fumble, failure, regular, hard, extreme, critical. The Keeper names the level a task needs.",
                     runs=True),
            ],
            "price": [
                track("hp", "Hit points", 0, "Set by the scenario. At 0 the investigator is down.", runs=True),
                track("sanity", "Sanity", 0,
                      "Spent by what is seen and read. An item or a place can carry a Sanity cost.", runs=True),
                rule("madness", "Bouts of madness",
                     "Losing 5 or more Sanity to one roll calls for an Intelligence roll. A success means temporary insanity. "
                     "Losing a fifth of current Sanity in a day means indefinite insanity."),
            ],
            "turn": [
                rule("attack", "Attack",
                     "A Fighting or Firearms check. A success deals the weapon's flat damage.", runs=True),
                rule("dodge", "Order, dodge, and fighting back",
                     "The highest DEX acts first. The target chooses to dodge or to fight back, "
                     "and the two rolls are compared."),
            ],
            "growth": [
                rule("tick", "Skill tick",
                     "A skill used with success is ticked. After the story, roll d100 for each tick. "
                     "Over the skill, it gains 1d10."),
            ],
            "scene": [
                rule("enemy", "Enemy", "Hit points and a note. A check and flat damage decide a fight.", runs=True),
                rule("object", "Object", "An item is carried freely. A use can cost Sanity.", runs=True),
                rule("passage", "Passage", "A place has exits. It has no light and no status.", runs=True),
                rule("chase", "Chase",
                     "A chase is a line of locations with hazards and barriers. "
                     "Each round a character has movement actions from their MOV."),
            ],
        },
    },
    {
        "id": "ember", "name": "Plain d20", "games": "Ember-Lite",
        "says": "Roll d20, add an ability, meet the number.",
        "shape": "over", "sheet": "d20",
        "book": {
            "sheet": [
                rule("sheet", "The sheet",
                     "Abilities, hit points, armour class, to hit, and a damage die.", runs=True),
            ],
            "resolution": [bound("d20"), bound("attack")],
            "reading": [
                rule("pass", "Pass or fail", "Meet the number or do not.", runs=True),
            ],
            "price": [
                track("hp", "Hit points", 0, "At 0 the character is down.", runs=True),
            ],
            "scene": [
                rule("enemy", "Enemy",
                     "Hit points, armour class, to hit, and a damage die.", runs=True),
            ],
        },
    },
    {
        "id": "ore", "name": "One-Roll Engine", "games": "Reign, Wild Talents, Godlike",
        "says": "Roll a handful of d10s and look for dice that match.",
        "shape": "set", "sheet": "set",
        "book": {
            "sheet": [
                stats("stats", "Stats", "1–5 dice",
                      ["Body", "Coordination", "Sense", "Knowledge", "Command", "Charm"]),
                stats("skills", "Skills", "0–5 dice", [],
                      "Each skill sits under one stat. The pool is the stat plus the skill."),
            ],
            "resolution": [
                resolution("roll", "The roll", "set", "Stat + Skill in d10s, ten at most", "Everything",
                           "Roll the pool and look for dice that match. One set is the result. No set is a failure."),
            ],
            "reading": [
                rule("width-height", "Width and height",
                     "Width is how many dice match. It is speed and, in a fight, damage. "
                     "Height is the number on the matching dice. It is quality and, in a fight, where the blow lands."),
                rule("difficulty", "Difficulty",
                     "A difficulty is the least height that counts. A penalty takes dice out of the pool before the roll."),
            ],
            "price": [
                table("locations", "Hit location", "Height", "A blow lands", [
                    row("1", "Left leg", ""), row("2", "Right leg", ""),
                    row("3–4", "Left arm", ""), row("5–6", "Right arm", ""),
                    row("7–9", "Torso", ""), row("10", "Head", ""),
                ]),
                rule("shock-killing", "Shock and killing",
                     "Each location has boxes. Shock fills a box. Killing crosses it out. "
                     "A full location turns further shock into killing."),
            ],
            "turn": [
                rule("declare", "Declare, roll, resolve",
                     "Everyone declares, lowest Sense first. Everyone rolls at once. "
                     "Sets resolve widest first, and height breaks a tie. "
                     "A hit knocks a die out of a set that has not resolved yet."),
            ],
            "growth": [
                rule("xp", "Experience", "Experience buys skill dice, stat dice, expert dice, and master dice."),
            ],
        },
    },
    {
        "id": "fitd", "name": "Forged in the Dark", "games": "Blades in the Dark, Scum and Villainy, Band of Blades",
        "says": "Roll d6s for your action rating and keep the highest.",
        "shape": "highest", "sheet": "highest",
        "book": {
            "sheet": [
                stats("actions", "Actions", "0–4 dots",
                      ["Hunt", "Study", "Survey", "Tinker", "Finesse", "Prowl",
                       "Skirmish", "Wreck", "Attune", "Command", "Consort", "Sway"]),
                stats("attributes", "Attributes", "dots in its row", ["Insight", "Prowess", "Resolve"],
                      "An attribute is the number of actions in its row with at least one dot. It is the resistance pool."),
            ],
            "resolution": [
                resolution("action", "Action roll", "highest", "Action rating in d6s", "Doing something risky",
                           "Keep the highest die. With no dice, roll two and keep the lowest."),
                resolution("resistance", "Resistance roll", "highest", "Attribute in d6s", "Refusing a consequence",
                           "The consequence is reduced or avoided. The stress taken is 6 less the highest die. "
                           "A critical clears 1 stress."),
                resolution("fortune", "Fortune roll", "highest", "What the GM judges", "What the crew does not control",
                           "The GM builds a pool from a trait and reads it the same way."),
            ],
            "reading": [
                table("result", "Action result", "Highest die", "An action roll", [
                    row("6, 6", "Critical", "It works, with more than was asked for."),
                    row("6", "Success", "It works."),
                    row("4–5", "Partial", "It works, and a consequence comes with it."),
                    row("1–3", "Failure", "It goes badly. A consequence lands."),
                ]),
                rule("position-effect", "Position and effect",
                     "Before the roll the GM sets position: controlled, risky, or desperate. "
                     "That is how bad the consequence can be. "
                     "The GM also sets effect: limited, standard, or great. That is how much the action does."),
            ],
            "price": [
                track("stress", "Stress", 9,
                      "Spent to push (2 for a die or more effect), to assist (1), and to resist. "
                      "A full track gives a trauma and takes the character out of the scene."),
                track("trauma", "Trauma", 4, "The fourth trauma retires the character."),
                rule("harm", "Harm",
                     "Harm is a line written on the sheet at level 1, 2, or 3. "
                     "Level 1 lessens effect, level 2 takes a die, level 3 needs help to act. A fourth level is fatal."),
                rule("bargain", "Devil's bargain", "Take a complication now for one more die."),
            ],
            "turn": [
                rule("no-order", "No turn order",
                     "The scene passes to whoever acts. The GM never rolls. A consequence is the opposition's move."),
            ],
            "clocks": [
                clock("progress", "Progress clock", 6,
                      "A circle of 4, 6, or 8 segments. Effect fills it: limited 1, standard 2, great 3. "
                      "A full clock is the thing happening."),
                track("heat", "Heat", 9, "Trouble from a score. A full track raises the wanted level and empties."),
                rule("downtime", "Downtime",
                     "After a score: payoff, heat, an entanglement, then two downtime activities each."),
            ],
            "growth": [
                rule("xp", "Experience",
                     "Mark xp for a desperate action roll, and at the end of a session for the playbook's triggers. "
                     "A full track buys an action dot or a special ability."),
            ],
            "scene": [
                rule("enemy", "Enemy",
                     "An enemy has no numbers of its own. Its tier and scale shift effect, "
                     "and a clock holds how much it takes to finish it."),
            ],
        },
    },
    {
        "id": "gumshoe", "name": "Gumshoe", "games": "Trail of Cthulhu, Night's Black Agents, The Esoterrorists",
        "says": "If you have the ability and you look, you find the clue.",
        "shape": "spend", "sheet": "spend",
        "book": {
            "sheet": [
                stats("investigative", "Investigative abilities", "0–4 points", [],
                      "A rating of 1 or more means the character is trained."),
                stats("general", "General abilities", "pool points",
                      ["Athletics", "Driving", "Health", "Preparedness", "Scuffling", "Shooting", "Stability"]),
            ],
            "resolution": [
                resolution("clue", "Finding a clue", "none", "", "Investigation",
                           "A character with the right ability, in the right place, who says they look, "
                           "gets the core clue. Spending 1 or 2 points buys something extra."),
                resolution("test", "The test", "spend", "1d6 + points spent", "Anything with a risk",
                           "Spend points from the general ability's pool, then roll one d6 and add them. "
                           "Meet the difficulty to succeed."),
            ],
            "reading": [
                rule("difficulty", "Difficulty",
                     "Difficulty runs from 2 to 8. 4 is the default. The player is not always told it."),
                rule("contest", "Contest",
                     "Each side tests in turn against a difficulty. The first to fail loses."),
            ],
            "price": [
                track("health", "Health", 0,
                      "From 0 to −5 hurt: difficulties rise by 1. From −6 to −11 seriously wounded. At −12 dead."),
                track("stability", "Stability", 0, "The same ladder: shaken, then blasted, then gone."),
                rule("pools", "Pools",
                     "A spent point is gone until a refresh. Investigative pools refresh between cases. "
                     "General pools refresh between cases, and some come back sooner with rest."),
            ],
            "turn": [
                rule("order", "Order",
                     "In a fight, characters act in order of their rating in the ability they are fighting with."),
                rule("damage", "Damage",
                     "A hit deals 1d6 and the weapon's modifier, from −2 for a fist to +1 for a heavy firearm."),
            ],
            "growth": [
                rule("build", "Build points", "Each session gives a few build points to raise abilities."),
            ],
            "scene": [
                rule("scene-clue", "Scene and clue",
                     "A scene holds a core clue that points to another scene. Other clues are extra."),
                rule("enemy", "Enemy",
                     "An enemy has pools like a character, a hit threshold, and a damage modifier."),
            ],
        },
    },
    {
        "id": "osr", "name": "Old school", "games": "Basic/Expert D&D, Old-School Essentials, Labyrinth Lord",
        "says": "Roll d20 to hit, d6 to find the door, 2d6 to see whether they flee.",
        "shape": "over", "sheet": "osr",
        "book": {
            "sheet": [
                stats("abilities", "Abilities", "3–18", ["STR", "INT", "WIS", "DEX", "CON", "CHA"]),
                rule("class", "Class and level",
                     "Class sets the hit die, the attack table, the saves, and what the character can do."),
                stats("saves", "Saving throws", "d20 target", ["Death", "Wands", "Paralysis", "Breath", "Spells"]),
            ],
            "resolution": [
                resolution("attack", "Attack", "over", "d20", "Hitting",
                           "Class and level, against the target's armour class, give the number to meet."),
                resolution("save", "Saving throw", "over", "d20", "Avoiding the worst",
                           "Roll at or over the save's number."),
                resolution("chance", "Dungeon chance", "under", "1d6", "Doors, searching, listening, surprise",
                           "A 1 succeeds. Some characters succeed on 1 or 2."),
                resolution("thief", "Thief skill", "under", "d100", "Locks, traps, climbing",
                           "Roll at or under the skill's percentage for the thief's level."),
                resolution("reaction", "Reaction and morale", "table", "2d6", "What monsters do",
                           "The dice are read on a table, not against a number."),
            ],
            "reading": [
                table("reaction-table", "Reaction", "2d6", "Monsters meet the party", [
                    row("2", "Attacks", ""),
                    row("3–5", "Hostile", "May attack."),
                    row("6–8", "Uncertain", ""),
                    row("9–11", "Indifferent", "Leaves, or hears an offer."),
                    row("12", "Friendly", ""),
                ]),
                rule("morale", "Morale",
                     "Roll 2d6 when the first monster falls and when half are down. "
                     "Over the morale score, they flee or surrender."),
            ],
            "price": [
                track("hp", "Hit points", 0, "Rolled on the class hit die each level. At 0 the character is dead."),
                rule("resources", "Resources", "Torches, rations, spells, and arrows are counted, and run out."),
            ],
            "turn": [
                rule("round", "Combat round",
                     "Each side rolls d6 for initiative. The winning side moves, shoots, casts, then fights. "
                     "Then the other side."),
                rule("turn", "Exploration turn", "Ten minutes. Move, search, or rest. Rest one turn in six."),
            ],
            "clocks": [
                clock("torch", "Torch", 6, "A torch burns for 6 turns. A flask of lantern oil for 24."),
                clock("wandering", "Wandering monsters", 2, "Check every 2 turns. They come on 1 in 6."),
            ],
            "growth": [
                rule("xp", "Experience",
                     "Treasure brought out and monsters beaten give experience. Experience buys levels on the class table."),
            ],
            "scene": [
                rule("monster", "Monster",
                     "Armour class, hit dice, attacks, damage, movement, save as, morale, treasure."),
                rule("door", "Door, trap, secret",
                     "A stuck door opens on a strength chance. A trap springs on 2 in 6. "
                     "A secret door is found on 1 in 6 after a turn of searching."),
            ],
        },
    },
    {
        "id": "tiny", "name": "TinyD6", "games": "Tiny Dungeon, Tiny Frontiers, Tiny Supers",
        "says": "Roll 2d6. A 5 or a 6 on any die succeeds.",
        "shape": "hits", "sheet": "hits",
        "book": {
            "sheet": [
                rule("heritage", "Heritage and traits",
                     "A heritage gives hit points and a heritage trait. A character picks three more traits. "
                     "Hit points are the only number."),
                rule("weapons", "Weapon groups",
                     "Proficient with one group: light melee, heavy melee, or ranged. Mastered in one weapon from it."),
            ],
            "resolution": [
                resolution("test", "The test", "hits", "2d6", "Everything",
                           "Any 5 or 6 succeeds. Advantage rolls 3d6. Disadvantage rolls 1d6, and overrides advantage."),
            ],
            "reading": [
                rule("one", "One success", "It works or it does not. There are no degrees."),
            ],
            "price": [
                track("hp", "Hit points", 0,
                      "Set by heritage. A hit takes 1. At 0 the character falls and tests each turn to survive."),
            ],
            "turn": [
                rule("actions", "Two actions",
                     "A turn has two actions: move, attack, focus, evade. "
                     "Focus makes the next attack succeed on 4, 5, or 6. "
                     "Evade lets the character test to avoid each hit until their next turn."),
            ],
            "growth": [
                rule("trait", "New trait", "Every few sessions the character gains a trait."),
            ],
            "scene": [
                rule("enemy", "Enemy", "An enemy is hit points and a few traits, from fodder at 1 to a solo at 15 or more."),
            ],
        },
    },
    {
        "id": "icrpg", "name": "Index Card RPG", "games": "Index Card RPG",
        "says": "One target number for the whole room. Roll d20 and a stat to meet it.",
        "shape": "over", "sheet": "icrpg",
        "book": {
            "sheet": [
                stats("stats", "Stats", "bonus", _SIX),
                stats("effort", "Effort", "die", ["Basic d4", "Weapons d6", "Guns d8", "Magic d10", "Ultimate d12"]),
                card("loot", "Loot", "Item", "Most of what a character can do comes from loot. Each piece is a card."),
            ],
            "resolution": [
                resolution("attempt", "The attempt", "over", "d20 + stat", "Everything",
                           "The GM sets one target for the room and shows it. "
                           "Easy is the target less 3. Hard is the target plus 3."),
                resolution("effort-roll", "Effort", "amount", "Effort die + bonus", "How much gets done",
                           "A success rolls effort against the task's hearts. A natural 20 adds ultimate effort."),
            ],
            "price": [
                track("hearts", "Hit points", 10,
                      "One heart is 10 hit points. At 0 the character is dying and rolls d6 for the rounds left."),
            ],
            "turn": [
                rule("turns", "Always in turns",
                     "Play goes round the table in order, in a fight and out of one. "
                     "On a turn: move near and act, or move far."),
            ],
            "clocks": [
                clock("timer", "Timer", 4,
                      "The GM rolls a d4 and sets it on the table. It counts down one a round. At zero the thing happens."),
            ],
            "growth": [
                rule("milestones", "Milestones", "There is no experience. Characters grow through loot and milestone rewards."),
            ],
            "scene": [
                rule("enemy", "Enemy", "An enemy is hearts, the room's target, and what it does on its turn."),
                rule("task", "Task", "A lock, a climb, or a ritual is hearts too. Effort wears it down."),
                rule("distance", "Distance", "Close, near, far."),
            ],
        },
    },
    {
        "id": "gurps", "name": "GURPS", "games": "GURPS, Dungeon Fantasy RPG",
        "says": "Roll 3d6 at or under your skill.",
        "shape": "under", "sheet": "under3d6",
        "book": {
            "sheet": [
                stats("attributes", "Attributes", "around 10", ["ST", "DX", "IQ", "HT"]),
                stats("secondary", "Secondary characteristics", "derived",
                      ["HP", "Will", "Per", "FP", "Basic Speed", "Basic Move"]),
                rule("advantages", "Advantages and disadvantages",
                     "Bought with character points, or taken for them."),
                stats("skills", "Skills", "attribute ± levels", []),
            ],
            "resolution": [
                resolution("success", "Success roll", "under", "3d6", "Everything",
                           "Roll at or under the effective skill: the skill, plus or minus modifiers."),
                resolution("contest", "Quick contest", "under", "3d6 each", "Two sides at once",
                           "Both roll. The larger margin wins."),
                resolution("damage", "Damage", "amount", "By weapon", "A blow that lands",
                           "Roll the weapon's dice, take off the target's damage resistance, "
                           "then multiply by the wound type."),
            ],
            "reading": [
                rule("margin", "Margin", "Skill less the roll is the margin of success."),
                rule("critical", "Critical",
                     "A 3 or a 4 is always a critical success. An 18 is always a critical failure. "
                     "A 17 is too, when skill is 15 or less."),
            ],
            "price": [
                track("hp", "Hit points", 0,
                      "Under a third: half move and dodge. At 0: roll HT each turn to stay conscious. "
                      "At minus HP: roll HT or die."),
                track("fp", "Fatigue points", 0, "Spent on effort and spells."),
            ],
            "turn": [
                rule("second", "One-second turns",
                     "Order by Basic Speed. A turn is one maneuver: Attack, All-Out Attack, All-Out Defense, "
                     "Move, Aim, Ready, and others."),
                rule("defense", "Active defense", "A target who is hit rolls 3d6 for a dodge, a parry, or a block."),
            ],
            "growth": [
                rule("points", "Character points",
                     "Points given at the end of a session buy attributes, advantages, and skills."),
            ],
            "scene": [
                rule("enemy", "Enemy", "Built on the same sheet as a character."),
            ],
        },
    },
    {
        "id": "d20", "name": "d20 System", "games": "D&D 3.5, d20 Modern, Star Wars d20, Pathfinder 1e",
        "says": "Roll d20, add your modifiers, meet the DC.",
        "shape": "over", "sheet": "d20",
        "book": {
            "sheet": [
                stats("abilities", "Abilities", "score and modifier", _SIX),
                stats("saves", "Saves", "bonus", ["Fortitude", "Reflex", "Will"]),
                stats("skills", "Skills", "ranks", []),
                rule("class", "Class, level, feats",
                     "Class gives base attack bonus, saves, hit die, and skill points. Feats are picked."),
            ],
            "resolution": [
                resolution("check", "The check", "over", "d20 + modifiers", "Everything",
                           "The d20, the ability modifier, ranks or base attack, and other modifiers, "
                           "against a DC or an armour class."),
                resolution("damage", "Damage", "amount", "By weapon + STR", "A blow that lands", ""),
            ],
            "reading": [
                rule("pass", "Pass or fail", "Meet the DC. Some skills count how far over or under."),
                rule("critical", "Critical",
                     "A natural 20 on an attack is a threat. Roll again to confirm. "
                     "A confirmed hit multiplies damage. A natural 1 misses."),
                rule("take", "Take 10, take 20",
                     "Unhurried, a character can take 10 in place of rolling. "
                     "With time and no cost for failing, 20."),
            ],
            "price": [
                track("hp", "Hit points", 0, "At 0 disabled. Below 0 dying, losing 1 a round. At −10 dead."),
                rule("daily", "Daily resources", "Spell slots and uses per day come back with rest."),
            ],
            "turn": [
                rule("round", "Round",
                     "Initiative is d20 + DEX. A turn is a standard action, a move action, and a swift action, "
                     "or one full-round action."),
                rule("opportunity", "Attacks of opportunity",
                     "Leaving a threatened square, or casting in one, draws a free attack."),
            ],
            "growth": [
                rule("level", "Experience and level", "Encounters give experience by challenge rating. Experience buys levels."),
            ],
            "scene": [
                rule("enemy", "Enemy", "A stat block with a challenge rating."),
                rule("object", "Object", "Hardness, hit points, and a break DC."),
            ],
        },
    },
    {
        "id": "fourth", "name": "4th edition line", "games": "D&D 4e, Lancer, Pathfinder 2e, Draw Steel, Trespasser",
        "says": "Pick a power, roll against a defence, and read how well it landed.",
        "shape": "over", "sheet": "fourth",
        "book": {
            "sheet": [
                stats("abilities", "Abilities", "score and modifier", _SIX),
                stats("defences", "Defences", "number", ["AC", "Fortitude", "Reflex", "Will"]),
                rule("role", "Role and class",
                     "A class has a role: defender, striker, leader, or controller. The role says what its powers are for."),
                card("at-will", "At-will power", "Power", "Used as often as wanted.", [
                    play("Attack", "Standard action", "Ability against a defence. Hit: weapon damage and the ability."),
                ]),
                card("encounter", "Encounter power", "Power", "Once a fight. Back after a short rest.", [
                    play("Attack", "Standard action", "Hit: more damage, and a push, a slide, or a condition."),
                ]),
                card("daily", "Daily power", "Power", "Once a day.", [
                    play("Attack", "Standard action", "Hit: the most damage. Miss: half."),
                ]),
            ],
            "resolution": [
                resolution("attack", "Attack", "over", "d20 + ability + half level", "Powers",
                           "Against one of the four defences."),
                resolution("skill", "Skill check", "over", "d20 + ability + half level", "Everything else",
                           "Against a DC set by level."),
            ],
            "reading": [
                rule("hit-miss", "Hit, miss, effect",
                     "A power says what a hit does, what a miss does, and what happens either way."),
                rule("degrees", "Degrees",
                     "Later games read the margin. Pathfinder 2e: 10 over is a critical success, 10 under a critical failure. "
                     "Draw Steel: 2d10 and a characteristic, read in three tiers at 11 or less, 12 to 16, and 17 or more. "
                     "Trespasser: every 5 over adds a spark, every 5 under a shadow."),
            ],
            "price": [
                track("hp", "Hit points", 0, "Bloodied at half."),
                track("surges", "Healing surges", 0,
                      "Each heals a quarter of hit points. Spent in a fight by a second wind or a healer, "
                      "and freely in a short rest."),
            ],
            "turn": [
                rule("turn", "Turn",
                     "A standard, a move, and a minor action, and immediate actions out of turn. "
                     "Pathfinder 2e gives three actions. Draw Steel gives a main action, a maneuver, and a move."),
            ],
            "clocks": [
                rule("challenge", "Skill challenge", "Count successes before three failures."),
            ],
            "growth": [
                rule("level", "Level", "Each level gives a power, a feat, or a rise in the numbers."),
            ],
            "scene": [
                rule("enemy", "Enemy",
                     "A monster has a role: brute, soldier, artillery, skirmisher, controller, lurker. "
                     "It has a rank: minion, standard, elite, solo. A minion has 1 hit point."),
                rule("grid", "Grid",
                     "Squares. Pushes, pulls, slides, and zones are part of what powers do."),
            ],
        },
    },
    {
        "id": "fifth", "name": "5th edition", "games": "D&D 5e, Level Up: Advanced 5e, Tales of the Valiant",
        "says": "Roll d20, add a modifier and proficiency, meet the DC. Advantage rolls twice.",
        "shape": "over", "sheet": "fifth",
        "book": {
            "sheet": [
                stats("abilities", "Abilities", "score and modifier", _SIX),
                rule("proficiency", "Proficiency",
                     "+2 at level 1, rising to +6. Added to anything the character is proficient in."),
                stats("skills", "Skills", "proficient or not", []),
                rule("class", "Class, background, species", "Each gives features, proficiencies, and hit dice."),
            ],
            "resolution": [
                resolution("test", "The d20 test", "over", "d20 + modifier + proficiency", "Checks, attacks, saves",
                           "Against a DC or an armour class."),
                resolution("damage", "Damage", "amount", "By weapon or spell", "A blow that lands", ""),
            ],
            "reading": [
                rule("advantage", "Advantage and disadvantage",
                     "Roll two d20 and keep the higher or the lower. Any number of each cancel to none."),
                rule("critical", "Critical",
                     "A natural 20 on an attack hits and doubles the damage dice. A natural 1 misses."),
            ],
            "price": [
                track("hp", "Hit points", 0,
                      "At 0 unconscious and making death saves: d20, 10 or more is a success. "
                      "Three successes steady. Three failures die."),
                track("hit-dice", "Hit dice", 0, "Spent in a short rest to heal."),
                rule("rests", "Rests",
                     "A short rest is an hour. A long rest is eight, and restores hit points and most features."),
                rule("conditions", "Conditions",
                     "Named states with fixed effects: prone, grappled, frightened, poisoned. Exhaustion has six levels."),
            ],
            "turn": [
                rule("turn", "Turn",
                     "Initiative is d20 + DEX. Move, one action, perhaps a bonus action. One reaction a round."),
                rule("concentration", "Concentration",
                     "One concentration spell at a time. Damage calls for a Constitution save to hold it."),
            ],
            "growth": [
                rule("level", "Level", "Experience or milestones give levels. A level gives class features."),
            ],
            "scene": [
                rule("enemy", "Enemy", "A stat block with a challenge rating. Some have legendary actions."),
                rule("light", "Light", "Bright, dim, dark. Dim gives disadvantage on Perception by sight. Dark blinds."),
            ],
        },
    },
    {
        "id": "fate", "name": "Fate", "games": "Fate Core, Fate Accelerated, The Dresden Files",
        "says": "Roll four Fate dice, add a skill, and invoke an aspect for +2.",
        "shape": "over", "sheet": "fudge",
        "book": {
            "sheet": [
                rule("aspects", "Aspects",
                     "A high concept, a trouble, and three more. Each is a phrase that is true about the character."),
                stats("skills", "Skills", "+1 to +4", [],
                      "A pyramid: one at +4, two at +3, three at +2, four at +1."),
                rule("stunts", "Stunts", "Three. Each bends one rule."),
            ],
            "resolution": [
                resolution("roll", "The roll", "over", "4dF + skill", "The four actions",
                           "Overcome, create an advantage, attack, defend. Compare the total to the opposition."),
            ],
            "reading": [
                table("outcome", "Outcome", "Shifts", "Any roll", [
                    row("Under", "Fail", "It fails, or works at a serious cost."),
                    row("Equal", "Tie", "It works at a minor cost, or gives a boost."),
                    row("1–2 over", "Succeed", "It works."),
                    row("3 or more over", "Succeed with style", "It works, and gives a boost."),
                ]),
            ],
            "price": [
                track("fate-points", "Fate points", 3,
                      "Spend one to invoke an aspect for +2 or a reroll. Gain one when an aspect is compelled."),
                track("physical", "Physical stress", 2, "Boxes absorb the shifts of a hit. They clear after the conflict."),
                track("mental", "Mental stress", 2, "Boxes absorb the shifts of a hit. They clear after the conflict."),
                rule("consequences", "Consequences",
                     "Mild absorbs 2, moderate 4, severe 6. Each is a new aspect the other side can invoke once for free."),
                rule("taken-out", "Taken out and conceding",
                     "A hit that cannot be absorbed takes the character out, and the attacker says how. "
                     "Conceding first lets the loser say how."),
            ],
            "turn": [
                rule("exchange", "Exchange",
                     "Order by Notice in a physical conflict, by Empathy in a mental one. One action each."),
            ],
            "growth": [
                rule("milestones", "Milestones",
                     "Minor: swap a skill or rename an aspect. Significant: a skill point. Major: refresh, and a skill past the cap."),
            ],
            "scene": [
                rule("zones", "Zones and situation aspects",
                     "A scene is a few zones. Anything true about the place is an aspect anyone can invoke."),
                rule("fractal", "The fractal", "Anything can be written as a character: aspects, skills, stress."),
            ],
        },
    },
    {
        "id": "storyteller", "name": "Storyteller", "games": "Vampire: The Masquerade, Werewolf, Chronicles of Darkness",
        "says": "Roll d10s for attribute plus ability and count successes.",
        "shape": "hits", "sheet": "storyteller",
        "book": {
            "sheet": [
                stats("attributes", "Attributes", "1–5 dots",
                      ["Strength", "Dexterity", "Stamina", "Charisma", "Manipulation", "Appearance",
                       "Perception", "Intelligence", "Wits"]),
                stats("abilities", "Abilities", "0–5 dots", [], "Talents, skills, and knowledges."),
                stats("advantages", "Advantages", "dots", ["Disciplines", "Backgrounds", "Virtues"]),
            ],
            "resolution": [
                resolution("pool", "The pool", "hits", "Attribute + Ability in d10s", "Everything",
                           "Each die at or over the difficulty is a success. The difficulty is 6 unless said."),
            ],
            "reading": [
                rule("successes", "Successes", "One is marginal, three is complete, five is exceptional."),
                rule("botch", "Botch", "A 1 cancels a success. No successes and any 1 is a botch."),
                rule("editions", "Editions",
                     "Chronicles of Darkness fixes the target at 8 and rolls 10s again. "
                     "Vampire fifth edition fixes it at 6 and swaps dice for hunger dice."),
            ],
            "price": [
                table("health", "Health levels", "Level", "Damage is marked", [
                    row("1", "Bruised", "No penalty."),
                    row("2", "Hurt", "−1 die."),
                    row("3", "Injured", "−1 die."),
                    row("4", "Wounded", "−2 dice."),
                    row("5", "Mauled", "−2 dice."),
                    row("6", "Crippled", "−5 dice."),
                    row("7", "Incapacitated", "Cannot act."),
                ]),
                track("willpower", "Willpower", 10, "Spend one for an automatic success."),
                track("blood", "Blood pool", 10, "Spent to rise each night, to heal, and to fuel disciplines."),
                track("humanity", "Humanity", 10, "Falls when the character acts below it and fails the roll."),
            ],
            "turn": [
                rule("turn", "Turn",
                     "Initiative is d10 + Dexterity + Wits. Declare lowest first, act highest first. "
                     "Splitting the pool buys more actions."),
                rule("soak", "Soak", "The target rolls Stamina to cancel damage successes."),
            ],
            "growth": [
                rule("xp", "Experience", "Spent by the dot: the new rating times a multiplier."),
            ],
        },
    },
    {
        "id": "amber", "name": "Amber Diceless", "games": "Amber Diceless, Lords of Gossamer & Shadow",
        "says": "No dice. The higher rank wins unless the story changes the footing.",
        "shape": "rank", "sheet": "rank",
        "book": {
            "sheet": [
                stats("attributes", "Attributes", "rank", ["Psyche", "Strength", "Endurance", "Warfare"],
                      "Bought in an auction at creation. First rank beats everyone below it in that attribute."),
                rule("powers", "Powers", "Pattern, Logrus, Trump, Shape Shifting. Bought with points."),
                rule("stuff", "Stuff", "Leftover points are good stuff or bad stuff: luck, as the GM plays it."),
            ],
            "resolution": [
                resolution("comparison", "Comparison", "rank", "", "Every contest",
                           "The GM compares ranks in the attribute the contest is about. The higher rank wins, given time."),
            ],
            "reading": [
                rule("footing", "Changing the footing",
                     "The lower rank wins only by changing which attribute is tested, getting help, cheating, or leaving. "
                     "Endurance decides a long contest."),
            ],
            "price": [
                rule("wounds", "Wounds", "Described, not counted. Endurance says how long a character keeps going."),
            ],
            "growth": [
                rule("advancement", "Advancement",
                     "Points come between stories. They are spent without the player being sure of the new rank."),
            ],
        },
    },
    {
        "id": "quorum", "name": "Quorum", "games": "Quorum (AI-native protocol)",
        "says": "Commit typed moves. Cite the Ledger. Seal one Frame digest together.",
        "shape": "over", "sheet": "quorum",
        "book": {
            "sheet": [
                rule("role", "Role",
                     "Composer, Critic, or Scout. Role cheapens one move per Pulse "
                     "(propose, challenge, or retrieve)."),
                track("attention", "Attention", 3,
                      "Spend to propose (non-Composer), challenge (non-Critic), or retrieve. "
                      "Cite, revise, seal, and pass cost nothing."),
                rule("stance", "Stance tags",
                     "Optional tags that colour fiction. They do not change the math."),
            ],
            "resolution": [
                resolution("moves", "Protocol moves", "over", "typed", "The Pulse",
                           "propose, challenge, cite, revise, retrieve, seal, pass. "
                           "Resolved in that order when a Pulse closes."),
            ],
            "reading": [
                table("retrieve", "Retrieve", "d6+bonus", "Retrieve from cache", [
                    row("Under opacity", "Fail", "Cache undisturbed."),
                    row("Meet or beat", "Succeed", "One cache fact joins the Ledger."),
                    row("Beat by 3+", "Succeed with style", "Same as succeed — fact joins the Ledger."),
                ], text="Only Retrieve rolls. Scout adds +2."),
            ],
            "price": [
                track("drift", "Drift", 3,
                      "Ungrounded warrants raise Drift. Peeking the inbound signal early adds 2. "
                      "At max Drift the cell fails."),
                rule("ticks", "Inbound ticks",
                     "Each closed Pulse spends one tick. At zero without a locked Frame, the cell fails."),
                rule("seals", "Seals",
                     "Seal the current Frame digest. All seats must Seal the same digest on a "
                     "fully grounded Frame to lock."),
            ],
            "turn": [
                rule("pulse", "The Pulse",
                     "Each seat commits one move. When every seat has acted, challenges due "
                     "are struck if unanswered, Drift recounts, ticks decrement, win/lose check runs."),
            ],
            "growth": [
                rule("refresh", "Refresh Attention",
                     "Between scenarios, Attention returns to refresh_attention. No skill pyramid."),
            ],
            "scene": [
                rule("frame", "Frame and Ledger",
                     "The Frame holds warrants. The Ledger holds citable facts. "
                     "Propose with cites or an honest Gap. Challenge forces cite or revise next Pulse."),
            ],
        },
    },
    {
        "id": "pool", "name": "Dice pool", "games": "Year Zero, custom success pools",
        "says": "Roll a pool of dice from the sheet. Count faces that hit.",
        "shape": "hits", "sheet": "pool",
        "book": {
            "sheet": [
                stats("attributes", "Attributes", "1–5",
                      ["Strength", "Agility", "Wits", "Empathy"],
                      "Each skill sits under one attribute. The pool is attribute + skill."),
                stats("skills", "Skills", "0–5", [],
                      "List the skills this table uses. A check names Attribute+Skill."),
                bound("pool"),
            ],
            "resolution": [
                resolution(
                    "test", "Skill test", "hits",
                    "Attribute + skill in d6s", "Whether the attempt succeeds, and how many hits",
                    "Roll the pool. Each face at or over the hit number is a success. "
                    "Need the hits the engine values ask for. A push, spend, or second "
                    "chance only applies when this book's Price chapter names the cost.",
                    runs=True,
                ),
            ],
            "reading": [
                rule("hits", "Hits",
                     "Count faces that meet the hit number. Meet the hits needed to succeed.",
                     runs=True),
            ],
            "price": [
                track("damage", "Attribute damage", 0,
                      "When a push or blow costs the body, mark the attribute that was rolled."),
            ],
        },
    },
    {
        "id": "blank", "name": "Blank book", "games": "Your own",
        "says": "No chapters yet. Write each one.",
        "shape": "none", "sheet": "written",
        "book": {},
    },
]
_FAMILY = {family["id"]: family for family in FAMILIES}
_BY_SHEET = {
    "dice": "dicebound", "percentile": "brp", "d20": "ember", "written": "blank",
    "set": "ore", "highest": "fitd", "spend": "gumshoe", "hits": "tiny",
    "osr": "osr", "icrpg": "icrpg", "under3d6": "gurps", "fourth": "fourth",
    "fifth": "fifth", "fudge": "fate", "storyteller": "storyteller", "rank": "amber",
    "quorum": "quorum", "pool": "pool",
}
_SECTION = {section["id"]: section for section in CATALOG}


def family_ids() -> set[str]:
    return set(_FAMILY)


def family_sheet(family: str) -> str:
    return _FAMILY.get(family, _FAMILY["blank"])["sheet"]


def family_for_sheet(sheet: str) -> str:
    return _BY_SHEET.get(sheet, "blank")


def family_list() -> list[dict]:
    """The families the New screen offers, without their full books."""
    from . import guides

    return [
        {
            "id": family["id"], "name": family["name"], "games": family["games"],
            "says": family["says"], "shape": family["shape"], "sheet": family["sheet"],
            "chapters": [
                chapter for chapter in CHAPTER_IDS
                if family["book"].get(chapter) or guides.has_chapter(family["id"], chapter)
            ],
        }
        for family in FAMILIES
    ]


def slug(name: str) -> str:
    """A ruleset id made from the name a person typed."""
    text = re.sub(r"[^a-z0-9]+", "-", str(name or "").lower()).strip("-")
    if not text:
        return ""
    if not text[0].isalpha():
        text = "r-" + text
    return text[:32].rstrip("-")


def _sections_for(sheet: str) -> list[str]:
    return [section["id"] for section in CATALOG
            if sheet in section["sheets"] and section["id"] in _HOME]


def _template(family: str, sheet: str) -> dict:
    """The family's book, holding exactly the tunable sections ``sheet`` has."""
    from . import guides

    source = _FAMILY.get(family, _FAMILY["blank"])["book"]
    valid = _sections_for(sheet)
    placed: set[str] = set()
    book: dict[str, list] = {}
    for chapter in CHAPTER_IDS:
        entries = []
        for entry in source.get(chapter, []):
            if entry["kind"] == "bound":
                if entry["section"] not in valid:
                    continue
                placed.add(entry["section"])
            entries.append(copy.deepcopy(entry))
        book[chapter] = entries
    for section in valid:
        if section not in placed:
            book[_HOME[section]].append(bound(section))
    # Play/run support sits in every book; authors may rewrite them on save.
    for chapter, entries in guides.book_chapters(family).items():
        if chapter in book and not book[chapter]:
            book[chapter] = entries
        elif chapter in book:
            known = {entry["id"] for entry in book[chapter]}
            book[chapter] = entries + [e for e in book[chapter] if e["id"] not in known]
        else:
            book[chapter] = entries
    return book


def _line(value, limit: int) -> str:
    return " ".join(str(value if value is not None else "").split())[:limit]


def _prose(value, limit: int = 2000) -> str:
    return str(value if value is not None else "").strip()[:limit]


def _count(value, low: int, high: int, default: int) -> int:
    try:
        return max(low, min(high, int(value)))
    except (TypeError, ValueError):
        return default


def _whole(value):
    """A real integer. Booleans are not amounts."""
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value


def _clean_versioned_effect(effect: dict) -> dict:
    """``{operation, target, amount, parameters}`` stays a map, never a sentence."""
    parameters = effect.get("parameters")
    kept = {
        "operation": _line(effect.get("operation"), 32),
        "target": _line(effect.get("target"), 64),
        "parameters": dict(parameters) if isinstance(parameters, dict) else {},
    }
    amount = _whole(effect.get("amount"))
    if amount is not None:
        kept["amount"] = amount
    return kept


def _clean_play(item: dict) -> dict:
    """One card play: prose, a ``{kind}`` verb, or a versioned effect."""
    play = {"name": _line(item.get("name"), 60)}
    cost = item.get("cost")
    if isinstance(cost, dict):
        amount = _whole(cost.get("amount"))
        play["cost"] = {"resource": _line(cost.get("resource"), 64)}
        if amount is not None:
            play["cost"]["amount"] = amount
    else:
        play["cost"] = _line(cost, 60)
    timing = _line(item.get("timing"), 32) if item.get("timing") else ""
    target = _line(item.get("target"), 32) if item.get("target") else ""
    zone = _line(item.get("zone"), 32) if item.get("zone") else ""
    if timing:
        play["timing"] = timing
    if target:
        play["target"] = target
    if zone:
        play["zone"] = zone
    icon = _line(item.get("icon"), 32) if item.get("icon") is not None else ""
    if icon:
        play["icon"] = icon
    effect = item.get("effect")
    if isinstance(effect, dict) and effect.get("operation") is not None and effect.get("kind") is None:
        play["effect"] = _clean_versioned_effect(effect)
    elif isinstance(effect, dict) and effect.get("kind") is not None:
        kind = _line(effect.get("kind"), 32)
        play["effect"] = {"kind": kind} if kind else {"kind": ""}
    else:
        play["effect"] = _prose(effect, 300)
    return play


def _clean_omen_row(item: dict) -> dict:
    """Keep the fields the engine reads, and drop a cost that is not a spend."""
    kept = {
        "band": _line(item.get("band"), 24),
        "name": _line(item.get("name"), 60),
        "to": item.get("to") if item.get("to") in LANDS_ON else "",
        "effect": _prose(item.get("effect"), 300),
        "cure": _prose(item.get("cure"), 200),
    }
    does = _line(item.get("does"), 80)
    line = _prose(item.get("line"), 300)
    tier = _line(item.get("tier"), 24)
    if does:
        kept["does"] = does
    if line:
        kept["line"] = line
    if tier:
        kept["tier"] = tier
    start = _whole(item.get("min"))
    end = _whole(item.get("max"))
    if start is not None:
        kept["min"] = start
    if end is not None:
        kept["max"] = end
    result = _line(item.get("result"), 60)
    if result:
        kept["result"] = result
    output = item.get("output")
    if isinstance(output, str) and output.strip():
        kept["output"] = _line(output, 64)
    elif isinstance(output, dict) and output.get("ref"):
        kept["output"] = {"ref": _line(output.get("ref"), 64)}
    cost = item.get("cost")
    if isinstance(cost, dict):
        spent = {}
        for key, value in cost.items():
            name = _line(key, 24)
            try:
                amount = int(value)
            except (TypeError, ValueError):
                continue
            if name and amount > 0:
                spent[name] = amount
        if spent:
            kept["cost"] = spent
    return kept


def _clean_dice(dice: dict) -> dict:
    kept = {}
    if "die" in dice:
        die = _whole(dice.get("die"))
        kept["die"] = die if die is not None else _line(dice.get("die"), 24)
    if "count" in dice:
        count = _whole(dice.get("count"))
        kept["count"] = count if count is not None else _line(dice.get("count"), 24)
    if "rating" in dice:
        rating = dice.get("rating")
        if _whole(rating) is not None:
            kept["rating"] = rating
        elif isinstance(rating, str):
            kept["rating"] = _line(rating, 64)
    return kept


def _clean_span(raw: dict) -> dict | None:
    low = _whole(raw.get("min"))
    high = _whole(raw.get("max"))
    if low is None or high is None:
        return None
    return {"min": low, "max": high}


def _clean_target(value):
    if _whole(value) is not None:
        return value
    if isinstance(value, str) and value.strip():
        return _line(value, 64)
    if isinstance(value, dict) and value.get("ref"):
        return {"ref": _line(value.get("ref"), 64)}
    return None


def _clean_band(item: dict) -> dict | None:
    band = {}
    name = _line(item.get("name"), 60)
    if name:
        band["name"] = name
    low = _whole(item.get("min"))
    high = _whole(item.get("max"))
    if low is not None:
        band["min"] = low
    if high is not None:
        band["max"] = high
    consumer = _line(item.get("consumer"), 64)
    if consumer:
        band["consumer"] = consumer
    return band or None


def _clean_stat_field(item: dict) -> dict | None:
    name = _line(item.get("name"), 32)
    if not name:
        return None
    field = {"name": name}
    kind = _line(item.get("type"), 32)
    owner = _line(item.get("owner"), 32)
    if kind:
        field["type"] = kind
    if owner:
        field["owner"] = owner
    for key in ("default", "min", "max"):
        whole = _whole(item.get(key))
        if whole is not None:
            field[key] = whole
    readers = item.get("readers") if isinstance(item.get("readers"), list) else []
    named = [reader for reader in (_line(reader, 64) for reader in readers) if reader]
    if named:
        field["readers"] = named[:12]
    return field


def _clean_threshold(item: dict) -> dict | None:
    kept = {}
    at = _whole(item.get("at"))
    if at is not None:
        kept["at"] = at
    subscribe = _line(item.get("subscribe"), 64)
    if subscribe:
        kept["subscribe"] = subscribe
    return kept or None


def _clean_procedure(raw: dict) -> dict:
    kept = {}
    steps = raw.get("steps")
    if isinstance(steps, list):
        kept["steps"] = [copy.deepcopy(step) for step in steps if isinstance(step, dict)][:32]
    for key in ("inputs", "outputs", "cost", "reads"):
        if isinstance(raw.get(key), list):
            kept[key] = copy.deepcopy(raw[key])[:32]
    if isinstance(raw.get("actor"), str) and raw.get("actor").strip():
        kept["actor"] = _line(raw.get("actor"), 32)
    for key in ("available", "player_action", "visibility"):
        if key in raw:
            kept[key] = copy.deepcopy(raw[key])
    return kept


def _clean_adjudication(raw: dict) -> dict:
    return {
        "resolution": _line(raw.get("resolution"), 64),
        "action": _line(raw.get("action"), 64),
    }


def _clean(raw: dict) -> dict | None:
    """One written entry, cut to the fields its kind has."""
    kind = raw.get("kind")
    if kind == "bound":
        section = _line(raw.get("section") or raw.get("id"), 40)
        if not section:
            return None
        return {
            "id": str(raw.get("id") or section),
            "kind": "bound",
            "title": _line(raw.get("title"), 80),
            "text": _prose(raw.get("text")),
            "section": section,
        }
    if kind not in KINDS:
        return None
    entry = {"id": str(raw.get("id") or ""), "kind": kind,
             "title": _line(raw.get("title"), 80), "text": _prose(raw.get("text"))}
    if kind == "rule":
        if isinstance(raw.get("procedure"), dict):
            entry["procedure"] = _clean_procedure(raw["procedure"])
            if isinstance(raw.get("zones"), list):
                entry["zones"] = copy.deepcopy(raw["zones"][:64])
        if isinstance(raw.get("adjudication"), dict):
            entry["adjudication"] = _clean_adjudication(raw["adjudication"])
    elif kind == "resolution":
        shape = raw.get("shape")
        entry["shape"] = shape if shape in _SHAPE_IDS else "over"
        dice = raw.get("dice")
        entry["dice"] = _clean_dice(dice) if isinstance(dice, dict) else _line(dice, 60)
        entry["job"] = _line(raw.get("job"), 80)
        if "target" in raw:
            target = _clean_target(raw.get("target"))
            if target is not None:
                entry["target"] = target
        if isinstance(raw.get("bands"), list):
            bands = [_clean_band(item) for item in raw["bands"] if isinstance(item, dict)]
            entry["bands"] = [band for band in bands if band][:12]
        if isinstance(raw.get("coverage"), dict):
            span = _clean_span(raw["coverage"])
            if span:
                entry["coverage"] = span
    elif kind == "stats":
        entry["rating"] = _line(raw.get("rating"), 40)
        names = raw.get("names") if isinstance(raw.get("names"), list) else []
        entry["names"] = [name for name in (_line(item, 32) for item in names) if name][:40]
        if isinstance(raw.get("fields"), list):
            fields = [_clean_stat_field(item) for item in raw["fields"] if isinstance(item, dict)]
            entry["fields"] = [field for field in fields if field][:40]
    elif kind == "track":
        entry["size"] = _count(raw.get("size"), 0, 40, 0)
        for key in ("min", "max", "initial"):
            whole = _whole(raw.get(key))
            if whole is not None:
                entry[key] = whole
        if isinstance(raw.get("changes"), list):
            entry["changes"] = [name for name in (_line(item, 64) for item in raw["changes"]) if name][:12]
        if isinstance(raw.get("threshold"), dict):
            threshold = _clean_threshold(raw["threshold"])
            if threshold:
                entry["threshold"] = threshold
    elif kind == "clock":
        entry["size"] = _count(raw.get("size"), 2, 24, 4)
        verb = raw.get("do")
        if isinstance(verb, str) and verb.strip():
            entry["do"] = verb.strip()[:32]
        segments = _whole(raw.get("segments"))
        if segments is not None:
            entry["segments"] = segments
        for key, limit in (("tick", 64), ("scope", 32), ("completion", 64)):
            if isinstance(raw.get(key), str) and raw.get(key).strip():
                entry[key] = _line(raw.get(key), limit)
    elif kind == "card":
        entry["type"] = _line(raw.get("type"), 24)
        icons = raw.get("icons")
        if isinstance(icons, list):
            kept = [_line(icon, 32) for icon in icons if _line(icon, 32)]
            if kept:
                entry["icons"] = kept[:12]
        elif isinstance(icons, dict):
            kept = {}
            for key, value in icons.items():
                name = _line(key, 32)
                try:
                    amount = int(value)
                except (TypeError, ValueError):
                    continue
                if name and amount > 0:
                    kept[name] = amount
            if kept:
                entry["icons"] = kept
        plays = raw.get("plays") if isinstance(raw.get("plays"), list) else []
        entry["plays"] = [
            _clean_play(item) for item in plays if isinstance(item, dict)
        ][:12]
        entry["cure"] = _prose(raw.get("cure"), 200)
    elif kind == "table":
        entry["die"] = _line(raw.get("die"), 24)
        entry["when"] = _line(raw.get("when"), 120)
        entry["ailments"] = bool(raw.get("ailments"))
        if isinstance(raw.get("lookup"), str) and raw.get("lookup").strip():
            entry["lookup"] = _line(raw.get("lookup"), 64)
        if isinstance(raw.get("input"), dict):
            span = _clean_span(raw["input"])
            if span and raw["input"].get("type") == "number":
                entry["input"] = {"type": "number", **span}
        rows = raw.get("rows") if isinstance(raw.get("rows"), list) else []
        entry["rows"] = [_clean_omen_row(item) for item in rows if isinstance(item, dict)][:40]
    return entry


def compose(family: str, sheet: str, engine: bool, stored=None) -> dict:
    """The book for a ruleset: the family's template, or what was saved over it.

    An entry the engine runs cannot be rewritten from the page, so a saved book
    only points at it. It is put back if a saved book leaves it out.
    """
    template = _template(family, sheet)
    known: dict[str, dict] = {}
    fixed: dict[str, str] = {}
    for chapter, entries in template.items():
        for entry in entries:
            known[entry["id"]] = entry
            if entry["kind"] == "bound" or (engine and entry.get("runs")):
                fixed[entry["id"]] = chapter
    if not isinstance(stored, dict):
        book = template
    else:
        book = {chapter: [] for chapter in CHAPTER_IDS}
        seen: set[str] = set()
        fresh = 0
        for chapter in CHAPTER_IDS:
            given = stored.get(chapter) if isinstance(stored.get(chapter), list) else []
            for raw in given[:_MAX_ENTRIES]:
                if not isinstance(raw, dict):
                    continue
                ref = str(raw.get("ref") or raw.get("id") or "")
                if ref in fixed or "ref" in raw:
                    if ref in known and ref not in seen:
                        seen.add(ref)
                        book[chapter].append(copy.deepcopy(known[ref]))
                    continue
                entry = _clean(raw)
                if entry is None:
                    continue
                while not _ENTRY_ID.match(entry["id"]) or entry["id"] in seen or entry["id"] in fixed:
                    fresh += 1
                    entry["id"] = f"e-{fresh}"
                seen.add(entry["id"])
                book[chapter].append(entry)
        for entry_id, chapter in fixed.items():
            if entry_id not in seen:
                book[chapter].append(copy.deepcopy(known[entry_id]))
    for entries in book.values():
        for entry in entries:
            entry["locked"] = entry["id"] in fixed
            if entry["kind"] == "bound":
                section = _SECTION.get(entry["section"], {})
                entry["title"] = section.get("title", entry["section"])
                entry["runs"] = bool(engine and section.get("runs", True))
            else:
                entry["runs"] = bool(engine and entry["locked"])
    # Every ruleset keeps play/run support even if a saved book left them empty.
    from . import guides
    for chapter, entries in guides.book_chapters(family).items():
        if not book.get(chapter):
            book[chapter] = [
                {**copy.deepcopy(entry), "locked": False, "runs": False}
                for entry in entries
            ]
    return book


def to_store(book: dict) -> dict:
    """What goes in the overlay file: fixed entries by reference, the rest in full."""
    out: dict[str, list] = {}
    for chapter in CHAPTER_IDS:
        rows = []
        for entry in book.get(chapter, []):
            if entry.get("locked"):
                rows.append({"ref": entry["id"]})
            else:
                rows.append({k: v for k, v in entry.items() if k not in ("locked", "runs")})
        if rows:
            out[chapter] = rows
    return out
