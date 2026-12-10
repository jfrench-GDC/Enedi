"""Authored dice-pool characters (the Year Zero Engine sheet).

Year Zero: an archetype sets a key attribute and its skills. 14 attribute
points, each 2–4 (the key attribute may reach 5). 10 skill points, at most 3
in the archetype's skills and 1 in any other. One talent from the archetype.
Health equals Strength. A pool ruleset with other attributes or skills reads
them from the profile and keeps the same point budgets unless tuned.
"""
from __future__ import annotations

import random

from . import Result, as_int, check_choice, creation_rules, field, need_name, option, ratings, text_list

ID = "pool"

YZ_ATTRS = ["Strength", "Agility", "Wits", "Empathy"]
YZ_SKILLS = ["Endure", "Force", "Fight", "Sneak", "Move", "Shoot", "Scout", "Comprehend", "Survive",
             "Manipulate", "Heal", "Insight"]
ARCHETYPES = {
    "Soldier": ("Strength", ["Endure", "Fight", "Shoot"], ["Bodyguard", "Hard Hitter", "Sharpshooter"]),
    "Brute": ("Strength", ["Endure", "Force", "Fight"], ["Unbreakable", "Rampage", "Iron Grip"]),
    "Scout": ("Agility", ["Move", "Scout", "Survive"], ["Pathfinder", "Fast Footwork", "Eagle Eye"]),
    "Rogue": ("Agility", ["Sneak", "Move", "Manipulate"], ["Light Fingers", "Backstab", "Shadow"]),
    "Scholar": ("Wits", ["Comprehend", "Insight", "Scout"], ["Lore Keeper", "Analyst", "Polyglot"]),
    "Tinker": ("Wits", ["Comprehend", "Force", "Survive"], ["Jury-Rigger", "Scrounger", "Inventor"]),
    "Medic": ("Empathy", ["Heal", "Insight", "Endure"], ["Field Surgeon", "Calm Voice", "Herbalist"]),
    "Leader": ("Empathy", ["Manipulate", "Insight", "Fight"], ["Commanding", "Inspiring", "Negotiator"]),
}


def _sheet(profile: dict) -> tuple[list[str], list[str]]:
    rules = profile.get("rules") or {}
    attrs = list(rules.get("attributes") or profile.get("attributes") or YZ_ATTRS)
    skills = list(rules.get("skills") or YZ_SKILLS)
    return attrs, skills


def _archetypes(profile: dict, attrs: list[str], skills: list[str]) -> dict:
    own = creation_rules(profile).get("archetypes")
    if isinstance(own, dict) and own:
        return {n: (str(a.get("attribute")), list(a.get("skills") or []), list(a.get("talents") or []))
                for n, a in own.items() if isinstance(a, dict)}
    return {n: a for n, a in ARCHETYPES.items() if a[0] in attrs and all(s in skills for s in a[1])}


def schema(profile: dict) -> dict:
    attrs, skills = _sheet(profile)
    rules = creation_rules(profile)
    archetypes = _archetypes(profile, attrs, skills)
    return {
        "title": "Character",
        "summary": (f"Archetype, {as_int(rules.get('attribute_points'), 14)} attribute points (2–4, key 5), "
                    f"{as_int(rules.get('skill_points'), 10)} skill points, a talent."),
        "sections": [
            {"id": "identity", "title": "Character", "kind": "fields", "fields": [
                field("name", "Name"),
                field("archetype", "Archetype", "choice", options=[
                    option(n, n, f"Key attribute {a[0]}; skills {', '.join(a[1])}") for n, a in archetypes.items()]),
                field("concept", "Concept"), field("look", "Appearance", "longtext"),
                field("friend", "Buddy"), field("rival", "Rival"),
                field("drives", "Big dream")]},
            {"id": "attributes", "title": "Attributes", "kind": "ratings", "key": "attributes",
             "items": [{"name": a, "min": 2, "max": 5, "step": 1} for a in attrs]},
            {"id": "skills", "title": "Skills", "kind": "ratings", "key": "skills",
             "items": [{"name": s, "min": 0, "max": 3, "step": 1} for s in skills]},
            {"id": "talents", "title": "Talent", "kind": "picks", "key": "talents", "options": sorted(
                {t for a in archetypes.values() for t in a[2]}), "min": 1, "max": 1},
            {"id": "derived", "title": "Derived", "kind": "derived", "items": [{"key": "max_hp", "label": "Health"}]},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 10},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result)
    rules = creation_rules(profile)
    attrs, skills = _sheet(profile)
    archetypes = _archetypes(profile, attrs, skills)
    arch = None
    if check_choice(result, "archetype", [option(n) for n in archetypes], "Archetype"):
        arch = archetypes[str(sheet["archetype"])]
    key_attr = arch[0] if arch else None
    key_skills = set(arch[1]) if arch else set()

    rated = ratings(sheet, "attributes")
    values = {}
    for a in attrs:
        value = rated.get(a, 2)
        top = 5 if a == key_attr else 4
        if not 2 <= value <= top:
            result.issue(f"{a} must be 2–{top}{' (key attribute)' if top == 5 else ''}.")
        values[a] = value
    sheet["attributes"] = values
    result.budget("Attribute points", sum(values.values()), as_int(rules.get("attribute_points"), 14),
                  section="attributes")

    rated = ratings(sheet, "skills")
    out = {}
    for s in skills:
        value = rated.get(s, 0)
        top = 3 if s in key_skills else 1
        if not 0 <= value <= top:
            result.issue(f"{s} may be at most {top} at creation{' (archetype skill)' if top == 3 else ''}.")
        out[s] = value
    for s in rated:
        if s not in skills:
            result.issue(f"{s} is not a skill in this game.")
    sheet["skills"] = out
    result.budget("Skill points", sum(out.values()), as_int(rules.get("skill_points"), 10), section="skills")

    talents = text_list(sheet, "talents")
    if len(talents) != 1:
        result.issue("Choose one talent.")
    elif arch and talents[0] not in arch[2]:
        result.issue(f"{talents[0]} is not a {sheet['archetype']} talent.")
    sheet["talents"] = talents
    if key_attr:
        sheet["key_attribute"] = key_attr
    health = values.get("Strength", values.get(attrs[0], 2) if attrs else 2)
    sheet["hp"] = sheet["max_hp"] = health
    sheet["gear"] = text_list(sheet, "gear")
    return result
