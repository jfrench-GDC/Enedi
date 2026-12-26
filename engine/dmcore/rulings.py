"""The numbers and switches each resolution model actually runs.

Dicebound, Call of Cthulhu, and Ember Lite are three models: a dice pool, a
percentile roll, and a d20 check. A ruleset tunes that model. The engine reads
the saved numbers; the defaults are the values the procedures already used.
"""
from __future__ import annotations

import copy
import re

# Named die types on the desk: sides, how many, keep rule, and chrome.
# ``pattern`` is a look hint (gold / obsidian / blood / bone / solid); fill/rim/ink are the paint.
_DIE_KIND = {
    "label": "Die",
    "sides": 20,
    "count": 1,
    "keep": "all",  # all | highest | lowest
    "fill": "#c4922e",
    "rim": "#6d4c14",
    "ink": "#1a1206",
    "rim_width": 2,
    "pattern": "solid",
}

_DIE_KINDS = {
    "player": {
        **_DIE_KIND,
        "label": "Action Die",
        "fill": "#c4922e",
        "rim": "#6d4c14",
        "ink": "#1a1206",
        "rim_width": 2,
        "pattern": "gold",
    },
    "enemy": {
        **_DIE_KIND,
        "label": "Enemy Die",
        "fill": "#121218",
        "rim": "#a0121c",
        "ink": "#f0c8c4",
        "rim_width": 3,
        "pattern": "obsidian",
    },
    "boss": {
        **_DIE_KIND,
        "label": "Boss Die",
        "count": 2,
        "keep": "highest",
        "fill": "#0c0c10",
        "rim": "#e0a33a",
        "ink": "#f6e2a8",
        "rim_width": 4,
        "pattern": "obsidian",
    },
    "omen": {
        **_DIE_KIND,
        "label": "Red Die",
        "fill": "#c23a2e",
        "rim": "#5a1210",
        "ink": "#2a0c0a",
        "rim_width": 2,
        "pattern": "blood",
    },
    "pool": {
        **_DIE_KIND,
        "label": "Pool Die",
        "sides": 4,
        "fill": "#f4ecdd",
        "rim": "#1a1410",
        "ink": "#1a1206",
        "rim_width": 2,
        "pattern": "bone",
    },
}

# Dicebound verb phases (D-033). ``noncombat`` verbs are refused while the actor
# is in combat; ``combat`` and ``either`` verbs are never refused by the lock.
# Keys are engine method names (the session action ``type`` aliases are in
# ``VERB_ALIASES``). Authored per system here and per scenario via ``verb_phase``.
VERB_PHASES = ("combat", "noncombat", "either")
VERB_ALIASES = {"study": "study_mark", "recall": "recall_mark", "resolve": "resolve_pending"}
_VERB_PHASE = {
    "strike": "combat", "use_ability": "combat", "improvise": "combat",
    "react": "combat", "resolve_pending": "combat",
    "equip": "combat", "unequip": "combat",
    "roll_round": "either", "glance": "either", "look": "either", "examine": "either",
    "read": "noncombat", "study_mark": "noncombat", "recall_mark": "noncombat",
    "talk": "noncombat", "take": "noncombat",
}
VERB_PHASE_VERBS = frozenset(_VERB_PHASE)

# The most counter actions a round may allow (Studio's number box stops here too).
REACTIONS_PER_ROUND_MAX = 9


def normalize_verb_phase(table) -> dict:
    """Keep only ``verb -> combat|noncombat|either`` rows; aliases fold to method names."""
    out: dict = {}
    if not isinstance(table, dict):
        return out
    for key, value in table.items():
        verb = str(key or "").strip()
        verb = VERB_ALIASES.get(verb, verb)
        phase = str(value or "").strip().lower()
        if verb and phase in VERB_PHASES:
            out[verb] = phase
    return out


_DICE = {
    # Dock / D-028 shape: 4×d4, face_cap 1, Insight (alias Resolve) — matches
    # nightmare_dicebound example dice so forge and play share one book.
    "die_count": 4,
    "die_sides": 4,
    "face_cap": 1,
    "point_budget": 10,
    "prof_cap": 3,
    "prof_divisor": 2,
    "attributes": ["Brawn", "Finesse", "Vision", "Insight"],
    "hand_slots": 2,
    "ready_after_rounds": 1,
    "improvised": True,
    "improvised_uses": 1,
    "reactions": True,
    "reactions_per_round": 1,
    "failed_counter_resolves": True,
    "fist_cost": 1,
    "fist_attributes": ["Brawn", "Finesse"],
    "recall_cost": {"Insight": 1},
    "bargain_npc": "the-curio-shop-keeper",
    "bargain_item": "red-seal-scrap",
    "bargain_die": "ember",
    "bargain_seed": 3,
    "bargain_facts": ["quilp-bargain", "quilp-third-die"],
    "bargain_objective": "Quilp's Bargain",
    "bargain_text": (
        "Quilp takes the wax scrap with both hands and laughs too long. "
        "Another die settles into your palm — blank faces waiting. "
        "He presses a few points of fate into the grain. Spend them wisely."
    ),
    "fist_damage": 1,
    "fist_to_hit": 0,
    "fist_crit": False,
    "crit_natural": 20,
    "fumble_natural": 1,
    "crit_multiplier": 2,
    "starting_vitals": 25,
    "vitals_per_level": 5,
    "min_hp": 1,
    "min_sanity": 1,
    "sanity": True,
    "conditions": True,
    "env_severity": {"pitch": 3, "darkness": 2, "fog": 1, "dim": 0},
    "env_vision": {"pitch": 3, "darkness": 2, "fog": 1, "dim": 0, "lit": 0},
    "env_sanity": {"pitch": -3, "darkness": -2, "fog": -1, "dim": 0, "lit": 0},
    "lit_entry_heal": 1,
    "verb_phase": dict(_VERB_PHASE),
    "die_kinds": copy.deepcopy(_DIE_KINDS),
    "labels": {
        "pool": "Pool",
        "round": "Roll the round",
        "look": "Look harder",
        "strike": "Bare fist",
        "hands": "Hands",
        "improvised": "Within reach",
        "sanity": "Sanity",
        # D-038: the lines a failed or spent reaction shows. {action} is the
        # reaction's name in lower case ("block", "dodge", "cover").
        "reaction_failed": "You failed to {action} — the blow lands.",
        "reaction_spent": "You have already reacted this round.",
    },
}

