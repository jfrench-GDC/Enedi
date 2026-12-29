"""4th edition first-level characters (Player's Handbook classes and races).

Point buy: scores start 10,10,10,10,10 and 8 with 22 points to spend (costs
from 8: 9=1 … 18=18, so 32 in all); only one score may sit below 10. Race adds
+2/+2 (humans +2 to one). Class sets HP (base + CON score), healing surges
(base + CON mod), defence bonuses, trained skills (+5) and armour. Defences:
AC, Fortitude (STR/CON), Reflex (DEX/INT), Will (WIS/CHA). Powers: two
at-will (humans three), one encounter, one daily; one feat (humans two).
"""
from __future__ import annotations

import random

from . import (Result, as_int, check_choice, creation_rules, field, identity, need_name, option,
               ratings, text_list)

ID = "fourth"

ABILITIES = ["STR", "CON", "DEX", "INT", "WIS", "CHA"]
COST = {8: 0, 9: 1, 10: 2, 11: 3, 12: 4, 13: 5, 14: 7, 15: 9, 16: 11, 17: 14, 18: 18}
SKILLS = {
    "Acrobatics": "DEX", "Arcana": "INT", "Athletics": "STR", "Bluff": "CHA", "Diplomacy": "CHA",
    "Dungeoneering": "WIS", "Endurance": "CON", "Heal": "WIS", "History": "INT", "Insight": "WIS",
    "Intimidate": "CHA", "Nature": "WIS", "Perception": "WIS", "Religion": "INT", "Stealth": "DEX",
    "Streetwise": "CHA", "Thievery": "DEX",
}
ARMOUR_PENALTY = {"Acrobatics", "Athletics", "Endurance", "Stealth", "Thievery"}

# name: (ability +2s, speed, skill bonuses, traits)
RACES = {
    "Dragonborn": (("STR", "CHA"), 6, {"History": 2, "Intimidate": 2}, ["Dragon breath", "Dragonborn fury"]),
    "Dwarf": (("CON", "WIS"), 5, {"Dungeoneering": 2, "Endurance": 2}, ["Low-light vision", "Dwarven resilience", "Stand your ground"]),
    "Eladrin": (("DEX", "INT"), 6, {"Arcana": 2, "History": 2}, ["Fey step", "Trance", "Extra trained skill"]),
    "Elf": (("DEX", "WIS"), 7, {"Nature": 2, "Perception": 2}, ["Elven accuracy", "Wild step", "Group awareness"]),
    "Half-elf": (("CON", "CHA"), 6, {"Diplomacy": 2, "Insight": 2}, ["Dilettante", "Group diplomacy"]),
    "Halfling": (("DEX", "CHA"), 6, {"Acrobatics": 2, "Thievery": 2}, ["Second chance", "Nimble reaction", "Bold"]),
    "Human": ((), 6, {}, ["+2 to one ability", "Bonus feat", "Bonus at-will power", "Bonus trained skill", "+1 Fortitude, Reflex, Will"]),
    "Tiefling": (("INT", "CHA"), 6, {"Bluff": 2, "Stealth": 2}, ["Infernal wrath", "Bloodhunt", "Fire resistance"]),
}

