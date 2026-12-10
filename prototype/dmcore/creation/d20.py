"""d20 System (3.5) first-level characters.

25-point buy (8–18 before race, DMG costs), racial adjustments, class hit die,
base attack, base saves and skill points ((class + INT) × 4, humans +4).
Class skills cost 1 point a rank (max 4), cross-class 2 (max 2). One feat
(+1 human, +1 fighter bonus feat). HP = max hit die + CON. AC = 10 + armour +
shield + DEX (capped by armour) + size. Saves sit in ``skills`` as Fortitude,
Reflex and Will totals so checks read them like any other rating.
"""
from __future__ import annotations

import random

from . import (Result, as_int, check_choice, creation_rules, field, identity, need_name, option,
               ratings, text_list)

ID = "d20"

ABILITIES = ["STR", "DEX", "CON", "INT", "WIS", "CHA"]
COST = {8: 0, 9: 1, 10: 2, 11: 3, 12: 4, 13: 5, 14: 6, 15: 8, 16: 10, 17: 13, 18: 16}

RACES = {
    "Human": ({}, "Medium", 30, {}, "Bonus feat; 4 extra skill points at 1st level."),
    "Dwarf": ({"CON": 2, "CHA": -2}, "Medium", 20, {}, "Darkvision 60 ft; stonecunning; +2 saves vs poison and spells."),
    "Elf": ({"DEX": 2, "CON": -2}, "Medium", 30, {"Listen": 2, "Search": 2, "Spot": 2},
            "Low-light vision; immune to sleep; +2 saves vs enchantment."),
    "Gnome": ({"CON": 2, "STR": -2}, "Small", 20, {"Listen": 2}, "Low-light vision; +2 saves vs illusions."),
    "Half-elf": ({}, "Medium", 30, {"Listen": 1, "Search": 1, "Spot": 1, "Diplomacy": 2, "Gather Information": 2},
                 "Low-light vision; immune to sleep; elven blood."),
    "Half-orc": ({"STR": 2, "INT": -2, "CHA": -2}, "Medium", 30, {}, "Darkvision 60 ft; orc blood."),
    "Halfling": ({"DEX": 2, "STR": -2}, "Small", 20, {"Climb": 2, "Jump": 2, "Listen": 2, "Move Silently": 2},
                 "+1 all saves; +1 thrown weapons; +2 vs fear."),
}

SKILLS = {
    "Appraise": "INT", "Balance": "DEX", "Bluff": "CHA", "Climb": "STR", "Concentration": "CON",
    "Craft": "INT", "Decipher Script": "INT", "Diplomacy": "CHA", "Disable Device": "INT",
    "Disguise": "CHA", "Escape Artist": "DEX", "Forgery": "INT", "Gather Information": "CHA",
    "Handle Animal": "CHA", "Heal": "WIS", "Hide": "DEX", "Intimidate": "CHA", "Jump": "STR",
    "Knowledge (arcana)": "INT", "Knowledge (dungeoneering)": "INT", "Knowledge (geography)": "INT",
    "Knowledge (history)": "INT", "Knowledge (local)": "INT", "Knowledge (nature)": "INT",
    "Knowledge (nobility and royalty)": "INT", "Knowledge (religion)": "INT",
    "Knowledge (the planes)": "INT", "Listen": "WIS", "Move Silently": "DEX", "Open Lock": "DEX",
    "Perform": "CHA", "Profession": "WIS", "Ride": "DEX", "Search": "INT", "Sense Motive": "WIS",
    "Sleight of Hand": "DEX", "Spellcraft": "INT", "Spot": "WIS", "Survival": "WIS", "Swim": "STR",
    "Tumble": "DEX", "Use Magic Device": "CHA", "Use Rope": "DEX",
}
TRAINED_ONLY = {"Decipher Script", "Disable Device", "Handle Animal", "Open Lock", "Profession",
                "Sleight of Hand", "Spellcraft", "Tumble", "Use Magic Device"} | {
    s for s in SKILLS if s.startswith("Knowledge")}
ARMOUR_CHECK = {"Balance", "Climb", "Escape Artist", "Hide", "Jump", "Move Silently", "Sleight of Hand", "Tumble"}
KNOWLEDGE = [s for s in SKILLS if s.startswith("Knowledge")]

