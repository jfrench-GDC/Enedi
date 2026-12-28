"""Quorum seats: a role, an Attention budget and stance tags.

Composer proposes Frames, Critic challenges them, Scout retrieves facts from
the cache. Attention starts at the protocol's default (3) and refreshes to the
same each Pulse. Two or three stance tags say how the seat argues. Variants
that also roll d20 checks (Relay Compact) add ability modifiers: six points,
0–3 each.
"""
from __future__ import annotations

import random

from . import Result, as_int, check_choice, check_ratings, creation_rules, field, need_name, option, text_list

ID = "quorum"

ROLES = {
    "composer": ("Composer", "Proposes and revises the Frame; cheap Propose once a Pulse."),
    "critic": ("Critic", "Challenges claims that lack a citation; cheap Challenge once a Pulse."),
    "scout": ("Scout", "Retrieves facts from the cache (d6 vs opacity) and cites them."),
}


def role_label(role: str | None) -> str:
    """Player-facing role name from the authored Quorum chargen labels."""
    key = str(role or "").strip()
    if not key:
        return ""
    packed = ROLES.get(key.lower())
    if packed:
        return packed[0]
    for label, _about in ROLES.values():
        if key == label:
            return label
    return key


def _abilities(profile: dict) -> list[str]:
    rules = profile.get("rules") or {}
    return [str(a) for a in (rules.get("abilities") or [])]


def schema(profile: dict) -> dict:
    sections = [
        {"id": "identity", "title": "Seat", "kind": "fields", "fields": [
            field("name", "Name"),
            field("role", "Role", "choice", options=[option(k, v[0], v[1]) for k, v in ROLES.items()]),
            field("concept", "Persona"), field("description", "Description", "longtext")]},
        {"id": "stance", "title": "Stance tags", "kind": "list", "key": "stance", "min": 2, "max": 3},
    ]
    abilities = _abilities(profile)
    if abilities:
        sections.append({"id": "abilities", "title": "Abilities", "kind": "ratings", "key": "abilities",
                         "signed": True, "items": [{"name": a, "min": 0, "max": 3, "step": 1} for a in abilities]})
    sections.append({"id": "derived", "title": "Attention", "kind": "derived", "items": [
        {"key": "attention", "label": "Attention"}, {"key": "refresh_attention", "label": "Refresh"}]})
    return {"title": "Seat", "summary": "Pick a role, write the stance you argue from.", "sections": sections}


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    from ..engines.quorum import DEFAULT_ATTENTION
    result = Result(draft)
    sheet = result.sheet
    need_name(result, "seat")
    rules = creation_rules(profile)
    sheet["role"] = str(sheet.get("role") or "").strip().lower()
    check_choice(result, "role", [option(k) for k in ROLES], "Role")
    stance = text_list(sheet, "stance")
    if not 2 <= len(stance) <= 3:
        result.issue("Write two or three stance tags.")
    sheet["stance"] = stance
    attention = as_int(rules.get("attention"), DEFAULT_ATTENTION)
    sheet["attention"] = sheet["refresh_attention"] = attention
    abilities = _abilities(profile)
    if abilities:
        rated = check_ratings(result, "abilities", abilities, 0, 3, "Abilities")
        sheet["abilities"] = rated
        result.budget("Ability points", sum(rated.values()), as_int(rules.get("ability_points"), 6),
                      section="abilities")
    sheet["hp"] = sheet["max_hp"] = 1
    return result
