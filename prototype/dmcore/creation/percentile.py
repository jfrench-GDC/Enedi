"""Call of Cthulhu 7th edition investigators (and the shared BRP percentile sheet).

Characteristics: roll (3d6×5; SIZ/INT/EDU (2d6+6)×5) or the optional 460-point
spread. Age deducts from them and from MOV. Derived: HP (CON+SIZ)/10, MP POW/5,
SAN = POW, MOV 7/8/9, Build and Damage Bonus from STR+SIZ. Skills: occupation
points from the occupation's formula spent on its eight skills plus Credit
Rating, personal-interest points INT×2 on anything but Cthulhu Mythos.
"""
from __future__ import annotations

import random

from . import Result, as_int, check_choice, creation_rules, field, lineage, need_name, option, ratings, text_list

ID = "percentile"

CHARS = ["STR", "CON", "SIZ", "DEX", "APP", "INT", "POW", "EDU"]
TWO_D6 = {"SIZ", "INT", "EDU"}

SKILLS: dict[str, int | str] = {
    "Accounting": 5, "Anthropology": 1, "Appraise": 5, "Archaeology": 1,
    "Art/Craft (Photography)": 5, "Art/Craft (Acting)": 5, "Art/Craft (Literature)": 5,
    "Charm": 15, "Climb": 20, "Credit Rating": 0, "Cthulhu Mythos": 0, "Disguise": 5,
    "Dodge": "DEX/2", "Drive Auto": 20, "Electrical Repair": 10, "Fast Talk": 5,
    "Fighting (Brawl)": 25, "Firearms (Handgun)": 20, "Firearms (Rifle/Shotgun)": 25,
    "First Aid": 30, "History": 5, "Intimidate": 15, "Jump": 20, "Language (Latin)": 1,
    "Language (Own)": "EDU", "Law": 5, "Library Use": 20, "Listen": 20, "Locksmith": 1,
    "Mechanical Repair": 10, "Medicine": 1, "Natural World": 10, "Navigate": 10,
    "Occult": 5, "Operate Heavy Machinery": 1, "Persuade": 10, "Pilot (Aircraft)": 1,
    "Psychoanalysis": 1, "Psychology": 10, "Ride": 5, "Science (Biology)": 1,
    "Science (Chemistry)": 1, "Science (Pharmacy)": 1, "Sleight of Hand": 10,
    "Spot Hidden": 25, "Stealth": 20, "Survival": 10, "Swim": 20, "Throw": 20, "Track": 10,
}

# Specialities that may be named freely ("Language (French)") and their base.
SPECIALITY_BASE = {
    "Art/Craft": 5, "Science": 1, "Language": 1, "Pilot": 1, "Survival": 10,
    "Fighting": {"Brawl": 25, "Axe": 15, "Flail": 10, "Garrote": 15, "Spear": 20,
                 "Sword": 20, "Whip": 5, "Chainsaw": 10},
    "Firearms": {"Handgun": 20, "Rifle/Shotgun": 25, "Bow": 15, "Heavy Weapons": 10,
                 "Machine Gun": 10, "Submachine Gun": 15},
}

INTERPERSONAL = ("Charm", "Fast Talk", "Intimidate", "Persuade")