# name: (hit die, BAB, good saves, skill points, armour allowed, class skills, features)
CLASSES = {
    "Barbarian": (12, 1, ("Fortitude",), 4, "medium",
                  ["Climb", "Craft", "Handle Animal", "Intimidate", "Jump", "Listen", "Ride", "Survival", "Swim"],
                  ["Fast movement (+10 ft)", "Illiteracy", "Rage 1/day"]),
    "Bard": (6, 0, ("Reflex", "Will"), 6, "light",
             ["Appraise", "Balance", "Bluff", "Climb", "Concentration", "Craft", "Decipher Script", "Diplomacy",
              "Disguise", "Escape Artist", "Gather Information", "Hide", "Jump", *KNOWLEDGE, "Listen",
              "Move Silently", "Perform", "Profession", "Sense Motive", "Sleight of Hand", "Spellcraft", "Swim",
              "Tumble", "Use Magic Device"],
             ["Bardic music", "Bardic knowledge", "Countersong", "Fascinate", "Inspire courage +1", "Spells (CHA)"]),
    "Cleric": (8, 0, ("Fortitude", "Will"), 2, "heavy",
               ["Concentration", "Craft", "Diplomacy", "Heal", "Knowledge (arcana)", "Knowledge (history)",
                "Knowledge (religion)", "Knowledge (the planes)", "Profession", "Spellcraft"],
               ["Aura", "Spells (WIS)", "Two domains", "Turn or rebuke undead", "Spontaneous casting"]),
    "Druid": (8, 0, ("Fortitude", "Will"), 4, "medium",
              ["Concentration", "Craft", "Diplomacy", "Handle Animal", "Heal", "Knowledge (nature)", "Listen",
               "Profession", "Ride", "Spellcraft", "Spot", "Survival", "Swim"],
              ["Animal companion", "Nature sense", "Wild empathy", "Spells (WIS)", "No metal armour"]),
    "Fighter": (10, 1, ("Fortitude",), 2, "heavy",
                ["Climb", "Craft", "Handle Animal", "Intimidate", "Jump", "Ride", "Swim"],
                ["Bonus fighter feat"]),
    "Monk": (8, 0, ("Fortitude", "Reflex", "Will"), 4, "none",
             ["Balance", "Climb", "Concentration", "Craft", "Diplomacy", "Escape Artist", "Hide", "Jump",
              "Knowledge (arcana)", "Knowledge (religion)", "Listen", "Move Silently", "Perform", "Profession",
              "Sense Motive", "Spot", "Swim", "Tumble"],
             ["AC bonus (WIS)", "Flurry of blows", "Unarmed strike 1d6", "Bonus feat"]),
    "Paladin": (10, 1, ("Fortitude",), 2, "heavy",
                ["Concentration", "Craft", "Diplomacy", "Handle Animal", "Heal", "Knowledge (nobility and royalty)",
                 "Knowledge (religion)", "Profession", "Ride", "Sense Motive"],
                ["Aura of good", "Detect evil", "Smite evil 1/day"]),
    "Ranger": (8, 1, ("Fortitude", "Reflex"), 6, "light",
               ["Climb", "Concentration", "Craft", "Handle Animal", "Heal", "Hide", "Jump",
                "Knowledge (dungeoneering)", "Knowledge (geography)", "Knowledge (nature)", "Listen",
                "Move Silently", "Profession", "Ride", "Search", "Spot", "Survival", "Swim", "Use Rope"],
               ["1st favoured enemy", "Track", "Wild empathy"]),
    "Rogue": (6, 0, ("Reflex",), 8, "light",
              ["Appraise", "Balance", "Bluff", "Climb", "Craft", "Decipher Script", "Diplomacy", "Disable Device",
               "Disguise", "Escape Artist", "Forgery", "Gather Information", "Hide", "Intimidate", "Jump",
               "Knowledge (local)", "Listen", "Move Silently", "Open Lock", "Perform", "Profession", "Search",
               "Sense Motive", "Sleight of Hand", "Spot", "Swim", "Tumble", "Use Magic Device", "Use Rope"],
              ["Sneak attack +1d6", "Trapfinding"]),
    "Sorcerer": (4, 0, ("Will",), 2, "none",
                 ["Bluff", "Concentration", "Craft", "Knowledge (arcana)", "Profession", "Spellcraft"],
                 ["Summon familiar", "Spells (CHA): 4 cantrips, 2 first-level known"]),
    "Wizard": (4, 0, ("Will",), 2, "none",
               ["Concentration", "Craft", "Decipher Script", *KNOWLEDGE, "Profession", "Spellcraft"],
               ["Scribe Scroll", "Summon familiar", "Spellbook: all cantrips + 3 + INT first-level spells"]),
}
ARMOUR_RANK = {"none": 0, "light": 1, "medium": 2, "heavy": 3}