# name: (HP base, surges base, defences, required skills, choices, count, armour, shield, features)
CLASSES = {
    "Cleric": (12, 7, {"Will": 2}, ["Religion"], ["Arcana", "Diplomacy", "Heal", "History", "Insight"], 3,
               "Chainmail", None, ["Channel Divinity", "Healer's lore", "Healing word"]),
    "Fighter": (15, 9, {"Fortitude": 2}, [], ["Athletics", "Endurance", "Heal", "Intimidate", "Streetwise"], 3,
                "Scale", "Heavy", ["Combat challenge", "Combat superiority", "Fighter weapon talent"]),
    "Paladin": (15, 10, {"Fortitude": 1, "Reflex": 1, "Will": 1}, ["Religion"],
                ["Diplomacy", "Endurance", "Heal", "History", "Insight", "Intimidate"], 3,
                "Plate", "Heavy", ["Channel Divinity", "Divine challenge", "Lay on hands"]),
    "Ranger": (12, 6, {"Fortitude": 1, "Reflex": 1}, ["Dungeoneering|Nature"],
               ["Acrobatics", "Athletics", "Dungeoneering", "Endurance", "Heal", "Nature", "Perception", "Stealth"], 4,
               "Hide", None, ["Fighting style", "Hunter's quarry", "Prime shot"]),
    "Rogue": (12, 6, {"Reflex": 2}, ["Stealth", "Thievery"],
              ["Acrobatics", "Athletics", "Bluff", "Dungeoneering", "Insight", "Intimidate", "Perception", "Streetwise"], 4,
              "Leather", None, ["First strike", "Rogue tactics", "Rogue weapon talent", "Sneak attack 2d6"]),
    "Warlock": (12, 6, {"Reflex": 1, "Will": 1}, ["Arcana"],
                ["Bluff", "History", "Insight", "Intimidate", "Religion", "Streetwise", "Thievery"], 4,
                "Leather", None, ["Eldritch blast", "Eldritch pact", "Prime shot", "Shadow walk", "Warlock's curse"]),
    "Warlord": (12, 7, {"Fortitude": 1, "Will": 1}, [],
                ["Athletics", "Diplomacy", "Endurance", "Heal", "History", "Intimidate"], 4,
                "Chainmail", "Heavy", ["Combat leader", "Commanding presence", "Inspiring word"]),
    "Wizard": (10, 6, {"Will": 2}, ["Arcana"],
               ["Diplomacy", "Dungeoneering", "History", "Insight", "Nature", "Religion"], 3,
               "Cloth", None, ["Arcane implement mastery", "Cantrips", "Ritual casting", "Spellbook"]),
}
# name: (AC bonus, check penalty, speed penalty, heavy)
ARMOUR = {"Cloth": (0, 0, 0, False), "Leather": (2, 0, 0, False), "Hide": (3, -1, 0, False),
          "Chainmail": (6, -1, -1, True), "Scale": (7, 0, -1, True), "Plate": (8, -2, -1, True)}
ARMOUR_ORDER = list(ARMOUR)
SHIELDS = {"None": (0, 0), "Light": (1, 0), "Heavy": (2, -2)}
ALIGNMENTS = ["Good", "Lawful good", "Unaligned", "Evil", "Chaotic evil"]


def mod(score: int) -> int:
    return (int(score) - 10) // 2


