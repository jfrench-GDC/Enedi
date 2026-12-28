"""Rulesets with a written sheet (no mechanics): a character in words."""
from __future__ import annotations

import random

from . import Result, field, identity, need_name, text_list

ID = "written"
BUILDABLE = True


def _numbers(profile: dict) -> list[dict]:
    """The ruleset's own numbers, as rows of the builder."""
    spec = profile.get("character") if isinstance(profile, dict) else None
    rows = []
    for row in (spec or {}).get("fields") or [] if isinstance(spec, dict) else []:
        name = str(row.get("id") or "").strip() if isinstance(row, dict) else ""
        if not name or row.get("type") not in (None, "number"):
            continue
        low = _whole(row.get("min"), 0)
        label = str(row.get("label") or name.replace("-", " ").replace("_", " ").capitalize())
        rows.append(field(name, label, "number", min=low, max=_whole(row.get("max"), low),
                          placeholder=str(_whole(row.get("initial"), low))))
    return rows


def schema(profile: dict) -> dict:
    numbers = _numbers(profile)
    return {
        "title": "Character",
        "summary": "This ruleset plays from a written sheet: who they are, what they carry, what drives them.",
        "sections": [
            identity(noun="Character"),
            *([{"id": "numbers", "title": "Numbers", "kind": "fields", "fields": numbers}] if numbers else []),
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
    fields, tracks = {}, {}
    for row in spec.get("fields") or []:
        if not isinstance(row, dict) or not str(row.get("id") or "").strip():
            continue
        name = str(row["id"])
        low = _whole(row.get("min"), 0)
        high = _whole(row.get("max"), low)
        if name in sheet and isinstance(sheet[name], int) and not isinstance(sheet[name], bool):
            value = sheet[name]
        else:
            value = _whole(row.get("initial"), low)
        if value < low or value > high:
            result.issue(f"{name} is outside {low}–{high}.")
        spent += value
        fields[name] = value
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
        tracks[name] = value
    # Play reads these two. The numbers beside the name are the draft.
    for key, values in (("fields", fields), ("tracks", tracks)):
        if values:
            sheet[key] = values
        else:
            sheet.pop(key, None)
    budget = spec.get("budget")
    if isinstance(budget, int) and not isinstance(budget, bool):
        # Spending less than all of it is allowed, so this is shown, not demanded.
        result.budgets.append({"label": "Creation budget", "used": spent, "total": budget, "section": "numbers"})
        if spent > budget:
            result.issue(f"Creation budget: {spent} spent of {budget}.")
    loadout = spec.get("loadout")
    gear = sheet.get("gear") if isinstance(sheet.get("gear"), list) else []
    if isinstance(loadout, int) and not isinstance(loadout, bool) and len(gear) > loadout:
        result.issue(f"Loadout: {len(gear)} carried of {loadout}.")