# Investigator Handbook occupations: (points formula, credit rating, skills).
# Skill tokens: an exact skill, "Art/Craft"/"Science"/"Language"/"Fighting"/
# "Firearms" (any speciality), "interpersonal", "A|B" (either), "any".
COC_OCCUPATIONS = {
    "Antiquarian": ("EDU*4", (30, 70), ["Appraise", "Art/Craft", "History", "Library Use",
                    "Language", "interpersonal", "Spot Hidden", "any"]),
    "Author": ("EDU*4", (9, 30), ["Art/Craft (Literature)", "History", "Library Use",
               "Natural World|Occult", "Language", "Language (Own)", "Psychology", "any"]),
    "Clergy": ("EDU*4", (9, 60), ["Accounting", "History", "Library Use", "Listen",
               "Language", "interpersonal", "Psychology", "any"]),
    "Dilettante": ("EDU*2+APP*2", (50, 99), ["Art/Craft", "Firearms", "Language", "Ride",
                   "interpersonal", "any", "any", "any"]),
    "Doctor of Medicine": ("EDU*4", (30, 80), ["First Aid", "Language (Latin)", "Medicine",
                           "Psychology", "Science (Biology)", "Science (Pharmacy)", "any", "any"]),
    "Journalist": ("EDU*4", (9, 30), ["Art/Craft (Photography)", "History", "Library Use",
                   "Language (Own)", "interpersonal", "Psychology", "any", "any"]),
    "Lawyer": ("EDU*4", (30, 80), ["Accounting", "Law", "Library Use", "interpersonal",
               "interpersonal", "Psychology", "any", "any"]),
    "Librarian": ("EDU*4", (9, 35), ["Accounting", "Library Use", "Language", "Language (Own)",
                  "any", "any", "any", "any"]),
    "Nurse": ("EDU*4", (9, 30), ["First Aid", "Listen", "Medicine", "interpersonal",
              "Psychology", "Science (Biology)", "Science (Chemistry)", "Spot Hidden"]),
    "Parapsychologist": ("EDU*4", (9, 30), ["Anthropology", "Art/Craft (Photography)", "History",
                         "Library Use", "Occult", "Language", "Psychology", "any"]),
    "Police Detective": ("EDU*2+DEX|STR*2", (20, 50), ["Art/Craft (Acting)|Disguise", "Firearms",
                         "Law", "Listen", "interpersonal", "Psychology", "Spot Hidden", "any"]),
    "Private Investigator": ("EDU*2+DEX|STR*2", (9, 30), ["Art/Craft (Photography)", "Disguise",
                             "Law", "Library Use", "interpersonal", "Psychology", "Spot Hidden", "any"]),
    "Professor": ("EDU*4", (20, 70), ["Library Use", "Language", "Language (Own)", "Psychology",
                  "any", "any", "any", "any"]),
    "Soldier": ("EDU*2+DEX|STR*2", (9, 30), ["Climb|Swim", "Dodge", "Fighting", "Firearms",
                "Stealth", "Survival", "First Aid|Mechanical Repair|Language",
                "First Aid|Mechanical Repair|Language"]),
}

BRP_OCCUPATIONS = {
    "Scholar": ("EDU*4", (10, 40), ["History", "Library Use", "Language", "Language (Own)",
                "Natural World|Occult", "Science", "Psychology", "any"]),
    "Healer": ("EDU*4", (10, 40), ["First Aid", "Medicine", "Natural World", "Science (Biology)",
               "Psychology", "Listen", "interpersonal", "any"]),
    "Soldier": ("EDU*2+DEX|STR*2", (5, 25), ["Climb|Swim", "Dodge", "Fighting", "Firearms",
                "Stealth", "Survival", "First Aid", "any"]),
    "Thief": ("EDU*2+DEX*2", (5, 30), ["Appraise", "Climb", "Locksmith", "Sleight of Hand",
              "Stealth", "Spot Hidden", "interpersonal", "any"]),
    "Ranger": ("EDU*2+DEX|STR*2", (5, 25), ["Navigate", "Natural World", "Survival", "Track",
               "Firearms", "Stealth", "Listen", "any"]),
    "Mechanic": ("EDU*4", (9, 30), ["Electrical Repair", "Mechanical Repair",
                 "Operate Heavy Machinery", "Drive Auto", "Science", "Spot Hidden", "Locksmith", "any"]),
}

AGE_BANDS = [  # (low, high, deduct from STR/CON/DEX, APP, young deduction, MOV)
    (15, 19, 0, 0, 10, 0), (20, 39, 0, 0, 0, 0), (40, 49, 5, 5, 0, 1), (50, 59, 10, 10, 0, 2),
    (60, 69, 20, 15, 0, 3), (70, 79, 40, 20, 0, 4), (80, 89, 80, 25, 0, 5),
]

BUILD = [(64, -2, "-2"), (84, -1, "-1"), (124, 0, "None"), (164, 1, "+1D4"),
         (204, 2, "+1D6"), (284, 3, "+2D6"), (364, 4, "+3D6")]


def _brp(profile: dict) -> bool:
    return "brp" in lineage(profile) or creation_rules(profile).get("edition") == "brp"


def occupations(profile: dict) -> dict:
    rules = creation_rules(profile)
    own = rules.get("occupations")
    if isinstance(own, dict) and own:
        return {name: (spec.get("points", "EDU*4"), tuple(spec.get("credit", (9, 30))), list(spec.get("skills", [])))
                for name, spec in own.items() if isinstance(spec, dict)}
    return BRP_OCCUPATIONS if _brp(profile) else COC_OCCUPATIONS