def schema(profile: dict) -> dict:
    return {
        "title": "Character (4e)",
        "summary": "Point buy, race, class, trained skills, powers and a feat; defences and surges follow.",
        "sections": [
            identity(
                field("race", "Race", "choice", options=[
                    option(n, n, ("+2 " + " +2 ".join(r[0]) + "; " if r[0] else "") + ", ".join(r[3])) for n, r in RACES.items()]),
                field("class", "Class", "choice", options=[
                    option(n, n, f"HP {c[0]} + CON; surges {c[1]} + CON mod; {c[5]} trained skills") for n, c in CLASSES.items()]),
                field("human_bonus", "Human +2 ability", "choice", options=[option(a) for a in ABILITIES],
                      when={"race": ["Human"]}),
                field("alignment", "Alignment", "choice", options=[option(a) for a in ALIGNMENTS]),
                field("deity", "Deity"), concept=False, noun="Character"),
            {"id": "point_buy", "title": "Ability scores (point buy, before race)", "kind": "ratings",
             "key": "point_buy", "costs": COST, "items": [{"name": a, "min": 8, "max": 18, "step": 1} for a in ABILITIES]},
            {"id": "scores", "title": "Ability scores", "kind": "derived",
             "items": [{"key": f"scores.{a}", "label": a, "modifier": f"abilities.{a}"} for a in ABILITIES]},
            {"id": "trained", "title": "Trained skills", "kind": "picks", "key": "trained", "options": list(SKILLS),
             "min": 3, "max": 6},
            {"id": "defences", "title": "Defences & vitals", "kind": "derived", "items": [
                {"key": "defences.AC", "label": "AC"}, {"key": "defences.Fortitude", "label": "Fortitude"},
                {"key": "defences.Reflex", "label": "Reflex"}, {"key": "defences.Will", "label": "Will"},
                {"key": "max_hp", "label": "HP"}, {"key": "bloodied", "label": "Bloodied"},
                {"key": "surge_value", "label": "Surge value"}, {"key": "max_surges", "label": "Surges/day"},
                {"key": "initiative", "label": "Initiative"}, {"key": "speed", "label": "Speed"}]},
            {"id": "skills", "title": "Skills", "kind": "derived", "key": "skills"},
            {"id": "at_will", "title": "At-will attack powers", "kind": "list", "key": "at_will", "min": 2, "max": 3},
            {"id": "encounter", "title": "Encounter attack power", "kind": "list", "key": "encounter", "min": 1, "max": 1},
            {"id": "daily", "title": "Daily attack power", "kind": "list", "key": "daily", "min": 1, "max": 1},
            {"id": "feats", "title": "Feats", "kind": "list", "key": "feats", "min": 1, "max": 2},
            {"id": "kit", "title": "Arms & armour", "kind": "fields", "fields": [
                field("weapon", "Weapon or implement"), field("weapon_damage", "Damage (e.g. 1d8)"),
                field("weapon_ability", "Attack ability", "choice", options=[option(a) for a in ABILITIES]),
                field("weapon_proficiency", "Proficiency bonus", "number", min=0, max=3),
                field("armour", "Armour", "choice", options=[option(n, n, f"+{a[0]} AC") for n, a in ARMOUR.items()]),
                field("shield", "Shield", "choice", options=[option(n, n, f"+{s[0]} AC/Reflex") for n, s in SHIELDS.items()]),
            ]},
            {"id": "features", "title": "Class & race features", "kind": "derived", "key": "features"},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 16},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result)
    bought = ratings(sheet, "point_buy")
    for a in ABILITIES:
        bought.setdefault(a, 10)
        if bought[a] not in COST:
            result.issue(f"{a} must be bought at 8–18 (it is {bought[a]}).")
    if sum(1 for v in bought.values() if v < 10) > 1:
        result.issue("Only one ability may start below 10.")
    sheet["point_buy"] = {a: bought[a] for a in ABILITIES}
    result.budget("Ability points", sum(COST.get(v, 99) for v in bought.values()),
                  as_int(creation_rules(profile).get("point_buy"), 22) + 10, section="point_buy")

    race_name = str(sheet.get("race") or "").strip()
    race = RACES.get(race_name) if check_choice(result, "race", [option(n) for n in RACES], "Race") else None
    race = race or RACES["Human"]
    cls_name = str(sheet.get("class") or "").strip()
    cls = CLASSES.get(cls_name) if check_choice(result, "class", [option(n) for n in CLASSES], "Class") else None
    if cls is None:
        cls_name, cls = "Fighter", CLASSES["Fighter"]
    hp_base, surge_base, def_bonus, required, choices, count, armour_max, shield_max, features = cls
    human = race_name == "Human"
    scores = dict(bought)
    for a in race[0]:
        scores[a] += 2
    if human:
        pick = str(sheet.get("human_bonus") or "")
        if pick not in ABILITIES:
            result.issue("A human adds +2 to one ability.")
        else:
            scores[pick] += 2
    mods = {a: mod(v) for a, v in scores.items()}
    sheet["scores"], sheet["abilities"] = scores, mods

    trained = text_list(sheet, "trained")
    for req in required:
        if not any(r in trained for r in req.split("|")):
            result.issue(f"A {cls_name.lower()} is trained in {' or '.join(req.split('|'))}.")
    expected = len(required) + count + (1 if human else 0) + (1 if race_name == "Eladrin" else 0)
    for s in trained:
        if s not in SKILLS:
            result.issue(f"{s} is not a 4e skill.")
        elif s not in choices and not any(s in r.split("|") for r in required) and not (
                (human or race_name == "Eladrin")):
            result.issue(f"{s} is not on the {cls_name.lower()} skill list.")
    if len(set(trained)) != expected:
        result.issue(f"Train {expected} skills ({len(set(trained))} chosen).")
    sheet["trained"] = trained

    armour_name = str(sheet.get("armour") or "Cloth")
    armour = ARMOUR.get(armour_name)
    if armour is None:
        result.issue(f"{armour_name} is not armour in these rules.")
        armour_name, armour = "Cloth", ARMOUR["Cloth"]
    if ARMOUR_ORDER.index(armour_name) > ARMOUR_ORDER.index(armour_max):
        result.issue(f"A {cls_name.lower()} is trained in armour up to {armour_max.lower()}.")
    shield_name = str(sheet.get("shield") or "None")
    shield = SHIELDS.get(shield_name, SHIELDS["None"])
    if shield_name != "None" and (shield_max is None or (shield_name == "Heavy" and shield_max != "Heavy")):
        result.issue(f"A {cls_name.lower()} is not trained with {shield_name.lower()} shields.")
    penalty = armour[1] + shield[1]

    totals = {}
    for name, ability in SKILLS.items():
        totals[name] = mods[ability] + (5 if name in trained else 0) + race[2].get(name, 0) + (
            penalty if name in ARMOUR_PENALTY else 0)
    human_def = 1 if human else 0
    ac_ability = 0 if armour[3] else max(mods["DEX"], mods["INT"])
    defences = {
        "AC": 10 + armour[0] + shield[0] + ac_ability,
        "Fortitude": 10 + max(mods["STR"], mods["CON"]) + def_bonus.get("Fortitude", 0) + human_def,
        "Reflex": 10 + max(mods["DEX"], mods["INT"]) + def_bonus.get("Reflex", 0) + shield[0] + human_def,
        "Will": 10 + max(mods["WIS"], mods["CHA"]) + def_bonus.get("Will", 0) + human_def,
    }
    sheet["defences"] = defences
    sheet["ac"] = defences["AC"]
    totals.update({"Fortitude": defences["Fortitude"], "Reflex": defences["Reflex"], "Will": defences["Will"]})
    hp = hp_base + scores["CON"] + (5 if "Toughness" in text_list(sheet, "feats") else 0)
    sheet["hp"] = sheet["max_hp"] = hp
    sheet["bloodied"] = hp // 2
    sheet["surge_value"] = hp // 4
    sheet["surges"] = sheet["max_surges"] = surge_base + mods["CON"]
    sheet["initiative"] = mods["DEX"]
    sheet["speed"] = race[1] + armour[2]

    at_will, encounter, daily = (text_list(sheet, k) for k in ("at_will", "encounter", "daily"))
    if len(at_will) != (3 if human else 2):
        result.issue(f"Choose {3 if human else 2} at-will attack powers.")
    if len(encounter) != 1:
        result.issue("Choose one encounter attack power.")
    if len(daily) != 1:
        result.issue("Choose one daily attack power.")
    sheet["at_will"], sheet["encounter"], sheet["daily"] = at_will, encounter, daily
    sheet["powers"] = ([f"At-will: {p}" for p in at_will] + [f"Encounter: {p}" for p in encounter]
                       + [f"Daily: {p}" for p in daily])
    feats = text_list(sheet, "feats")
    if len(feats) != (2 if human else 1):
        result.issue(f"Choose {2 if human else 1} feat{'s' if human else ''}.")
    sheet["feats"] = feats

    ability = str(sheet.get("weapon_ability") or "STR")
    if ability not in ABILITIES:
        ability = "STR"
    weapon = str(sheet.get("weapon") or "").strip()
    if not weapon:
        result.issue("Name a weapon or implement.")
    prof = as_int(sheet.get("weapon_proficiency"), 0)
    sheet["to_hit"] = mods[ability] + prof
    die = str(sheet.get("weapon_damage") or "1d4").strip()
    sheet["damage"] = f"{die}{mods[ability]:+d}" if mods[ability] else die
    sheet["weapons"] = [{"name": weapon or "Weapon", "attack": f"{sheet['to_hit']:+d} vs AC", "damage": sheet["damage"]}]
    if weapon:
        totals[weapon] = sheet["to_hit"]
    sheet["skills"] = totals
    sheet["features"] = list(features) + list(race[3])
    sheet["species"] = race_name
    sheet["level"] = 1
    sheet["gear"] = text_list(sheet, "gear")
    return result
