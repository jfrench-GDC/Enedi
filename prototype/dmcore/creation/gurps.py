"""GURPS 4th edition characters (150-point heroes).

Attributes from 10: ST ±10/level, DX ±20, IQ ±20, HT ±10. Secondary: HP = ST
(±2), Will = IQ (±5), Per = IQ (±5), FP = HT (±3), Basic Speed = (HT+DX)/4
(±5 per 0.25), Basic Move = Speed (±5), Dodge = Move-speed + 3. Skills cost
1/2/4/8 points (+4 per level after) for attribute +0/+1/+2/+3 on Easy, −1 on
Average, −2 on Hard, −3 on Very Hard. Advantages cost points; Disadvantages give
up to 50 and Quirks up to 5 more. Damage (thrust/swing) follows ST.
"""
from __future__ import annotations

import random
import re

from . import Result, as_int, creation_rules, field, identity, need_name, ratings, text_list

ID = "gurps"

ATTR_COST = {"ST": 10, "DX": 20, "IQ": 20, "HT": 10}
SECONDARY_COST = {"HP": 2, "Will": 5, "Per": 5, "FP": 3}
DIFF = {"E": 0, "A": -1, "H": -2, "VH": -3}
SKILLS = {
    "Acrobatics": ("DX", "H"), "Acting": ("IQ", "A"), "Area Knowledge": ("IQ", "E"), "Axe/Mace": ("DX", "A"),
    "Bow": ("DX", "A"), "Brawling": ("DX", "E"), "Broadsword": ("DX", "A"), "Camouflage": ("IQ", "E"),
    "Carousing": ("HT", "E"), "Climbing": ("DX", "A"), "Computer Operation": ("IQ", "E"),
    "Criminology": ("IQ", "A"), "Diagnosis": ("IQ", "H"), "Diplomacy": ("IQ", "H"), "Driving": ("DX", "A"),
    "Electronics Repair": ("IQ", "A"), "Fast-Talk": ("IQ", "A"), "First Aid": ("IQ", "E"), "Forensics": ("IQ", "H"),
    "Guns (Pistol)": ("DX", "E"), "Guns (Rifle)": ("DX", "E"), "Hidden Lore": ("IQ", "A"), "Hiking": ("HT", "A"),
    "History": ("IQ", "H"), "Holdout": ("IQ", "A"), "Intimidation": ("Will", "A"), "Interrogation": ("IQ", "A"),
    "Judo": ("DX", "H"), "Karate": ("DX", "H"), "Knife": ("DX", "E"), "Law": ("IQ", "H"), "Leadership": ("IQ", "A"),
    "Lockpicking": ("IQ", "A"), "Mechanic": ("IQ", "A"), "Naturalist": ("IQ", "H"), "Navigation": ("IQ", "A"),
    "Observation": ("Per", "A"), "Occultism": ("IQ", "A"), "Physician": ("IQ", "H"), "Pickpocket": ("DX", "H"),
    "Rapier": ("DX", "A"), "Research": ("IQ", "A"), "Riding": ("DX", "A"), "Running": ("HT", "A"),
    "Savoir-Faire": ("IQ", "E"), "Search": ("Per", "A"), "Shadowing": ("IQ", "A"), "Shield": ("DX", "E"),
    "Shortsword": ("DX", "A"), "Smallsword": ("DX", "A"), "Spear": ("DX", "A"), "Stealth": ("DX", "A"),
    "Streetwise": ("IQ", "A"), "Survival": ("Per", "A"), "Swimming": ("HT", "E"), "Tactics": ("IQ", "H"),
    "Thaumatology": ("IQ", "VH"), "Thrown Weapon (Knife)": ("DX", "E"), "Tracking": ("Per", "A"),
    "Traps": ("IQ", "A"), "Two-Handed Sword": ("DX", "A"), "Wrestling": ("DX", "A"),
}
MELEE = {"Axe/Mace", "Brawling", "Broadsword", "Judo", "Karate", "Knife", "Rapier", "Shortsword", "Smallsword",
         "Spear", "Two-Handed Sword", "Wrestling"}
