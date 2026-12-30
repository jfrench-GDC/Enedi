"""Ruleset profiles: the small contract shared by the UI, the GM, and the engine.

The engine runs more than one game system. Rather than let the phone grow a
branch per ruleset (``if CoC … else …``), the server publishes a *profile*: the
capabilities this ruleset has and the labels its table uses. The UI renders from
those capabilities, and shared components — dialogue bubbles, item callouts — sit
above them and never change.

A profile is descriptive, not authoritative. The engine still validates every
action; a profile only tells the interface which controls to offer. Edits from
the rules editor are stored as JSON overlays and merged here on every read.
"""
from __future__ import annotations

import copy
import hashlib
import json
import os
import re
import tempfile
from contextlib import contextmanager
from pathlib import Path
from typing import Any

from . import book as books
from . import paths
from . import kit as kits
from . import kernels
from . import verbs
from . import world as worlds
from .filelock import exclusive
from .rulings import catalog_for, merge_rules


def _assist_gate(kind: str, ops) -> dict | None:
    try:
        import enedi_core
    except ImportError:
        return None
    call = getattr(enedi_core, "assist_call", None)
    if not callable(call):
        return None
    return json.loads(call(json.dumps({"op": "gate_ops", "kind": kind, "ops": ops or []})))

# Every profile has the same keys, so the client can read them without guessing.
# ``sheet`` picks the character block: a dice-bound pool, a percentile sheet, or
# the simple d20 attributes of Ember-Lite.
_JOURNAL_SECTIONS = ("scenario", "locations", "evidence", "enemies", "gear", "help")

_BASE = {
    "pool": False,
    "hands": False,
    "improvised": False,
    "reactions": False,
    "sanity": True,
    "conditions": True,
    "attributes": [],
    "labels": {},
    "voice": "",
    "art": "",
    "wait": {},
    "notes": "",
    # Shop attribution. Separate roles become filter pills later.
    "credit": {
        "designer": "",
        "author": "",
        "publisher": "",
        "developer": "",
    },
    # Full investigative Trace by default; Quorum-like families narrow this.
    "journal": list(_JOURNAL_SECTIONS),
    # Reusable content templates (items, NPCs, enemies, puzzles, tokens).
    "kit": kits.empty_kit(),
    # Climates, surfaces, clock types / triggers / ops (entity-attached clocks).
    "world": worlds.empty_world(),
}

# Player wait-pill lines while the table resolves. Keys match client kinds /
# intent buckets. Profiles overlay flavor; the rules editor can rewrite them.
_WAIT_KEYS = (
    "idle", "scene", "look", "move", "talk", "take", "examine", "strike",
    "equip", "stow", "cure", "resolve", "use", "react", "improvise",
    "steal", "listen",
)

_WAIT_PLAIN = {
    "idle": "The moment holds.",
    "scene": "You hold still.",
    "look": "You look around, inspecting everything in sight.",
    "move": "You move on.",
    "talk": "You speak, waiting on an answer.",
    "take": "You reach for it.",
    "examine": "You lean closer, reading what remains.",
    "strike": "You wind up for the blow.",
    "equip": "You settle the grip.",
    "stow": "You stow it from hand.",
    "cure": "You steady yourself.",
    "resolve": "You take the blow.",
    "use": "You set yourself to it.",
    "react": "You answer the blow.",
    "improvise": "You force the moment.",
    "steal": "Quick hands.",
    "listen": "You wait, listening.",
}

_WAIT_FOG = {
    **_WAIT_PLAIN,
    "idle": "The fog holds.",
    "scene": "You hold still as the fog shifts.",
    "move": "You walk into the fog.",
    "steal": "Quick hands in the fog.",
    "cure": "You steady, spending the omen.",
}

_WAIT_QUORUM = {
    **_WAIT_PLAIN,
    "idle": "The Pulse holds.",
    "scene": "You hold the channel open.",
    "look": "You sense the station.",
    "move": "You shift on the Relay.",
    "talk": "You send, waiting on reply.",
    "take": "You reach for the warrant.",
    "examine": "You read the Ledger closer.",
    "strike": "You prepare the challenge.",
    "equip": "You set your Attention.",
    "stow": "You clear the hand.",
    "cure": "You steady your Attention.",
    "resolve": "You take the Drift.",
    "use": "You set yourself to the move.",
    "react": "You answer the Pulse.",
    "improvise": "You force the Frame.",
    "steal": "Quick hands on the channel.",
    "listen": "You wait on the residual.",
}

_WAIT_LATTICE = {
    **_WAIT_PLAIN,
    "idle": "The Lattice holds.",
    "scene": "You hold the membrane open.",
    "look": "You sense the cell.",
    "move": "You shift through context.",
    "talk": "You send, waiting on reply.",
    "take": "You reach for the Hook.",
    "examine": "You read the Trace closer.",
    "strike": "You prepare the overwrite.",
    "equip": "You set a Token.",
    "stow": "You clear the hand.",
    "cure": "You steady your Bindings.",
    "resolve": "You take the Drift.",
    "use": "You set yourself to the act.",
    "react": "You answer the contest.",
    "improvise": "You force the Frame.",
    "steal": "Quick hands on the membrane.",
    "listen": "You wait on the Trace.",
}


def _wait(pack=None):
    """Full wait map: plain defaults, then a flavor pack."""
    out = dict(_WAIT_PLAIN)
    if isinstance(pack, dict):
        for key, text in pack.items():
            name = str(key).strip()
            if name in _WAIT_KEYS and str(text).strip():
                out[name] = str(text).strip()[:160]
    return out


def _rail(play="Play", you="You", pack="Pack", journal="Journal", hands=None):
    """Desk RHSP tab labels. ``hands`` None hides that tab unless ``hands`` cap is on."""
    return {"play": play, "you": you, "pack": pack, "journal": journal, "hands": hands}


def _journal(*parts):
    """Ordered, de-duped journal panes. Falls back to scenario + help."""
    allowed = set(_JOURNAL_SECTIONS)
    out = []
    src = parts if parts else _JOURNAL_SECTIONS
    for part in src:
        name = str(part or "").strip()
        if name in allowed and name not in out:
            out.append(name)
    return out or ["scenario", "help"]


def _cover_art(value):
    """Studio cover ref as ``owner.yaml|file.jpg``, or empty for the default plate."""
    text = str(value or "").strip()
    if not text:
        return ""
    if len(text) > 240 or "|" not in text:
        return ""
    owner, name = text.split("|", 1)
    owner, name = owner.strip(), name.strip()
    if not owner or not name or "/" in name or "\\" in name or "|" in name:
        return ""
    return f"{owner}|{name}"


def _credit(*, designer="", author="", publisher="", developer=""):
    """Shop roles kept separate so the UI can render filterable pills."""
    return {
        "designer": str(designer or "").strip()[:80],
        "author": str(author or "").strip()[:80],
        "publisher": str(publisher or "").strip()[:80],
        "developer": str(developer or "").strip()[:80],
    }


def _normalize_credit(value, *, default_developer=""):
    """Accept a role dict, a legacy string, or nothing."""
    if isinstance(value, dict):
        return _credit(
            designer=value.get("designer") or "",
            author=value.get("author") or "",
            publisher=value.get("publisher") or "",
            developer=value.get("developer") or default_developer,
        )
    text = str(value or "").strip()
    if not text:
        return _credit(developer=default_developer) if default_developer else _credit()
    # Legacy "Designer · Publisher" strings → designer + publisher.
    if " · " in text:
        left, right = text.split(" · ", 1)
        return _credit(designer=left, publisher=right, developer=default_developer)
    return _credit(designer=text, developer=default_developer)


