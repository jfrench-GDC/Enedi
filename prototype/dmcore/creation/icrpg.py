"""Index Card RPG heroes (Master Edition, Alfheim).

Choose a Life Form (two bonuses) and a Type (one starting ability, one starting
loot). Assign 6 points to the six stats and 4 points to the Effort bonuses
(Basic d4, Weapons & Tools d6, Guns d8, Magic & Energy d10, Ultimate d12). One
Heart (10 HP). Defense is 10 + CON + armour loot. Take 4 Basic Loot.
"""
from __future__ import annotations

import random

from . import Result, as_int, check_choice, creation_rules, field, need_name, option, ratings, text_list

ID = "icrpg"

STATS = ["STR", "DEX", "CON", "INT", "WIS", "CHA"]
EFFORTS = {"Basic": 4, "Weapons": 6, "Guns": 8, "Magic": 10, "Ultimate": 12}
LIFE_FORMS = {
    "Human": {"INT": 1, "CHA": 1}, "Dwarf": {"STR": 1, "CON": 1}, "Elf": {"DEX": 1, "CHA": 1},
    "Torton": {"CON": 1, "Magic": 1}, "Gerblin": {"DEX": 1, "Guns": 1},
}
TYPES = {
    "Warrior": (["Slayer", "Defender", "Pit Fighter"], ["Weapon Gem", "Shield Glove", "Battle Standard"]),
    "Hunter": (["Quick Draw", "Dead Eye", "Trap Expert"], ["Crystal Scope", "Arcane Cartridge", "Trap Launcher"]),
    "Shadow": (["Assassin", "Thief", "Scout"], ["Dagger Kit", "Spider Claws", "Pocket Cloak"]),
    "Bard": (["Battle Hymn", "Provoker", "Thespian"], ["Fine Instrument", "Heirloom", "Reverse Cloak"]),
    "Mage": (["Spell Scholar", "Wild Power", "Dark Pact"], ["Astral Grimoire", "Memory Ring", "The Master's Skull"]),
    "Priest": (["Elemental", "Healer", "Monk"], ["Greenstaff", "Book of Truths", "Amber Beads"]),
}
BASIC_LOOT = {
    "Adventurer's Pack": 0, "Miner's Pack": 0, "Polar Pack": 0, "Fisherman's Satchel": 0, "Mender's Toolbox": 0,
    "Healer's Case": 0, "Climbing Gear": 0, "Mixed Armor Garb": 2, "Heavy Plate and Chain Armor": 4,
    "Common Shield": 2, "Iron Shield": 3, "Traveler's Garb": 1, "Sword and Scabbard": 0,
    "Battle Axe and Harness": 0, "Spearman's Kit": 0, "Bow and Quiver": 0, "Crossbow and Bolt Kit": 0,
    "Warhammer": 0, "Great Sword": 0, "Knife Belt": 0, "Knight's Weapon Kit": 0, "Quarter Staff and Wraps": 0,
    "Exotic Weaponry": 0, "Maps": 0,
}


def schema(profile: dict) -> dict:
    return {
        "title": "Hero (ICRPG)",
        "summary": "Life form and type, 6 stat points, 4 effort points, one starting ability and loot, 4 basic loot.",
        "sections": [
            {"id": "identity", "title": "Hero", "kind": "fields", "fields": [
                field("name", "Name"),
                field("life_form", "Life form", "choice", options=[
                    option(n, n, ", ".join(f"+{v} {k}" for k, v in b.items())) for n, b in LIFE_FORMS.items()]),
                field("type", "Type", "choice", options=[option(n) for n in TYPES]),
                field("starting_ability", "Starting ability", "choice", options=[
                    option(a, a, t) for t, (abilities, _) in TYPES.items() for a in abilities]),
                field("starting_loot", "Starting loot", "choice", options=[
                    option(item, item, t) for t, (_, loot) in TYPES.items() for item in loot]),
                field("concept", "Story", placeholder="What just pushed you onto the road?")]},
            {"id": "stat_points", "title": "Stats (6 points)", "kind": "ratings", "key": "stat_points", "signed": True,
             "items": [{"name": s, "min": 0, "max": 6, "step": 1} for s in STATS]},
            {"id": "effort_points", "title": "Effort (4 points)", "kind": "ratings", "key": "effort_points", "signed": True,
             "items": [{"name": e, "min": 0, "max": 4, "step": 1} for e in EFFORTS if e != "Ultimate"]},
            {"id": "loot", "title": "Basic loot", "kind": "picks", "key": "basic_loot", "options": list(BASIC_LOOT),
             "min": 4, "max": 4},
            {"id": "derived", "title": "Hero", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "hearts", "label": "Hearts"},
                {"key": "defense", "label": "Defense"},
                *({"key": f"stats.{s}", "label": s} for s in STATS),
                *({"key": f"effort_bonus.{e}", "label": f"{e} (d{d})"} for e, d in EFFORTS.items())]},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result, "hero")
    rules = creation_rules(profile)
    life = LIFE_FORMS.get(str(sheet.get("life_form") or "")) if check_choice(
        result, "life_form", [option(n) for n in LIFE_FORMS], "Life form") else None
    kind = TYPES.get(str(sheet.get("type") or "")) if check_choice(
        result, "type", [option(n) for n in TYPES], "Type") else None
    if kind:
        if sheet.get("starting_ability") not in kind[0]:
            result.issue(f"Choose a {sheet['type']} starting ability: {', '.join(kind[0])}.")
        if sheet.get("starting_loot") not in kind[1]:
            result.issue(f"Choose a {sheet['type']} starting loot: {', '.join(kind[1])}.")
    points = ratings(sheet, "stat_points")
    effort_pts = ratings(sheet, "effort_points")
    for name in points:
        if name not in STATS:
            result.issue(f"{name} is not a stat.")
    for name in effort_pts:
        if name not in EFFORTS:
            result.issue(f"{name} is not an Effort.")
    result.budget("Stat points", sum(points.values()), as_int(rules.get("stat_points"), 6), section="stat_points")
    result.budget("Effort points", sum(effort_pts.values()), as_int(rules.get("effort_points"), 4), section="effort_points")
    life = life or {}
    stats = {s: points.get(s, 0) + life.get(s, 0) for s in STATS}
    for s, v in stats.items():
        if v > 10:
            result.issue(f"{s} cannot exceed +10.")
    bonus = {e: effort_pts.get(e, 0) + life.get(e, 0) for e in EFFORTS}
    loot = text_list(sheet, "basic_loot")
    for item in loot:
        if item not in BASIC_LOOT:
            result.issue(f"{item} is not Alfheim basic loot.")
    if len(loot) != 4:
        result.issue(f"Take 4 basic loot ({len(loot)} chosen).")
    armour = sum(BASIC_LOOT.get(item, 0) for item in loot)
    sheet["stat_points"], sheet["effort_points"], sheet["basic_loot"] = points, effort_pts, loot
    sheet["stats"] = stats
    sheet["effort"] = dict(EFFORTS)
    sheet["effort_bonus"] = bonus
    sheet["hearts"] = 1
    sheet["hp"] = sheet["max_hp"] = 10
    sheet["defense"] = 10 + stats["CON"] + armour
    sheet["ac"] = sheet["defense"]
    sheet["loot"] = ([sheet.get("starting_loot")] if sheet.get("starting_loot") else []) + loot
    sheet["features"] = [f"Starting ability: {sheet.get('starting_ability')}"] if sheet.get("starting_ability") else []
    return result