_PERCENTILE = {
    "hard_divisor": 2,
    "extreme_divisor": 5,
    "critical_roll": 1,
    "fumble_roll": 100,
    "fumble_from": 96,
    "fumble_below": 50,
    "damage_bonus": [
        [2, 64, "-2", -2],
        [65, 84, "-1", -1],
        [85, 124, "0", 0],
        [125, 164, "1d4", 1],
        [165, 204, "1d6", 2],
        [205, 284, "2d6", 3],
        [285, 364, "3d6", 4],
        [365, 444, "4d6", 5],
    ],
    "sanity": True,
    "conditions": True,
    "labels": {"sanity": "Sanity", "luck": "Luck", "look": "Search"},
}

_D20 = {
    "die": "1d20",
    "dc_easy": 10,
    "dc_medium": 15,
    "dc_hard": 20,
    "crit_natural": 20,
    "fumble_natural": 1,
    "crit_multiplier": 2,
    "abilities": ["STR", "DEX", "WIS", "INT", "CHA"],
    "sanity": False,
    "conditions": True,
    "labels": {"look": "Search"},
}

_SET = {
    "pool_cap": 10, "difficulty_default": 0,
    "attributes": ["Body", "Coordination", "Sense", "Knowledge", "Command", "Charm"],
    "sanity": False, "conditions": True,
    "labels": {"look": "Sense", "pool": "Dice pool"},
}
_HIGHEST = {
    "stress_max": 9, "trauma_max": 4,
    "attributes": [
        "Hunt", "Study", "Survey", "Tinker", "Finesse", "Prowl",
        "Skirmish", "Wreck", "Attune", "Command", "Consort", "Sway",
    ],
    "sanity": False, "conditions": True,
    "labels": {"look": "Survey", "sanity": "Stress", "round": "Action roll"},
}
_SPEND = {
    "default_difficulty": 4, "die": "1d6",
    "attributes": [
        "Athletics", "Driving", "Health", "Preparedness",
        "Scuffling", "Shooting", "Stability",
    ],
    "sanity": True, "conditions": True, "hand_slots": 1,
    "labels": {"look": "Investigate", "sanity": "Stability", "hands": "Pools"},
}
_HITS = {
    "dice": 2, "success_on": 5, "focus_on": 4,
    "sanity": False, "conditions": True,
    "labels": {"look": "Test", "round": "Test"},
}
_OSR = {
    "die": "1d20", "chance_die": "1d6", "chance_success": 1,
    "abilities": ["STR", "INT", "WIS", "DEX", "CON", "CHA"],
    "sanity": False, "conditions": True,
    "labels": {"look": "Search"},
}
_ICRPG = {
    "die": "1d20", "target_default": 12, "easy_mod": -3, "hard_mod": 3,
    "abilities": ["STR", "DEX", "CON", "INT", "WIS", "CHA"],
    "sanity": False, "conditions": True,
    "labels": {"look": "Attempt", "round": "Attempt"},
}
_UNDER3D6 = {
    "dice": 3, "die": "3d6",
    "attributes": ["ST", "DX", "IQ", "HT"],
    "sanity": False, "conditions": True,
    "labels": {"look": "Sense roll"},
}
_FOURTH = {
    "die": "1d20", "degrees": False,
    "abilities": ["STR", "DEX", "CON", "INT", "WIS", "CHA"],
    "sanity": False, "conditions": True,
    "labels": {"look": "Perception", "round": "Power"},
}
_FIFTH = {
    "die": "1d20", "dc_easy": 10, "dc_medium": 15, "dc_hard": 20,
    "crit_natural": 20, "fumble_natural": 1,
    "abilities": ["STR", "DEX", "CON", "INT", "WIS", "CHA"],
    "sanity": False, "conditions": True,
    "labels": {"look": "Perception"},
}
_FUDGE = {
    "dice": 4, "refresh": 3,
    "sanity": False, "conditions": True, "hand_slots": 1,
    "labels": {"look": "Notice", "hands": "Fate points", "pool": "Fate points"},
}
_STORYTELLER_ATTRIBUTES = [
    "Strength", "Dexterity", "Stamina", "Charisma", "Manipulation",
    "Appearance", "Perception", "Intelligence", "Wits",
]
_STORYTELLER_ABILITIES = [
    "Alertness", "Athletics", "Awareness", "Brawl", "Empathy", "Expression",
    "Intimidation", "Leadership", "Streetwise", "Subterfuge",
    "Animal Ken", "Crafts", "Drive", "Etiquette", "Firearms", "Larceny",
    "Melee", "Performance", "Stealth", "Survival",
    "Academics", "Computer", "Finance", "Investigation", "Law", "Medicine",
    "Occult", "Politics", "Science", "Technology",
]
_STORYTELLER_DISCIPLINES = [
    "Animalism", "Auspex", "Celerity", "Chimerstry", "Dementation", "Dominate",
    "Fortitude", "Necromancy", "Obfuscate", "Obtenebration", "Potence", "Presence",
    "Protean", "Quietus", "Serpentis", "Thaumaturgy", "Vicissitude",
]
_STORYTELLER_BACKGROUNDS = [
    "Allies", "Alternate Identity", "Contacts", "Domain", "Fame", "Generation",
    "Herd", "Influence", "Mentor", "Resources", "Retainers", "Status",
]
_STORYTELLER_VIRTUES = ["Conscience", "Self-Control", "Courage"]
# [level, die penalty, name, unused]. -99 or the name Incapacitated: cannot act.
_STORYTELLER_HEALTH = [
    [1, 0, "Bruised", 0],
    [2, -1, "Hurt", 0],
    [3, -1, "Injured", 0],
    [4, -2, "Wounded", 0],
    [5, -2, "Mauled", 0],
    [6, -5, "Crippled", 0],
    [7, -99, "Incapacitated", 0],
]
_STORYTELLER = {
    "difficulty": 6,
    "again": 0,
    "ones_cancel": True,
    "botch": True,
    "marginal_at": 1,
    "complete_at": 3,
    "exceptional_at": 5,
    "attributes": list(_STORYTELLER_ATTRIBUTES),
    "abilities": list(_STORYTELLER_ABILITIES),
    "disciplines": list(_STORYTELLER_DISCIPLINES),
    "backgrounds": list(_STORYTELLER_BACKGROUNDS),
    "virtues": list(_STORYTELLER_VIRTUES),
    "humanity_from": ["Conscience", "Self-Control"],
    "willpower_from": ["Courage"],
    "willpower_gain": 1,
    "health": [list(row) for row in _STORYTELLER_HEALTH],
    "soak": "Stamina",
    "attack_attribute": "Strength",
    "attack_ability": "Brawl",
    "initiative": ["Dexterity", "Wits"],
    "sanity": False,
    "conditions": True,
    "labels": {"look": "Perception", "pool": "Dice pool"},
}
_RANK = {
    "attributes": ["Psyche", "Strength", "Endurance", "Warfare"],
    "sanity": False, "conditions": False,
    "labels": {"look": "Psyche", "round": "Compare"},
}
# Authored pool: any custom ruleset can turn this on and roll without a builtin family fork.
_POOL = {
    "die_sides": 6,
    "success_on": 6,
    "need": 1,
    "read": "count",
    "attributes": ["Strength", "Agility", "Wits", "Empathy"],
    "skills": [],
    "sanity": False,
    "conditions": True,
    "labels": {"look": "Scout", "pool": "Dice pool", "round": "Push"},
}