PROFILES = {
    "dicebound": {
        **_BASE,
        "check_program": "addition",
        "id": "dicebound",
        "name": "Dicebound",
        "family": "dicebound",
        "sheet": "dice",
        "starter_party": [
            {
                "id": "pc",
                "name": "Investigator",
                "kind": "pc",
                "hp": 12,
                "sanity": 13,
                "dice": [
                    {"id": "iron", "faces": [{"Brawn": 1}, {"Brawn": 1}, {"Finesse": 1}, {}]},
                    {"id": "glass", "faces": [{"Finesse": 1}, {"Vision": 1}, {}, {}]},
                    {"id": "bone", "faces": [{"Vision": 1}, {"Insight": 1}, {}, {}]},
                    {"id": "ash", "faces": [{"Insight": 1}, {"Brawn": 1}, {}, {}]},
                ],
            }
        ],
        "credit": _credit(
            designer="Justin French & James Buckle",
            author="Justin French & James Buckle",
            developer="Enedi",
        ),
        "pool": True,
        "hands": True,
        "improvised": True,
        "reactions": True,
        "attributes": ["Brawn", "Finesse", "Vision", "Insight"],
        "voice": (
            "Victorian gothic horror: fog, salt, plague dread. Second person as you. "
            "Vivid and paced for reading aloud."
        ),
        "wait": dict(_WAIT_FOG),
        "labels": {
            "pool": "Pool",
            "round": "Roll the round",
            "look": "Look harder",
            "strike": "Bare fist",
            "hands": "Hands",
            "improvised": "Within reach",
            "sanity": "Sanity",
            "create_title": "Bind your Dice",
            "create_body": "Body and Sanity",
            "create_body_lead": "Twenty-five points, split between HP and Sanity. You choose the balance.",
            "create_dice": "Four dice",
            "create_dice_lead": "Ten points across four d4s. One icon per face — mix stats. Icons are the points.",
            "create_commit": "Bind",
            "create_skip": "Take the example dice",
        },
        "rail": _rail(hands="Hands"),
        "world": worlds.dicebound_world(),
        "kit": {
            "items": {
                "fishers-knife": {
                    "name": "Fisher's Knife",
                    "kind": "weapon",
                    "notes": "On the skiffman's belt. He has not offered it.",
                    "abilities": [
                        {
                            "name": "quick_slash",
                            "cost": {"Finesse": 1},
                            "effect": {"damage": "1d4"},
                        },
                        {
                            "name": "hard_stab",
                            "cost": {"Brawn": 1, "Finesse": 1},
                            "check": {"ability": "Finesse", "dc": 14, "partial": 2, "tag": "cut"},
                            "effect": {
                                "damage": "1d6+1",
                                "status": "Bleeding",
                                "status_rounds": 2,
                            },
                            "partial_effect": {"damage": "1d4"},
                        },
                    ],
                },
                "dock-lantern": {
                    "name": "Dock Lantern",
                    "kind": "tool",
                    "light": 2,
                    "notes": "Still burning, set on the barrel.",
                    "abilities": [
                        {
                            "name": "decipher",
                            "cost": {"Vision": 1},
                            "check": {
                                "ability": "Vision",
                                "dc": 12,
                                "partial": 3,
                                "tag": "perception",
                            },
                            "effect": {"sanity": 1},
                            "fail_effect": {"sanity": -1},
                        },
                    ],
                },
            },
            "enemies": {
                "fog-maggot": {
                    "name": "Fog Maggot",
                    "hp": 6,
                    "ac": 12,
                    "to_hit": 3,
                    "damage": "1d4",
                    "tier": "minion",
                    "resist": {"cut": 1},
                    "vuln": {"fire": 1},
                    "notes": "Soft body; hard to see in the fog.",
                },
                "sealed-abomata": {
                    "name": "The Sealed Abomata",
                    "hp": 22,
                    "ac": 14,
                    "to_hit": 2,
                    "damage": "1d8",
                    "tier": "boss",
                    "body_shot": "glance",
                    "resist": {"cut": 2, "smash": 2},
                    "vuln": {"pierce": 1},
                    "journal": "A sealed plate of wet iron and meat. It rolls 2d20 keep-highest.",
                    "attack_table": [
                        {
                            "band": "2-12",
                            "name": "Crushing Bulk",
                            "damage": "1d6",
                            "line": "The Abomata's bulk rolls through you.",
                        },
                        {
                            "band": "13-22",
                            "name": "Bell-Tongue Lash",
                            "damage": "1d8",
                            "line": "The tongue of the dead bell snaps out.",
                        },
                        {
                            "band": "23-32",
                            "name": "Seal-Scream",
                            "damage": "1d10",
                            "sanity": -1,
                            "line": "The seal on its chest screams.",
                        },
                        {
                            "band": "33-40",
                            "name": "Red Tide",
                            "damage": "2d6",
                            "line": "Red fog tears open.",
                        },
                    ],
                    "weak_points": [
                        {
                            "id": "cracked-seal",
                            "name": "cracked seal",
                            "hint": "A hairline fracture on the sealed plate — pierce there.",
                            "ac_mod": -13,
                            "damage_bonus": 21,
                            "vuln": {"pierce": 2},
                        },
                        {
                            "id": "bell-eye",
                            "name": "bell's eye",
                            "hint": "Deep in the bell-cage, a wet eye watches.",
                            "ac_mod": -2,
                            "vuln": {"pierce": 1},
                            "on_hit": {"status": "Confused"},
                        },
                    ],
                },
            },
            "faces": {
                "items": {
                    "id": "items",
                    "kind": "items",
                    "label": "Item card",
                    "w": 240,
                    "h": 336,
                    "slots": [
                        {"id": "kicker", "label": "Kind", "bind": "kind", "x": 0.08, "y": 0.04, "w": 0.5, "h": 0.05},
                        {"id": "title", "label": "Title", "bind": "name", "x": 0.08, "y": 0.10, "w": 0.84, "h": 0.08},
                        {"id": "art", "label": "Art", "bind": "art", "x": 0.08, "y": 0.19, "w": 0.84, "h": 0.28},
                        {"id": "abilities", "label": "Abilities", "bind": "abilities", "x": 0.08, "y": 0.49, "w": 0.84, "h": 0.22},
                        {"id": "body", "label": "Notes", "bind": "notes", "x": 0.08, "y": 0.72, "w": 0.84, "h": 0.18},
                        {"id": "footer", "label": "Id", "bind": "id", "x": 0.08, "y": 0.92, "w": 0.4, "h": 0.04},
                    ],
                },
                "enemies": {
                    "id": "enemies",
                    "kind": "enemies",
                    "label": "Enemy card",
                    "w": 260,
                    "h": 380,
                    "slots": [
                        {"id": "tier", "label": "Tier", "bind": "tier", "x": 0.08, "y": 0.03, "w": 0.4, "h": 0.045},
                        {"id": "title", "label": "Title", "bind": "name", "x": 0.08, "y": 0.08, "w": 0.84, "h": 0.07},
                        {"id": "art", "label": "Art", "bind": "art", "x": 0.08, "y": 0.16, "w": 0.84, "h": 0.22},
                        {"id": "stats", "label": "Stats", "bind": "stats", "x": 0.08, "y": 0.40, "w": 0.84, "h": 0.08},
                        {"id": "resist", "label": "Resist", "bind": "resist", "x": 0.08, "y": 0.50, "w": 0.40, "h": 0.08},
                        {"id": "vuln", "label": "Vuln", "bind": "vuln", "x": 0.52, "y": 0.50, "w": 0.40, "h": 0.08},
                        {"id": "attacks", "label": "Attacks", "bind": "attack_table", "x": 0.08, "y": 0.60, "w": 0.84, "h": 0.16},
                        {"id": "marks", "label": "Marks", "bind": "weak_points", "x": 0.08, "y": 0.78, "w": 0.84, "h": 0.12},
                        {"id": "footer", "label": "Id", "bind": "id", "x": 0.08, "y": 0.92, "w": 0.4, "h": 0.045},
                    ],
                },
            },
        },
    },
    "coc7": {
        **_BASE,
        "check_program": "digits",
        "action_programs": {
            "defence": "brp_defence",
            "damage_bonus": "brp_damage_bonus",
            "insanity": "brp_insanity",
            "skill_tick": "brp_skill_tick",
            "chase": "brp_chase",
        },
        "id": "coc7",
        "name": "Call of Cthulhu",
        "family": "brp",
        "sheet": "percentile",
        "credit": _credit(designer="Sandy Petersen", publisher="Chaosium", developer="Enedi"),
        "attributes": ["STR", "CON", "SIZ", "DEX", "APP", "INT", "POW", "EDU"],
        "labels": {
            "sanity": "Sanity",
            "luck": "Luck",
            "look": "Search",
        },
        "rail": _rail(play="Play", you="Investigator", pack="Kit", journal="Notes"),
    },
    "brp": {
        **_BASE,
        "check_program": "digits",
        "action_programs": {
            "defence": "brp_defence",
            "damage_bonus": "brp_damage_bonus",
            "insanity": "brp_insanity",
            "skill_tick": "brp_skill_tick",
            "chase": "brp_chase",
        },
        "id": "brp",
        "name": "Basic Roleplaying",
        "family": "brp",
        "sheet": "percentile",
        "credit": _credit(designer="Greg Stafford & Lynn Willis", publisher="Chaosium", developer="Enedi"),
        "attributes": ["STR", "CON", "SIZ", "DEX", "APP", "INT", "POW", "EDU"],
        "labels": {"sanity": "Sanity", "luck": "Luck", "look": "Search"},
        "rail": _rail(you="Adventurer", pack="Gear", journal="Journal"),
    },
    "ember-lite": {
        **_BASE,
        "check_program": "addition",
        "id": "ember-lite",
        "name": "Ember-Lite",
        "family": "ember",
        "sheet": "d20",
        # Engine mapping only — not an Enedi original design (Dicebound is).
        "credit": _credit(developer="Enedi"),
        "sanity": False,
        "attributes": ["STR", "DEX", "WIS", "INT", "CHA"],
        "labels": {"look": "Search"},
        "rail": _rail(),
        # Example of ruleset-defined libraries beyond the built-in five.
        "kit": {
            "kinds": [
                {"id": "items", "label": "Items", "editor": "items", "builtin": True},
                {"id": "npcs", "label": "NPCs", "editor": "npcs", "builtin": True},
                {"id": "enemies", "label": "Enemies", "editor": "enemies", "builtin": True},
                {"id": "puzzles", "label": "Puzzles", "editor": "puzzles", "builtin": True},
                {"id": "tokens", "label": "Tokens", "editor": "tokens", "builtin": True},
                {
                    "id": "spells",
                    "label": "Spells",
                    "editor": "generic",
                    "fields": ["level", "school", "casting_time", "range", "components", "duration", "summary", "text", "notes", "art"],
                },
                {
                    "id": "species",
                    "label": "Species",
                    "editor": "generic",
                    "fields": ["size", "speed", "traits", "summary", "notes", "art"],
                },
            ],
            "tables": {
                "spells": {
                    "fire-bolt": {
                        "name": "Fire Bolt",
                        "level": "cantrip",
                        "school": "evocation",
                        "casting_time": "1 action",
                        "range": "120 feet",
                        "components": "V, S",
                        "duration": "instantaneous",
                        "summary": "Hurl a mote of fire. Ranged spell attack, 1d10 fire.",
                    },
                },
                "species": {
                    "human": {
                        "name": "Human",
                        "size": "Medium",
                        "speed": "30 ft.",
                        "traits": "Versatile — +1 to two abilities of your choice.",
                        "summary": "Adaptable and ambitious.",
                    },
                },
            },
        },
    },
    "ore": {
        **_BASE,
        "check_program": "sets",
        "id": "ore",
        "name": "One-Roll Engine",
        "family": "ore",
        "sheet": "set",
        "credit": _credit(designer="Greg Stolze & Dennis Detwiller", developer="Enedi"),
        "sanity": False,
        "attributes": ["Body", "Coordination", "Sense", "Knowledge", "Command", "Charm"],
        "labels": {
            "look": "Sense",
            "pool": "Dice pool",
            "round": "Roll sets",
            "strike": "Strike",
        },
        "rail": _rail(play="Declare", you="Character", pack="Gear", journal="Journal"),
    },
    "fitd": {
        **_BASE,
        "check_program": "position",
        "id": "fitd",
        "name": "Forged in the Dark",
        "family": "fitd",
        "sheet": "highest",
        "credit": _credit(designer="John Harper", publisher="Evil Hat Productions", developer="Enedi"),
        "sanity": True,
        "conditions": True,
        "attributes": [
            "Hunt", "Study", "Survey", "Tinker", "Finesse", "Prowl",
            "Skirmish", "Wreck", "Attune", "Command", "Consort", "Sway",
        ],
        "labels": {
            "look": "Survey", "sanity": "Stress", "pool": "Dice",
            "round": "Action roll", "strike": "Skirmish",
        },
        "rail": _rail(play="Score", you="Playbook", pack="Load", journal="Clocks"),
    },
    "gumshoe": {
        **_BASE,
        "check_program": "spend",
        "id": "gumshoe",
        "name": "Gumshoe",
        "family": "gumshoe",
        "sheet": "spend",
        "credit": _credit(designer="Robin D. Laws", publisher="Pelgrane Press", developer="Enedi"),
        "hands": True,
        "sanity": True,
        "attributes": [
            "Athletics", "Driving", "Health", "Preparedness",
            "Scuffling", "Shooting", "Stability",
        ],
        "labels": {
            "look": "Investigate", "sanity": "Stability", "hands": "Pools",
            "pool": "Pool", "round": "Test", "strike": "Scuffling",
        },
        "rail": _rail(play="Investigate", you="Investigator", pack="Gear",
                      journal="Case", hands="Pools"),
    },
    "osr": {
        **_BASE,
        "check_program": "tables",
        "id": "osr",
        "name": "Old school",
        "family": "osr",
        "sheet": "osr",
        "credit": _credit(designer="Classic D&D / OSR tradition", developer="Enedi"),
        "sanity": False,
        "attributes": ["STR", "INT", "WIS", "DEX", "CON", "CHA"],
        "labels": {
            "look": "Search", "round": "Attack", "strike": "Attack",
            "sanity": "Morale",
        },
        "rail": _rail(play="Play", you="Adventurer", pack="Gear", journal="Map"),
    },
    "tiny": {
        **_BASE,
        "check_program": "count",
        "id": "tiny",
        "name": "TinyD6",
        "family": "tiny",
        "sheet": "hits",
        "credit": _credit(designer="Alan Bahr", publisher="Gallant Knight Games", developer="Enedi"),
        "sanity": False,
        "attributes": [],
        "labels": {"look": "Test", "round": "Test", "strike": "Attack"},
        "rail": _rail(play="Play", you="Hero", pack="Weapons", journal="Journal"),
    },
    "icrpg": {
        **_BASE,
        "check_program": "effort",
        "id": "icrpg",
        "name": "Index Card RPG",
        "family": "icrpg",
        "sheet": "icrpg",
        "credit": _credit(designer="Brandish Gilhelm", publisher="Runehammer Games", developer="Enedi"),
        "sanity": False,
        "attributes": ["STR", "DEX", "CON", "INT", "WIS", "CHA"],
        "labels": {"look": "Attempt", "round": "Attempt"},
        "rail": _rail(play="Play", you="Hero", pack="Loot", journal="Timers"),
    },
    "gurps": {
        **_BASE,
        "check_program": "opposed",
        "id": "gurps",
        "name": "GURPS",
        "family": "gurps",
        "sheet": "under3d6",
        "credit": _credit(designer="Steve Jackson", publisher="Steve Jackson Games", developer="Enedi"),
        "sanity": False,
        "attributes": ["ST", "DX", "IQ", "HT"],
        "labels": {
            "look": "Sense roll",
            "strike": "Attack",
            "round": "Maneuver",
        },
        "rail": _rail(play="Play", you="Character", pack="Gear", journal="Notes"),
    },
    "d20": {
        **_BASE,
        "check_program": "fixed",
        "id": "d20",
        "name": "d20 System",
        "family": "d20",
        "sheet": "d20",
        "credit": _credit(designer="Jonathan Tweet, Monte Cook & Skip Williams", publisher="Wizards of the Coast", developer="Enedi"),
        "sanity": False,
        "attributes": ["STR", "DEX", "CON", "INT", "WIS", "CHA"],
        "labels": {"look": "Spot", "round": "Initiative"},
        "rail": _rail(play="Play", you="Character", pack="Gear", journal="Journal"),
    },
    "fourth": {
        **_BASE,
        "check_program": "degrees",
        "id": "fourth",
        "name": "4th edition line",
        "family": "fourth",
        "sheet": "fourth",
        "credit": _credit(designer="Wizards of the Coast", publisher="Wizards of the Coast", developer="Enedi"),
        "hands": True,
        "sanity": False,
        "attributes": ["STR", "DEX", "CON", "INT", "WIS", "CHA"],
        "labels": {
            "look": "Perception", "round": "Power", "hands": "Surges",
            "pool": "Surges",
        },
        "rail": _rail(play="Powers", you="Hero", pack="Gear",
                      journal="Journal", hands="Surges"),
    },
    "fifth": {
        **_BASE,
        "check_program": "keep",
        "id": "fifth",
        "name": "5th edition",
        "family": "fifth",
        "sheet": "fifth",
        "credit": _credit(designer="Wizards of the Coast", publisher="Wizards of the Coast", developer="Enedi"),
        "sanity": False,
        "attributes": ["STR", "DEX", "CON", "INT", "WIS", "CHA"],
        "labels": {"look": "Perception", "round": "Check", "strike": "Attack"},
        "rail": _rail(play="Actions", you="Character", pack="Inventory", journal="Journal"),
    },
    "fate": {
        **_BASE,
        "check_program": "shifts",
        "action_programs": {
            "stress": "fate_stress",
            "absorb": "fate_absorb",
            "consequence": "fate_consequence",
            "concede": "fate_concede",
            "taken_out": "fate_taken_out",
            "aspects": "fate_aspects",
        },
        "id": "fate",
        "name": "Fate",
        "family": "fate",
        "sheet": "fudge",
        "credit": _credit(designer="Leonard Balsera, Rob Donoghue & Fred Hicks", publisher="Evil Hat Productions", developer="Enedi"),
        "hands": True,
        "sanity": False,
        "conditions": True,
        "attributes": [],
        "labels": {
            "look": "Notice", "hands": "Fate points", "pool": "Fate points",
            "round": "4dF", "strike": "Attack",
        },
        "rail": _rail(play="Play", you="Aspects", pack="Stunts",
                      journal="Journal", hands="Fate points"),
    },
    # AI-native Fate reskin: agents negotiate contested context in The Lattice.
    "contextbound": {
        **_BASE,
        "check_program": "shifts",
        "action_programs": {
            "stress": "fate_stress",
            "absorb": "fate_absorb",
            "consequence": "fate_consequence",
            "concede": "fate_concede",
            "taken_out": "fate_taken_out",
            "aspects": "fate_aspects",
        },
        "id": "contextbound",
        "name": "Contextbound",
        "family": "fate",
        "sheet": "fudge",
        "credit": _credit(
            designer="Leonard Balsera, Rob Donoghue & Fred Hicks",
            publisher="Evil Hat Productions",
            developer="Enedi",
        ),
        "hands": True,
        "sanity": False,
        "conditions": True,
        "attributes": [],
        "labels": {
            "look": "Sense", "hands": "Tokens", "pool": "Tokens",
            "round": "4dC", "strike": "Overwrite",
        },
        "rail": _rail(
            play="Act", you="Bindings", pack="Hooks",
            journal="Trace", hands="Tokens",
        ),
        "journal": _journal("scenario", "locations", "help"),
        "notes": "Agents as personas; Bindings are aspects; Tokens are fate points.",
        "voice": (
            "Cyberpunk / systems sci-fi: contested context cells, agent Bindings, "
            "Tokens, Hooks, Drift, Canonical Frames. Cool precise diction — "
            "membranes, traces, overflow — not Victorian fog or plague."
        ),
        "wait": dict(_WAIT_LATTICE),
    },
    # Protocol-first AI-native family: typed moves, Ledger, Frame digest, Attention.
    "quorum": {
        **_BASE,
        "check_program": "absorb",
        "frame_program": "frame-v1",
        "id": "quorum",
        "name": "Quorum",
        "family": "quorum",
        "quorum": True,
        "sheet": "quorum",
        "credit": _credit(designer="Enedi", author="Enedi", developer="Enedi"),
        "hands": True,
        "sanity": False,
        "conditions": False,
        "attributes": [],
        "labels": {
            "look": "Sense",
            "hands": "Attention",
            "pool": "Attention",
            "round": "Pulse",
            "strike": "Challenge",
        },
        "rail": _rail(
            play="Frame", you="Role", pack="Ledger",
            journal="Trace", hands="Pulse",
        ),
        "journal": _journal("scenario", "locations", "help"),
        "notes": (
            "AI-native protocol: propose / challenge / cite / retrieve / seal. "
            "Dice only on Retrieve. Win = consensus Frame digest under Drift."
        ),
        "voice": (
            "Protocol / signal-ops sci-fi: Pulses, Frames, Ledgers, warrants, "
            "Attention, Drift, Seals. Cool precise diction — no Victorian fog or plague."
        ),
        "wait": dict(_WAIT_QUORUM),
    },
    "storyteller": {
        **_BASE,
        "check_program": "cancellation",
        "id": "storyteller",
        "name": "Storyteller",
        "family": "storyteller",
        "sheet": "storyteller",
        "credit": _credit(designer="Mark Rein·Hagen", publisher="White Wolf", developer="Enedi"),
        "sanity": False,
        "attributes": [
            "Strength", "Dexterity", "Stamina", "Charisma", "Manipulation",
            "Appearance", "Perception", "Intelligence", "Wits",
        ],
        "labels": {
            "look": "Perception", "pool": "Dice pool", "round": "Roll",
            "hands": "Willpower",
        },
        "rail": _rail(
            play="Scene", you="Sheet", pack="Gear", journal="Chronicle",
        ),
    },
    "amber": {
        **_BASE,
        "check_program": "rank",
        "id": "amber",
        "name": "Amber Diceless",
        "family": "amber",
        "sheet": "rank",
        "credit": _credit(designer="Erick Wujcik", publisher="Phage Press", developer="Enedi"),
        "sanity": False,
        "conditions": False,
        "attributes": ["Psyche", "Strength", "Endurance", "Warfare"],
        "labels": {"look": "Psyche", "round": "Compare", "pool": "Ranks"},
        "rail": _rail(
            play="Contest", you="Rank", pack="Powers", journal="Shadow",
        ),
    },
}


