"""5th edition first-level characters (SRD 5.1 / 2014 rules).

27-point buy (8–15 before race, PHB costs), racial ability increases (half-elf
+2 CHA and +1 to two others), class hit die, saving throws and skill choices,
background skills, rogue expertise. Proficiency +2. HP = hit die max + CON.
AC from armour (or unarmoured defence). Skill and save totals go in ``skills``
so a check reads one number; ``abilities`` holds modifiers, ``scores`` the scores.
"""
from __future__ import annotations

import random

from . import (Result, as_int, check_choice, creation_rules, field, identity, need_name, option,
               ratings, text_list)

ID = "fifth"

ABILITIES = ["STR", "DEX", "CON", "INT", "WIS", "CHA"]
SAVE_NAMES = {"STR": "Strength save", "DEX": "Dexterity save", "CON": "Constitution save",
              "INT": "Intelligence save", "WIS": "Wisdom save", "CHA": "Charisma save"}
COST = {8: 0, 9: 1, 10: 2, 11: 3, 12: 4, 13: 5, 14: 7, 15: 9}
PROF = 2

SKILLS = {
    "Acrobatics": "DEX", "Animal Handling": "WIS", "Arcana": "INT", "Athletics": "STR",
    "Deception": "CHA", "History": "INT", "Insight": "WIS", "Intimidation": "CHA",
    "Investigation": "INT", "Medicine": "WIS", "Nature": "INT", "Perception": "WIS",
    "Performance": "CHA", "Persuasion": "CHA", "Religion": "INT", "Sleight of Hand": "DEX",
    "Stealth": "DEX", "Survival": "WIS",
}

# name: (ability increases, speed, skills granted, traits)
RACES = {
    "Human": ({a: 1 for a in ABILITIES}, 30, [], ["Extra language"]),
    "Hill dwarf": ({"CON": 2, "WIS": 1}, 25, [], ["Darkvision", "Dwarven resilience", "Stonecunning", "Dwarven toughness (+1 HP/level)"]),
    "High elf": ({"DEX": 2, "INT": 1}, 30, ["Perception"], ["Darkvision", "Fey ancestry", "Trance", "Cantrip (INT)"]),
    "Lightfoot halfling": ({"DEX": 2, "CHA": 1}, 25, [], ["Lucky", "Brave", "Halfling nimbleness", "Naturally stealthy"]),
    "Dragonborn": ({"STR": 2, "CHA": 1}, 30, [], ["Draconic ancestry", "Breath weapon 2d6", "Damage resistance"]),
    "Rock gnome": ({"INT": 2, "CON": 1}, 25, [], ["Darkvision", "Gnome cunning", "Artificer's lore", "Tinker"]),
    "Half-elf": ({"CHA": 2}, 30, [], ["Darkvision", "Fey ancestry", "Skill versatility (two skills)"]),
    "Half-orc": ({"STR": 2, "CON": 1}, 30, ["Intimidation"], ["Darkvision", "Relentless endurance", "Savage attacks"]),
    "Tiefling": ({"CHA": 2, "INT": 1}, 30, [], ["Darkvision", "Hellish resistance", "Infernal legacy"]),
}

