"""Old-school (B/X) first-level characters.

Roll 3d6 in order. Pick a class whose minimums you meet (dwarf CON 9, elf INT 9,
halfling DEX 9 and CON 9). You may lower STR, INT or WIS by 2 to raise the prime
requisite by 1 (never below 9; CON and CHA never lowered, DEX only raised).
Roll the class hit die (+CON, at least 1). Saving throws, THAC0 19, thief
skills and descending AC come from the class and armour tables.
"""
from __future__ import annotations

import random

from . import Result, as_int, check_choice, creation_rules, field, need_name, option, ratings, text_list

ID = "osr"

ABILITIES = ["STR", "INT", "WIS", "DEX", "CON", "CHA"]
SAVES = ["Death", "Wands", "Paralysis", "Breath", "Spells"]
# name: (hit die, prime requisites, minimums, saves, features)
CLASSES = {
    "Cleric": (6, ["WIS"], {}, [11, 12, 14, 16, 15], ["Turn undead", "Spells from 2nd level", "No edged weapons"]),
    "Fighter": (8, ["STR"], {}, [12, 13, 14, 15, 16], ["Any armour and weapon"]),
    "Magic-User": (4, ["INT"], {}, [13, 14, 13, 16, 15], ["Spellbook: one 1st-level spell", "No armour", "Dagger only"]),
    "Thief": (4, ["DEX"], {}, [13, 14, 13, 16, 15], ["Thief skills", "Backstab (+4, ×2 damage)", "Leather armour only"]),
    "Dwarf": (8, ["STR"], {"CON": 9}, [8, 9, 10, 13, 12], ["Infravision 60'", "Detect construction tricks", "Listen at doors 2-in-6"]),
    "Elf": (6, ["INT", "STR"], {"INT": 9}, [12, 13, 13, 15, 15], ["Infravision 60'", "Detect secret doors 2-in-6", "Immune to ghoul paralysis", "Spellbook: one 1st-level spell"]),
    "Halfling": (6, ["DEX", "STR"], {"DEX": 9, "CON": 9}, [8, 9, 10, 13, 12], ["Hide 90% outdoors", "+1 missiles", "−2 AC vs large foes"]),
}
THIEF = {"Climb Sheer Surfaces": 87, "Find/Remove Traps": 10, "Hide in Shadows": 10, "Move Silently": 20,
         "Open Locks": 15, "Pick Pockets": 20}
ARMOUR = {"None": 9, "Leather": 7, "Chain mail": 5, "Plate mail": 3}
WEAPONS = {"Dagger": "1d4", "Short sword": "1d6", "Sword": "1d8", "Two-handed sword": "1d10", "Mace": "1d6",
           "War hammer": "1d6", "Hand axe": "1d6", "Battle axe": "1d8", "Spear": "1d6", "Staff": "1d4",
           "Short bow": "1d6", "Long bow": "1d6", "Crossbow": "1d6", "Sling": "1d4"}
ALIGNMENTS = ["Lawful", "Neutral", "Chaotic"]


def mod(score: int) -> int:
    score = int(score)
    if score <= 3:
        return -3
    if score <= 5:
        return -2
    if score <= 8:
        return -1
    if score <= 12:
        return 0
    if score <= 15:
        return 1
    if score <= 17:
        return 2
    return 3