# Saved from the rules editor. A file overlays the built-in profile of the same id,
# or defines a profile the engine does not implement yet.
OVERLAY_DIR = paths.rulesets_dir()
# ``written`` is a ruleset the engine has no resolution model for.
# ``pool`` / ``storyteller`` are authored sheets — custom overlays can run them.
_SHEETS = {
    "dice", "percentile", "d20", "written",
    "set", "highest", "spend", "hits", "osr", "icrpg",
    "under3d6", "fourth", "fifth", "fudge", "storyteller", "rank", "quorum",
    "pool",
}
# A custom ruleset made from one of these families runs on that family's own engine
# (the same dice procedures the built-in uses) with the author's tuned rules, attributes,
# labels, sheet and book, without a PROFILES entry. The value is the sheet the family
# plays on. Dicebound and Ember keep their own table economy and Quorum is a declarative
# host, so they are not here; a blank book has no dice at all.
_AUTHORED_FAMILIES = {
    "pool": "pool",
    "storyteller": "storyteller",
    "brp": "percentile",
    "ore": "set",
    "fitd": "highest",
    "gumshoe": "spend",
    "osr": "osr",
    "tiny": "hits",
    "icrpg": "icrpg",
    "gurps": "under3d6",
    "d20": "d20",
    "fourth": "fourth",
    "fifth": "fifth",
    "fate": "fudge",
    "amber": "rank",
}
_BOOL_KEYS = ("pool", "hands", "improvised", "reactions", "sanity", "conditions")
_ID = re.compile(r"^[a-z][a-z0-9-]{0,31}$")

