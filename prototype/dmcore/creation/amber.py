"""Amber Diceless characters (100 points, no auction at the table).

Each attribute (Psyche, Strength, Endurance, Warfare) is bought above Amber
rank with points (the bid that would win the auction), sits at Amber rank for
0, or is sold down: Chaos rank gives back 10, Human rank 25. Powers: Pattern
Imprint 50, Logrus Mastery 45, Trump Artistry 40, Shape Shifting 35, Power
Words 10, Magic Sorcery 15, Conjuration 20. Items, allies and shadows cost
what the player writes beside them. What is left over is Good Stuff; spending
up to 10 more than you have is Bad Stuff.
"""
from __future__ import annotations

import random
import re

from . import Result, as_int, creation_rules, field, identity, need_name, ratings, text_list

ID = "amber"

ATTRS = ["Psyche", "Strength", "Endurance", "Warfare"]
POWERS = {"Pattern Imprint": 50, "Logrus Mastery": 45, "Trump Artistry": 40, "Shape Shifting": 35,
          "Power Words": 10, "Magic Sorcery": 15, "Conjuration": 20}
SOLD = {"Chaos": -10, "Human": -25}
COSTED = re.compile(r"^(.*?)\s*\((\d+)\)\s*$")


def schema(profile: dict) -> dict:
    return {
        "title": "Amberite",
        "summary": "100 points across attributes (above Amber, Amber, Chaos or Human rank), powers and items; "
                   "leftover is Good Stuff.",
        "sections": [
            identity(field("parentage", "Parentage"), noun="Amberite"),
            {"id": "ranks", "title": "Attributes (points above Amber)", "kind": "ratings", "key": "ranks",
             "items": [{"name": a, "min": 0, "max": 100, "step": 1} for a in ATTRS]},
            {"id": "sold", "title": "Sold-down attributes", "kind": "fields", "fields": [
                field(f"rank_{a.lower()}", f"{a} rank", "choice", options=[
                    {"id": "Amber", "label": "Amber (or above)"}, {"id": "Chaos", "label": "Chaos (+10 points)"},
                    {"id": "Human", "label": "Human (+25 points)"}]) for a in ATTRS]},
            {"id": "powers", "title": "Powers", "kind": "picks", "key": "powers", "options": [
                f"{p} ({c})" for p, c in POWERS.items()], "min": 0, "max": 4},
            {"id": "items", "title": "Items, allies & shadows (cost)", "kind": "list", "key": "items", "min": 0, "max": 8,
             "help": "e.g. Personal Shadow (2), Ally: Benedict (6)"},
            {"id": "derived", "title": "Stuff", "kind": "derived", "items": [
                {"key": "stuff", "label": "Good (+) / Bad (−) Stuff"}, {"key": "points_spent", "label": "Points spent"}]},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result, "Amberite")
    rules = creation_rules(profile)
    bought = ratings(sheet, "ranks")
    ranks, spent = {}, 0
    for a in ATTRS:
        level = str(sheet.get(f"rank_{a.lower()}") or "Amber")
        points = max(0, bought.get(a, 0))
        if level in SOLD:
            if points:
                result.issue(f"{a} cannot be both sold to {level} rank and bid above Amber.")
            ranks[a] = SOLD[level]
            spent += SOLD[level]
        else:
            ranks[a] = points
            spent += points
    powers = []
    for line in text_list(sheet, "powers"):
        name = COSTED.sub(r"\1", line).strip()
        if name not in POWERS:
            result.issue(f"{name} is not an Amber power.")
            continue
        powers.append(name)
        spent += POWERS[name]
    if "Pattern Imprint" in powers and "Logrus Mastery" in powers:
        result.issue("Pattern and Logrus cannot be held together.")
    items = []
    for line in text_list(sheet, "items"):
        m = COSTED.match(line)
        if not m:
            result.issue(f"Give “{line}” its point cost, e.g. {line} (2).")
            continue
        items.append(line)
        spent += int(m.group(2))
    total = as_int(rules.get("points"), 100)
    stuff = total - spent
    if stuff < -10:
        result.issue(f"{spent} points spent; at most 10 over ({total}) as Bad Stuff.")
    sheet["ranks"] = ranks
    sheet["powers"] = powers
    sheet["items"] = items
    sheet["stuff"] = stuff
    sheet["points_spent"] = spent
    sheet["hp"] = sheet["max_hp"] = max(1, 10 + ranks["Endurance"] // 10)
    return result
