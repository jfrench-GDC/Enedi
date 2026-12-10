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
    return result