# name: (hit die, saves, skill count, skill options, armour, features, caster)
CLASSES = {
    "Barbarian": (12, ("STR", "CON"), 2, ["Animal Handling", "Athletics", "Intimidation", "Nature", "Perception", "Survival"],
                  "medium+shield", ["Rage (2/day)", "Unarmoured defence (10 + DEX + CON)"], False),
    "Bard": (8, ("DEX", "CHA"), 3, list(SKILLS), "light",
             ["Spellcasting (CHA)", "Bardic inspiration (d6)"], True),
    "Cleric": (8, ("WIS", "CHA"), 2, ["History", "Insight", "Medicine", "Persuasion", "Religion"],
               "medium+shield", ["Spellcasting (WIS)", "Divine domain"], True),
    "Druid": (8, ("INT", "WIS"), 2, ["Arcana", "Animal Handling", "Insight", "Medicine", "Nature", "Perception",
              "Religion", "Survival"], "medium+shield", ["Druidic", "Spellcasting (WIS)"], True),
    "Fighter": (10, ("STR", "CON"), 2, ["Acrobatics", "Animal Handling", "Athletics", "History", "Insight",
                "Intimidation", "Perception", "Survival"], "heavy+shield", ["Fighting style", "Second wind"], False),
    "Monk": (8, ("STR", "DEX"), 2, ["Acrobatics", "Athletics", "History", "Insight", "Religion", "Stealth"],
             "none", ["Unarmoured defence (10 + DEX + WIS)", "Martial arts (d4)"], False),
    "Paladin": (10, ("WIS", "CHA"), 2, ["Athletics", "Insight", "Intimidation", "Medicine", "Persuasion", "Religion"],
                "heavy+shield", ["Divine sense", "Lay on hands (5 HP)"], False),
    "Ranger": (10, ("STR", "DEX"), 3, ["Animal Handling", "Athletics", "Insight", "Investigation", "Nature",
               "Perception", "Stealth", "Survival"], "medium+shield", ["Favoured enemy", "Natural explorer"], False),
    "Rogue": (8, ("DEX", "INT"), 4, ["Acrobatics", "Athletics", "Deception", "Insight", "Intimidation",
              "Investigation", "Perception", "Performance", "Persuasion", "Sleight of Hand", "Stealth"],
              "light", ["Expertise (two skills)", "Sneak attack 1d6", "Thieves' cant"], False),
    "Sorcerer": (6, ("CON", "CHA"), 2, ["Arcana", "Deception", "Insight", "Intimidation", "Persuasion", "Religion"],
                 "none", ["Spellcasting (CHA)", "Sorcerous origin"], True),
    "Warlock": (8, ("WIS", "CHA"), 2, ["Arcana", "Deception", "History", "Intimidation", "Investigation", "Nature",
                "Religion"], "light", ["Otherworldly patron", "Pact magic (CHA)"], True),
    "Wizard": (6, ("INT", "WIS"), 2, ["Arcana", "History", "Insight", "Investigation", "Medicine", "Religion"],
               "none", ["Spellcasting (INT)", "Arcane recovery"], True),
}

BACKGROUNDS = {
    "Acolyte": ["Insight", "Religion"], "Charlatan": ["Deception", "Sleight of Hand"],
    "Criminal": ["Deception", "Stealth"], "Entertainer": ["Acrobatics", "Performance"],
    "Folk Hero": ["Animal Handling", "Survival"], "Guild Artisan": ["Insight", "Persuasion"],
    "Hermit": ["Medicine", "Religion"], "Noble": ["History", "Persuasion"],
    "Outlander": ["Athletics", "Survival"], "Sage": ["Arcana", "History"],
    "Sailor": ["Athletics", "Perception"], "Soldier": ["Athletics", "Intimidation"],
    "Urchin": ["Sleight of Hand", "Stealth"],
}

# name: (base AC, DEX cap, category, stealth disadvantage, STR needed)
ARMOUR = {
    "None": (10, 99, "none", False, 0), "Padded": (11, 99, "light", True, 0), "Leather": (11, 99, "light", False, 0),
    "Studded leather": (12, 99, "light", False, 0), "Hide": (12, 2, "medium", False, 0),
    "Chain shirt": (13, 2, "medium", False, 0), "Scale mail": (14, 2, "medium", True, 0),
    "Breastplate": (14, 2, "medium", False, 0), "Half plate": (15, 2, "medium", True, 0),
    "Ring mail": (14, 0, "heavy", True, 0), "Chain mail": (16, 0, "heavy", True, 13),
    "Splint": (17, 0, "heavy", True, 15), "Plate": (18, 0, "heavy", True, 15),
}
RANK = {"none": 0, "light": 1, "medium": 2, "heavy": 3}
WEAPONS = {
    "Club": ("1d4", "bludgeoning", "simple", ""), "Dagger": ("1d4", "piercing", "simple", "finesse"),
    "Handaxe": ("1d6", "slashing", "simple", ""), "Mace": ("1d6", "bludgeoning", "simple", ""),
    "Quarterstaff": ("1d6", "bludgeoning", "simple", ""), "Spear": ("1d6", "piercing", "simple", ""),
    "Light crossbow": ("1d8", "piercing", "simple", "ranged"), "Shortbow": ("1d6", "piercing", "simple", "ranged"),
    "Battleaxe": ("1d8", "slashing", "martial", ""), "Longsword": ("1d8", "slashing", "martial", ""),
    "Rapier": ("1d8", "piercing", "martial", "finesse"), "Scimitar": ("1d6", "slashing", "martial", "finesse"),
    "Shortsword": ("1d6", "piercing", "martial", "finesse"), "Warhammer": ("1d8", "bludgeoning", "martial", ""),
    "Greataxe": ("1d12", "slashing", "martial", ""), "Greatsword": ("2d6", "slashing", "martial", ""),
    "Longbow": ("1d8", "piercing", "martial", "ranged"),
}
MARTIAL = {"Barbarian", "Fighter", "Paladin", "Ranger"}
SIMPLE_PLUS = {"Bard": {"Longsword", "Rapier", "Shortsword"}, "Rogue": {"Longsword", "Rapier", "Shortsword"},
               "Monk": {"Shortsword"}, "Druid": {"Scimitar"}, "Wizard": set(), "Sorcerer": set(),
               "Cleric": set(), "Warlock": set()}