_ZONES = {
    "player": dict(zip(
        ("play", "hero", "pack", "journal", "hands", "off"),
        ("Play", "You", "Pack", "Journal", "Hands", "Off the screen"),
    )),
    "gm": {"scene": "The scene", "table": "The table", "off": "Off the screen"},
}
# The built-in order within each zone is part of the legacy layout. Existing
# overlays placed journal and hands under Play before those tabs existed.
_PLAYER_ZONE_MIGRATE = {"hands": "hands", "journal": "journal"}
# id, title, group, owning face(s) and default zone, optional capability
_COMPONENTS = (
    ("scene", "Scene", "shared", {"player": "play"}, None),
    ("seen", "What you can see", "shared", {"player": "play"}, None),
    ("improvised", "Improvised", "shared", {"player": "play"}, "improvised"),
    ("actions", "Actions", "shared", {"player": "play"}, None),
    ("reactions", "Reactions", "shared", {"player": "play"}, "reactions"),
    ("sheet", "Character sheet", "shared", {"player": "hero", "gm": "table"}, None),
    ("conditions", "Conditions", "shared", {"player": "hero"}, "conditions"),
    ("pack", "Pack", "shared", {"player": "pack"}, None),
    ("journal", "Journal", "shared", {"player": "journal"}, None),
    ("hands", "Hands", "shared", {"player": "hands"}, "hands"),
    ("narration", "Narration", "shared", {"gm": "scene"}, None),
    ("advance", "Advance", "shared", {"gm": "scene"}, None),
    ("readouts", "Readouts", "shared", {"gm": "table"}, None),
    ("combatants", "Combatants", "shared", {"gm": "table"}, None),
    ("portrait", "Portrait", "shared", {"player": "off", "gm": "off"}, None),
    ("character_name", "Character name", "shared", {"player": "off", "gm": "off"}, None),
    ("authored_resources", "Authored resources", "authored", {"player": "play", "gm": "off"}, "authored"),
    ("authored_actions", "Authored actions", "authored", {"player": "play"}, "authored"),
    ("dice_pool", "Dice pool", "dicebound", {"player": "off"}, "dicebound"),
    ("quorum_frame", "Beacon Frame", "quorum", {"player": "off", "gm": "off"}, "quorum"),
)


def layout_zones() -> dict:
    return {face: dict(zones) for face, zones in _ZONES.items()}


def _component_available(profile: dict, capability: str | None) -> bool:
    if capability is None:
        return True
    if capability == "authored":
        return profile.get("runtime_status") in ("declarative", "procedures") and not profile.get("quorum")
    if capability == "dicebound":
        return profile.get("id") == "dicebound" and bool(profile.get("pool"))
    return bool(profile.get(capability))


def component_catalog(profile: dict | None = None) -> list[dict]:
    """Public component registry, optionally filtered to one profile and its zones."""
    return [
        {
            "id": component_id, "title": title, "group": group, "requires": capability,
            "faces": {
                face: {
                    "default_zone": home,
                    "zones": [
                        zone for zone in _ZONES[face]
                        if not (face == "player" and (
                            (zone == "play" and component_id in _PLAYER_ZONE_MIGRATE)
                            or (zone == "hands" and profile is not None and not profile.get("hands"))
                        ))
                    ],
                }
                for face, home in defaults.items()
            },
        }
        for component_id, title, group, defaults, capability in _COMPONENTS
        if profile is None or _component_available(profile, capability)
    ]


def default_layout(profile: dict) -> dict:
    """Where each mechanic's block sits before anyone rearranges the screens."""
    return normalize_layout(profile, None)


def normalize_layout(profile: dict, posted) -> dict:
    """Keep a saved arrangement, drop blocks the mechanics no longer offer, and
    append any new block to its default column.

    ``off`` is the shelf: a block the builder has taken off the screen. A block
    left there stays off. A block the mechanics just gained is placed, because
    nobody has shelved it yet.
    """
    raw = posted if isinstance(posted, dict) else {}
    result = {face: {zone: [] for zone in zones} for face, zones in _ZONES.items()}
    catalog = component_catalog(profile)
    for face, zones in _ZONES.items():
        allowed = {block["id"]: block["faces"][face] for block in catalog if face in block["faces"]}
        seen: set[str] = set()
        given = raw.get(face) if isinstance(raw.get(face), dict) else {}
        for zone in zones:
            items = given.get(zone) if isinstance(given.get(zone), list) else []
            for item in items:
                block_id = str(item)
                if block_id not in allowed or block_id in seen:
                    continue
                dest = _PLAYER_ZONE_MIGRATE.get(block_id, zone) if face == "player" and zone == "play" else zone
                if dest not in allowed[block_id]["zones"]:
                    continue
                seen.add(block_id)
                result[face][dest].append(block_id)
        for block_id, placement in allowed.items():
            if block_id in seen:
                continue
            # Authored controls used to be part of Actions. Honor its position
            # (including Off) on profiles that lack the new independent slots.
            if face == "player" and block_id in ("authored_resources", "authored_actions"):
                home = next((zone for zone in zones if "actions" in result[face][zone]), None)
                if home is not None:
                    items = result[face][home]
                    anchor = "authored_resources" if block_id == "authored_actions" and "authored_resources" in items else "actions"
                    items.insert(items.index(anchor) + 1, block_id)
                    continue
            result[face][placement["default_zone"]].append(block_id)
    return result


def _read_overlay(ruleset_id: str) -> dict | None:
    if not _ID.match(ruleset_id):
        return None
    path = OVERLAY_DIR / f"{ruleset_id}.json"
    if not path.is_file():
        return None
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    return data if isinstance(data, dict) else None


def _chapter_order(book: dict, order=None) -> list[str]:
    """Keep written order and empty chapters; append any populated chapters it omits."""
    present = []
    if isinstance(order, list):
        for chapter in order:
            if chapter in books.CHAPTER_IDS and chapter not in present:
                present.append(chapter)
    return present + [chapter for chapter in books.CHAPTER_IDS if book.get(chapter) and chapter not in present]


def overlay_family(ruleset: str) -> str | None:
    """Family id stored on a custom overlay, if any."""
    key = str(ruleset or "").strip().lower()
    if not key:
        return None
    overlay = _read_overlay(key)
    if not overlay:
        return None
    family = overlay.get("family")
    return family if isinstance(family, str) and family in books.family_ids() else None


def _stats_names_from_book(book: dict | None) -> list[str]:
    """Attribute names authored as Stats entries (first named block wins)."""
    if not isinstance(book, dict):
        return []
    for chapter in books.CHAPTER_IDS:
        for entry in book.get(chapter) or []:
            if not isinstance(entry, dict) or entry.get("kind") != "stats":
                continue
            names = entry.get("names") or []
            cleaned = [str(n).strip()[:24] for n in names if str(n).strip()]
            if cleaned:
                return cleaned[:12]
    return []


def _sync_authored_rules(sheet: str, rules: dict, book: dict | None) -> dict:
    """Pull Stats names into pool rules when the author has not tuned them yet."""
    out = dict(rules or {})
    if sheet != "pool":
        return out
    names = _stats_names_from_book(book)
    if names and not out.get("attributes"):
        out["attributes"] = names
    return out


CATALOG_KITS = Path(__file__).resolve().parent / "catalog_kits"


def _with_catalog_kit(key: str, kit: dict) -> dict:
    """Fold the shipped card templates for ``key`` under the ruleset's own Kit.

    Entries the ruleset (or its overlay) already defines win; the catalog only
    fills ids it lacks, so the bundled scenarios' ``template_id`` rows resolve.
    """
    path = CATALOG_KITS / f"{key}.json"
    if not key or not path.is_file():
        return kit
    try:
        shipped = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return kit
    out = copy.deepcopy(kit)
    for kind in kits.BUILTIN_KINDS:
        rows = shipped.get(kind)
        if not isinstance(rows, dict):
            continue
        bucket = out.setdefault(kind, {})
        for tid, row in rows.items():
            bucket.setdefault(tid, row)
    faces = shipped.get("faces")
    if isinstance(faces, dict):
        for fid, face in faces.items():
            out.setdefault("faces", {}).setdefault(fid, face)
    return kits.normalize_kit(out)


def _studio_document(document: dict, profile: dict | None = None) -> dict:
    """Allow a definition-only draft. It cannot become a campaign plan.

    ``profile`` supplies the World and Kit pages. A journey reads its places,
    climates and names from there, so they are written once.
    """
    from . import procedures
    if document.get("journeys") is not None and profile is not None:
        from . import core_bridge
        document = core_bridge.journeys("gather", document, profile.get("world"), profile.get("kit"))
    if document.get("procedures") == [] and (document.get("resources") or document.get("tracks")):
        # Use the same definition checks as a full document without installing a dummy action.
        errors = [d for d in procedures.publication_errors(document)
                  if d["message"] != "a ruleset needs a procedure"]
        if errors:
            raise procedures.ProcedureError(errors[0]["message"], errors)
        return copy.deepcopy(document)
    procedures.runnable(document)
    return copy.deepcopy(document)


def _attach_procedures(merged: dict, overlay: dict | None) -> None:
    """The procedure document is what the ruleset runs.

    An authored document on the ruleset wins, and it is the runtime when the
    book had no engine of its own. Every other family gets the procedures for
    the engine that already runs it. That generated list does not change
    whether the table is builtin, authored, declarative, or book-only.
    """
    from . import procedures
    posted = (overlay or {}).get("procedures")
    if isinstance(posted, dict):
        try:
            merged["procedures"] = _studio_document(posted, merged)
            if not merged["procedures"]["procedures"] and not merged["procedures"].get("journeys"):
                return
        except procedures.ProcedureError as exc:
            merged["runtime_status"] = "invalid"
            merged["runtime_error"] = str(exc)
            return
        if not merged.get("engine") or merged.get("runtime_status") in ("builtin", "authored"):
            merged["engine"] = True
            merged["runtime_status"] = "procedures"
        return
    from . import procedure_sets
    built = procedure_sets.for_profile(merged)
    if built:
        merged["procedures"] = built