def base_value(skill: str, chars: dict[str, int]) -> int | None:
    base = SKILLS.get(skill)
    if base == "DEX/2":
        return chars.get("DEX", 0) // 2
    if base == "EDU":
        return chars.get("EDU", 0)
    if isinstance(base, int):
        return base
    if "(" in skill and skill.endswith(")"):
        head, spec = skill[:-1].split("(", 1)
        head, spec = head.strip(), spec.strip()
        found = SPECIALITY_BASE.get(head)
        if isinstance(found, dict):
            return found.get(spec)
        if isinstance(found, int) and spec:
            return found
    return None


def _points(formula: str, chars: dict[str, int]) -> int:
    total = 0
    for term in formula.replace(" ", "").split("+"):
        names, _, mult = term.partition("*")
        best = max(chars.get(name, 0) for name in names.split("|"))
        total += best * as_int(mult or 1, 1)
    return total


def _matches(token: str, skill: str) -> bool:
    if token == "any":
        return skill != "Cthulhu Mythos"
    if token == "interpersonal":
        return skill in INTERPERSONAL
    if "|" in token:
        return any(_matches(part, skill) for part in token.split("|"))
    if token == "Language":
        return skill.startswith("Language (") and skill != "Language (Own)"
    if token in ("Art/Craft", "Science", "Fighting", "Firearms", "Pilot", "Survival"):
        return skill == token or skill.startswith(token + " (")
    return skill == token


def _cover(tokens: list[str], picked: list[str]) -> list[str]:
    """Occupation skill slots the picks leave unfilled (most specific first)."""
    left = list(picked)
    missing = []
    order = sorted(tokens, key=lambda t: (t == "any", t == "interpersonal" or "|" in t, t))
    for token in order:
        hit = next((s for s in left if _matches(token, s)), None)
        if hit is None:
            missing.append(token)
        else:
            left.remove(hit)
    return missing


def _token_label(token: str) -> str:
    if token == "interpersonal":
        return "one of Charm, Fast Talk, Intimidate or Persuade"
    if token == "any":
        return "any one other skill"
    if token == "Language":
        return "a Language (Other)"
    if "|" in token:
        return " or ".join(token.split("|"))
    if token in ("Art/Craft", "Science", "Fighting", "Firearms"):
        return f"{'an' if token[0] in 'AEIOU' else 'a'} {token} speciality"
    return token


def roll_characteristics(rng: random.Random) -> dict[str, int]:
    out = {}
    for name in CHARS:
        if name in TWO_D6:
            out[name] = (rng.randint(1, 6) + rng.randint(1, 6) + 6) * 5
        else:
            out[name] = sum(rng.randint(1, 6) for _ in range(3)) * 5
    return out


def schema(profile: dict) -> dict:
    occ = occupations(profile)
    brp = _brp(profile)
    skill_items = [{"name": name, "min": 0, "max": 99, "step": 5, "fine": True}
                   for name in SKILLS if name != "Cthulhu Mythos"]
    return {
        "title": "Investigator" if not brp else "Adventurer",
        "summary": ("Roll or buy characteristics, pick an occupation, spend occupation "
                    "and personal-interest points on skills."),
        "sections": [
            {"id": "identity", "title": "Investigator" if not brp else "Adventurer", "kind": "fields",
             "fields": [
                 field("name", "Name"),
                 field("occupation", "Occupation", "choice", options=[
                     option(name, name, f"Skill points {spec[0].replace('*', '×').replace('|', ' or ')}; "
                                       f"Credit Rating {spec[1][0]}–{spec[1][1]}; "
                                       + ", ".join(_token_label(t) for t in spec[2]))
                     for name, spec in occ.items()]),
                 field("age", "Age", "number", min=15, max=89),
                 field("sex", "Pronouns / sex"),
                 field("residence", "Residence"),
                 field("birthplace", "Birthplace"),
             ]},
            {"id": "characteristics", "title": "Characteristics", "kind": "ratings",
             "key": "characteristics", "roll": True, "roll_label": "Roll 3D6×5 / (2D6+6)×5",
             "method_key": "method", "methods": [option("rolled", "Rolled"), option("points", "460-point spread")],
             "items": [{"name": n, "min": 40 if n in TWO_D6 else 15, "max": 90, "step": 5} for n in CHARS]},
            {"id": "luck", "title": "Luck", "kind": "fields", "roll": True, "roll_label": "Roll 3D6×5",
             "fields": [field("luck", "Luck", "number", min=15, max=90, step=5)]},
            {"id": "derived", "title": "Derived", "kind": "derived", "items": [
                {"key": "max_hp", "label": "Hit points"}, {"key": "magic_points", "label": "Magic points"},
                {"key": "sanity", "label": "Sanity"}, {"key": "mov", "label": "MOV"},
                {"key": "build", "label": "Build"}, {"key": "damage_bonus", "label": "Damage bonus"}]},
            {"id": "occupation_skills", "title": "Occupation skills", "kind": "picks",
             "key": "occupation_skills", "options": "skills", "min": 8, "max": 8,
             "help": "Eight skills from your occupation's list. Credit Rating is always an occupation skill."},
            {"id": "skills", "title": "Skills", "kind": "ratings", "key": "skills", "percent": True,
             "open": True, "open_hint": "Add a speciality, e.g. Language (French) or Science (Astronomy)",
             "items": skill_items},
            {"id": "weapons", "title": "Weapons", "kind": "table", "key": "weapons",
             "columns": [{"key": "name", "label": "Weapon"}, {"key": "skill", "label": "Skill"},
                         {"key": "damage", "label": "Damage"}, {"key": "range", "label": "Range"},
                         {"key": "attacks", "label": "Attacks"}, {"key": "ammo", "label": "Ammo"},
                         {"key": "malf", "label": "Malf"}]},
            {"id": "gear", "title": "Gear & possessions", "kind": "list", "key": "gear", "min": 0, "max": 20},
            {"id": "wealth", "title": "Cash & assets", "kind": "derived", "items": [
                {"key": "spending_level", "label": "Spending level"}, {"key": "cash", "label": "Cash"},
                {"key": "assets", "label": "Assets"}]},
            {"id": "backstory", "title": "Backstory", "kind": "fields", "fields": [
                field("backstory.description", "Personal description", "longtext"),
                field("backstory.ideology", "Ideology / beliefs", "longtext"),
                field("backstory.significant_people", "Significant people", "longtext"),
                field("backstory.meaningful_locations", "Meaningful locations", "longtext"),
                field("backstory.treasured_possessions", "Treasured possessions", "longtext"),
                field("backstory.traits", "Traits", "longtext"),
            ]},
        ],
    }