# name: (AC bonus, max DEX, check penalty, category)
ARMOUR = {
    "None": (0, 99, 0, "none"), "Padded": (1, 8, 0, "light"), "Leather": (2, 6, 0, "light"),
    "Studded leather": (3, 5, -1, "light"), "Chain shirt": (4, 4, -2, "light"),
    "Hide": (3, 4, -3, "medium"), "Scale mail": (4, 3, -4, "medium"), "Chainmail": (5, 2, -5, "medium"),
    "Breastplate": (5, 3, -4, "medium"), "Banded mail": (6, 1, -6, "heavy"),
    "Half-plate": (7, 0, -7, "heavy"), "Full plate": (8, 1, -6, "heavy"),
}
SHIELDS = {"None": (0, 0), "Buckler": (1, -1), "Light shield": (1, -1), "Heavy shield": (2, -2), "Tower shield": (4, -10)}
WEAPONS = {
    "Unarmed strike": ("1d3", "×2", "melee"), "Dagger": ("1d4", "19–20/×2", "melee"),
    "Club": ("1d6", "×2", "melee"), "Quarterstaff": ("1d6", "×2", "melee"), "Mace, heavy": ("1d8", "×2", "melee"),
    "Morningstar": ("1d8", "×2", "melee"), "Shortspear": ("1d6", "×2", "melee"), "Rapier": ("1d6", "18–20/×2", "melee"),
    "Short sword": ("1d6", "19–20/×2", "melee"), "Longsword": ("1d8", "19–20/×2", "melee"),
    "Battleaxe": ("1d8", "×3", "melee"), "Greataxe": ("1d12", "×3", "melee"), "Greatsword": ("2d6", "19–20/×2", "melee"),
    "Scimitar": ("1d6", "18–20/×2", "melee"), "Warhammer": ("1d8", "×3", "melee"),
    "Light crossbow": ("1d8", "19–20/×2", "ranged"), "Shortbow": ("1d6", "×3", "ranged"),
    "Longbow": ("1d8", "×3", "ranged"), "Sling": ("1d4", "×2", "ranged"), "Javelin": ("1d6", "×2", "ranged"),
}
FEATS = [
    "Acrobatic", "Agile", "Alertness", "Animal Affinity", "Athletic", "Blind-Fight", "Brew Potion",
    "Combat Casting", "Combat Expertise", "Combat Reflexes", "Deceitful", "Deft Hands", "Diligent", "Dodge",
    "Endurance", "Eschew Materials", "Extra Turning", "Great Fortitude", "Improved Initiative",
    "Improved Unarmed Strike", "Investigator", "Iron Will", "Lightning Reflexes", "Magical Aptitude",
    "Martial Weapon Proficiency", "Mounted Combat", "Negotiator", "Nimble Fingers", "Persuasive",
    "Point Blank Shot", "Power Attack", "Precise Shot", "Quick Draw", "Run", "Self-Sufficient",
    "Skill Focus", "Spell Focus", "Spell Penetration", "Stealthy", "Toughness", "Track",
    "Two-Weapon Fighting", "Weapon Finesse", "Weapon Focus",
]
FIGHTER_FEATS = {"Blind-Fight", "Combat Expertise", "Combat Reflexes", "Dodge", "Improved Initiative",
                 "Improved Unarmed Strike", "Mounted Combat", "Point Blank Shot", "Power Attack",
                 "Precise Shot", "Quick Draw", "Two-Weapon Fighting", "Weapon Finesse", "Weapon Focus"}
DOMAINS = ["Air", "Animal", "Chaos", "Death", "Destruction", "Earth", "Evil", "Fire", "Good", "Healing",
           "Knowledge", "Law", "Luck", "Magic", "Plant", "Protection", "Strength", "Sun", "Travel",
           "Trickery", "War", "Water"]
ALIGNMENTS = ["Lawful good", "Neutral good", "Chaotic good", "Lawful neutral", "True neutral",
              "Chaotic neutral", "Lawful evil", "Neutral evil", "Chaotic evil"]


def mod(score: int) -> int:
    return (int(score) - 10) // 2


