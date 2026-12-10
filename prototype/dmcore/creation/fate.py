"""Fate Core characters (and Contextbound, which plays Fate under Lattice names).

Five aspects: High Concept, Trouble and three more. Skills in a pyramid: one
Great (+4), two Good (+3), three Fair (+2), four Average (+1). Three free
stunts at refresh 3; each extra stunt costs a point of refresh (minimum 1).
Stress: two boxes, three with Physique/Will at Average or Fair, four at Good
or better. Consequences: mild (2), moderate (4), severe (6).
"""
from __future__ import annotations

import random

from . import Result, as_int, creation_rules, field, lineage, need_name, ratings, text_list

ID = "fate"

FATE_SKILLS = ["Athletics", "Burglary", "Contacts", "Crafts", "Deceive", "Drive", "Empathy", "Fight",
               "Investigate", "Lore", "Notice", "Physique", "Provoke", "Rapport", "Resources", "Shoot",
               "Stealth", "Will"]
PYRAMID = {4: 1, 3: 2, 2: 3, 1: 4}
LADDER = {4: "Great", 3: "Good", 2: "Fair", 1: "Average"}


def _names(profile: dict) -> dict:
    rules = creation_rules(profile)
    lattice = "contextbound" in lineage(profile) or rules.get("names") == "lattice"
    skills = rules.get("skills") if isinstance(rules.get("skills"), list) else None
    if lattice:
        return {"aspect": "Binding", "stunt": "Hook", "points": "Tokens",
                "skills": skills or [s if s != "Crafts" else "Craft" for s in FATE_SKILLS]}
    return {"aspect": "Aspect", "stunt": "Stunt", "points": "Fate points", "skills": skills or list(FATE_SKILLS)}


def _aspects(raw) -> list[tuple[str, str]]:
    out = []
    for n, item in enumerate(raw if isinstance(raw, list) else []):
        if isinstance(item, dict) and item:
            label, text = next(iter(item.items()))
        else:
            label, text = "", item
        text = str(text or "").strip()
        if text:
            out.append((str(label or ""), text))
    return out


def schema(profile: dict) -> dict:
    names = _names(profile)
    label = names["aspect"]
    return {
        "title": "Character (Fate)" if label == "Aspect" else "Persona (Contextbound)",
        "summary": (f"Five {label.lower()}s, a skill pyramid (+4, +3×2, +2×3, +1×4), three {names['stunt'].lower()}s "
                    "at refresh 3; stress and consequences follow."),
        "sections": [
            {"id": "identity", "title": "Character", "kind": "fields", "fields": [
                field("name", "Name"), field("description", "Description", "longtext")]},
            {"id": "aspects", "title": f"{label}s", "kind": "list", "key": "aspects", "min": 5, "max": 5,
             "labels": ["High Concept", "Trouble", label, label, label]},
            {"id": "skills", "title": "Skills", "kind": "ratings", "key": "skills", "ladder": LADDER,
             "pyramid": PYRAMID, "items": [{"name": s, "min": 0, "max": 4, "step": 1} for s in names["skills"]]},
            {"id": "stunts", "title": f"{names['stunt']}s", "kind": "list", "key": "stunts", "min": 3, "max": 5,
             "help": f"Three are free; each extra {names['stunt'].lower()} costs a point of refresh."},
            {"id": "derived", "title": "Stress & refresh", "kind": "derived", "items": [
                {"key": "refresh", "label": "Refresh"}, {"key": "fate_points", "label": names["points"]},
                {"key": "physical_stress", "label": "Physical stress"}, {"key": "mental_stress", "label": "Mental stress"},
                {"key": "consequences", "label": "Consequences"}]},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result)
    names = _names(profile)
    rules = creation_rules(profile)
    label = names["aspect"]

    aspects = _aspects(sheet.get("aspects"))
    if len(aspects) != 5:
        result.issue(f"Write five {label.lower()}s: High Concept, Trouble and three more ({len(aspects)} written).")
    fixed = ["High Concept", "Trouble"]
    sheet["aspects"] = [{(fixed[n] if n < 2 else (lbl if lbl and lbl not in fixed else label)): text}
                        for n, (lbl, text) in enumerate(aspects)]

    skills = {k: v for k, v in ratings(sheet, "skills").items() if v}
    for name, value in skills.items():
        if name not in names["skills"]:
            result.issue(f"{name} is not a skill in this game.")
        if not 1 <= value <= 4:
            result.issue(f"{name} starts between Average (+1) and Great (+4).")
    pyramid = rules.get("pyramid") if isinstance(rules.get("pyramid"), dict) else PYRAMID
    pyramid = {as_int(k): as_int(v) for k, v in pyramid.items()}
    for rating, want in sorted(pyramid.items(), reverse=True):
        have = sum(1 for v in skills.values() if v == rating)
        if have != want:
            result.issue(f"The pyramid needs {want} skill{'s' if want > 1 else ''} at "
                         f"{LADDER.get(rating, rating)} (+{rating}); you have {have}.")
    sheet["skills"] = dict(sorted(skills.items(), key=lambda kv: (-kv[1], kv[0])))

    stunts = text_list(sheet, "stunts")
    free = as_int(rules.get("free_stunts"), 3)
    base_refresh = as_int(rules.get("refresh") or (profile.get("rules") or {}).get("refresh"), 3)
    refresh = base_refresh - max(0, len(stunts) - free)
    if len(stunts) < free:
        result.issue(f"Write {free} {names['stunt'].lower()}s ({len(stunts)} written).")
    if refresh < 1:
        result.issue("Refresh cannot drop below 1; drop a stunt.")
    sheet["stunts"] = stunts
    sheet["refresh"] = max(1, refresh)
    sheet["fate_points"] = sheet["refresh"]

    def boxes(skill: str) -> list[int]:
        value = skills.get(skill, 0)
        return [1, 2, 3, 4] if value >= 3 else [1, 2, 3] if value >= 1 else [1, 2]

    sheet["physical_stress"] = boxes("Physique")
    sheet["mental_stress"] = boxes("Will")
    consequences = {"Mild": "", "Moderate": "", "Severe": ""}
    if skills.get("Physique", 0) >= 5:
        consequences["Mild (physical)"] = ""
    if skills.get("Will", 0) >= 5:
        consequences["Mild (mental)"] = ""
    sheet["consequences"] = consequences
    sheet["hp"] = sheet["max_hp"] = len(sheet["physical_stress"])
    return result