def _wealth(credit: int, brp: bool) -> tuple[str, str, str]:
    if brp:
        level = "Destitute" if credit <= 0 else "Poor" if credit < 10 else "Comfortable" if credit < 50 else "Wealthy"
        return level, f"{credit * 2} coin", f"{credit * 20} coin in property and goods"
    if credit <= 0:
        return "Penniless ($0.50/day)", "$0.50", "None"
    if credit <= 9:
        return "Poor ($2/day)", f"${credit}", f"${credit * 10:,}"
    if credit <= 49:
        return "Average ($10/day)", f"${credit * 2}", f"${credit * 50:,}"
    if credit <= 89:
        return "Wealthy ($50/day)", f"${credit * 5}", f"${credit * 500:,}"
    if credit <= 98:
        return "Rich ($250/day)", f"${credit * 20:,}", f"${credit * 2000:,}"
    return "Super rich ($5,000/day)", "$50,000", "$5,000,000+"


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    brp = _brp(profile)
    rules = creation_rules(profile)
    need_name(result, "investigator")

    if roll == "characteristics":
        sheet["characteristics"] = roll_characteristics(rng)
        sheet["method"] = "rolled"
    if roll == "luck":
        luck = sum(rng.randint(1, 6) for _ in range(3)) * 5
        if 15 <= as_int(sheet.get("age"), 25) <= 19:
            luck = max(luck, sum(rng.randint(1, 6) for _ in range(3)) * 5)
        sheet["luck"] = luck

    chars = ratings(sheet, "characteristics")
    for name in CHARS:
        chars.setdefault(name, 50)
    sheet["characteristics"] = {name: chars[name] for name in CHARS}
    age = as_int(sheet.get("age"), 25)
    sheet["age"] = age
    band = next((b for b in AGE_BANDS if b[0] <= age <= b[1]), None)
    if band is None:
        result.issue("Age must be 15–89.")
        band = AGE_BANDS[1]
    method = str(sheet.get("method") or "points")
    sheet["method"] = method
    for name in CHARS:
        low = 40 if name in TWO_D6 else 15
        if not low - band[2] - band[3] - band[4] <= chars[name] <= 90:
            result.issue(f"{name} {chars[name]} is outside {low}–90.")
        if chars[name] % 5 and method == "rolled":
            result.issue(f"Rolled {name} should be a multiple of 5.")
    if method == "points":
        deduct = band[2] + band[3] + band[4]
        result.budget("Characteristic points", sum(chars.values()),
                      as_int(rules.get("characteristic_points"), 460) - deduct, section="characteristics")

    luck = as_int(sheet.get("luck"), 0)
    if not 15 <= luck <= 90:
        result.issue("Roll Luck (3D6×5).")

    # Derived values.
    hp = (chars["CON"] + chars["SIZ"]) // 10
    sheet["hp"] = sheet["max_hp"] = hp
    sheet["magic_points"] = sheet["max_magic_points"] = chars["POW"] // 5
    sheet["sanity"] = sheet["max_sanity"] = chars["POW"]
    if chars["DEX"] < chars["SIZ"] and chars["STR"] < chars["SIZ"]:
        mov = 7
    elif chars["DEX"] > chars["SIZ"] and chars["STR"] > chars["SIZ"]:
        mov = 9
    else:
        mov = 8
    sheet["mov"] = max(1, mov - band[5])
    total = chars["STR"] + chars["SIZ"]
    build, bonus = next(((b, d) for top, b, d in BUILD if total <= top), (5, "+4D6"))
    sheet["build"] = build
    sheet["damage_bonus"] = bonus

    # Occupation and skills.
    occ = occupations(profile)
    chosen = check_choice(result, "occupation", [option(n) for n in occ], "Occupation")
    spec = occ.get(str(sheet.get("occupation") or "")) if chosen else None
    occ_points = _points(spec[0], chars) if spec else 0
    interest = chars["INT"] * 2

    raw = ratings(sheet, "skills")
    skills: dict[str, int] = {}
    for name in SKILLS:
        base = base_value(name, chars) or 0
        skills[name] = max(raw.get(name, base), 0)
    for name, value in raw.items():
        if name in skills:
            continue
        if base_value(name, chars) is None:
            result.issue(f"{name} is not a Call of Cthulhu skill (name a speciality like Science (Astronomy)).")
            continue
        skills[name] = value
    picked = [s for s in text_list(sheet, "occupation_skills") if s != "Credit Rating"]
    for name in picked:
        if name not in skills:
            skills[name] = base_value(name, chars) or 0
    sheet["occupation_skills"] = picked

    spent_occ = spent_int = 0
    for name, value in skills.items():
        base = base_value(name, chars) or 0
        if name == "Cthulhu Mythos":
            if value:
                result.issue("Cthulhu Mythos starts at 0; no investigator begins knowing.")
            continue
        if value > 99:
            result.issue(f"{name} cannot exceed 99.")
        if value < base:
            result.issue(f"{name} cannot go below its base {base}%.")
            continue
        gain = value - base
        if name in picked or name == "Credit Rating":
            spent_occ += gain
        else:
            spent_int += gain
    # Occupation skills may also take interest points once occupation points run out.
    overflow = max(0, spent_occ - occ_points)
    if spec:
        if len(picked) != 8:
            result.issue(f"Choose 8 occupation skills ({len(picked)} chosen).")
        for token in _cover(spec[2], picked):
            result.issue(f"{sheet['occupation']} needs {_token_label(token)} among its skills.")
        low, high = spec[1]
        credit = skills.get("Credit Rating", 0)
        if not low <= credit <= high:
            result.issue(f"Credit Rating for a {sheet['occupation']} must be {low}–{high} (it is {credit}).")
        result.budget("Occupation points", min(spent_occ, occ_points), occ_points, section="skills")
    result.budget("Personal interest points", spent_int + overflow, interest, section="skills")

    sheet["skills"] = {name: value for name, value in skills.items()
                       if value or name in ("Credit Rating", "Cthulhu Mythos")}
    level, cash, assets = _wealth(skills.get("Credit Rating", 0), brp)
    sheet["spending_level"], sheet["cash"], sheet["assets"] = level, cash, assets

    weapons = [w for w in (sheet.get("weapons") or []) if isinstance(w, dict) and w.get("name")]
    if not any(str(w.get("name")).lower().startswith("unarmed") for w in weapons):
        weapons.insert(0, {"name": "Unarmed", "skill": "Fighting (Brawl)", "damage": f"1D3{'' if bonus in ('None', '0') else '+DB'}",
                           "range": "—", "attacks": "1", "ammo": "—", "malf": "—"})
    sheet["weapons"] = weapons
    sheet["gear"] = text_list(sheet, "gear")
    story = sheet.get("backstory") if isinstance(sheet.get("backstory"), dict) else {}
    sheet["backstory"] = {k: str(v) for k, v in story.items() if str(v or "").strip()}
    if not sheet["backstory"]:
        result.issue("Write at least one backstory entry (ideology, people, places, possessions or traits).")
    return result