def schema(profile: dict) -> dict:
    return {
        "title": "Adventurer (B/X)",
        "summary": "Roll 3d6 in order, choose a class you qualify for, adjust the prime requisite, roll hit points.",
        "sections": [
            {"id": "identity", "title": "Adventurer", "kind": "fields", "fields": [
                field("name", "Name"),
                field("class", "Class", "choice", options=[
                    option(n, n, f"d{c[0]}; prime {', '.join(c[1])}" + (f"; needs {', '.join(f'{a} {v}' for a, v in c[2].items())}" if c[2] else ""))
                    for n, c in CLASSES.items()]),
                field("alignment", "Alignment", "choice", options=[option(a) for a in ALIGNMENTS]),
                field("background", "Background", "longtext"), field("look", "Look", "longtext")]},
            {"id": "rolled", "title": "Rolled abilities (3d6 in order)", "kind": "ratings", "key": "rolled",
             "roll": True, "roll_label": "Roll 3d6 in order", "locked": True,
             "items": [{"name": a, "min": 3, "max": 18, "step": 1} for a in ABILITIES]},
            {"id": "scores", "title": "Adjusted scores", "kind": "ratings", "key": "scores",
             "help": "Lower STR, INT or WIS by 2 to raise a prime requisite by 1 (not below 9).",
             "items": [{"name": a, "min": 3, "max": 18, "step": 1} for a in ABILITIES]},
            {"id": "hp", "title": "Hit points", "kind": "fields", "roll": True, "roll_label": "Roll hit die",
             "fields": [field("hp_roll", "Hit die roll", "number", min=1, max=8)]},
            {"id": "kit", "title": "Arms & armour", "kind": "fields", "fields": [
                field("weapon", "Weapon", "choice", options=[option(n, n, d) for n, d in WEAPONS.items()]),
                field("armour", "Armour", "choice", options=[option(n, n, f"AC {v}") for n, v in ARMOUR.items()]),
                field("shield", "Shield", "choice", options=[option("No"), option("Yes", "Shield", "AC −1")])]},
            {"id": "derived", "title": "Combat & saves", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "ac", "label": "AC"}, {"key": "thac0", "label": "THAC0"},
                {"key": "to_hit", "label": "Melee bonus"}, {"key": "damage", "label": "Damage"},
                *({"key": f"stats.{s}", "label": s} for s in SAVES)]},
            {"id": "skills", "title": "Thief skills", "kind": "derived", "key": "thief_skills", "when": {"class": ["Thief"]}},
            {"id": "spells", "title": "Spells", "kind": "list", "key": "spells", "min": 0, "max": 1},
            {"id": "languages", "title": "Languages", "kind": "list", "key": "languages", "min": 1, "max": 6},
            {"id": "gear", "title": "Equipment", "kind": "list", "key": "gear", "min": 0, "max": 16},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result, "adventurer")
    if roll == "rolled":
        sheet["rolled"] = {a: sum(rng.randint(1, 6) for _ in range(3)) for a in ABILITIES}
        sheet["scores"] = dict(sheet["rolled"])
    cls_name = str(sheet.get("class") or "").strip()
    cls = CLASSES.get(cls_name) if check_choice(result, "class", [option(n) for n in CLASSES], "Class") else None
    if cls is None:
        cls_name, cls = "Fighter", CLASSES["Fighter"]
    hd, primes, minimums, saves, features = cls
    if roll == "hp":
        sheet["hp_roll"] = rng.randint(1, hd)

    rolled = ratings(sheet, "rolled")
    if len([a for a in ABILITIES if a in rolled]) != 6:
        result.issue("Roll 3d6 in order for all six abilities.")
    scores = ratings(sheet, "scores") or dict(rolled)
    raised = lowered = 0
    for a in ABILITIES:
        r, s = rolled.get(a, 10), scores.setdefault(a, rolled.get(a, 10))
        if not 3 <= r <= 18:
            result.issue(f"Rolled {a} must be 3–18.")
        if s > r:
            if a not in primes:
                result.issue(f"Only a prime requisite ({', '.join(primes)}) may be raised.")
            raised += s - r
        elif s < r:
            if a not in ("STR", "INT", "WIS") or a in primes:
                result.issue(f"{a} cannot be lowered.")
            if s < 9:
                result.issue(f"{a} cannot be lowered below 9.")
            lowered += r - s
    if lowered and lowered != raised * 2:
        result.issue(f"Lowering {lowered} points buys {lowered // 2} in the prime requisite (you raised {raised}).")
    if raised and lowered < raised * 2:
        result.issue("Each point of prime requisite costs two points lowered.")
    for a, need in minimums.items():
        if scores[a] < need:
            result.issue(f"A {cls_name.lower()} needs {a} {need}.")
    sheet["rolled"], sheet["scores"] = {a: rolled.get(a, 10) for a in ABILITIES}, {a: scores[a] for a in ABILITIES}
    mods = {a: mod(scores[a]) for a in ABILITIES}
    sheet["abilities"] = mods
    check_choice(result, "alignment", [option(a) for a in ALIGNMENTS], "Alignment")

    hp_roll = as_int(sheet.get("hp_roll"), 0)
    if not 1 <= hp_roll <= hd:
        result.issue(f"Roll the d{hd} hit die.")
        hp_roll = max(1, min(hd, hp_roll))
    sheet["hp_roll"] = hp_roll
    sheet["hp"] = sheet["max_hp"] = max(1, hp_roll + mods["CON"])

    armour = str(sheet.get("armour") or "None")
    shield = str(sheet.get("shield") or "No") == "Yes"
    if armour not in ARMOUR:
        result.issue(f"{armour} is not armour in these rules.")
        armour = "None"
    if cls_name == "Magic-User" and (armour != "None" or shield):
        result.issue("Magic-users wear no armour and carry no shield.")
    if cls_name == "Thief" and (armour not in ("None", "Leather") or shield):
        result.issue("Thieves wear leather armour at most, with no shield.")
    weapon = str(sheet.get("weapon") or "")
    if weapon not in WEAPONS:
        result.issue("Choose a weapon.")
        weapon = "Dagger"
    if cls_name == "Cleric" and weapon not in ("Mace", "War hammer", "Staff", "Sling"):
        result.issue("Clerics use only blunt weapons.")
    if cls_name == "Magic-User" and weapon != "Dagger":
        result.issue("Magic-users may use only a dagger.")
    if cls_name == "Halfling" and weapon in ("Two-handed sword", "Long bow"):
        result.issue("Halflings cannot use two-handed swords or long bows.")
    if cls_name == "Dwarf" and weapon in ("Two-handed sword", "Long bow"):
        result.issue("Dwarves cannot use two-handed swords or long bows.")
    ac = ARMOUR[armour] - (1 if shield else 0) - mods["DEX"]
    sheet["ac"] = ac
    sheet["thac0"] = 19
    ranged = weapon in ("Short bow", "Long bow", "Crossbow", "Sling")
    sheet["to_hit"] = (mods["DEX"] + (1 if cls_name == "Halfling" else 0)) if ranged else mods["STR"]
    die = WEAPONS[weapon]
    sheet["damage"] = die if ranged or not mods["STR"] else f"{die}{mods['STR']:+d}"
    sheet["weapons"] = [{"name": weapon, "damage": sheet["damage"], "attack": f"THAC0 19, {sheet['to_hit']:+d}"}]
    sheet["stats"] = {name: value - (mods["WIS"] if name in ("Wands", "Spells") else 0)
                      for name, value in zip(SAVES, saves)}
    sheet["saves"] = dict(sheet["stats"])
    skills = {"Attack": sheet["to_hit"]}
    if cls_name == "Thief":
        sheet["thief_skills"] = dict(THIEF, **{"Hear Noise (in 6)": 2})
        skills.update(THIEF)
    sheet["skills"] = skills
    spells = text_list(sheet, "spells")
    if cls_name in ("Magic-User", "Elf") and len(spells) != 1:
        result.issue("A starting spellbook holds one 1st-level spell.")
    if cls_name not in ("Magic-User", "Elf") and spells:
        result.issue("Only magic-users and elves start with a spell.")
    sheet["spells"] = spells
    languages = text_list(sheet, "languages") or ["Common", f"{sheet.get('alignment') or 'Neutral'} alignment tongue"]
    extra = max(0, mods["INT"])
    if len(languages) > 2 + extra + (4 if cls_name in ("Dwarf", "Elf", "Halfling") else 0):
        result.issue(f"INT {scores['INT']} allows {extra} extra language{'s' if extra != 1 else ''}.")
    sheet["languages"] = languages
    sheet["features"] = features
    sheet["level"] = 1
    sheet["gear"] = text_list(sheet, "gear")
    return result