def schema(profile: dict) -> dict:
    return {
        "title": "Character (3.5)",
        "summary": "25-point buy, race, class, skill ranks, feats, then arms and armour.",
        "sections": [
            identity(
                field("race", "Race", "choice", options=[
                    option(n, n, " ".join(filter(None, [", ".join(f"{a} {v:+d}" for a, v in r[0].items()), r[4]])))
                    for n, r in RACES.items()]),
                field("class", "Class", "choice", options=[
                    option(n, n, f"d{c[0]}, BAB +{c[1]}, good saves {', '.join(c[2])}, {c[3]} + INT skill points")
                    for n, c in CLASSES.items()]),
                field("alignment", "Alignment", "choice", options=[option(a) for a in ALIGNMENTS]),
                field("deity", "Deity"), concept=False, noun="Character"),
            {"id": "point_buy", "title": "Ability scores (point buy, before race)", "kind": "ratings",
             "key": "point_buy", "costs": COST, "items": [{"name": a, "min": 8, "max": 18, "step": 1} for a in ABILITIES]},
            {"id": "scores", "title": "Final scores", "kind": "derived",
             "items": [{"key": f"scores.{a}", "label": a, "modifier": f"abilities.{a}"} for a in ABILITIES]},
            {"id": "combat", "title": "Combat", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "ac", "label": "AC"}, {"key": "bab", "label": "Base attack"},
                {"key": "initiative", "label": "Initiative"}, {"key": "to_hit", "label": "Attack"},
                {"key": "damage", "label": "Damage"}, {"key": "speed", "label": "Speed"},
                {"key": "saves.Fortitude", "label": "Fortitude"}, {"key": "saves.Reflex", "label": "Reflex"},
                {"key": "saves.Will", "label": "Will"}]},
            {"id": "skill_ranks", "title": "Skill ranks", "kind": "ratings", "key": "skill_ranks",
             "items": [{"name": s, "min": 0, "max": 4, "step": 1, "ability": a} for s, a in SKILLS.items()]},
            {"id": "skills", "title": "Skill totals", "kind": "derived", "key": "skills"},
            {"id": "feats", "title": "Feats", "kind": "picks", "key": "feats", "options": FEATS, "min": 1, "max": 3},
            {"id": "domains", "title": "Domains (clerics)", "kind": "picks", "key": "domains", "options": DOMAINS,
             "min": 0, "max": 2, "when": {"class": ["Cleric"]}},
            {"id": "kit", "title": "Arms & armour", "kind": "fields", "fields": [
                field("weapon", "Weapon", "choice", options=[option(n, n, f"{w[0]} {w[1]} ({w[2]})") for n, w in WEAPONS.items()]),
                field("armour", "Armour", "choice", options=[option(n, n, f"+{a[0]} AC, max DEX {a[1] if a[1] < 99 else '—'} ({a[3]})") for n, a in ARMOUR.items()]),
                field("shield", "Shield", "choice", options=[option(n, n, f"+{s[0]} AC") for n, s in SHIELDS.items()]),
            ]},
            {"id": "features", "title": "Class & race features", "kind": "derived", "key": "features"},
            {"id": "spells", "title": "Spells", "kind": "list", "key": "spells", "min": 0, "max": 12},
            {"id": "languages", "title": "Languages", "kind": "list", "key": "languages", "min": 1, "max": 6},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 16},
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
            result.issue(f"{a} must be bought at 8–18 (it is {bought[a]}).")
    sheet["point_buy"] = {a: bought[a] for a in ABILITIES}
    result.budget("Ability points", sum(COST.get(v, 99) for v in bought.values()),
                  as_int(rules.get("point_buy"), 25), section="point_buy")

    race_ok = check_choice(result, "race", [option(n) for n in RACES], "Race")
    race = RACES.get(str(sheet.get("race") or "")) if race_ok else RACES["Human"]
    cls_ok = check_choice(result, "class", [option(n) for n in CLASSES], "Class")
    cls_name = str(sheet.get("class") or "") if cls_ok else "Fighter"
    hd, bab, good, skill_pts, armour_ok, class_skills, features = CLASSES.get(cls_name, CLASSES["Fighter"])
    check_choice(result, "alignment", [option(a) for a in ALIGNMENTS], "Alignment")
    if cls_name == "Monk" and "lawful" not in str(sheet.get("alignment") or "").lower():
        result.issue("A monk must be lawful.")
    if cls_name == "Paladin" and sheet.get("alignment") != "Lawful good":
        result.issue("A paladin must be lawful good.")
    if cls_name == "Barbarian" and "lawful" in str(sheet.get("alignment") or "").lower():
        result.issue("A barbarian cannot be lawful.")

    scores = {a: bought[a] + race[0].get(a, 0) for a in ABILITIES}
    mods = {a: mod(v) for a, v in scores.items()}
    sheet["scores"], sheet["abilities"] = scores, mods
    small = race[1] == "Small"

    # Skills.
    ranks = ratings(sheet, "skill_ranks")
    budget = max(1, skill_pts + mods["INT"]) * 4 + (4 if sheet.get("race") == "Human" else 0)
    spent = 0
    for name, rank in ranks.items():
        if name not in SKILLS:
            result.issue(f"{name} is not a 3.5 skill.")
            continue
        own = name in class_skills
        cap = 4 if own else 2
        if not 0 <= rank <= cap:
            result.issue(f"{name}: {'class' if own else 'cross-class'} skills max {cap} ranks at 1st level.")
        spent += rank * (1 if own else 2)
    result.budget("Skill points", spent, budget, section="skill_ranks")
    sheet["skill_ranks"] = {k: v for k, v in ranks.items() if v}

    # Armour.
    armour_name = str(sheet.get("armour") or "None")
    shield_name = str(sheet.get("shield") or "None")
    armour = ARMOUR.get(armour_name)
    shield = SHIELDS.get(shield_name)
    if armour is None:
        result.issue(f"{armour_name} is not armour in these rules.")
        armour = ARMOUR["None"]
    if shield is None:
        result.issue(f"{shield_name} is not a shield in these rules.")
        shield = SHIELDS["None"]
    if ARMOUR_RANK[armour[3]] > ARMOUR_RANK[armour_ok]:
        result.issue(f"A {cls_name.lower()} is not proficient with {armour[3]} armour.")
    if cls_name == "Druid" and armour_name in ("Chain shirt", "Scale mail", "Chainmail", "Breastplate"):
        result.issue("Druids will not wear metal armour.")
    if shield_name != "None" and cls_name in ("Monk", "Sorcerer", "Wizard"):
        result.issue(f"A {cls_name.lower()} is not proficient with shields.")
    if shield_name == "Tower shield" and cls_name != "Fighter":
        result.issue("Only fighters are proficient with tower shields.")
    acp = armour[2] + shield[1]

    totals = {}
    for name, ability in SKILLS.items():
        rank = ranks.get(name, 0)
        if not rank and name in TRAINED_ONLY:
            continue
        total = rank + mods[ability] + race[3].get(name, 0)
        if name in ARMOUR_CHECK:
            total += acp
        if name == "Swim":
            total += acp * 2
        if name == "Hide" and small:
            total += 4
        totals[name] = total

    feats = text_list(sheet, "feats")
    allowed = 1 + (1 if sheet.get("race") == "Human" else 0) + (1 if cls_name == "Fighter" else 0)
    auto = []
    if cls_name == "Wizard":
        auto.append("Scribe Scroll")
    if cls_name == "Ranger":
        auto.append("Track")
    if cls_name == "Monk":
        auto.append("Improved Unarmed Strike")
    chosen = [f for f in feats if f not in auto]
    for feat in chosen:
        if feat.split(" (")[0] not in FEATS:
            result.issue(f"{feat} is not a 3.5 feat on this list.")
    if len(chosen) != allowed:
        result.issue(f"Choose {allowed} feat{'s' if allowed > 1 else ''} ({len(chosen)} chosen).")
    if cls_name == "Fighter" and not any(f.split(" (")[0] in FIGHTER_FEATS for f in chosen):
        result.issue("A fighter's bonus feat must be a fighter feat.")
    if "Weapon Finesse" in chosen and bab < 1:
        result.issue("Weapon Finesse needs base attack +1.")
    if "Precise Shot" in chosen and "Point Blank Shot" not in chosen:
        result.issue("Precise Shot needs Point Blank Shot.")
    if "Spell Focus" in chosen and cls_name not in ("Bard", "Cleric", "Druid", "Sorcerer", "Wizard"):
        result.issue("Spell Focus needs the ability to cast spells.")
    sheet["feats"] = auto + chosen
    for feat, skills in (("Alertness", ("Listen", "Spot")), ("Stealthy", ("Hide", "Move Silently")),
                         ("Negotiator", ("Diplomacy", "Sense Motive")), ("Persuasive", ("Bluff", "Intimidate")),
                         ("Investigator", ("Gather Information", "Search")), ("Athletic", ("Climb", "Swim")),
                         ("Acrobatic", ("Jump", "Tumble")), ("Agile", ("Balance", "Escape Artist")),
                         ("Deft Hands", ("Sleight of Hand", "Use Rope")), ("Diligent", ("Appraise", "Decipher Script")),
                         ("Self-Sufficient", ("Heal", "Survival")), ("Deceitful", ("Disguise", "Forgery")),
                         ("Magical Aptitude", ("Spellcraft", "Use Magic Device")),
                         ("Animal Affinity", ("Handle Animal", "Ride")), ("Nimble Fingers", ("Disable Device", "Open Lock"))):
        if feat in sheet["feats"]:
            for name in skills:
                if name in totals:
                    totals[name] += 2

    saves = {"Fortitude": (2 if "Fortitude" in good else 0) + mods["CON"],
             "Reflex": (2 if "Reflex" in good else 0) + mods["DEX"],
             "Will": (2 if "Will" in good else 0) + mods["WIS"]}
    if sheet.get("race") == "Halfling":
        saves = {k: v + 1 for k, v in saves.items()}
    for feat, save in (("Great Fortitude", "Fortitude"), ("Lightning Reflexes", "Reflex"), ("Iron Will", "Will")):
        if feat in sheet["feats"]:
            saves[save] += 2
    sheet["saves"] = saves
    totals.update(saves)

    if cls_name == "Cleric":
        domains = text_list(sheet, "domains")
        if len(domains) != 2 or any(d not in DOMAINS for d in domains):
            result.issue("A cleric chooses two domains.")
        sheet["domains"] = domains

    hp = hd + mods["CON"] + (3 if "Toughness" in sheet["feats"] else 0)
    sheet["hp"] = sheet["max_hp"] = max(1, hp)
    dex_ac = min(mods["DEX"], armour[1])
    ac = 10 + armour[0] + shield[0] + dex_ac + (1 if small else 0)
    if cls_name == "Monk" and armour_name == "None" and shield_name == "None":
        ac += max(0, mods["WIS"])
    if "Dodge" in sheet["feats"]:
        ac += 1
    sheet["ac"] = ac
    sheet["bab"] = bab
    sheet["initiative"] = mods["DEX"] + (4 if "Improved Initiative" in sheet["feats"] else 0)
    sheet["speed"] = f"{race[2] + (10 if cls_name == 'Barbarian' and ARMOUR_RANK[armour[3]] < 3 else 0)} ft"
    weapon = str(sheet.get("weapon") or "")
    if weapon not in WEAPONS:
        result.issue("Choose a weapon.")
        weapon = "Unarmed strike"
    die, crit, reach = WEAPONS[weapon]
    if cls_name == "Monk" and weapon == "Unarmed strike":
        die = "1d6"
    finesse = "Weapon Finesse" in sheet["feats"] and weapon in ("Dagger", "Rapier", "Short sword", "Unarmed strike")
    attack_mod = mods["DEX"] if reach == "ranged" or finesse else mods["STR"]
    focus = 1 if any(f.startswith("Weapon Focus") for f in sheet["feats"]) else 0
    sheet["to_hit"] = bab + attack_mod + (1 if small else 0) + focus
    dmg = mods["STR"] if reach == "melee" or weapon == "Sling" else 0
    if small:
        die = {"1d3": "1d2", "1d4": "1d3", "1d6": "1d4", "1d8": "1d6", "1d12": "1d10", "2d6": "1d10"}.get(die, die)
    sheet["damage"] = f"{die}{dmg:+d}" if dmg else die
    sheet["weapons"] = [{"name": weapon, "attack": f"{sheet['to_hit']:+d}", "damage": sheet["damage"], "critical": crit}]
    totals[weapon] = sheet["to_hit"]
    sheet["skills"] = totals
    sheet["features"] = list(features) + [race[4]]
    sheet["level"] = 1
    sheet["species"] = sheet.get("race")
    sheet["languages"] = text_list(sheet, "languages") or ["Common"]
    sheet["spells"] = text_list(sheet, "spells")
    if cls_name in ("Wizard", "Sorcerer", "Cleric", "Druid", "Bard") and not sheet["spells"]:
        result.issue(f"List the {cls_name.lower()}'s starting spells.")
    sheet["gear"] = text_list(sheet, "gear")
    return result
