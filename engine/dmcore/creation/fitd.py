"""Forged in the Dark scoundrels (Blades in the Dark playbooks).

A playbook gives three action dots; add four more, none above 2 at creation.
Choose heritage, background, vice (with purveyor), one special ability from the
playbook, a close friend and a rival. Attributes (Insight, Prowess, Resolve)
count the actions with any dots. Stress 0 of 9, trauma 0 of 4, no harm.
"""
from __future__ import annotations

import random

from . import Result, as_int, check_choice, creation_rules, field, need_name, option, ratings, text_list

ID = "fitd"

ACTIONS = {
    "Insight": ["Hunt", "Study", "Survey", "Tinker"],
    "Prowess": ["Finesse", "Prowl", "Skirmish", "Wreck"],
    "Resolve": ["Attune", "Command", "Consort", "Sway"],
}
PLAYBOOKS = {
    "Cutter": ({"Skirmish": 2, "Command": 1}, "A dangerous and intimidating fighter",
               ["Battleborn", "Bodyguard", "Ghost Fighter", "Leader", "Mule", "Not to Be Trifled With", "Savage", "Vigorous"]),
    "Hound": ({"Hunt": 2, "Survey": 1}, "A deadly sharpshooter and tracker",
              ["Sharpshooter", "Focused", "Ghost Hunter", "Scout", "Survivor", "Tough as Nails", "Vengeful"]),
    "Leech": ({"Tinker": 2, "Wreck": 1}, "A saboteur and technician",
              ["Alchemist", "Analyst", "Artificer", "Fortitude", "Ghost Ward", "Physicker", "Saboteur", "Venomous"]),
    "Lurk": ({"Prowl": 2, "Finesse": 1}, "A stealthy infiltrator and burglar",
             ["Infiltrator", "Ambush", "Daredevil", "The Devil's Footsteps", "Expertise", "Ghost Veil", "Reflexes", "Shadow"]),
    "Slide": ({"Sway": 2, "Consort": 1}, "A subtle manipulator and spy",
              ["Rook's Gambit", "Cloak & Dagger", "Ghost Voice", "Like Looking into a Mirror",
               "A Little Something on the Side", "Mesmerism", "Subterfuge", "Trust in Me"]),
    "Spider": ({"Consort": 2, "Study": 1}, "A devious mastermind",
               ["Foresight", "Calculating", "Connected", "Functioning Vice", "Ghost Contract", "Jail Bird",
                "Mastermind", "Weaving the Web"]),
    "Whisper": ({"Attune": 2, "Study": 1}, "An arcane adept and channeler",
                ["Compel", "Ghost Mind", "Iron Will", "Occultist", "Ritual", "Strange Methods", "Tempest", "Warded"]),
}
HERITAGES = ["Akoros", "The Dagger Isles", "Iruvia", "Severos", "Skovlan", "Tycheros"]
BACKGROUNDS = ["Academic", "Labor", "Law", "Trade", "Military", "Noble", "Underworld"]
VICES = ["Faith", "Gambling", "Luxury", "Obligation", "Pleasure", "Stupor", "Weird"]


def schema(profile: dict) -> dict:
    return {
        "title": "Scoundrel",
        "summary": "Playbook, heritage and background; four more action dots (max 2); a special ability and a vice.",
        "sections": [
            {"id": "identity", "title": "Scoundrel", "kind": "fields", "fields": [
                field("name", "Name"), field("alias", "Alias"),
                field("playbook", "Playbook", "choice", options=[
                    option(n, n, f"{p[1]}; starts " + ", ".join(f"{a} {d}" for a, d in p[0].items())) for n, p in PLAYBOOKS.items()]),
                field("heritage", "Heritage", "choice", options=[option(h) for h in HERITAGES]),
                field("background_choice", "Background", "choice", options=[option(b) for b in BACKGROUNDS]),
                field("background", "Background detail", "longtext"),
                field("vice", "Vice", "choice", options=[option(v) for v in VICES]),
                field("vice_purveyor", "Vice purveyor"),
                field("friend", "Close friend"), field("rival", "Rival"),
                field("look", "Look", "longtext")]},
            {"id": "actions", "title": "Actions", "kind": "ratings", "key": "actions", "dots": True, "groups": ACTIONS,
             "items": [{"name": a, "min": 0, "max": 2, "step": 1} for g in ACTIONS.values() for a in g]},
            {"id": "special_abilities", "title": "Special ability", "kind": "picks", "key": "special_abilities",
             "options": sorted({s for p in PLAYBOOKS.values() for s in p[2]}), "min": 1, "max": 1},
            {"id": "derived", "title": "Attributes & stress", "kind": "derived", "items": [
                {"key": "attributes.Insight", "label": "Insight"}, {"key": "attributes.Prowess", "label": "Prowess"},
                {"key": "attributes.Resolve", "label": "Resolve"}, {"key": "max_stress", "label": "Stress max"},
                {"key": "max_trauma", "label": "Trauma max"}]},
            {"id": "gear", "title": "Items", "kind": "list", "key": "gear", "min": 0, "max": 12},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    sheet = result.sheet
    need_name(result, "scoundrel")
    rules = creation_rules(profile)
    playbook = None
    if check_choice(result, "playbook", [option(n) for n in PLAYBOOKS], "Playbook"):
        playbook = PLAYBOOKS[str(sheet["playbook"])]
    check_choice(result, "heritage", [option(h) for h in HERITAGES], "Heritage")
    check_choice(result, "background_choice", [option(b) for b in BACKGROUNDS], "Background")
    check_choice(result, "vice", [option(v) for v in VICES], "Vice")
    if not str(sheet.get("vice_purveyor") or "").strip():
        result.issue("Name your vice purveyor.")

    rated = ratings(sheet, "actions")
    every = [a for g in ACTIONS.values() for a in g]
    for name in rated:
        if name not in every:
            result.issue(f"{name} is not an action.")
    start = playbook[0] if playbook else {}
    actions = {a: rated.get(a, start.get(a, 0)) for a in every}
    for a, value in actions.items():
        if value < start.get(a, 0):
            result.issue(f"{a} cannot drop below the playbook's {start.get(a, 0)}.")
        if value > as_int(rules.get("max_dots"), 2):
            result.issue(f"{a} may have at most 2 dots at creation.")
    added = sum(actions.values()) - sum(start.values())
    result.budget("Action dots", added, as_int(rules.get("free_dots"), 4), section="actions")
    sheet["actions"] = actions
    sheet["attributes"] = {attr: sum(1 for a in names if actions[a] > 0) for attr, names in ACTIONS.items()}

    special = text_list(sheet, "special_abilities")
    if len(special) != 1:
        result.issue("Choose one special ability.")
    elif playbook and special[0] not in playbook[2]:
        result.issue(f"{special[0]} is not a {sheet['playbook']} ability.")
    sheet["special_abilities"] = special
    for key in ("friend", "rival"):
        if not str(sheet.get(key) or "").strip():
            result.issue(f"Name your {'close friend' if key == 'friend' else 'rival'}.")
    sheet["stress"], sheet["max_stress"] = 0, as_int(rules.get("max_stress"), 9)
    sheet["trauma"], sheet["max_trauma"] = 0, 4
    sheet["harm"] = []
    sheet["concept"] = playbook[1] if playbook else ""
    sheet["hp"] = sheet["max_hp"] = 3
    sheet["gear"] = text_list(sheet, "gear")
    return result
