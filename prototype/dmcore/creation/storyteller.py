"""Storyteller characters: Vampire: The Masquerade 20th and World of Darkness mortals.

Attributes start at one dot (Nosferatu Appearance 0) and are prioritised
7/5/3 across Physical, Social and Mental (mortals 6/4/3). Abilities 13/9/5
across Talents, Skills and Knowledges (mortals 11/7/4), none above 3 before
freebies. Vampires take 3 dots of their clan's Disciplines; everyone takes
5 Background dots and 7 Virtue dots (each Virtue starts at 1). Humanity =
Conscience + Self-Control; Willpower = Courage. Freebie points (15 for
vampires, 21 for mortals, +up to 7 from Flaws) buy the rest: Attribute 5,
Ability 2, Discipline 7, Background 1, Virtue 2, Humanity 1, Willpower 1.
Health: seven levels. Blood pool and per-turn spend follow Generation.
"""
from __future__ import annotations

import random
import re

from . import Result, as_int, check_choice, creation_rules, field, need_name, option, ratings, text_list

ID = "storyteller"
_KINDRED_ONLY = {"Domain", "Generation", "Herd"}


def _names(profile: dict, key: str, fallback: list[str]) -> list[str]:
    """Names the engine page authored, or the classic list when it has not."""
    rules = profile.get("rules") if isinstance(profile.get("rules"), dict) else {}
    raw = rules.get(key) if isinstance(rules, dict) else None
    if isinstance(raw, list):
        names = [str(item).strip() for item in raw if str(item).strip()]
        if names:
            return names
    return list(fallback)


def _bucket(names: list[str], groups: dict[str, list[str]]) -> dict[str, list[str]]:
    """Keep classic groups for names they own. Anything the engine added is Other."""
    known = {name: group for group, members in groups.items() for name in members}
    out = {group: [] for group in groups}
    other = []
    for name in names:
        group = known.get(name)
        if group:
            out[group].append(name)
        else:
            other.append(name)
    if other:
        out["Other"] = other
    return {group: members for group, members in out.items() if members}


def _backgrounds(profile: dict, vampire: bool) -> list[str]:
    names = _names(profile, "backgrounds", BACKGROUNDS)
    if vampire:
        return names
    return [name for name in names if name not in _KINDRED_ONLY]

GROUPS = {
    "Physical": ["Strength", "Dexterity", "Stamina"],
    "Social": ["Charisma", "Manipulation", "Appearance"],
    "Mental": ["Perception", "Intelligence", "Wits"],
}
ABILITY_GROUPS = {
    "Talents": ["Alertness", "Athletics", "Awareness", "Brawl", "Empathy", "Expression", "Intimidation",
                "Leadership", "Streetwise", "Subterfuge"],
    "Skills": ["Animal Ken", "Crafts", "Drive", "Etiquette", "Firearms", "Larceny", "Melee", "Performance",
               "Stealth", "Survival"],
    "Knowledges": ["Academics", "Computer", "Finance", "Investigation", "Law", "Medicine", "Occult",
                   "Politics", "Science", "Technology"],
}
CLANS = {
    "Assamite": ["Celerity", "Obfuscate", "Quietus"], "Brujah": ["Celerity", "Potence", "Presence"],
    "Followers of Set": ["Obfuscate", "Presence", "Serpentis"], "Gangrel": ["Animalism", "Fortitude", "Protean"],
    "Giovanni": ["Dominate", "Necromancy", "Potence"], "Lasombra": ["Dominate", "Obtenebration", "Potence"],
    "Malkavian": ["Auspex", "Dementation", "Obfuscate"], "Nosferatu": ["Animalism", "Obfuscate", "Potence"],
    "Ravnos": ["Animalism", "Chimerstry", "Fortitude"], "Toreador": ["Auspex", "Celerity", "Presence"],
    "Tremere": ["Auspex", "Dominate", "Thaumaturgy"], "Tzimisce": ["Animalism", "Auspex", "Vicissitude"],
    "Ventrue": ["Dominate", "Fortitude", "Presence"], "Caitiff": [],
}
ALL_DISCIPLINES = sorted({d for ds in CLANS.values() for d in ds})
BACKGROUNDS = ["Allies", "Alternate Identity", "Contacts", "Domain", "Fame", "Generation", "Herd", "Influence",
               "Mentor", "Resources", "Retainers", "Status"]
MORTAL_BACKGROUNDS = ["Allies", "Alternate Identity", "Contacts", "Fame", "Influence", "Mentor", "Resources",
                      "Retainers", "Status"]