DAMAGE = {7: ("1d-3", "1d-2"), 8: ("1d-3", "1d-2"), 9: ("1d-2", "1d-1"), 10: ("1d-2", "1d"), 11: ("1d-1", "1d+1"),
          12: ("1d-1", "1d+2"), 13: ("1d", "2d-1"), 14: ("1d", "2d"), 15: ("1d+1", "2d+1"), 16: ("1d+1", "2d+2"),
          17: ("1d+2", "3d-1"), 18: ("1d+2", "3d"), 19: ("2d-1", "3d+1"), 20: ("2d-1", "3d+2")}
COSTED = re.compile(r"^(.*?)\s*\[\s*([+-]?\d+)\s*\]\s*$")


def skill_level(points: int, attr: int, difficulty: str) -> int | None:
    if points <= 0:
        return None
    if points == 1:
        step = 0
    elif points < 4:
        step = 1
    elif points < 8:
        step = 2
    else:
        step = 3 + (points - 8) // 4
    return attr + DIFF[difficulty] + step


def _traits(lines: list[str]) -> list[tuple[str, int]]:
    out = []
    for line in lines:
        m = COSTED.match(line)
        out.append((m.group(1).strip(), int(m.group(2))) if m else (line, 0))
    return out


def schema(profile: dict) -> dict:
    rules = creation_rules(profile)
    return {
        "title": "Character (GURPS)",
        "summary": f"{as_int(rules.get('points'), 150)} character points: attributes, secondary characteristics, "
                   "advantages, disadvantages (to −50), quirks and skills.",
        "sections": [
            identity(noun="Character"),
            {"id": "attributes", "title": "Attributes", "kind": "ratings", "key": "attributes",
             "items": [{"name": a, "min": 7, "max": 20, "step": 1, "base": 10, "cost": c} for a, c in ATTR_COST.items()]},
            {"id": "secondary", "title": "Secondary adjustments", "kind": "ratings", "key": "secondary",
             "signed": True, "items": [{"name": n, "min": -3, "max": 5, "step": 1, "cost": c} for n, c in SECONDARY_COST.items()]
             + [{"name": "Basic Speed", "min": -2, "max": 4, "step": 1, "cost": 5, "help": "per ±0.25"},
                {"name": "Basic Move", "min": -2, "max": 3, "step": 1, "cost": 5}]},
            {"id": "advantages", "title": "Advantages", "kind": "list", "key": "advantages", "min": 0, "max": 10,
             "help": "Name [cost], e.g. Combat Reflexes [15]"},
            {"id": "disadvantages", "title": "Disadvantages", "kind": "list", "key": "disadvantages", "min": 0, "max": 8,
             "help": "Name [cost], e.g. Code of Honour (Gentleman's) [-10]"},
            {"id": "quirks", "title": "Quirks", "kind": "list", "key": "quirks", "min": 0, "max": 5, "help": "Each is [-1]"},
            {"id": "skill_points", "title": "Skills (points)", "kind": "ratings", "key": "skill_points",
             "items": [{"name": s, "min": 0, "max": 24, "step": 1, "help": f"{a}/{d}"} for s, (a, d) in SKILLS.items()]},
            {"id": "derived", "title": "Characteristics", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "fp", "label": "FP"}, {"key": "stats.Will", "label": "Will"},
                {"key": "stats.Per", "label": "Per"}, {"key": "stats.Basic Speed", "label": "Basic Speed"},
                {"key": "stats.Basic Move", "label": "Basic Move"}, {"key": "stats.Dodge", "label": "Dodge"},
                {"key": "stats.Parry", "label": "Parry"}, {"key": "stats.Block", "label": "Block"},
                {"key": "thrust", "label": "Thrust"}, {"key": "swing", "label": "Swing"},
                {"key": "points_left", "label": "Unspent points"}]},
            {"id": "skills", "title": "Skill levels", "kind": "derived", "key": "skills"},
            {"id": "gear", "title": "Equipment", "kind": "list", "key": "gear", "min": 0, "max": 16},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result)
    rules = creation_rules(profile)
    raw = ratings(sheet, "attributes")
    attrs = {a: raw.get(a, 10) for a in ATTR_COST}
    spent = sum((attrs[a] - 10) * c for a, c in ATTR_COST.items())
    for a, v in attrs.items():
        if not 7 <= v <= 20:
            result.issue(f"{a} {v} is outside a hero's 7–20.")
    sec = ratings(sheet, "secondary")
    for name in sec:
        if name not in SECONDARY_COST and name not in ("Basic Speed", "Basic Move"):
            result.issue(f"{name} is not a secondary characteristic.")
    spent += sum(sec.get(n, 0) * c for n, c in SECONDARY_COST.items())
    spent += (sec.get("Basic Speed", 0) + sec.get("Basic Move", 0)) * 5
    hp = attrs["ST"] + sec.get("HP", 0)
    will = attrs["IQ"] + sec.get("Will", 0)
    per = attrs["IQ"] + sec.get("Per", 0)
    fp = attrs["HT"] + sec.get("FP", 0)
    speed = (attrs["HT"] + attrs["DX"]) / 4 + sec.get("Basic Speed", 0) * 0.25
    move = int(speed) + sec.get("Basic Move", 0)
    if abs(sec.get("HP", 0)) > attrs["ST"] * 0.3:
        result.issue("HP may differ from ST by at most ±30%.")

    adv = _traits(text_list(sheet, "advantages"))
    dis = _traits(text_list(sheet, "disadvantages"))
    quirks = text_list(sheet, "quirks")
    for name, cost in adv:
        if cost <= 0:
            result.issue(f"Give {name} its point cost, e.g. {name} [15].")
    for name, cost in dis:
        if cost >= 0:
            result.issue(f"Give {name} its negative cost, e.g. {name} [-10].")
    dis_total = sum(c for _, c in dis)
    limit = as_int(rules.get("disadvantage_limit"), -50)
    if dis_total < limit:
        result.issue(f"Disadvantages total {dis_total}; the limit is {limit}.")
    if len(quirks) > 5:
        result.issue("At most five quirks.")
    spent += sum(c for _, c in adv) + dis_total - len(quirks)
    combat_reflexes = any(n.lower().startswith("combat reflexes") for n, _ in adv)

    points = ratings(sheet, "skill_points")
    base = {"ST": attrs["ST"], "DX": attrs["DX"], "IQ": attrs["IQ"], "HT": attrs["HT"], "Will": will, "Per": per}
    levels = {}
    for name, pts in points.items():
        if name not in SKILLS:
            result.issue(f"{name} is not on this skill list.")
            continue
        if pts not in (0, 1, 2) and pts % 4:
            result.issue(f"{name}: skills cost 1, 2, 4, 8, 12 … points.")
        attr, diff = SKILLS[name]
        level = skill_level(pts, base[attr], diff)
        if level is not None:
            levels[name] = level
            spent += pts
    total = as_int(rules.get("points"), 150)
    result.budget("Character points", spent, total, section="attributes")

    melee = [levels[s] for s in levels if s in MELEE]
    parry = (max(melee) // 2 + 3 + (1 if combat_reflexes else 0)) if melee else None
    block = (levels["Shield"] // 2 + 3 + (1 if combat_reflexes else 0)) if "Shield" in levels else None
    dodge = int(speed) + 3 + (1 if combat_reflexes else 0)
    stats = {"Will": will, "Per": per, "Basic Speed": speed, "Basic Move": move, "Dodge": dodge, "HP": hp, "FP": fp}
    if parry is not None:
        stats["Parry"] = parry
    if block is not None:
        stats["Block"] = block
    sheet["attributes"] = attrs
    sheet["secondary"] = {k: v for k, v in sec.items() if v}
    sheet["skill_points"] = {k: v for k, v in points.items() if v}
    sheet["skills"] = levels
    sheet["stats"] = stats
    sheet["hp"] = sheet["max_hp"] = hp
    sheet["fp"] = fp
    thrust, swing = DAMAGE.get(max(7, min(20, attrs["ST"])), ("1d-2", "1d"))
    sheet["thrust"], sheet["swing"] = thrust, swing
    sheet["advantages"] = [f"{n} [{c}]" for n, c in adv]
    sheet["disadvantages"] = [f"{n} [{c}]" for n, c in dis]
    sheet["quirks"] = quirks
    sheet["points"] = total
    sheet["points_left"] = total - spent
    sheet["gear"] = text_list(sheet, "gear")
    return result