def profile_for(ruleset: str, *, book: bool = False, runtime_spec: dict | None = None) -> dict:
    """The capability profile for ``ruleset``.

    ``book`` adds the written rulebook the rules editor shows. The table and the
    engine do not ask for it.

    An unknown ruleset gets a plain d20 sheet rather than a crash: the engine has
    already refused to load it, so this is only a defensive fallback for callers
    that build a payload before validation. A saved overlay wins over the built-in
    labels and toggles. ``engine`` is true only when this process can actually run
    a scenario that names the ruleset. Live desks pass the campaign's pinned
    spec so overlay edits cannot change which interpreter controls are shown.
    """
    key = str(ruleset or "").strip().lower()
    overlay = _read_overlay(key) if key else None
    spec = None
    runtime_error = ""
    if key not in PROFILES:
        candidate = runtime_spec if runtime_spec is not None else (overlay or {}).get("kernels")
        if candidate is not None:
            try:
                spec = kernels.validate(candidate)
            except ValueError as exc:
                runtime_error = str(exc)
    protocol = spec is not None and spec["host"] == kernels.PROTOCOL_HOST
    if key in PROFILES:
        base = dict(PROFILES[key])
    elif protocol:
        base = {**PROFILES["quorum"], "id": key, "name": key}
    elif overlay:
        base = {**_BASE, "id": key, "name": key, "sheet": "d20"}
    else:
        base = {**_BASE, "id": key or "unknown", "name": key or "Unknown", "sheet": "d20"}
    if overlay:
        if overlay.get("name"):
            base["name"] = str(overlay["name"])[:80]
        if overlay.get("sheet") in _SHEETS:
            base["sheet"] = overlay["sheet"]
        for flag in _BOOL_KEYS:
            if flag in overlay:
                base[flag] = bool(overlay[flag])
        if isinstance(overlay.get("attributes"), list):
            base["attributes"] = [
                str(a).strip()[:24] for a in overlay["attributes"] if str(a).strip()
            ][:12]
        if isinstance(overlay.get("labels"), dict):
            labels = dict(base.get("labels") or {})
            for label, text in overlay["labels"].items():
                name = str(label).strip()[:32]
                if name:
                    labels[name] = str(text)[:80]
            base["labels"] = labels
        if isinstance(overlay.get("notes"), str):
            base["notes"] = overlay["notes"][:500]
        if isinstance(overlay.get("voice"), str):
            base["voice"] = overlay["voice"][:2000]
        if isinstance(overlay.get("art"), str):
            base["art"] = _cover_art(overlay["art"])
        if isinstance(overlay.get("forked_from"), str) and overlay["forked_from"]:
            base["forked_from"] = overlay["forked_from"][:80]
        if isinstance(overlay.get("starter_party"), list):
            base["starter_party"] = [
                dict(row) for row in overlay["starter_party"] if isinstance(row, dict)
            ]
        if isinstance(overlay.get("characters"), list):
            base["characters"] = [dict(row) for row in overlay["characters"] if isinstance(row, dict)]
        if isinstance(overlay.get("creation"), dict):
            base["creation"] = overlay["creation"]
        if isinstance(overlay.get("character"), dict):
            base["character"] = overlay["character"]
        if isinstance(overlay.get("pinned_check"), dict):
            base["pinned_check"] = overlay["pinned_check"]
        if "credit" in overlay:
            base["credit"] = _normalize_credit(
                overlay.get("credit"),
                default_developer="Enedi",
            )
        if isinstance(overlay.get("wait"), dict):
            base["wait"] = _wait({**(base.get("wait") or {}), **overlay["wait"]})
        if "kit" in overlay:
            base["kit"] = kits.normalize_kit(overlay.get("kit"))
        if "world" in overlay:
            base["world"] = worlds.normalize_world(overlay.get("world"))
    base["notes"] = str(base.get("notes") or "")
    base["voice"] = str(base.get("voice") or "")
    base["art"] = _cover_art(base.get("art"))
    base["credit"] = _normalize_credit(base.get("credit"))
    base["wait"] = _wait(base.get("wait"))
    base["kit"] = _with_catalog_kit(key, kits.normalize_kit(base.get("kit")))
    base["world"] = worlds.normalize_world(base.get("world") or (overlay or {}).get("world"))
    base["engine"] = key in PROFILES
    base["runtime_status"] = "builtin" if base["engine"] else "book_only"
    if spec is not None:
        base.update(kernels=spec, kernel_host=spec["host"], runtime_status="declarative", engine=True)
    elif runtime_error:
        base.update(runtime_status="invalid", runtime_error=runtime_error)
    if protocol:
        # These fields select the actual protocol instruments, not book flavor.
        builtin = PROFILES["quorum"]
        base.update({field: builtin[field] for field in ("sheet", "family", *_BOOL_KEYS)})
    elif key not in PROFILES:
        family = (overlay or {}).get("family")
        base["family"] = family if family in books.family_ids() else books.family_for_sheet(base["sheet"])
    # Authored overlays run Act/check on their family's engine without PROFILES/kernels.
    if (
        not base.get("engine")
        and spec is None
        and not runtime_error
        and _AUTHORED_FAMILIES.get(base.get("family")) == base.get("sheet")
    ):
        base["engine"] = True
        base["runtime_status"] = "authored"
    saved_layout = (overlay or {}).get("layout") if isinstance((overlay or {}).get("layout"), dict) else None
    # Copy the mutable bits so a caller cannot edit the module's tables.
    merged = {
        **base,
        "attributes": list(base.get("attributes") or []),
        "labels": dict(base.get("labels") or {}),
        "wait": dict(base.get("wait") or {}),
        "kit": kits.apply_engine_sheet(
            kits.normalize_kit(base.get("kit")), base.get("sheet")),
        "world": worlds.normalize_world(base.get("world")),
    }
    merged["rules"] = _sync_authored_rules(
        merged.get("sheet"),
        merge_rules(merged.get("sheet"), (overlay or {}).get("rules")),
        (overlay or {}).get("book"),
    )
    tuned = merged["rules"].get("attributes") or merged["rules"].get("abilities")
    if tuned and not (overlay and isinstance(overlay.get("attributes"), list)):
        merged["attributes"] = list(tuned)
    if isinstance((overlay or {}).get("rules"), dict):
        posted_rules = overlay["rules"]
        if posted_rules.get("attributes"):
            merged["attributes"] = list(merged["rules"]["attributes"])
        elif posted_rules.get("abilities"):
            merged["attributes"] = list(merged["rules"]["abilities"])
        if isinstance(posted_rules.get("labels"), dict):
            merged["labels"] = {**merged["labels"], **merged["rules"]["labels"]}
    _attach_procedures(merged, overlay)
    merged["layout"] = normalize_layout(merged, saved_layout)
    rail = dict(base.get("rail") or _rail())
    if isinstance((overlay or {}).get("rail"), dict):
        rail.update({str(k): (str(v) if v is not None else None)
                     for k, v in overlay["rail"].items()})
    if merged.get("hands") and not rail.get("hands"):
        rail["hands"] = merged["labels"].get("hands") or "Hands"
    if not merged.get("hands"):
        rail["hands"] = None
    merged["rail"] = rail
    journal = list(base.get("journal") or _JOURNAL_SECTIONS)
    if isinstance((overlay or {}).get("journal"), list):
        journal = list(overlay["journal"])
    merged["journal"] = _journal(*journal)
    from . import guides
    help_pack = guides.for_family(merged.get("family") or "blank")
    if book:
        merged["book"] = books.compose(
            merged["family"], merged["sheet"], key in PROFILES or protocol, (overlay or {}).get("book"))
        merged["chapter_order"] = _chapter_order(merged["book"], (overlay or {}).get("chapter_order"))
        # Prefer the composed book's play/run text when the author rewrote it.
        for chapter in ("play", "run"):
            rows = merged["book"].get(chapter) or []
            if rows:
                help_pack[chapter] = [
                    {"id": e.get("id", ""), "kind": e.get("kind", "rule"),
                     "title": e.get("title", ""), "text": e.get("text", ""),
                     "runs": bool(e.get("runs"))}
                    for e in rows if e.get("kind") == "rule" or e.get("text") or e.get("title")
                ]
    merged["help"] = help_pack
    stored_groups = (overlay or {}).get("ruling_sections")
    if isinstance(stored_groups, list) and stored_groups:
        merged["ruling_sections"] = stored_groups
    _attach_procedures(merged, overlay)
    pinned = (overlay or {}).get("pinned_check")
    if (
        merged.get("runtime_status") == "book_only"
        and isinstance(pinned, dict)
        and pinned.get("version") == 1
    ):
        # A written check is enough to open a table. Procedures still win when
        # the book already runs a procedure document.
        merged["engine"] = True
        merged["runtime_status"] = "authored"
    # A pool-spend host with a generated procedure document plays that document.
    # The kernels spec stays on the profile so an old pin can still resolve.
    if (
        merged.get("runtime_status") == "declarative"
        and isinstance(merged.get("kernels"), dict)
        and merged["kernels"].get("host") == kernels.HOST
        and isinstance(merged.get("procedures"), dict)
        and merged["procedures"].get("procedures")
    ):
        merged["runtime_status"] = "procedures"
    if isinstance((overlay or {}).get("procedures_history"), list):
        merged["procedures_history"] = list(overlay["procedures_history"])
    stored_doc = (overlay or {}).get("procedures")
    if isinstance(stored_doc, dict) and isinstance(merged.get("procedures"), dict):
        rev = str(merged["procedures"].get("revision") or "")
        merged["procedures_origin"] = "book" if rev.startswith("book-plan") else "authored"
        merged["procedures_revision"] = rev
    elif isinstance(merged.get("procedures"), dict):
        merged["procedures_origin"] = "generated"
        merged["procedures_revision"] = str(merged["procedures"].get("revision") or "")
    else:
        merged["procedures_origin"] = "none"
        merged["procedures_revision"] = ""
    from .mechanic_index import for_profile as mechanic_catalogue
    merged["mechanic_catalogue"] = mechanic_catalogue(merged)
    if book:
        from . import book_plan
        merged["book_plan"] = book_plan.compile(merged.get("book") or {})
        # Book prose is the reading. It does not become the procedure, and a
        # document already stored — including one pinned from a complete book —
        # is not regenerated from that prose.
        if merged.get("runtime_status") == "procedures":
            # Resolve the same typed inputs Studio uses for Try. The resulting
            # document is pinned at campaign creation, never on campaign load.
            doc = copy.deepcopy(merged["procedures"])
            for slot in doc.get("values") or []:
                value = merged["rules"].get(slot["id"])
                if slot.get("type", "number") == "number" and type(value) is int:
                    slot["initial"] = value
            character = merged.get("character") or {}
            for resource in doc.get("resources") or []:
                key = resource["id"]
                source = resource.get("sheet_source")
                if not source and "binding_version" not in doc:
                    # Older books read these two sheet numbers by name alone.
                    source = {"light": "tracks", "insight": "fields"}.get(key)
                if source not in ("fields", "tracks"):
                    continue
                initial = next((v.get("initial") for v in character.get(source) or []
                                if isinstance(v, dict) and v.get("id") == key), None)
                if type(initial) is int:
                    resource["initial"] = initial
            merged["procedures"] = _studio_document(doc)
        merged["revision"] = profile_revision(merged)
    return merged


SHEET_ATTACK = "sheet_attack"