ALIGNMENTS = ["Lawful good", "Neutral good", "Chaotic good", "Lawful neutral", "Neutral",
              "Chaotic neutral", "Lawful evil", "Neutral evil", "Chaotic evil"]


def mod(score: int) -> int:
    return (int(score) - 10) // 2


def schema(profile: dict) -> dict:
    return {
        "title": "Character (5e)",
        "summary": "27-point buy, race, class and background, skill proficiencies, then equipment.",
        "sections": [
            identity(
                field("race", "Race", "choice", options=[
                    option(n, n, ", ".join(f"{a} +{v}" for a, v in r[0].items()) + "; " + ", ".join(r[3]))
                    for n, r in RACES.items()]),
                field("class", "Class", "choice", options=[
                    option(n, n, f"d{c[0]}; saves {' & '.join(c[1])}; {c[2]} skills") for n, c in CLASSES.items()]),
                field("background_choice", "Background", "choice", options=[
                    option(n, n, " & ".join(s)) for n, s in BACKGROUNDS.items()]),
                field("alignment", "Alignment", "choice", options=[option(a) for a in ALIGNMENTS]),
                concept=False, noun="Character"),
            {"id": "point_buy", "title": "Ability scores (point buy, before race)", "kind": "ratings",
             "key": "point_buy", "costs": COST, "items": [{"name": a, "min": 8, "max": 15, "step": 1} for a in ABILITIES]},
            {"id": "asi_choice", "title": "Half-elf: +1 to two abilities", "kind": "picks", "key": "asi_choice",
             "options": [a for a in ABILITIES if a != "CHA"], "min": 0, "max": 2, "when": {"race": ["Half-elf"]}},
            {"id": "scores", "title": "Ability scores", "kind": "derived",
             "items": [{"key": f"scores.{a}", "label": a, "modifier": f"abilities.{a}"} for a in ABILITIES]},
            {"id": "class_skills", "title": "Class skills", "kind": "picks", "key": "class_skills",
             "options": list(SKILLS), "min": 2, "max": 4},
            {"id": "extra_skills", "title": "Half-elf: two more skills", "kind": "picks", "key": "extra_skills",
             "options": list(SKILLS), "min": 0, "max": 2, "when": {"race": ["Half-elf"]}},
            {"id": "expertise", "title": "Rogue: expertise", "kind": "picks", "key": "expertise",
             "options": list(SKILLS) + ["Thieves' tools"], "min": 0, "max": 2, "when": {"class": ["Rogue"]}},
            {"id": "combat", "title": "Combat", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "ac", "label": "AC"},
                {"key": "initiative", "label": "Initiative"}, {"key": "speed", "label": "Speed"},
                {"key": "to_hit", "label": "Attack"}, {"key": "damage", "label": "Damage"},
                {"key": "proficiency_bonus", "label": "Proficiency"}]},
            {"id": "skills", "title": "Saves & skills", "kind": "derived", "key": "skills"},
            {"id": "kit", "title": "Equipment", "kind": "fields", "fields": [
                field("weapon", "Weapon", "choice", options=[option(n, n, f"{w[0]} {w[1]} ({w[2]}{', ' + w[3] if w[3] else ''})") for n, w in WEAPONS.items()]),
                field("armour", "Armour", "choice", options=[option(n, n, f"AC {a[0]}{' + DEX' if a[1] else ''}{' (max 2)' if a[1] == 2 else ''}") for n, a in ARMOUR.items()]),
                field("shield", "Shield", "choice", options=[option("No"), option("Yes", "Shield", "+2 AC")]),
            ]},
            {"id": "features", "title": "Features & traits", "kind": "derived", "key": "features"},
            {"id": "spells", "title": "Cantrips & spells", "kind": "list", "key": "spells", "min": 0, "max": 12},
            {"id": "languages", "title": "Languages", "kind": "list", "key": "languages", "min": 1, "max": 6},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 16},
            {"id": "personality", "title": "Personality", "kind": "fields", "fields": [
                field("traits_text", "Personality traits", "longtext"), field("ideals", "Ideals", "longtext"),
                field("bonds", "Bonds", "longtext"), field("flaws_text", "Flaws", "longtext")]},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result)
    rules = creation_rules(profile)
    bought = ratings(sheet, "point_buy")
    for a in ABILITIES:
        bought.setdefault(a, 10)
        if bought[a] not in COST:
            result.issue(f"{a} must be bought at 8–15 (it is {bought[a]}).")
    sheet["point_buy"] = {a: bought[a] for a in ABILITIES}
    result.budget("Ability points", sum(COST.get(v, 99) for v in bought.values()),
                  as_int(rules.get("point_buy"), 27), section="point_buy")

    race_name = str(sheet.get("race") or "").strip()
    race = RACES.get(race_name) if check_choice(result, "race", [option(n) for n in RACES], "Race") else None
    race = race or RACES["Human"]
    cls_name = str(sheet.get("class") or "").strip()
    cls = CLASSES.get(cls_name) if check_choice(result, "class", [option(n) for n in CLASSES], "Class") else None
    if cls is None:
        cls_name, cls = "Fighter", CLASSES["Fighter"]
    hd, saves_prof, n_skills, skill_opts, armour_ok, features, caster = cls
    bg_name = str(sheet.get("background_choice") or "").strip()
    bg = BACKGROUNDS.get(bg_name) if check_choice(result, "background_choice", [option(n) for n in BACKGROUNDS], "Background") else []
    bg = bg or []
    check_choice(result, "alignment", [option(a) for a in ALIGNMENTS], "Alignment")

    scores = {a: bought[a] + race[0].get(a, 0) for a in ABILITIES}
    if race_name == "Half-elf":
        picks = [a for a in text_list(sheet, "asi_choice") if a in ABILITIES and a != "CHA"]
        if len(set(picks)) != 2:
            result.issue("A half-elf raises two abilities other than CHA by 1.")
        for a in set(picks):
            scores[a] += 1
    mods = {a: mod(v) for a, v in scores.items()}
    sheet["scores"], sheet["abilities"] = scores, mods
    sheet["proficiency_bonus"] = PROF

    chosen = text_list(sheet, "class_skills")
    for s in chosen:
        if s not in skill_opts:
            result.issue(f"{s} is not a {cls_name.lower()} skill choice.")
    if len(set(chosen)) != n_skills:
        result.issue(f"A {cls_name.lower()} chooses {n_skills} skills ({len(set(chosen))} chosen).")
    overlap = set(chosen) & set(bg)
    if overlap:
        result.issue(f"{', '.join(sorted(overlap))} already comes from the background; choose another.")
    extra = text_list(sheet, "extra_skills")
    if race_name == "Half-elf" and len(set(extra)) != 2:
        result.issue("A half-elf chooses two more skills.")
    proficient = set(chosen) | set(bg) | set(race[2]) | (set(extra) if race_name == "Half-elf" else set())
    expertise = dict.fromkeys(text_list(sheet, "expertise")) if cls_name == "Rogue" else {}
    if cls_name == "Rogue":
        if len(expertise) != 2:
            result.issue("A rogue picks two expertise proficiencies.")
        for s in expertise:
            if s != "Thieves' tools" and s not in proficient:
                result.issue(f"Expertise in {s} needs proficiency in it first.")
    sheet["proficiencies"] = sorted(proficient) + (["Thieves' tools"] if cls_name == "Rogue" else [])

    totals = {}
    for name, ability in SKILLS.items():
        bonus = mods[ability]
        if name in proficient:
            bonus += PROF * (2 if name in expertise else 1)
        totals[name] = bonus
    saves = {}
    for a in ABILITIES:
        saves[SAVE_NAMES[a]] = mods[a] + (PROF if a in saves_prof else 0)
    totals.update(saves)
    sheet["saves"] = saves

    armour_name = str(sheet.get("armour") or "None")
    armour = ARMOUR.get(armour_name)
    if armour is None:
        result.issue(f"{armour_name} is not armour in these rules.")
        armour = ARMOUR["None"]
    allowed = armour_ok.split("+")[0]
    if RANK[armour[2]] > RANK[allowed]:
        result.issue(f"A {cls_name.lower()} is not proficient with {armour[2]} armour.")
    shield = str(sheet.get("shield") or "No") == "Yes"
    if shield and "shield" not in armour_ok:
        result.issue(f"A {cls_name.lower()} is not proficient with shields.")
    if armour[4] and scores["STR"] < armour[4]:
        result.issue(f"{armour_name} needs STR {armour[4]} (speed −10 ft otherwise).")
    if cls_name == "Druid" and armour_name in ("Chain shirt", "Scale mail", "Breastplate", "Half plate", "Ring mail",
                                               "Chain mail", "Splint", "Plate"):
        result.issue("Druids will not wear metal armour.")
    if armour_name == "None" and cls_name == "Barbarian":
        ac = 10 + mods["DEX"] + mods["CON"]
    elif armour_name == "None" and cls_name == "Monk" and not shield:
        ac = 10 + mods["DEX"] + mods["WIS"]
    else:
        ac = armour[0] + min(mods["DEX"], armour[1])
    ac += 2 if shield else 0
    sheet["ac"] = ac
    if armour[3]:
        features = list(features) + ["Stealth at disadvantage (armour)"]

    hp = hd + mods["CON"] + (1 if race_name == "Hill dwarf" else 0)
    sheet["hp"] = sheet["max_hp"] = max(1, hp)
    sheet["initiative"] = mods["DEX"]
    sheet["speed"] = f"{race[1]} ft"
    weapon = str(sheet.get("weapon") or "")
    if weapon not in WEAPONS:
        result.issue("Choose a weapon.")
        weapon = "Club"
    die, kind, group, props = WEAPONS[weapon]
    proficient_weapon = group == "simple" or cls_name in MARTIAL or weapon in SIMPLE_PLUS.get(cls_name, set())
    if cls_name in ("Wizard", "Sorcerer") and weapon not in ("Dagger", "Quarterstaff", "Light crossbow", "Club"):
        proficient_weapon = False
    if not proficient_weapon:
        result.issue(f"A {cls_name.lower()} is not proficient with a {weapon.lower()}.")
    use = mods["DEX"] if props == "ranged" else max(mods["STR"], mods["DEX"]) if props == "finesse" else mods["STR"]
    sheet["to_hit"] = use + (PROF if proficient_weapon else 0)
    sheet["damage"] = f"{die}{use:+d}" if use else die
    sheet["weapons"] = [{"name": weapon, "attack": f"{sheet['to_hit']:+d}", "damage": f"{sheet['damage']} {kind}"}]
    totals[weapon] = sheet["to_hit"]
    sheet["skills"] = totals
    sheet["features"] = list(features) + list(race[3]) + ([f"Background: {bg_name}"] if bg_name else [])
    sheet["species"] = race_name
    sheet["level"] = 1
    sheet["languages"] = text_list(sheet, "languages") or ["Common"]
    sheet["spells"] = text_list(sheet, "spells")
    if caster and not sheet["spells"]:
        result.issue(f"List the {cls_name.lower()}'s cantrips and first-level spells.")
    sheet["gear"] = text_list(sheet, "gear")
    return result
