"""TinyD6 adventurers (Tiny Dungeon 2e).

Choose a Heritage (hit points and a heritage trait; humans take an extra
trait instead), three unique Traits from the Trait List, a Weapon Group to be
proficient with (Light Melee, Heavy Melee, Ranged) and one weapon in it to
Master, a Family Trade and a Belief.
"""
from __future__ import annotations

import random

from . import Result, check_choice, field, need_name, option, text_list

ID = "tiny"

HERITAGES = {
    "Human": (6, "", "Select an additional Trait from the Trait List."),
    "Fey": (6, "Bow Mastery", "Bows are Mastered and you have Advantage with them."),
    "Dwarf": (8, "Dark Vision", "See in total darkness; sudden light gives Disadvantage next turn."),
    "Goblin": (4, "Goblin Agility", "Test 1d6 when hit; on a success, evade and take no damage."),
    "Karhu": (7, "Powerful Claws", "Claw is a Mastered weapon; cannot use ranged weapons."),
    "Lizardfolk": (6, "Cold-Blooded", "Appeals to emotion against you suffer Disadvantage."),
    "Treefolk": (9, "Ancient Heart", "Healed only by direct sunlight and sleep."),
}
TRAITS = ["Acrobat", "Alchemist", "Armor Master", "Barfighter", "Beastspeaker", "Berserker", "Blacksmith",
          "Brawler", "Charismatic", "Cleave", "Dark-fighter", "Defender", "Diehard", "Drunken Master", "Dungeoneer",
          "Educated", "Eidetic Memory", "Familiar", "Fleet of Foot", "Healer", "Insightful", "Lucky", "Marksman",
          "Martial Artist", "Nimble Fingers", "Opportunist", "Perceptive", "Quartermaster", "Quick Shot", "Sneaky",
          "Spell Reader", "Spell-Touched", "Strong", "Survivalist", "Tough", "Tracker", "Trapmaster", "Vigilant"]
GROUPS = {
    "Light Melee": ["Dagger", "Short sword", "Hand axe", "Club", "Rapier"],
    "Heavy Melee": ["Longsword", "Greatsword", "Battle axe", "Warhammer", "Spear", "Halberd"],
    "Ranged": ["Shortbow", "Longbow", "Crossbow", "Sling", "Throwing knives"],
}


def schema(profile: dict) -> dict:
    return {
        "title": "Adventurer (TinyD6)",
        "summary": "Heritage, three traits, a weapon group and a mastered weapon, family trade and belief.",
        "sections": [
            {"id": "identity", "title": "Adventurer", "kind": "fields", "fields": [
                field("name", "Name"),
                field("heritage", "Heritage", "choice", options=[
                    option(n, n, f"{h[0]} HP; {h[1] + ': ' if h[1] else ''}{h[2]}") for n, h in HERITAGES.items()]),
                field("weapon_group", "Weapon group", "choice", options=[option(g, g, ", ".join(w)) for g, w in GROUPS.items()]),
                field("mastered", "Mastered weapon"),
                field("trade", "Family trade"), field("belief", "Belief", "longtext"),
                field("look", "Look", "longtext")]},
            {"id": "traits", "title": "Traits", "kind": "picks", "key": "traits", "options": TRAITS, "min": 3, "max": 4},
            {"id": "derived", "title": "Hit points", "kind": "derived", "items": [{"key": "max_hp", "label": "HP"}]},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 10},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result, "adventurer")
    heritage = None
    if check_choice(result, "heritage", [option(n) for n in HERITAGES], "Heritage"):
        heritage = HERITAGES[str(sheet["heritage"])]
    picked = [t for t in text_list(sheet, "traits") if not heritage or t != heritage[1]]
    want = 4 if sheet.get("heritage") == "Human" else 3
    for t in picked:
        if t not in TRAITS:
            result.issue(f"{t} is not on the Trait List.")
    if len(set(picked)) != len(picked):
        result.issue("Traits must be unique.")
    if len(picked) != want:
        result.issue(f"Choose {want} traits ({len(picked)} chosen).")
    sheet["traits"] = ([heritage[1]] if heritage and heritage[1] else []) + picked
    group = str(sheet.get("weapon_group") or "")
    if check_choice(result, "weapon_group", [option(g) for g in GROUPS], "Weapon group"):
        if sheet.get("heritage") == "Karhu" and group == "Ranged":
            result.issue("Karhu cannot use ranged weapons.")
    sheet["weapon_group"] = group.lower()
    if not str(sheet.get("mastered") or "").strip():
        result.issue("Name the weapon you have Mastered.")
    for key, label in (("trade", "family trade"), ("belief", "belief")):
        if not str(sheet.get(key) or "").strip():
            result.issue(f"Write your {label}.")
    hp = heritage[0] if heritage else 6
    if "Tough" in picked:
        hp += 2
    sheet["hp"] = sheet["max_hp"] = hp
    sheet["focus"] = "Marksman" in picked
    sheet["gear"] = text_list(sheet, "gear")
    return result