# ``written`` remains for blank custom books with no numbers yet.
DEFAULTS = {
    "dice": _DICE, "percentile": _PERCENTILE, "d20": _D20, "written": {},
    "set": _SET, "highest": _HIGHEST, "spend": _SPEND, "hits": _HITS,
    "osr": _OSR, "icrpg": _ICRPG, "under3d6": _UNDER3D6,
    "fourth": _FOURTH, "fifth": _FIFTH, "fudge": _FUDGE,
    "storyteller": _STORYTELLER, "rank": _RANK, "pool": _POOL,
}

_ALL_SHEETS = [
    "dice", "percentile", "d20", "set", "highest", "spend", "hits",
    "osr", "icrpg", "under3d6", "fourth", "fifth", "fudge",
    "storyteller", "rank", "pool",
]

# What the rules page shows. ``sentence`` is the rule, with field values filled in.
CATALOG = [
    {
        "id": "dice",
        "title": "Dice mechanics",
        "sheets": ["dice"],
        "sentence": "A character carries {die_count} dice with {die_sides} faces. A face holds at most {face_cap} points. The dice total {point_budget} points. Proficiency is the count of unlocked faces that show that attribute. One face counts once.",
        "fields": [
            {"key": "die_count", "label": "Dice", "kind": "int"},
            {"key": "die_sides", "label": "Faces", "kind": "int"},
            {"key": "face_cap", "label": "Points on a face", "kind": "int"},
            {"key": "point_budget", "label": "Point budget", "kind": "int"},
            {"key": "prof_divisor", "label": "Proficiency divisor", "kind": "int"},
            {"key": "prof_cap", "label": "Proficiency cap", "kind": "int"},
            {"key": "attributes", "label": "Attributes", "kind": "lines"},
        ],
    },
    {
        "id": "combat_lock",
        "title": "Combat lock",
        "sheets": ["dice"],
        "sentence": "While a foe is on the actor, a verb tagged noncombat is refused. Combat and either verbs stay open. A scenario can retag a verb.",
        "fields": [
            {"key": "verb_phase", "label": "Verb phases", "kind": "verb_phase"},
        ],
    },
    {
        "id": "reaction_limit",
        "title": "Counter actions",
        "sheets": ["dice"],
        "sentence": "Counter actions the player may try each round, across every blow that round: {reactions_per_round}. A counter that fails does not retry: the hit lands. Once the round's tries are spent, block, dodge and cover are refused until the next round. A failed counter lands its blow automatically: {failed_counter_resolves}.",
        "fields": [
            {"key": "reactions_per_round", "label": "Counter actions per round", "kind": "int"},
            {"key": "failed_counter_resolves", "label": "A failed counter lands the blow at once", "kind": "bool"},
        ],
    },
    {
        "id": "die_looks",
        "title": "Die looks",
        "sheets": ["dice"],
        "sentence": "Named die types paint the desk: player action, enemy counter, boss pair, omen Red Die, and the pool. Each kind sets sides, count, keep rule, colours, rim width, and pattern.",
        "fields": [
            {"key": "die_kinds", "label": "Die kinds", "kind": "die_kinds"},
        ],
    },
    {
        "id": "hands",
        "title": "Hands",
        "sheets": ["dice"],
        "sentence": "{hand_slots} hands. A readied item becomes active after {ready_after_rounds} round. An improvised object has {improvised_uses} use and breaks when that reaches zero.",
        "fields": [
            {"key": "hand_slots", "label": "Hands", "kind": "int"},
            {"key": "ready_after_rounds", "label": "Rounds until active", "kind": "int"},
            {"key": "improvised", "label": "Improvised objects", "kind": "bool"},
            {"key": "improvised_uses", "label": "Uses", "kind": "int"},
            {"key": "reactions", "label": "Reaction cards", "kind": "bool"},
        ],
    },
    {
        "id": "fist",
        "title": "Bare fist",
        "sheets": ["dice"],
        "sentence": "Spend {fist_cost} of {fist_attributes}. Roll 1d20 + {fist_to_hit} against AC. A hit deals {fist_damage}. A natural 20 doubles that damage only when critical is on.",
        "fields": [
            {"key": "fist_cost", "label": "Cost", "kind": "int"},
            {"key": "fist_attributes", "label": "Attributes", "kind": "lines"},
            {"key": "fist_to_hit", "label": "To hit", "kind": "int"},
            {"key": "fist_damage", "label": "Damage", "kind": "int"},
            {"key": "fist_crit", "label": "Critical", "kind": "bool"},
            {"key": "recall_cost", "label": "Recall cost", "kind": "map"},
            {"key": "bargain_npc", "label": "Bargain keeper", "kind": "text"},
            {"key": "bargain_item", "label": "Bargain offering", "kind": "text"},
            {"key": "bargain_die", "label": "Bargain die", "kind": "text"},
            {"key": "bargain_seed", "label": "Bargain seed", "kind": "int"},
            {"key": "bargain_facts", "label": "Bargain facts", "kind": "lines"},
            {"key": "bargain_objective", "label": "Bargain aim", "kind": "text"},
            {"key": "bargain_text", "label": "Bargain line", "kind": "text"},
        ],
    },
    {
        "id": "attack",
        "title": "Attack",
        "sheets": ["dice", "d20"],
        "sentence": "A natural {fumble_natural} misses. A natural {crit_natural} hits and multiplies damage by {crit_multiplier}. Any other roll hits when the total meets AC.",
        "fields": [
            {"key": "fumble_natural", "label": "Fumble", "kind": "int"},
            {"key": "crit_natural", "label": "Critical", "kind": "int"},
            {"key": "crit_multiplier", "label": "Critical multiplier", "kind": "int"},
        ],
    },
    {
        "id": "attack_fifth",
        "title": "Attack",
        "sheets": ["fifth"],
        "sentence": "A natural {fumble_natural} misses. A natural {crit_natural} is a critical hit.",
        "fields": [
            {"key": "fumble_natural", "label": "Fumble", "kind": "int"},
            {"key": "crit_natural", "label": "Critical", "kind": "int"},
        ],
    },
    {
        "id": "vitals",
        "title": "Vitals",
        "sheets": ["dice"],
        "sentence": "Level 1 splits {starting_vitals} points between HP and Sanity. Each level adds {vitals_per_level}. HP and Sanity each stay at least {min_hp}. At 0 Body or 0 Sanity the player dies.",
        "fields": [
            {"key": "starting_vitals", "label": "Level 1 budget", "kind": "int"},
            {"key": "vitals_per_level", "label": "Per level", "kind": "int"},
            {"key": "min_hp", "label": "Minimum HP", "kind": "int"},
            {"key": "min_sanity", "label": "Minimum Sanity", "kind": "int"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "world",
        "title": "World",
        "sheets": ["dice"],
        "sentence": "Every place has a Light: pitch -3, darkness -2, fog -1, dim 0, lit +1. Weather such as fog layers on top (darkness under fog is -3, pitch black) and smothers daylight. Each burning light in your hands adds its value (lantern +2 and candle +1 make +3); of the lights burning in the room only the strongest adds; a light in your pack or put out adds nothing. You can put a light out; lighting it again needs matches or tinder you carry, or another flame burning in your hand or the room. Below dim, the place raises the Vision difficulty and drains Sanity each round; -3 or lower plays as pitch black. Carried light lifts a place no higher than dim. A lit room heals {lit_entry_heal} Sanity on entry.",
        "fields": [
            {"key": "env_severity", "label": "Severity", "kind": "map"},
            {"key": "env_vision", "label": "Vision shift", "kind": "map"},
            {"key": "env_sanity", "label": "Sanity per round", "kind": "map"},
            {"key": "lit_entry_heal", "label": "Lit room heal", "kind": "int"},
        ],
    },
    {
        "id": "percentile",
        "title": "Percentile check",
        "sheets": ["percentile"],
        "sentence": "Roll 1–100. {critical_roll} is a critical. At or under the rating is a success, at or under the rating divided by {hard_divisor} is hard, and divided by {extreme_divisor} is extreme. {fumble_roll} is a fumble. A rating under {fumble_below} also fumbles from {fumble_from}. A bonus die keeps the lower tens digit. A penalty die keeps the higher one.",
        "fields": [
            {"key": "critical_roll", "label": "Critical", "kind": "int"},
            {"key": "hard_divisor", "label": "Hard divisor", "kind": "int"},
            {"key": "extreme_divisor", "label": "Extreme divisor", "kind": "int"},
            {"key": "fumble_roll", "label": "Fumble", "kind": "int"},
            {"key": "fumble_from", "label": "Fumble from", "kind": "int"},
            {"key": "fumble_below", "label": "When the rating is under", "kind": "int"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "bonus",
        "title": "Damage bonus",
        "sheets": ["percentile"],
        # Stored and shown. ``Engine.attack`` does not apply the bands yet.
        "runs": False,
        "sentence": "Strength plus Size picks a damage bonus and a build from the bands below.",
        "fields": [
            {"key": "damage_bonus", "label": "Bands", "kind": "bands"},
        ],
    },
    {
        "id": "d20",
        "title": "Ability check",
        "sheets": ["d20", "fifth"],
        "sentence": "Roll {die} and add the ability. Easy is {dc_easy}, medium is {dc_medium}, hard is {dc_hard}.",
        "fields": [
            {"key": "die", "label": "Die", "kind": "text"},
            {"key": "dc_easy", "label": "Easy", "kind": "int"},
            {"key": "dc_medium", "label": "Medium", "kind": "int"},
            {"key": "dc_hard", "label": "Hard", "kind": "int"},
            {"key": "abilities", "label": "Abilities", "kind": "lines"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "fourth",
        "title": "Power check",
        "sheets": ["fourth"],
        "sentence": "Roll {die} and add the ability. Degree-of-success banding is {degrees}.",
        "fields": [
            {"key": "die", "label": "Die", "kind": "text"},
            {"key": "degrees", "label": "Degrees of success", "kind": "bool"},
            {"key": "abilities", "label": "Abilities", "kind": "lines"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "osr",
        "title": "Old-school check",
        "sheets": ["osr"],
        "sentence": "Roll {die} for ability checks. A {chance_die} chance succeeds on {chance_success} or lower.",
        "fields": [
            {"key": "die", "label": "Check die", "kind": "text"},
            {"key": "chance_die", "label": "Chance die", "kind": "text"},
            {"key": "chance_success", "label": "Chance succeeds on", "kind": "int"},
            {"key": "abilities", "label": "Abilities", "kind": "lines"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "icrpg",
        "title": "Target check",
        "sheets": ["icrpg"],
        "sentence": "Roll {die} against target {target_default}. Easy lowers the target by {easy_mod}; hard raises it by {hard_mod}.",
        "fields": [
            {"key": "die", "label": "Die", "kind": "text"},
            {"key": "target_default", "label": "Default target", "kind": "int"},
            {"key": "easy_mod", "label": "Easy modifier", "kind": "int"},
            {"key": "hard_mod", "label": "Hard modifier", "kind": "int"},
            {"key": "abilities", "label": "Abilities", "kind": "lines"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "under3d6",
        "title": "Roll under",
        "sheets": ["under3d6"],
        "sentence": "Roll {die} ({dice} dice) under the attribute.",
        "fields": [
            {"key": "die", "label": "Dice expression", "kind": "text"},
            {"key": "dice", "label": "Dice count", "kind": "int"},
            {"key": "attributes", "label": "Attributes", "kind": "lines"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "set",
        "title": "One-roll sets",
        "sheets": ["set"],
        "sentence": "Build a pool up to {pool_cap} dice. Default difficulty is {difficulty_default}. Matching sets read width and height.",
        "fields": [
            {"key": "pool_cap", "label": "Pool cap", "kind": "int"},
            {"key": "difficulty_default", "label": "Default difficulty", "kind": "int"},
            {"key": "attributes", "label": "Attributes", "kind": "lines"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "highest",
        "title": "Action roll",
        "sheets": ["highest"],
        "sentence": "Roll action dice and keep the highest. Stress tops out at {stress_max}; trauma at {trauma_max}.",
        "fields": [
            {"key": "stress_max", "label": "Max stress", "kind": "int"},
            {"key": "trauma_max", "label": "Max trauma", "kind": "int"},
            {"key": "attributes", "label": "Actions", "kind": "lines"},
            {"key": "sanity", "label": "Use stress as sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "spend",
        "title": "Spend pools",
        "sheets": ["spend"],
        "sentence": "Spend from ability pools. General tests roll {die} against difficulty {default_difficulty}. {hand_slots} pool track sits on the table.",
        "fields": [
            {"key": "die", "label": "Die", "kind": "text"},
            {"key": "default_difficulty", "label": "Default difficulty", "kind": "int"},
            {"key": "hand_slots", "label": "Pool tracks", "kind": "int"},
            {"key": "attributes", "label": "Abilities", "kind": "lines"},
            {"key": "sanity", "label": "Sanity / Stability", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "hits",
        "title": "Hit dice",
        "sheets": ["hits"],
        "sentence": "Roll {dice} dice. A face of {success_on}+ succeeds; {focus_on}+ can focus.",
        "fields": [
            {"key": "dice", "label": "Dice", "kind": "int"},
            {"key": "success_on", "label": "Success on", "kind": "int"},
            {"key": "focus_on", "label": "Focus on", "kind": "int"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "fudge",
        "title": "Fate dice",
        "sheets": ["fudge"],
        "sentence": "Roll {dice} Fate dice. Fate points refresh to {refresh}. The table keeps {hand_slots} point track.",
        "fields": [
            {"key": "dice", "label": "Fate dice", "kind": "int"},
            {"key": "refresh", "label": "Refresh", "kind": "int"},
            {"key": "hand_slots", "label": "Point tracks", "kind": "int"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "storyteller",
        "title": "The pool",
        "sheets": ["storyteller"],
        "sentence": "Roll Attribute + Ability in d10s. A face of {difficulty}+ is a success. Again {again} (0 is off) explodes. Ones cancel when that switch is on, and a cancelled roll with a 1 is a botch. {marginal_at} is marginal, {complete_at} is complete, {exceptional_at} is exceptional.",
        "fields": [
            {"key": "difficulty", "label": "Difficulty", "kind": "int"},
            {"key": "again", "label": "Again (0 off)", "kind": "int"},
            {"key": "ones_cancel", "label": "Ones cancel a success", "kind": "bool"},
            {"key": "botch", "label": "Botch when none remain", "kind": "bool"},
            {"key": "marginal_at", "label": "Marginal at", "kind": "int"},
            {"key": "complete_at", "label": "Complete at", "kind": "int"},
            {"key": "exceptional_at", "label": "Exceptional at", "kind": "int"},
            {"key": "attributes", "label": "Attributes", "kind": "lines"},
            {"key": "abilities", "label": "Abilities", "kind": "lines"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "storyteller_sheet",
        "title": "Sheet lists",
        "sheets": ["storyteller"],
        "sentence": "Character creation, the sheet, and kit checks offer these names and no others.",
        "fields": [
            {"key": "disciplines", "label": "Disciplines", "kind": "lines"},
            {"key": "backgrounds", "label": "Backgrounds", "kind": "lines"},
            {"key": "virtues", "label": "Virtues", "kind": "lines"},
            {"key": "humanity_from", "label": "Humanity is the sum of", "kind": "lines"},
            {"key": "willpower_from", "label": "Willpower is the sum of", "kind": "lines"},
        ],
    },
    {
        "id": "storyteller_health",
        "title": "Health",
        "sheets": ["storyteller"],
        "sentence": "The deepest marked level sets the die penalty before the pool is rolled. Incapacitated cannot act.",
        "fields": [
            {"key": "health", "label": "Health levels", "kind": "levels"},
        ],
    },
    {
        "id": "storyteller_will",
        "title": "Willpower",
        "sheets": ["storyteller"],
        "sentence": "Spending a point adds {willpower_gain} automatic success to the roll that is already in front of you.",
        "fields": [
            {"key": "willpower_gain", "label": "Successes per point", "kind": "int"},
        ],
    },
    {
        "id": "storyteller_fight",
        "title": "Attack and soak",
        "sheets": ["storyteller"],
        "sentence": "A blow rolls {attack_attribute} + {attack_ability} in d10s at the pool's difficulty. The target rolls {soak} and cancels successes. What remains is damage. Kit enemies offer a dice pool and a soak, not armor class.",
        "fields": [
            {"key": "attack_attribute", "label": "Attack attribute", "kind": "attr"},
            {"key": "attack_ability", "label": "Attack ability", "kind": "ability"},
            {"key": "soak", "label": "Soak with", "kind": "attr"},
        ],
    },
    {
        "id": "storyteller_initiative",
        "title": "Initiative",
        "sheets": ["storyteller"],
        "sentence": "Initiative is 1d10 plus these ratings.",
        "fields": [
            {"key": "initiative", "label": "Added to the d10", "kind": "lines"},
        ],
    },
    {
        "id": "pool",
        "title": "Authored pool",
        "sheets": ["pool"],
        "sentence": "Roll attribute + skill in d{die_sides}. Faces of {success_on}+ count. Need {need} hit(s). Read as {read}.",
        "fields": [
            {"key": "die_sides", "label": "Die sides", "kind": "int"},
            {"key": "success_on", "label": "Hit on", "kind": "int"},
            {"key": "need", "label": "Hits needed", "kind": "int"},
            {"key": "read", "label": "Read (count / any / highest)", "kind": "text"},
            {"key": "attributes", "label": "Attributes", "kind": "lines"},
            {"key": "skills", "label": "Skills", "kind": "lines"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "rank",
        "title": "Ranked compare",
        "sheets": ["rank"],
        "sentence": "No dice — compare ranked attributes directly.",
        "fields": [
            {"key": "attributes", "label": "Attributes", "kind": "lines"},
            {"key": "sanity", "label": "Sanity", "kind": "bool"},
            {"key": "conditions", "label": "Conditions", "kind": "bool"},
        ],
    },
    {
        "id": "sheet",
        "title": "Character sheet",
        "sheets": list(_ALL_SHEETS),
        "sentence": "",
        "fields": [],
    },
    {
        "id": "words",
        "title": "Words",
        "sheets": list(_ALL_SHEETS),
        "sentence": "The words on the table's controls.",
        "fields": [
            {"key": "labels", "label": "Labels", "kind": "map"},
        ],
    },
]

_SHEET_SENTENCE = {
    "dice": "The sheet shows the dice pool, the attributes, and the points left this round.",
    "percentile": "The sheet shows characteristics, skills, Luck, and Sanity as percentages.",
    "d20": "The sheet shows the abilities and a d20 check.",
    "set": "The sheet shows stats and skills as dice, and reads matching sets.",
    "highest": "The sheet shows action ratings, stress, harm, and trauma.",
    "spend": "The sheet shows investigative ratings and general ability pools.",
    "hits": "The sheet shows traits and hit points; tests succeed on 5 or 6.",
    "osr": "The sheet shows abilities, class, level, and saving throws.",
    "icrpg": "The sheet shows stats, effort dice, hearts, and loot cards.",
    "under3d6": "The sheet shows attributes, secondary characteristics, and skills.",
    "fourth": "The sheet shows abilities, defences, and at-will / encounter / daily powers.",
    "fifth": "The sheet shows abilities, proficiency, skills, and class features.",
    "fudge": "The sheet shows aspects, a skill pyramid, stunts, and fate points.",
    "storyteller": "The sheet shows attributes, abilities, and advantages as dots.",
    "rank": "The sheet shows ranked attributes and powers — no dice.",
    "pool": "The sheet shows attributes and skills; checks roll a pool and count hits.",
}


def sheet_sentence(sheet: str) -> str:
    return _SHEET_SENTENCE.get(sheet, _SHEET_SENTENCE["d20"])


def merge_rules(sheet: str, posted) -> dict:
    """Defaults for ``sheet``, with a saved overlay coerced onto the same keys."""
    base = copy.deepcopy(DEFAULTS[sheet] if sheet in DEFAULTS else DEFAULTS["d20"])
    if not isinstance(posted, dict):
        return base
    for key, sample in base.items():
        if key not in posted:
            continue
        base[key] = _coerce(sample, posted[key])
    if isinstance(base.get("verb_phase"), dict):
        merged = dict(_VERB_PHASE)
        merged.update(normalize_verb_phase(base["verb_phase"]))
        base["verb_phase"] = merged
    if "reactions_per_round" in base:
        base["reactions_per_round"] = max(1, min(REACTIONS_PER_ROUND_MAX,
                                                 int(base["reactions_per_round"])))
    if sheet == "written" and isinstance(posted, dict):
        for key, value in posted.items():
            if key not in base and _author_value(value):
                base[key] = copy.deepcopy(value)
    return base


def _author_value(value) -> bool:
    """A number, switch, list, die, or table an author added on a new ruleset."""
    if isinstance(value, bool) or isinstance(value, int):
        return True
    if isinstance(value, list) and all(isinstance(item, str) for item in value):
        return True
    if isinstance(value, str) and value[:1].isdigit() and "d" in value:
        count, _, sides = value.partition("d")
        return count.isdigit() and sides.isdigit() and int(count) >= 1 and int(sides) >= 2
    if isinstance(value, dict) and value and all(
        isinstance(item, int) and not isinstance(item, bool) for item in value.values()
    ):
        return True
    return False


def catalog_for(sheet: str) -> list[dict]:
    rows = []
    for section in CATALOG:
        if sheet not in section["sheets"]:
            continue
        item = {
            "id": section["id"],
            "title": section["title"],
            "sentence": sheet_sentence(sheet) if section["id"] == "sheet" else section["sentence"],
            "fields": section["fields"],
            "runs": bool(section.get("runs", True)),
        }
        rows.append(item)
    return rows


_FIELD_KINDS = frozenset({
    "int", "bool", "lines", "map", "text", "bands", "levels", "attr", "ability",
    "verb_phase", "die_kinds",
})


def _field_index(sheet: str) -> dict:
    index = {}
    for section in catalog_for(sheet):
        for field in section["fields"]:
            index[field["key"]] = field
    return index


def _section_id(text: str, used: set) -> str:
    raw = re.sub(r"[^a-z0-9]+", "-", str(text or "").strip().lower()).strip("-")[:32] or "group"
    sid = raw
    n = 2
    while sid in used:
        sid = f"{raw[:28]}-{n}"
        n += 1
    used.add(sid)
    return sid


def normalize_ruling_sections(posted, sheet: str) -> list[dict]:
    """An author's grouping of engine values. The values themselves stay in ``rules``.

    The sheet catalog is the guide a ruleset starts from. Once an author renames a
    group, rewrites its line, or moves a value, that grouping is what the page shows.
    """
    if not isinstance(posted, list):
        raise ValueError("Engine value groups must be a list.")
    known = _field_index(sheet)
    used: set[str] = set()
    seen: set[str] = set()
    out = []
    for raw in posted:
        if not isinstance(raw, dict):
            continue
        title = str(raw.get("title") or "").strip()[:80]
        if not title:
            continue
        sid = _section_id(str(raw.get("id") or title), used)
        sentence = str(raw.get("sentence") or "").strip()[:500]
        fields = []
        for field in raw.get("fields") or []:
            if not isinstance(field, dict):
                continue
            key = str(field.get("key") or "").strip()[:64]
            if not key or key == "procedures" or key in seen:
                continue
            sample = known.get(key)
            kind = sample["kind"] if sample else str(field.get("kind") or "text")
            if kind not in _FIELD_KINDS:
                kind = "text"
            label = str(field.get("label") or (sample or {}).get("label") or key).strip()[:80]
            seen.add(key)
            fields.append({"key": key, "label": label or key, "kind": kind})
        out.append({
            "id": sid,
            "title": title,
            "sentence": sentence,
            "fields": fields,
            "runs": bool(raw.get("runs", True)),
        })
    if not out:
        raise ValueError("Keep at least one engine value group.")
    return out


def _coerce(sample, value):
    if isinstance(sample, bool):
        return bool(value)
    if isinstance(sample, int) and not isinstance(sample, bool):
        try:
            return int(value)
        except (TypeError, ValueError):
            return sample
    if isinstance(sample, float):
        try:
            return float(value)
        except (TypeError, ValueError):
            return sample
    if isinstance(sample, str):
        return str(value if value is not None else "")[:500]
    if isinstance(sample, list) and sample and isinstance(sample[0], list):
        rows = []
        for row in value if isinstance(value, list) else []:
            if not isinstance(row, (list, tuple)) or len(row) < 4:
                continue
            try:
                rows.append([int(row[0]), int(row[1]), str(row[2])[:24], int(row[3])])
            except (TypeError, ValueError):
                continue
        return rows or copy.deepcopy(sample)
    if isinstance(sample, list):
        if not isinstance(value, list):
            return list(sample)
        return [str(item).strip()[:40] for item in value if str(item).strip()][:64] or list(sample)
    if isinstance(sample, dict):
        if not isinstance(value, dict):
            return copy.deepcopy(sample)
        sample_vals = list(sample.values())
        # Nested map of objects (die_kinds): deep-merge each named kind.
        if sample_vals and isinstance(sample_vals[0], dict):
            template = sample_vals[0]
            out = copy.deepcopy(sample)
            for key, item in value.items():
                name = str(key).strip()[:32]
                if not name or not isinstance(item, dict):
                    continue
                base = copy.deepcopy(out.get(name) or template)
                for field, raw in item.items():
                    field_name = str(field).strip()[:32]
                    if not field_name:
                        continue
                    if field_name in base:
                        base[field_name] = _coerce(base[field_name], raw)
                    elif isinstance(raw, (str, int, float, bool)):
                        # Allow a new colour/label field on a custom kind.
                        base[field_name] = raw if not isinstance(raw, str) else raw[:80]
                out[name] = base
            return out
        out = {}
        for key, item in value.items():
            name = str(key).strip()[:32]
            if not name:
                continue
            if isinstance(sample.get(name, next(iter(sample.values()), 0)), int):
                try:
                    out[name] = int(item)
                except (TypeError, ValueError):
                    continue
            else:
                out[name] = str(item)[:80]
        return out or dict(sample)
    return sample


def die_kind(rules: dict | None, name: str) -> dict:
    """One named die look from a rules profile, with defaults filled in."""
    kinds = (rules or {}).get("die_kinds") if isinstance(rules, dict) else None
    row = kinds.get(name) if isinstance(kinds, dict) else None
    base = copy.deepcopy(_DIE_KINDS.get(name) or _DIE_KIND)
    if isinstance(row, dict):
        for key, sample in list(base.items()):
            if key in row:
                base[key] = _coerce(sample, row[key])
        for key, value in row.items():
            if key not in base and isinstance(value, (str, int, float, bool)):
                base[key] = value if not isinstance(value, str) else value[:80]
    return base
