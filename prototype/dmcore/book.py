"""A ruleset written as a book: chapters, and the entries on each page.

The rules editor shows a ruleset the way a rulebook is read. Eight chapters cover
what every family of tabletop game has to say: what a character is, how an
attempt is rolled, how the result is read, what it costs, who acts, what else is
counting, how a character grows, and what a room is made of.

A book is written down. It is not an engine. An entry the engine runs for a
built-in ruleset is fixed here and marked ``runs``; its numbers live in the
profile's ``rules`` and are edited through a ``bound`` entry. Everything else is
the author's text, stored as given.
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
    "dice": "sheet", "bonus": "sheet",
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


def row(band, name, effect, cure="", to=""):
    return {"band": band, "name": name, "to": to, "effect": effect, "cure": cure}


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
                    row("16–20", "", "No effect beyond the hit points lost."),
                    row("", "Dislocated Shoulder", "One arm is disabled. That hand cannot be used.",
                        cure="Spend 2 Brawn on it during a round.", to="A hand"),
                    row("", "", "Later d20 rolls are reduced.", to="The d20"),
                    row("", "", "A Brawn or Finesse face is damaged.", to="A die face"),
                    row("", "", "A blank face becomes a damage face. Rolling it deals hit points again.",
                        to="A die face"),
                ], text="Each result is an ailment. It stays in play as a card until it is cured, "
                        "by an item or by a spend.", ailments=True),
                table("omen-sanity", "Sanity omen", "d20", "A character loses Sanity", [
                    row("", "", "Another enemy enters the room.", to="The room"),
                    row("", "", "A later d20 is rolled more than once and the lowest is kept.", to="The d20"),
                    row("", "", "A Vision or Resolve face is damaged.", to="A die face"),
                ], text="Each result is an ailment. It stays in play as a card until it is cured, "
                        "by an item or by a spend.", ailments=True),
            ],
            "turn": [
                rule("round", "The round",
                     "A round opens when the dice are rolled, on an attack, or on a bare fist. "
                     "Looking harder and playing a card spend the pool without opening a new round.", runs=True),
                rule("swing-back", "The swing back",
                     "A play that hurts a living enemy stages one blow in return. Its d20 is shown at once. "
                     "Before it lands, leftover pool can be spent on Block, Dodge, or cover, "
                     "each raising armour class against that one blow. A killing blow provokes nothing.", runs=True),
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
        "shape": "set", "sheet": "written",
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
        "shape": "highest", "sheet": "written",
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
        "shape": "spend", "sheet": "written",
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
        "shape": "over", "sheet": "written",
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
        "shape": "hits", "sheet": "written",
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
        "shape": "over", "sheet": "written",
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
        "shape": "under", "sheet": "written",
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
        "shape": "over", "sheet": "written",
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
        "shape": "over", "sheet": "written",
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
        "shape": "over", "sheet": "written",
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
        "shape": "over", "sheet": "written",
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
        "shape": "hits", "sheet": "written",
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
        "shape": "rank", "sheet": "written",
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
        "id": "blank", "name": "Blank book", "games": "Your own",
        "says": "No chapters yet. Write each one.",
        "shape": "none", "sheet": "written",
        "book": {},
    },
]
_FAMILY = {family["id"]: family for family in FAMILIES}
_BY_SHEET = {"dice": "dicebound", "percentile": "brp", "d20": "ember", "written": "blank"}
_SECTION = {section["id"]: section for section in CATALOG}


def family_ids() -> set[str]:
    return set(_FAMILY)


def family_sheet(family: str) -> str:
    return _FAMILY.get(family, _FAMILY["blank"])["sheet"]


def family_for_sheet(sheet: str) -> str:
    return _BY_SHEET.get(sheet, "blank")


def family_list() -> list[dict]:
    """The families the New screen offers, without their full books."""
    return [
        {
            "id": family["id"], "name": family["name"], "games": family["games"],
            "says": family["says"], "shape": family["shape"], "sheet": family["sheet"],
            "chapters": [chapter for chapter in CHAPTER_IDS if family["book"].get(chapter)],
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


def _clean(raw: dict) -> dict | None:
    """One written entry, cut to the fields its kind has."""
    kind = raw.get("kind")
    if kind not in KINDS or kind == "bound":
        return None
    entry = {"id": str(raw.get("id") or ""), "kind": kind,
             "title": _line(raw.get("title"), 80), "text": _prose(raw.get("text"))}
    if kind == "resolution":
        shape = raw.get("shape")
        entry["shape"] = shape if shape in _SHAPE_IDS else "over"
        entry["dice"] = _line(raw.get("dice"), 60)
        entry["job"] = _line(raw.get("job"), 80)
    elif kind == "stats":
        entry["rating"] = _line(raw.get("rating"), 40)
        names = raw.get("names") if isinstance(raw.get("names"), list) else []
        entry["names"] = [name for name in (_line(item, 32) for item in names) if name][:40]
    elif kind == "track":
        entry["size"] = _count(raw.get("size"), 0, 40, 0)
    elif kind == "clock":
        entry["size"] = _count(raw.get("size"), 2, 24, 4)
    elif kind == "card":
        entry["type"] = _line(raw.get("type"), 24)
        plays = raw.get("plays") if isinstance(raw.get("plays"), list) else []
        entry["plays"] = [
            {"name": _line(item.get("name"), 60), "cost": _line(item.get("cost"), 60),
             "effect": _prose(item.get("effect"), 300)}
            for item in plays if isinstance(item, dict)
        ][:12]
        entry["cure"] = _prose(raw.get("cure"), 200)
    elif kind == "table":
        entry["die"] = _line(raw.get("die"), 24)
        entry["when"] = _line(raw.get("when"), 120)
        entry["ailments"] = bool(raw.get("ailments"))
        rows = raw.get("rows") if isinstance(raw.get("rows"), list) else []
        entry["rows"] = [
            {"band": _line(item.get("band"), 24), "name": _line(item.get("name"), 60),
             "to": item.get("to") if item.get("to") in LANDS_ON else "",
             "effect": _prose(item.get("effect"), 300), "cure": _prose(item.get("cure"), 200)}
            for item in rows if isinstance(item, dict)
        ][:40]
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
