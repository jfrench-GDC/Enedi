"""Rulesets with a written sheet (no mechanics): a character in words."""
from __future__ import annotations

import random

from . import Result, identity, need_name, text_list

ID = "written"
BUILDABLE = True


def schema(profile: dict) -> dict:
    return {
        "title": "Character",
        "summary": "This ruleset plays from a written sheet: who they are, what they carry, what drives them.",
        "sections": [
            identity(noun="Character"),
            {"id": "traits", "title": "Traits", "kind": "list", "key": "traits", "min": 1, "max": 6},
            {"id": "drives", "title": "Drives", "kind": "list", "key": "drives", "min": 0, "max": 3},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 12},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    result = Result(draft)
    need_name(result)
    sheet = result.sheet
    for key in ("traits", "drives", "gear"):
        sheet[key] = text_list(sheet, key)
    if not sheet["traits"]:
        result.issue("Give them at least one trait.")
    _sheet_limits(profile, sheet, result)
    # Native Studio stores these numbers as flat draft fields. Transport only
    # declared numeric fields into the two separate, stable sheet namespaces.
    declarations = profile.get("character") or {}
    for section in ("fields", "tracks"):
        values = {}
        for row in declarations.get(section) or []:
            if not isinstance(row, dict) or row.get("type") not in (None, "number"):
                continue
            key = row.get("id")
            if isinstance(key, str) and type(sheet.get(key)) is int:
                values[key] = sheet[key]
        if values:
            sheet[section] = values
        else:
            sheet.pop(section, None)
    return result


def _whole(value, default: int = 0) -> int:
    if isinstance(value, bool) or not isinstance(value, int):
        return default
    return value


def _sheet_limits(profile: dict, sheet: dict, result: Result) -> None:
    """Fields, tracks, the creation budget, and the loadout are the sheet."""
    spec = profile.get("character") if isinstance(profile, dict) else None
    if not isinstance(spec, dict):
        return
    spent = 0
    for field in spec.get("fields") or []:
        if not isinstance(field, dict) or not str(field.get("id") or "").strip():
            continue
        name = str(field["id"])
        low = _whole(field.get("min"), 0)
        high = _whole(field.get("max"), low)
        if name in sheet and isinstance(sheet[name], int) and not isinstance(sheet[name], bool):
            value = sheet[name]
        else:
            value = _whole(field.get("initial"), low)
        if value < low or value > high:
            result.issue(f"{name} is outside {low}–{high}.")
        spent += value
    for track in spec.get("tracks") or []:
        if not isinstance(track, dict) or not str(track.get("id") or "").strip():
            continue
        name = str(track["id"])
        if name not in sheet or isinstance(sheet.get(name), bool) or not isinstance(sheet.get(name), int):
            continue
        low = _whole(track.get("min"), 0)
        high = _whole(track.get("max"), low)
        value = sheet[name]
        if value < low or value > high:
            result.issue(f"{name} is outside {low}–{high}.")
    budget = spec.get("budget")
    if isinstance(budget, int) and not isinstance(budget, bool) and spent > budget:
        result.issue(f"Creation budget: {spent} spent of {budget}.")
    loadout = spec.get("loadout")
    gear = sheet.get("gear") if isinstance(sheet.get("gear"), list) else []
    if isinstance(loadout, int) and not isinstance(loadout, bool) and len(gear) > loadout:
        result.issue(f"Loadout: {len(gear)} carried of {loadout}.")