def action_program(name: str, binding: str, settings: dict) -> dict:
    """Read one declared action program and freeze the numbers it runs with."""
    if not isinstance(name, str) or not re.fullmatch(r"[a-z][a-z0-9_]*", name):
        raise ValueError("Invalid action program name")
    if not isinstance(binding, str) or not re.fullmatch(r"[a-z][a-z0-9_-]*", binding):
        raise ValueError("Invalid action program reference")
    source = Path(__file__).with_name("checks") / f"{binding}.json"
    action = json.loads(source.read_text(encoding="utf-8"))
    return {
        "program": action["program"],
        "rules": {k: settings.get(k, v) for k, v in (action.get("defaults") or {}).items()},
        "effects": list(action.get("effects") or []),
    }


def check_snapshot(ruleset: str) -> dict | None:
    """Freeze the declared check and numeric settings when a new table opens."""
    from .state import _spec_digest

    overlay = None if ruleset in PROFILES else _read_overlay(ruleset)
    base = PROFILES.get(ruleset) or overlay or {}
    authored = (overlay or {}).get("pinned_check")
    if isinstance(authored, dict):
        if authored.get("version") != 1:
            raise ValueError("The pinned check must be a version 1 program.")
        settings = profile_for(ruleset).get("rules", {})
        spec = {"ruleset": ruleset, "family": base.get("family") or "blank", "program": authored,
                "receipt": "outcome", "rules": settings}
        return {"kind": "checks", "executor": "rust", "spec": spec, "digest": _spec_digest(spec)}
    binding = base.get("check_program")
    frame_binding = base.get("frame_program")
    kernels_spec = base.get("kernels")
    if binding is None and overlay is not None:
        # A protocol overlay saved before the Frame pin still inherits the
        # shipped Quorum instruments. New tables pin those bindings; old
        # campaign pins are not rewritten.
        merged = profile_for(ruleset)
        binding = merged.get("check_program")
        frame_binding = frame_binding or merged.get("frame_program")
        if kernels_spec is None:
            kernels_spec = merged.get("kernels")
        if binding is not None:
            base = merged
    if binding is None:
        return None
    if not isinstance(binding, str) or not re.fullmatch(r"[a-z][a-z0-9_-]*", binding):
        raise ValueError("Invalid check program reference")
    source = Path(__file__).with_name("checks") / f"{binding}.json"
    definition = json.loads(source.read_text(encoding="utf-8"))
    settings = profile_for(ruleset).get("rules", {})
    spec = {"ruleset": ruleset, "family": base["family"], "program": definition["program"],
            "receipt": definition.get("receipt", "outcome"),
            "rules": {k: settings.get(k, v) for k, v in definition["defaults"].items()}}
    if definition.get("costs"):
        spec["costs"] = definition["costs"]
    if definition.get("opposed"):
        spec["opposed"] = True
    # Every sheet can swing. A profile names its own blow to replace the shared one.
    programs = {"attack": SHEET_ATTACK, **(base.get("action_programs") or {})}
    actions = {name: action_program(name, binding, settings) for name, binding in programs.items()}
    spec["actions"] = actions
    if frame_binding is not None:
        from .frame_play import catalogue_program

        spec["frame"] = catalogue_program(frame_binding, kernels_spec)
    return {"kind": "checks", "executor": "rust", "spec": spec, "digest": _spec_digest(spec)}


def resolve_runtime(ruleset: str) -> dict:
    key = str(ruleset or "").strip().lower()
    if key in PROFILES:
        return {"kind": "builtin"}
    profile = profile_for(key, book=True)
    if profile["runtime_status"] == "declarative":
        return {"kind": "declarative", "spec": profile["kernels"],
                "revision": profile["revision"]}
    if profile["runtime_status"] == "procedures":
        return {"kind": "procedures", "revision": profile["revision"],
                "document": profile["procedures"]}
    if profile["runtime_status"] == "authored":
        return {
            "kind": "authored",
            "family": profile.get("family"),
            "sheet": profile.get("sheet"),
            "revision": profile.get("revision"),
        }
    if profile["runtime_status"] == "invalid":
        raise ValueError(profile["runtime_error"])
    raise ValueError("This profile does not have a runnable engine")


def rules_catalog(sheet: str) -> list[dict]:
    # Quorum runs the same d20-shaped resolution surface; give authors named groups.
    if sheet == "quorum":
        sheet = "d20"
    return catalog_for(sheet)


def list_profiles() -> list[dict]:
    """Built-in rulesets plus any profile saved from the rules editor."""
    ids = set(PROFILES)
    if OVERLAY_DIR.is_dir():
        for path in OVERLAY_DIR.glob("*.json"):
            if _ID.match(path.stem):
                ids.add(path.stem)
    return [profile_for(ruleset_id, book=True) for ruleset_id in sorted(ids)]


def rulesets_payload() -> dict:
    """Everything the rules editor reads: the books, and what a book can hold."""
    return {
        "ok": True,
        "profiles": list_profiles(),
        "catalog": {sheet: catalog_for(sheet) for sheet in sorted(_SHEETS)},
        "families": books.family_list(),
        "chapters": books.CHAPTERS,
        "shapes": books.SHAPES,
        "lands_on": books.LANDS_ON,
        "kernel_catalog": kernels.vocabulary(),
        "verbs": verbs.published(),
        "component_catalog": component_catalog(),
        "layout_zones": layout_zones(),
    }


def _exists(ruleset_id: str) -> bool:
    return ruleset_id in PROFILES or (OVERLAY_DIR / f"{ruleset_id}.json").is_file()


def _new_id(name: str) -> str:
    """An unused id for a ruleset that so far only has a name."""
    stem = books.slug(name)
    if not stem:
        raise ValueError("a ruleset needs a name")
    candidate, n = stem, 1
    while _exists(candidate):
        n += 1
        tail = f"-{n}"
        candidate = stem[: 32 - len(tail)].rstrip("-") + tail
    return candidate


def profile_revision(profile: dict) -> str:
    return hashlib.sha256(json.dumps(
        {key: value for key, value in profile.items() if key != "revision"},
        sort_keys=True,
    ).encode()).hexdigest()


@contextmanager
def _write_lock():
    # The HTTP host and Studio bridge can be separate processes.
    OVERLAY_DIR.mkdir(parents=True, exist_ok=True)
    with exclusive(OVERLAY_DIR / ".write.lock"):
        yield


def _check_revision(key: str, expected: str | None) -> None:
    if expected is not None:
        actual = profile_for(key, book=True)["revision"] if _exists(key) else ""
        if expected != actual:
            raise ValueError("This ruleset changed on disk. Reload it before saving.")


def delete_profile(ruleset_id: str, *, expected_revision: str | None = None) -> bool:
    """Remove what the rules editor saved for ``ruleset_id``.

    A ruleset made in the editor is gone. A built-in one goes back to the rules
    it shipped with.
    """
    key = str(ruleset_id or "").strip().lower()
    with _write_lock():
        if not _ID.match(key) or not _exists(key):
            raise ValueError("no such ruleset")
        _check_revision(key, expected_revision)
        path = OVERLAY_DIR / f"{key}.json"
        if not path.is_file():
            return False
        path.unlink()
        return True


def save_profile(posted: dict) -> dict:
    """Write a ruleset overlay and return the merged profile.

    The numbers in ``rules`` are what the engine runs for that resolution model.
    The ``book`` is the written rulebook. A ruleset posted with a name and a
    family but no id is new: it gets an id and the family's book.
    """
    if not isinstance(posted, dict):
        raise ValueError("a profile is required")
    family = posted.get("family")
    if family is not None and family not in books.family_ids():
        raise ValueError("pick a family for the ruleset")
    if not posted.get("id"):
        if family is None:
            raise ValueError("pick a family for the ruleset")
        if not books.slug(posted.get("name")):
            raise ValueError("a ruleset needs a name")
    with _write_lock():
        return _save_profile(posted)