VIRTUES = ["Conscience", "Self-Control", "Courage"]
ARCHETYPES = ["Architect", "Autocrat", "Bon Vivant", "Bravo", "Caregiver", "Celebrant", "Child", "Competitor",
              "Conformist", "Conniver", "Curmudgeon", "Deviant", "Director", "Fanatic", "Gallant", "Judge",
              "Loner", "Martyr", "Masochist", "Monster", "Pedagogue", "Penitent", "Perfectionist", "Rebel",
              "Rogue", "Survivor", "Thrill-Seeker", "Traditionalist", "Trickster", "Visionary"]
# Generation background dots → (generation, blood pool, blood per turn)
GENERATION = {0: (13, 10, 1), 1: (12, 11, 1), 2: (11, 12, 1), 3: (10, 13, 1), 4: (9, 14, 2), 5: (8, 15, 3)}
FREEBIE_COST = {"attribute": 5, "ability": 2, "discipline": 7, "background": 1, "virtue": 2,
                "humanity": 1, "willpower": 1}
TRAIT = re.compile(r"^(.*?)\s*\((\d+)\)\s*$")


def _vampire(profile: dict) -> bool:
    rules = creation_rules(profile)
    if rules.get("splat"):
        return rules.get("splat") == "vampire"
    text = f"{profile.get('id', '')} {profile.get('name', '')}".lower()
    return "vampire" in text or "masquerade" in text


def _numbers(vampire: bool, rules: dict) -> dict:
    base = ({"attributes": [7, 5, 3], "abilities": [13, 9, 5], "disciplines": 3, "backgrounds": 5,
             "virtues": 7, "freebies": 15} if vampire else
            {"attributes": [6, 4, 3], "abilities": [11, 7, 4], "disciplines": 0, "backgrounds": 5,
             "virtues": 7, "freebies": 21})
    for key in base:
        if key in rules:
            base[key] = rules[key]
    return base


def _costed(lines: list[str]) -> list[tuple[str, int]]:
    out = []
    for line in lines:
        m = TRAIT.match(line)
        out.append((m.group(1).strip(), int(m.group(2))) if m else (line, 0))
    return out


def schema(profile: dict) -> dict:
    vampire = _vampire(profile)
    nums = _numbers(vampire, creation_rules(profile))
    attr_groups = _bucket(_names(profile, "attributes", [n for g in GROUPS.values() for n in g]), GROUPS)
    ability_groups = _bucket(
        _names(profile, "abilities", [n for g in ABILITY_GROUPS.values() for n in g]), ABILITY_GROUPS)
    a = list(nums["attributes"]) + [0] * max(0, len(attr_groups) - len(nums["attributes"]))
    b = list(nums["abilities"]) + [0] * max(0, len(ability_groups) - len(nums["abilities"]))
    a, b = a[:len(attr_groups)], b[:len(ability_groups)]
    identity = [field("name", "Name"), field("concept", "Concept"),
                field("nature", "Nature", "choice", options=[option(x) for x in ARCHETYPES]),
                field("demeanor", "Demeanor", "choice", options=[option(x) for x in ARCHETYPES])]
    if vampire:
        identity += [field("clan", "Clan", "choice", options=[
                         option(c, c, ", ".join(ds) if ds else "Any three Disciplines; no clan weakness beyond Thin Blood of the clanless")
                         for c, ds in CLANS.items()]),
                     field("sire", "Sire"), field("chronicle", "Chronicle")]
    else:
        identity += [field("chronicle", "Chronicle")]
    identity += [field("background", "Background", "longtext"), field("look", "Look", "longtext")]
    sections = [
        {"id": "identity", "title": "Kindred" if vampire else "Mortal", "kind": "fields", "fields": identity},
        {"id": "attributes", "title": "Attributes (" + "/".join(str(n) for n in a) + ")", "kind": "ratings", "key": "attributes",
         "dots": True, "groups": attr_groups, "priorities": a,
         "items": [{"name": n, "min": 0, "max": 5, "step": 1, "base": 1} for g in attr_groups.values() for n in g]},
        {"id": "skills", "title": "Abilities (" + "/".join(str(n) for n in b) + ")", "kind": "ratings", "key": "skills",
         "dots": True, "groups": ability_groups, "priorities": b,
         "items": [{"name": n, "min": 0, "max": 5, "step": 1} for g in ability_groups.values() for n in g]},
    ]
    if vampire:
        disciplines = _names(profile, "disciplines", ALL_DISCIPLINES)
        sections.append({"id": "disciplines", "title": f"Disciplines ({nums['disciplines']})", "kind": "ratings",
                         "key": "disciplines", "dots": True, "open": True,
                         "items": [{"name": d, "min": 0, "max": 5, "step": 1} for d in disciplines]})
    sections += [
        {"id": "backgrounds", "title": f"Backgrounds ({nums['backgrounds']})", "kind": "ratings", "key": "backgrounds",
         "dots": True, "items": [{"name": n, "min": 0, "max": 5, "step": 1}
                                 for n in _backgrounds(profile, vampire)]},
        {"id": "virtues", "title": f"Virtues ({nums['virtues']})", "kind": "ratings", "key": "virtues", "dots": True,
         "items": [{"name": v, "min": 1, "max": 5, "step": 1, "base": 1}
                   for v in _names(profile, "virtues", VIRTUES)]},
        {"id": "bonus", "title": "Freebie extras", "kind": "fields", "fields": [
            field("humanity_bonus", "Extra Humanity dots", "number", min=0, max=5),
            field("willpower_bonus", "Extra Willpower dots", "number", min=0, max=5)]},
        {"id": "merits", "title": "Merits (cost)", "kind": "list", "key": "merits", "min": 0, "max": 6,
         "help": "e.g. Eidetic Memory (2)"},
        {"id": "flaws", "title": "Flaws (value)", "kind": "list", "key": "flaws", "min": 0, "max": 6,
         "help": "e.g. Nightmares (1); up to 7 points of Flaws"},
        {"id": "derived", "title": "Derived", "kind": "derived", "items": [
            {"key": "pools.humanity", "label": "Humanity"}, {"key": "pools.willpower", "label": "Willpower"},
            *([{"key": "pools.blood", "label": "Blood pool"}, {"key": "blood_per_turn", "label": "Blood per turn"},
               {"key": "generation", "label": "Generation"}] if vampire else []),
            {"key": "max_hp", "label": "Health levels"}, {"key": "freebies_left", "label": "Freebies left"}]},
        {"id": "gear", "title": "Equipment", "kind": "list", "key": "gear", "min": 0, "max": 12},
    ]
    return {"title": "Vampire (V20)" if vampire else "Mortal (World of Darkness)",
            "summary": ("Prioritise Attributes and Abilities, take Disciplines, Backgrounds and Virtues, "
                        "then spend freebies." if vampire else
                        "Prioritise Attributes and Abilities, take Backgrounds and Virtues, then spend freebies."),
            "sections": sections}


