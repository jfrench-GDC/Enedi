"""GUMSHOE investigators (Esoterrorists-style ability lists).

Investigative build points (20 for a group of four or more; 24 for three, 32
for two) and 60 general build points. Health and Stability start at 1 for
free. No general ability may be rated more than double the second-highest.
Health is the hit-point pool.
"""
from __future__ import annotations

import random

from . import Result, as_int, creation_rules, field, identity, need_name, ratings, text_list

ID = "gumshoe"

INVESTIGATIVE = {
    "Academic": ["Anthropology", "Archaeology", "Architecture", "Art History", "History", "Languages", "Law",
                 "Occult Studies", "Research", "Trivia"],
    "Interpersonal": ["Bullshit Detector", "Bureaucracy", "Cop Talk", "Flattery", "Interrogation", "Intimidation",
                      "Reassurance", "Streetwise"],
    "Technical": ["Chemistry", "Cryptography", "Data Recovery", "Evidence Collection", "Forensic Accounting",
                  "Forensic Pathology", "Photography"],
}
GENERAL = ["Athletics", "Disguise", "Driving", "Explosive Devices", "Filch", "First Aid", "Health", "Infiltration",
           "Mechanics", "Preparedness", "Scuffling", "Sense Trouble", "Shadowing", "Shooting", "Stability",
           "Surveillance"]
FREE = {"Health": 1, "Stability": 1}


def schema(profile: dict) -> dict:
    rules = creation_rules(profile)
    return {
        "title": "Investigator (GUMSHOE)",
        "summary": (f"{as_int(rules.get('investigative_points'), 20)} investigative and "
                    f"{as_int(rules.get('general_points'), 60)} general build points; Health and Stability start at 1."),
        "sections": [
            identity(field("occupation", "Occupation"), field("drives", "Drive"), noun="Investigator"),
            {"id": "investigative", "title": "Investigative abilities", "kind": "ratings", "key": "investigative",
             "groups": INVESTIGATIVE,
             "items": [{"name": a, "min": 0, "max": 4, "step": 1} for g in INVESTIGATIVE.values() for a in g]},
            {"id": "general", "title": "General abilities", "kind": "ratings", "key": "general",
             "items": [{"name": a, "min": FREE.get(a, 0), "max": 20, "step": 1, "base": FREE.get(a, 0)} for a in GENERAL]},
            {"id": "derived", "title": "Pools", "kind": "derived", "items": [
                {"key": "max_hp", "label": "Health"}, {"key": "general.Stability", "label": "Stability"}]},
            {"id": "gear", "title": "Kit", "kind": "list", "key": "gear", "min": 0, "max": 12},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result, "investigator")
    rules = creation_rules(profile)
    names = [a for g in INVESTIGATIVE.values() for a in g]
    inv = {k: v for k, v in ratings(sheet, "investigative").items() if v}
    for k, v in inv.items():
        if k not in names:
            result.issue(f"{k} is not an investigative ability.")
        if v < 0:
            result.issue(f"{k} cannot be negative.")
    result.budget("Investigative points", sum(inv.values()), as_int(rules.get("investigative_points"), 20),
                  section="investigative")
    raw = ratings(sheet, "general")
    gen = {}
    for k in GENERAL:
        value = raw.get(k, FREE.get(k, 0))
        if value < FREE.get(k, 0):
            result.issue(f"{k} starts at {FREE[k]}.")
        if value:
            gen[k] = value
    for k in raw:
        if k not in GENERAL:
            result.issue(f"{k} is not a general ability.")
    spent = sum(max(0, v - FREE.get(k, 0)) for k, v in gen.items())
    result.budget("General points", spent, as_int(rules.get("general_points"), 60), section="general")
    ordered = sorted(gen.values(), reverse=True)
    if len(ordered) >= 2 and ordered[0] > 2 * ordered[1]:
        result.issue(f"Your highest general ability ({ordered[0]}) is more than double the next ({ordered[1]}).")
    sheet["investigative"], sheet["general"] = inv, gen
    sheet["hp"] = sheet["max_hp"] = gen.get("Health", 1)
    sheet["gear"] = text_list(sheet, "gear")
    return result