def _save_profile(posted: dict) -> dict:
    if "sheet" in posted and posted.get("sheet") not in _SHEETS:
        raise ValueError(
            "sheet must be one of: " + ", ".join(sorted(_SHEETS))
        )
    family = posted.get("family")
    if posted.get("id"):
        ruleset_id = str(posted["id"]).strip().lower()
        if not _ID.match(ruleset_id):
            raise ValueError("a ruleset id is a short lowercase name, like dicebound")
    else:
        ruleset_id = _new_id(posted.get("name"))
    fresh = not _exists(ruleset_id)
    current = profile_for(ruleset_id, book=True)
    _check_revision(ruleset_id, posted.get("revision"))
    engine = ruleset_id in PROFILES
    saved = _read_overlay(ruleset_id) or {}
    # Explicit null clears a declarative kernels block; omit keeps the saved one.
    if "kernels" in posted:
        spec = posted["kernels"]
    else:
        spec = saved.get("kernels")
    if spec is not None:
        if engine:
            raise ValueError("Built-in rulesets cannot replace their engine")
        spec = kernels.validate(spec)
    protocol = spec is not None and spec["host"] == kernels.PROTOCOL_HOST
    if protocol and fresh:
        current = {**profile_for("quorum", book=True), "name": current["name"]}
    if posted.get("sheet") in _SHEETS:
        sheet = posted["sheet"]
    elif fresh and family is not None:
        sheet = books.family_sheet(family)
    elif (
        not engine
        and family is not None
        and family != current.get("family")
        and "sheet" not in posted
    ):
        # Switching family on a custom book takes that family's sheet (blank → pool).
        sheet = books.family_sheet(family)
    else:
        sheet = current.get("sheet")
    if protocol:
        family = sheet = "quorum"
    elif engine:
        family = current["family"]
    elif family is None:
        # An overlay saved before books existed names a sheet and no family.
        kept = not fresh and sheet == current.get("sheet")
        family = current["family"] if kept else books.family_for_sheet(sheet)
    if fresh and sheet == "written":
        # An unknown id reads as a d20 sheet. A new written book has only the
        # numbers its author declares, so none of that sheet's rules are saved.
        current = {**current, "attributes": [], "rules": {}, "sanity": False}
    out = {
        "id": ruleset_id,
        "name": str(posted.get("name") or current.get("name") or ruleset_id).strip()[:80],
        "family": family,
        "sheet": sheet,
        "notes": str(posted.get("notes", current.get("notes")) or "")[:500],
        "voice": str((posted["voice"] if "voice" in posted else current.get("voice")) or "")[:2000],
        "art": _cover_art(posted["art"] if "art" in posted else current.get("art")),
        "credit": _normalize_credit(
            posted["credit"] if "credit" in posted else current.get("credit")
        ),
    }
    if protocol:
        # Protocol overlays run the same absorb check and Frame program as
        # Quorum. Creators change costs and win/lose in kernels.protocol.
        quorum = PROFILES["quorum"]
        out["check_program"] = saved.get("check_program") or quorum["check_program"]
        out["frame_program"] = saved.get("frame_program") or quorum["frame_program"]
    elif saved.get("check_program") and family == saved.get("family"):
        out["check_program"] = saved["check_program"]
        if saved.get("frame_program"):
            out["frame_program"] = saved["frame_program"]
    pinned = posted.get("pinned_check", saved.get("pinned_check"))
    if pinned is None:
        pass
    elif isinstance(pinned, dict) and pinned.get("version") == 1:
        out["pinned_check"] = pinned
    else:
        raise ValueError("The pinned check must be a version 1 program.")
    for flag in _BOOL_KEYS:
        out[flag] = bool(posted[flag]) if flag in posted else bool(current.get(flag))
    if protocol:
        out.update({flag: PROFILES["quorum"][flag] for flag in _BOOL_KEYS})
    attributes = posted.get("attributes", current.get("attributes"))
    if not isinstance(attributes, list):
        raise ValueError("attributes must be a list")
    out["attributes"] = [str(a).strip()[:24] for a in attributes if str(a).strip()][:12]
    labels = posted.get("labels", current.get("labels"))
    if not isinstance(labels, dict):
        raise ValueError("labels must be a map")
    out["labels"] = {
        str(k).strip()[:32]: str(v)[:80]
        for k, v in labels.items() if str(k).strip()
    }
    wait_src = posted.get("wait", current.get("wait"))
    if wait_src is None:
        wait_src = {}
    if not isinstance(wait_src, dict):
        raise ValueError("wait must be a map")
    out["wait"] = _wait(wait_src)
    if "kit" in posted:
        out["kit"] = kits.normalize_kit(posted.get("kit"))
    else:
        out["kit"] = kits.normalize_kit(current.get("kit"))
    if "world" in posted:
        out["world"] = worlds.normalize_world(posted.get("world"))
    else:
        out["world"] = worlds.normalize_world(current.get("world"))
    out["rules"] = merge_rules(out["sheet"], posted.get("rules") if isinstance(posted.get("rules"), dict) else current.get("rules"))
    tuned = out["rules"].get("attributes") or out["rules"].get("abilities")
    if tuned:
        out["attributes"] = [str(a).strip()[:24] for a in tuned if str(a).strip()][:12]
    if "hand_slots" in out["rules"] and "hands" not in posted:
        out["hands"] = int(out["rules"]["hand_slots"]) > 0
    for flag in ("improvised", "reactions", "sanity", "conditions"):
        if flag in out["rules"] and flag not in posted:
            out[flag] = bool(out["rules"][flag])
    if isinstance(out["rules"].get("labels"), dict):
        posted_rules = posted.get("rules") if isinstance(posted.get("rules"), dict) else None
        # A rules editor writes labels inside rules. The top-level map is only
        # the previous mirror, so it must not paint over that edit.
        if isinstance(posted_rules, dict) and isinstance(posted_rules.get("labels"), dict):
            out["rules"]["labels"] = {**out["labels"], **out["rules"]["labels"]}
        else:
            out["rules"]["labels"] = {**out["rules"]["labels"], **out["labels"]}
        out["labels"] = dict(out["rules"]["labels"])
    if isinstance(posted.get("rail"), dict):
        rail = {**(_rail()), **(current.get("rail") or {}), **posted["rail"]}
    else:
        rail = dict(current.get("rail") or _rail())
    if out.get("hands") and not rail.get("hands"):
        rail["hands"] = (out.get("labels") or {}).get("hands") or "Hands"
    if not out.get("hands"):
        rail["hands"] = None
    # Null clears a tab. Keep nulls only for the built-in RHSP keys.
    rail = {
        key: value for key, value in rail.items()
        if value is not None or key in ("play", "you", "pack", "journal", "hands")
    }
    out["rail"] = rail
    if isinstance(posted.get("rail_icons"), dict):
        icons = {
            str(key): str(value).strip()
            for key, value in posted["rail_icons"].items()
            if str(key).strip() and str(value).strip() and str(key) in {
                k for k, v in rail.items() if v
            }
        }
        out["rail_icons"] = icons
    elif isinstance(current.get("rail_icons"), dict):
        out["rail_icons"] = {
            str(key): str(value).strip()
            for key, value in current["rail_icons"].items()
            if str(key).strip() and str(value).strip() and rail.get(str(key))
        }
    else:
        out["rail_icons"] = {}
    if isinstance(posted.get("journal"), list):
        out["journal"] = _journal(*posted["journal"])
    else:
        out["journal"] = _journal(*(current.get("journal") or _JOURNAL_SECTIONS))
    same_book = not fresh and sheet == current.get("sheet") and family == current.get("family")
    if isinstance(posted.get("book"), dict):
        written = posted["book"]
    elif same_book:
        written = current["book"]
    else:
        written = None  # the family's own book
    if "chapter_order" in posted:
        order = posted["chapter_order"]
        if (not isinstance(order, list) or any(chapter not in books.CHAPTER_IDS for chapter in order)
                or len(set(order)) != len(order)):
            raise ValueError("Chapter order must list known chapters without duplicates.")
    else:
        # A partial or older client save must not erase the stored metadata.
        order = saved.get("chapter_order") if same_book else None
    composed = books.compose(family, sheet, engine or protocol, written)
    out["book"] = books.to_store(composed)
    # Refuse unknown card effect kinds / icons / clock verbs before the write.
    verbs.check_book(out["book"])
    if isinstance(order, list):
        out["chapter_order"] = _chapter_order(composed, order)
    stored_rules = saved.get("procedures") if isinstance(saved.get("procedures"), dict) else None
    # Omitted intent keeps the stored document. An absent procedures field
    # never clears it. Replace stores the submission even when it matches the
    # generated preview. Clear removes it and keeps a recoverable copy.
    # Book prose does not create or replace that document.
    intent = str(posted.get("procedures_intent") or "keep")
    if "procedures_intent" in posted and intent not in ("keep", "replace", "clear"):
        raise ValueError("A procedures intent is keep, replace, or clear.")

    if intent == "clear":
        if stored_rules is not None:
            history = list(saved.get("procedures_history") or [])
            history.append({"revision": str(saved.get("revision") or ""), "document": stored_rules})
            out["procedures_history"] = history[-8:]
        stored_rules = None
    elif intent == "replace" and isinstance(posted.get("procedures"), dict):
        out["procedures"] = _studio_document(posted["procedures"], out)
        stored_rules = out["procedures"]
    elif isinstance(posted.get("procedures"), dict):
        from . import procedure_sets
        probe = dict(out)
        if spec is not None:
            probe["kernels"] = spec
        generated = procedure_sets.for_profile(probe)
        echoed = current.get("procedures") if isinstance(current.get("procedures"), dict) else None
        document = posted["procedures"]
        if fresh and stored_rules is None:
            # A new copy has no profile of its own yet. The preview it posts is
            # the source ruleset's generated document, not the blank fallback.
            source_id = posted.get("forked_from")
            if isinstance(source_id, str) and source_id and source_id != ruleset_id:
                source = profile_for(source_id, book=True)
                if isinstance(source.get("procedures"), dict):
                    echoed = source["procedures"]
        if stored_rules is not None and document == stored_rules:
            # The same authored document posted again is not an echo of generated
            # rules. Saving a chapter or a label must never clear it.
            out["procedures"] = stored_rules
        elif document in (generated, echoed):
            # Compare the entire document with the previous and new previews.
            # Changing a rule can regenerate the preview. Editing a resource
            # or its reset independently must survive a save under any name.
            if stored_rules is not None:
                out["procedures"] = stored_rules
        elif stored_rules is not None:
            # Keep, including an omitted intent. A different document in the
            # save is not permission to replace the stored one.
            out["procedures"] = stored_rules
        else:
            out["procedures"] = _studio_document(document, out)
    elif stored_rules is not None:
        out["procedures"] = stored_rules
    if "procedures_history" not in out and isinstance(saved.get("procedures_history"), list):
        out["procedures_history"] = list(saved["procedures_history"])[-8:]
    # Book prose stays on the book. It does not create a procedure, and it
    # does not replace one that is already stored.
    if spec is not None:
        out["kernels"] = spec
    posted_layout = posted.get("layout") if isinstance(posted.get("layout"), dict) else current.get("layout")
    # engine:true only for ids in PROFILES; kernels overlays are declarative, not builtin.
    runtime_status = ("builtin" if engine else "declarative" if "kernels" in out
                      else "procedures" if out.get("procedures", {}).get("procedures") else "book_only")
    layout_profile = {**out, "runtime_status": runtime_status,
                      "quorum": protocol or bool(engine and current.get("quorum"))}
    out["layout"] = normalize_layout(layout_profile, posted_layout)
    forked_from = posted.get("forked_from") or current.get("forked_from")
    if isinstance(forked_from, str) and forked_from and forked_from != ruleset_id:
        out["forked_from"] = forked_from[:80]
    if "ruling_sections" in posted:
        sections = posted.get("ruling_sections")
        if isinstance(sections, list) and sections:
            out["ruling_sections"] = sections
    elif isinstance(saved.get("ruling_sections"), list) and saved["ruling_sections"]:
        out["ruling_sections"] = saved["ruling_sections"]
    starter = posted["starter_party"] if "starter_party" in posted else current.get("starter_party")
    if isinstance(starter, list):
        out["starter_party"] = [dict(row) for row in starter if isinstance(row, dict)]
    if isinstance(posted.get("character"), dict):
        out["character"] = posted["character"]
    elif isinstance(current.get("character"), dict):
        out["character"] = current["character"]
    made = posted["creation"] if "creation" in posted else current.get("creation")
    if made:
        from .creation import own_creation
        out["creation"] = own_creation(made)
    characters = posted["characters"] if "characters" in posted else current.get("characters")
    if characters:
        from .creation import own_characters
        out["characters"] = own_characters(ruleset_id, characters, {**current, **out})
    worlds.check_tables(out.get("world"))
    path = OVERLAY_DIR / f"{ruleset_id}.json"
    tmp = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="w", encoding="utf-8", dir=OVERLAY_DIR, delete=False,
        ) as stream:
            tmp = Path(stream.name)
            stream.write(json.dumps(out, indent=2, ensure_ascii=False) + "\n")
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(tmp, path)
    finally:
        if tmp is not None:
            tmp.unlink(missing_ok=True)
    return profile_for(ruleset_id, book=True)


# -- AI rules assist (Phase B): propose → validate → optional save_profile ----

# Scalars / maps assist may ``set``; book rows use entry ops; numbers use set_rules.
ASSIST_SET_PATHS = frozenset({
    "voice", "labels", "notes", "name", "attributes", "wait",
})