def _priority_spend(result: Result, spends: dict[str, int], priorities: list[int], what: str,
                    cost: int) -> int:
    """Assign primary/secondary/tertiary to minimise freebies; return freebies used."""
    from itertools import permutations
    groups = list(spends)
    best = None
    for order in permutations(priorities):
        extra = sum(max(0, spends[g] - p) for g, p in zip(groups, order))
        short = sum(max(0, p - spends[g]) for g, p in zip(groups, order))
        key = (short, extra)
        if best is None or key < best[0]:
            best = (key, order)
    (short, extra), order = best
    for g, p in zip(groups, order):
        result.budget(f"{what}: {g}", min(spends[g], p), p, section=what.lower())
    return extra * cost


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result)
    vampire = _vampire(profile)
    nums = _numbers(vampire, creation_rules(profile))
    freebies = 0
    check_choice(result, "nature", [option(x) for x in ARCHETYPES], "Nature")
    check_choice(result, "demeanor", [option(x) for x in ARCHETYPES], "Demeanor")
    clan = None
    if vampire:
        if check_choice(result, "clan", [option(c) for c in CLANS], "Clan"):
            clan = str(sheet.get("clan"))

    attr_groups = _bucket(_names(profile, "attributes", [n for g in GROUPS.values() for n in g]), GROUPS)
    ability_groups = _bucket(
        _names(profile, "abilities", [n for g in ABILITY_GROUPS.values() for n in g]), ABILITY_GROUPS)
    attr_priorities = list(nums["attributes"]) + [0] * max(0, len(attr_groups) - len(nums["attributes"]))
    ability_priorities = list(nums["abilities"]) + [0] * max(0, len(ability_groups) - len(nums["abilities"]))
    attr_priorities = attr_priorities[:len(attr_groups)]
    ability_priorities = ability_priorities[:len(ability_groups)]

    # Attributes.
    rated = ratings(sheet, "attributes")
    attrs, spends = {}, {}
    for group, names in attr_groups.items():
        spend = 0
        for name in names:
            base = 0 if (name == "Appearance" and clan == "Nosferatu") else 1
            value = rated.get(name, base)
            if clan == "Nosferatu" and name == "Appearance" and value:
                result.issue("Nosferatu Appearance is always 0.")
            if not base <= value <= 5:
                result.issue(f"{name} must be {base}–5.")
            attrs[name] = value
            spend += max(0, value - base)
        spends[group] = spend
    for name in rated:
        if name not in attrs:
            result.issue(f"{name} is not an Attribute.")
    freebies += _priority_spend(result, spends, attr_priorities, "Attributes", FREEBIE_COST["attribute"])
    sheet["attributes"] = attrs

    # Abilities (stored as skills, the key checks read).
    rated = ratings(sheet, "skills")
    abilities, spends, over = {}, {}, 0
    for group, names in ability_groups.items():
        spend = 0
        for name in names:
            value = rated.get(name, 0)
            if not 0 <= value <= 5:
                result.issue(f"{name} must be 0–5.")
            if value > 3:
                over += value - 3
            if value:
                abilities[name] = value
            spend += min(value, 3)
        spends[group] = spend
    for name in rated:
        if not any(name in names for names in ability_groups.values()):
            result.issue(f"{name} is not an Ability.")
    freebies += _priority_spend(result, spends, ability_priorities, "Abilities", FREEBIE_COST["ability"])
    freebies += over * FREEBIE_COST["ability"]
    sheet["skills"] = abilities

    # Disciplines.
    if vampire:
        disc = {k: v for k, v in ratings(sheet, "disciplines").items() if v}
        allowed = CLANS.get(clan or "", [])
        for name in disc:
            if allowed and name not in allowed:
                result.issue(f"{name} is not a {clan} clan Discipline; buy out-of-clan powers with experience.")
            if name not in _names(profile, "disciplines", ALL_DISCIPLINES):
                result.issue(f"{name} is not a Discipline.")
        total = sum(disc.values())
        result.budget("Disciplines", min(total, nums["disciplines"]), nums["disciplines"], section="disciplines")
        freebies += max(0, total - nums["disciplines"]) * FREEBIE_COST["discipline"]
        sheet["disciplines"] = disc

    # Backgrounds.
    bgs = {k: v for k, v in ratings(sheet, "backgrounds").items() if v}
    allowed_bg = _backgrounds(profile, vampire)
    for name, value in bgs.items():
        if name not in allowed_bg:
            result.issue(f"{name} is not a Background{' for mortals' if not vampire else ''}.")
        if value > 5:
            result.issue(f"{name} cannot exceed 5.")
    total = sum(bgs.values())
    result.budget("Backgrounds", min(total, nums["backgrounds"]), nums["backgrounds"], section="backgrounds")
    freebies += max(0, total - nums["backgrounds"]) * FREEBIE_COST["background"]
    sheet["backgrounds"] = bgs

    # Virtues.
    raw = ratings(sheet, "virtues")
    virtue_names = _names(profile, "virtues", VIRTUES)
    virtues = {v: raw.get(v, 1) for v in virtue_names}
    for v, value in virtues.items():
        if not 1 <= value <= 5:
            result.issue(f"{v} must be 1–5.")
    total = sum(value - 1 for value in virtues.values())
    result.budget("Virtues", min(total, nums["virtues"]), nums["virtues"], section="virtues")
    freebies += max(0, total - nums["virtues"]) * FREEBIE_COST["virtue"]
    sheet["virtues"] = virtues

    humanity_bonus = max(0, as_int(sheet.get("humanity_bonus")))
    willpower_bonus = max(0, as_int(sheet.get("willpower_bonus")))
    humanity_from = _names(profile, "humanity_from", ["Conscience", "Self-Control"])
    willpower_from = _names(profile, "willpower_from", ["Courage"])
    humanity = min(10, sum(virtues.get(name, 0) for name in humanity_from) + humanity_bonus)
    willpower = min(10, sum(virtues.get(name, 0) for name in willpower_from) + willpower_bonus)
    freebies += humanity_bonus * FREEBIE_COST["humanity"] + willpower_bonus * FREEBIE_COST["willpower"]

    merits = _costed(text_list(sheet, "merits"))
    flaws = _costed(text_list(sheet, "flaws"))
    flaw_points = sum(v for _, v in flaws)
    if flaw_points > 7:
        result.issue("Flaws give at most 7 freebie points.")
    freebies += sum(v for _, v in merits)
    available = nums["freebies"] + min(flaw_points, 7)
    result.budget("Freebie points", freebies, available, section="bonus")
    sheet["freebies_left"] = available - freebies
    sheet["merits"] = [f"{n} ({v})" for n, v in merits]
    sheet["flaws"] = [f"{n} ({v})" for n, v in flaws]

    pools = {"willpower": willpower, "humanity": humanity}
    if vampire:
        gen_dots = min(5, bgs.get("Generation", 0))
        generation, pool, per_turn = GENERATION[gen_dots]
        pools["blood"] = pool
        sheet["generation"] = generation
        sheet["blood_per_turn"] = per_turn
        sheet["blood"] = pool
    sheet["pools"] = pools
    sheet["willpower"] = willpower
    sheet["humanity"] = humanity
    sheet["hp"] = sheet["max_hp"] = 7
    sheet["health_marked"] = 0
    sheet["gear"] = text_list(sheet, "gear")
    return result
