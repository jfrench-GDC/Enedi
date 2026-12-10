"""Ember-Lite: the minimal d20 sheet.

Nine points of ability modifiers across STR/DEX/WIS/INT/CHA (0–3 each).
HP 8 + 2×STR. AC 10 + DEX + armour. To-hit is the weapon's ability (STR for
melee, DEX for finesse and ranged); damage is the weapon die + that modifier.
"""
from __future__ import annotations

import random

from . import Result, as_int, check_choice, check_ratings, creation_rules, field, identity, need_name, option, text_list

ID = "ember"

ABILITIES = ["STR", "DEX", "WIS", "INT", "CHA"]

WEAPONS = {
    "Dagger": ("1d4", "DEX"), "Short sword": ("1d6", "DEX"), "Mace": ("1d6", "STR"),
    "Spear": ("1d6", "STR"), "Longsword": ("1d8", "STR"), "Warhammer": ("1d8", "STR"),
    "Shortbow": ("1d6", "DEX"), "Sling": ("1d4", "DEX"), "Staff": ("1d6", "STR"),
}
ARMOUR = {"None": 0, "Leather": 1, "Mail": 2, "Leather and shield": 2, "Mail and shield": 3}


def schema(profile: dict) -> dict:
    abilities = list(profile.get("attributes") or ABILITIES)
    return {
        "title": "Adventurer",
        "summary": "Nine ability points (0–3 each), a weapon and armour; HP, AC and to-hit follow.",
        "sections": [
            identity(field("class", "Calling", placeholder="Warden, hedge-witch, scout …"), noun="Adventurer"),
            {"id": "abilities", "title": "Abilities", "kind": "ratings", "key": "abilities",
             "signed": True, "items": [{"name": a, "min": 0, "max": 3, "step": 1} for a in abilities]},
            {"id": "kit", "title": "Weapon & armour", "kind": "fields", "fields": [
                field("weapon", "Weapon", "choice", options=[
                    option(n, n, f"{die} + {ab}") for n, (die, ab) in WEAPONS.items()]),
                field("armour", "Armour", "choice", options=[
                    option(n, n, f"AC +{v}") for n, v in ARMOUR.items()]),
            ]},
            {"id": "derived", "title": "Derived", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "ac", "label": "AC"},
                {"key": "to_hit", "label": "To hit"}, {"key": "damage", "label": "Damage"}]},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 10},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result, "adventurer")
    abilities = list(profile.get("attributes") or ABILITIES)
    rated = check_ratings(result, "abilities", abilities, 0, 3, "Abilities")
    sheet["abilities"] = rated
    result.budget("Ability points", sum(rated.values()),
                  as_int(creation_rules(profile).get("ability_points"), 9), section="abilities")
    weapon = check_choice(result, "weapon", [option(n) for n in WEAPONS], "Weapon")
    armour = check_choice(result, "armour", [option(n) for n in ARMOUR], "Armour")
    die, ab = WEAPONS.get(str(sheet.get("weapon") or ""), ("1d4", "STR")) if weapon else ("1d4", "STR")
    mod = rated.get(ab, 0)
    sheet["max_hp"] = sheet["hp"] = 8 + 2 * rated.get("STR", 0)
    sheet["ac"] = 10 + rated.get("DEX", 0) + (ARMOUR.get(str(sheet.get("armour") or ""), 0) if armour else 0)
    sheet["to_hit"] = mod
    sheet["damage"] = f"{die}+{mod}" if mod else die
    sheet["gear"] = text_list(sheet, "gear")
    return result
