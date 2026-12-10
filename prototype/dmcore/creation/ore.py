"""One-Roll Engine characters (Reign's six stats and skill list).

Point build: every stat starts at 1d; 75 points buy more. A stat die costs 5,
a skill die 1, an Expert Die 1, a Master Die 5. No stat above 5d, no skill
above 5d, and no pool (stat + skill) above 10 dice. Health is a silhouette of
hit locations: head 4 boxes, torso 10, each arm and leg 5. ``skills`` carries
the full pool for each skill (what a roll uses); ``skill_dice`` the dice
bought.
"""
from __future__ import annotations

import random

from . import Result, as_int, creation_rules, field, identity, need_name, ratings, text_list

ID = "ore"

STATS = ["Body", "Coordination", "Sense", "Knowledge", "Command", "Charm"]
SKILLS = {
    "Body": ["Athletics", "Endurance", "Fight", "Parry", "Run", "Vigor"],
    "Coordination": ["Climb", "Dodge", "Ride", "Stealth", "Weapon (Sword)", "Weapon (Bow)", "Weapon (Spear)"],
    "Sense": ["Direction", "Eerie", "Empathy", "Hearing", "Scrutinize", "Sight", "Taste/Touch/Smell"],
    "Knowledge": ["Healing", "Language (Native)", "Lore", "Strategy", "Tactics", "Student (Law)"],
    "Command": ["Haggle", "Inspire", "Intimidate"],
    "Charm": ["Fascinate", "Graces", "Jest", "Lie", "Plead"],
}
LOCATIONS = {"Head (10)": 4, "Torso (7–9)": 10, "Right arm (5–6)": 5, "Left arm (3–4)": 5,
             "Right leg (2)": 5, "Left leg (1)": 5}


def schema(profile: dict) -> dict:
    stats = list(profile.get("attributes") or STATS)
    return {
        "title": "Character (ORE)",
        "summary": "Every stat starts at 1d; spend 75 points: stat dice 5, skill dice 1, Expert 1, Master 5.",
        "sections": [
            identity(noun="Character"),
            {"id": "stats", "title": "Stats", "kind": "ratings", "key": "stats", "dice": True,
             "items": [{"name": s, "min": 1, "max": 5, "step": 1, "base": 1} for s in stats]},
            {"id": "skill_dice", "title": "Skills", "kind": "ratings", "key": "skill_dice", "dice": True,
             "groups": {s: SKILLS.get(s, []) for s in stats},
             "items": [{"name": k, "min": 0, "max": 5, "step": 1} for s in stats for k in SKILLS.get(s, [])]},
            {"id": "expert", "title": "Expert & Master Dice", "kind": "list", "key": "special_dice", "min": 0, "max": 6,
             "help": "e.g. Expert Die: Fight (1) or Master Die: Dodge (5)"},
            {"id": "advantages", "title": "Advantages (cost)", "kind": "list", "key": "advantages", "min": 0, "max": 6,
             "help": "e.g. Money (2), Status (3)"},
            {"id": "skills", "title": "Pools (stat + skill)", "kind": "derived", "key": "skills"},
            {"id": "locations", "title": "Hit locations", "kind": "derived", "key": "locations"},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 12},
        ],
    }


def _cost(line: str) -> int:
    import re
    m = re.search(r"\((\d+)\)\s*$", line)
    return int(m.group(1)) if m else 0


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result)
    rules = creation_rules(profile)
    stats_names = list(profile.get("attributes") or STATS)
    rated = ratings(sheet, "stats")
    stats = {}
    for s in stats_names:
        value = rated.get(s, 1)
        if not 1 <= value <= 5:
            result.issue(f"{s} must be 1d–5d.")
        stats[s] = value
    dice = ratings(sheet, "skill_dice")
    under = {k: s for s in stats_names for k in SKILLS.get(s, [])}
    pools = {}
    for name, value in dice.items():
        if not value:
            continue
        stat = under.get(name)
        if stat is None:
            result.issue(f"{name} is not a skill under any stat.")
            continue
        if not 0 <= value <= 5:
            result.issue(f"{name} must be 0–5 dice.")
        pool = stats[stat] + value
        if pool > 10:
            result.issue(f"{name} makes a {pool}-die pool; no pool goes above 10.")
        pools[name] = min(10, pool)
    specials = text_list(sheet, "special_dice")
    advantages = text_list(sheet, "advantages")
    spent = (sum(v - 1 for v in stats.values()) * 5 + sum(dice.values())
             + sum(_cost(s) for s in specials) + sum(_cost(a) for a in advantages))
    for line in specials:
        low = line.lower()
        if not (low.startswith("expert die") or low.startswith("master die")):
            result.issue(f"“{line}” should read Expert Die: Skill (1) or Master Die: Skill (5).")
        elif low.startswith("master die") and _cost(line) != 5:
            result.issue("A Master Die costs 5 points.")
        elif low.startswith("expert die") and _cost(line) != 1:
            result.issue("An Expert Die costs 1 point.")
    result.budget("Build points", spent, as_int(rules.get("points"), 75), section="stats")
    sheet["stats"] = stats
    sheet["skill_dice"] = {k: v for k, v in dice.items() if v}
    sheet["skills"] = pools
    sheet["special_dice"] = specials
    sheet["advantages"] = advantages
    sheet["locations"] = {k: {"boxes": v, "shock": 0, "killing": 0} for k, v in LOCATIONS.items()}
    sheet["hp"] = sheet["max_hp"] = sum(LOCATIONS.values())
    sheet["gear"] = text_list(sheet, "gear")
    return result