def _copy_book(book: Any) -> dict:
    if not isinstance(book, dict):
        return {chapter: [] for chapter in books.CHAPTER_IDS}
    out: dict[str, list] = {}
    for chapter in books.CHAPTER_IDS:
        rows = book.get(chapter) if isinstance(book.get(chapter), list) else []
        out[chapter] = [copy.deepcopy(row) for row in rows if isinstance(row, dict)]
    return out


def _find_entry(book: dict, entry_id: str, chapter: str | None = None) -> tuple[str, int, dict] | None:
    chapters = (chapter,) if chapter else books.CHAPTER_IDS
    for ch in chapters:
        rows = book.get(ch) or []
        for i, row in enumerate(rows):
            if isinstance(row, dict) and row.get("id") == entry_id:
                return ch, i, row
    return None


def _entry_is_fixed(entry: dict) -> bool:
    """Locked or engine-run entries stay reference-only for assist."""
    return bool(entry.get("locked") or entry.get("runs"))


def _ref_only(entry: dict) -> bool:
    """``{"ref": id}`` (optionally with matching id) — no content rewrite."""
    if not isinstance(entry, dict) or "ref" not in entry:
        return False
    ref = str(entry.get("ref") or "").strip()
    if not ref:
        return False
    # Allow only ref (+ optional id echo); anything else is a content mutation.
    keys = {k for k in entry if k not in ("ref", "id")}
    if keys:
        return False
    eid = entry.get("id")
    if eid is not None and str(eid).strip() and str(eid).strip() != ref:
        return False
    return True


def _strip_assist_entry(entry: dict) -> dict:
    """Custom entries never claim locked/runs/engine; compose re-derives flags."""
    cleaned = {k: v for k, v in entry.items() if k not in ("locked", "runs", "engine", "ref")}
    return cleaned


def _materialize_ruleset_ops(current: dict, ops: list) -> tuple[dict, list[str]]:
    """Apply assist ops onto a profile copy; return (candidate, op_issues)."""
    if not isinstance(ops, list):
        return copy.deepcopy(current), ["ops must be a list"]
    candidate = copy.deepcopy(current)
    candidate["book"] = _copy_book(current.get("book"))
    issues: list[str] = []

    for i, op in enumerate(ops):
        label = f"op {i}"
        if not isinstance(op, dict):
            issues.append(f"{label}: must be a mapping")
            continue
        kind = str(op.get("op") or "").strip().lower()
        if kind == "set":
            path = str(op.get("path") or "").strip()
            if path not in ASSIST_SET_PATHS:
                issues.append(
                    f"{label}: set path {path!r} is not allowed "
                    f"(use upsert_entry/patch_entry/remove_entry for book rows, "
                    f"or set_rules for numbers)"
                )
                continue
            if "value" not in op:
                issues.append(f"{label}: set requires value")
                continue
            value = op.get("value")
            if path == "labels" and value is not None and not isinstance(value, dict):
                issues.append(f"{label}: labels value must be a mapping")
                continue
            if path == "attributes" and value is not None and not isinstance(value, list):
                issues.append(f"{label}: attributes value must be a list")
                continue
            if path == "wait" and value is not None and not isinstance(value, dict):
                issues.append(f"{label}: wait value must be a mapping")
                continue
            candidate[path] = value
        elif kind == "set_rules":
            fields = op.get("fields")
            if not isinstance(fields, dict):
                issues.append(f"{label}: set_rules requires a mapping fields")
                continue
            rules = dict(candidate.get("rules") or {})
            rules.update(fields)
            candidate["rules"] = rules
        elif kind in ("upsert_entry", "patch_entry", "remove_entry"):
            chapter = str(op.get("chapter") or "").strip()
            if chapter not in books.CHAPTER_IDS:
                issues.append(f"{label}: chapter {chapter!r} is not allowed")
                continue
            rows = candidate["book"].setdefault(chapter, [])
            if kind == "upsert_entry":
                entry = op.get("entry")
                if not isinstance(entry, dict):
                    issues.append(f"{label}: upsert_entry requires a mapping entry")
                    continue
                if _ref_only(entry):
                    ref = str(entry["ref"]).strip()
                    found = _find_entry(candidate["book"], ref)
                    if found is None:
                        # Place a reference; compose expands fixed ids on save.
                        rows.append({"ref": ref, "id": ref})
                    elif found[0] != chapter:
                        # Move the fixed entry's slot to the requested chapter.
                        ch, idx, row = found
                        candidate["book"][ch].pop(idx)
                        rows.append(copy.deepcopy(row))
                    # else already present — reference-only is a no-op
                    continue
                rid = str(entry.get("id") or "").strip()
                if not rid:
                    issues.append(f"{label}: upsert_entry requires entry.id")
                    continue
                found = _find_entry(candidate["book"], rid)
                if found is not None and _entry_is_fixed(found[2]):
                    issues.append(
                        f"{label}: entry {rid!r} is locked/runs; "
                        f"mutate only via {{\"ref\": {rid!r}}}"
                    )
                    continue
                if entry.get("engine") is True:
                    issues.append(
                        f"{label}: cannot invent engine:true on a book entry"
                    )
                    continue
                row = _strip_assist_entry(dict(entry))
                row["id"] = rid
                if found is not None:
                    ch, idx, _ = found
                    if ch == chapter:
                        rows[idx] = row
                    else:
                        candidate["book"][ch].pop(idx)
                        rows.append(row)
                else:
                    rows.append(row)
            elif kind == "patch_entry":
                rid = op.get("id")
                if not rid or not isinstance(rid, str):
                    issues.append(f"{label}: patch_entry requires a string id")
                    continue
                fields = op.get("fields")
                if not isinstance(fields, dict):
                    issues.append(f"{label}: patch_entry requires a mapping fields")
                    continue
                found = _find_entry(candidate["book"], rid, chapter)
                if found is None:
                    issues.append(f"{label}: no {chapter} entry with id {rid!r}")
                    continue
                ch, idx, existing = found
                if _entry_is_fixed(existing):
                    issues.append(
                        f"{label}: entry {rid!r} is locked/runs; "
                        f"mutate only via {{\"ref\": {rid!r}}}"
                    )
                    continue
                if fields.get("engine") is True:
                    issues.append(f"{label}: cannot invent engine:true")
                    continue
                row = dict(existing)
                row.update(_strip_assist_entry(fields))
                row["id"] = rid
                candidate["book"][ch][idx] = row
            else:  # remove_entry
                rid = op.get("id")
                if not rid or not isinstance(rid, str):
                    issues.append(f"{label}: remove_entry requires a string id")
                    continue
                found = _find_entry(candidate["book"], rid, chapter)
                if found is None:
                    continue
                ch, idx, existing = found
                if _entry_is_fixed(existing):
                    issues.append(
                        f"{label}: entry {rid!r} is locked/runs and cannot be removed"
                    )
                    continue
                candidate["book"][ch].pop(idx)
        else:
            issues.append(f"{label}: unknown op {kind!r}")

    # Keep the derived engine flag from the loaded profile (never invent it).
    candidate["engine"] = bool(current.get("engine"))
    return candidate, issues


def _validate_ruleset_candidate(candidate: dict) -> list[str]:
    """Hard issues for a materialized profile (no write)."""
    issues: list[str] = []
    if (
        candidate.get("engine")
        and str(candidate.get("id") or "") not in PROFILES
        and candidate.get("runtime_status") not in ("authored", "declarative")
        and not (candidate.get("runtime_status") == "procedures" and candidate.get("procedures"))
    ):
        issues.append("cannot invent engine:true for a custom ruleset id")
    book = candidate.get("book")
    if isinstance(book, dict):
        try:
            # Validate as the editor sees it (full entries), then as stored (refs).
            verbs.check_book(book)
            family = candidate.get("family") or books.family_for_sheet(candidate.get("sheet"))
            sheet = candidate.get("sheet")
            engine = str(candidate.get("id") or "") in PROFILES
            composed = books.compose(family, sheet, engine, book)
            verbs.check_book(books.to_store(composed))
        except ValueError as exc:
            issues.append(str(exc))
    return issues


def apply_ruleset_ops(
    ops: list,
    *,
    ruleset_id: str | None = None,
    profile: dict | None = None,
    commit: bool = False,
) -> dict[str, Any]:
    """Propose ruleset patches: materialize → validate → optional ``save_profile``.

    Never writes when ops are malformed, locked/runs content is mutated (except
    ``{\"ref\": id}``), unknown effect/icon/clock verbs appear, or validation fails.
    """
    gated = _assist_gate("ruleset", ops)
    if gated is not None and not gated.get("ok"):
        current = profile
        if current is None:
            key = str(ruleset_id or "").strip().lower()
            if key and (_exists(key) or key in PROFILES):
                current = profile_for(key, book=True)
        return {
            "ok": False,
            "issues": list(gated.get("issues") or []),
            "warnings": [],
            "profile": dict(current or {}),
        }
    if profile is not None:
        if not isinstance(profile, dict):
            return {
                "ok": False,
                "issues": ["profile must be a mapping"],
                "warnings": [],
                "profile": {},
            }
        current = copy.deepcopy(profile)
        if not current.get("book"):
            rid = str(current.get("id") or ruleset_id or "").strip().lower()
            if rid:
                current = profile_for(rid, book=True)
    else:
        key = str(ruleset_id or "").strip().lower()
        if not key:
            return {
                "ok": False,
                "issues": ["apply_ruleset_ops needs a ruleset_id or profile"],
                "warnings": [],
                "profile": {},
            }
        if not _exists(key) and key not in PROFILES:
            return {
                "ok": False,
                "issues": [f"no such ruleset {key!r}"],
                "warnings": [],
                "profile": {},
            }
        current = profile_for(key, book=True)

    candidate, op_issues = _materialize_ruleset_ops(current, ops)
    if op_issues:
        return {
            "ok": False,
            "issues": op_issues,
            "warnings": [],
            "profile": candidate,
        }

    # Drop assist-only noise before validation / save.
    candidate.pop("revision", None)
    hard = _validate_ruleset_candidate(candidate)
    if hard:
        return {
            "ok": False,
            "issues": hard,
            "warnings": [],
            "profile": candidate,
        }

    if not commit:
        return {
            "ok": True,
            "issues": [],
            "warnings": [],
            "profile": candidate,
        }

    posted = dict(candidate)
    # Preserve optimistic concurrency when the loaded profile carried a revision.
    if current.get("revision"):
        posted["revision"] = current["revision"]
    # Never let a client invent builtin engine membership.
    posted.pop("engine", None)
    try:
        saved = save_profile(posted)
    except ValueError as exc:
        return {
            "ok": False,
            "issues": [str(exc)],
            "warnings": [],
            "profile": candidate,
        }
    return {
        "ok": True,
        "issues": [],
        "warnings": [],
        "profile": saved,
    }
