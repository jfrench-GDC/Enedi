"""Dicebound: bound dice and the 25-point Health/Sanity split.

The dice are forged in the bind-dice screen (``/api/character``); this template
checks a whole character with the same rules, so premades agree with the forge:
die count, sides, face cap and point budget come from the ruleset
(:func:`dmcore.dice.dice_shape`), and Health + Sanity = 25.
"""
from __future__ import annotations

import random

from . import Result, as_int, creation_rules, identity, need_name, text_list

ID = "dicebound"


def schema(profile: dict) -> dict:
    from ..dice import allowed_attributes, dice_shape
    rules = profile.get("rules") or {}
    count, sides, cap, budget = dice_shape(rules)
    attrs = list(allowed_attributes(rules))
    return {
        "title": "Bound character",
        "summary": (f"Forge {count} d{sides} with {budget} face points (at most {cap} on a face), "
                    "then split 25 points between Health and Sanity."),
        "forge": True,
        "sections": [
            identity(noun="Character"),
            {"id": "dice", "title": "Bound dice", "kind": "dice", "key": "dice",
             "attributes": attrs, "dice": count, "faces": sides, "face_max": cap, "budget": budget},
            {"id": "vitals", "title": "Health & Sanity", "kind": "fields", "fields": [
                {"key": "hp", "label": "Health", "type": "number", "min": 1, "max": 24},
                {"key": "sanity", "label": "Sanity", "type": "number", "min": 1, "max": 24}]},
            {"id": "derived", "title": "Proficiency", "kind": "derived",
             "items": [{"key": f"proficiency.{a}", "label": a} for a in attrs]},
            {"id": "traits", "title": "Traits", "kind": "list", "key": "traits", "min": 0, "max": 4},
        ],
    }


def check(profile: dict, draft: dict, roll: str | None, rng: random.Random) -> Result:
    from ..dice import allowed_attributes, proficiency_from_dice, validate_character_dice
    result = Result(draft)
    sheet = result.sheet
    need_name(result)
    rules = profile.get("rules") or {}
    dice = sheet.get("dice") if isinstance(sheet.get("dice"), list) else []
    problems = validate_character_dice(dice, rules)
    for problem in problems:
        result.issue(f"Dice: {problem}.")
    if not problems:
        from ..dice import Die
        dice = [Die(id=str(d.get("id") or "die"), faces=d.get("faces") or []).to_dict()
                for d in dice]
        sheet["dice"] = dice
    try:
        prof = proficiency_from_dice(dice, unlocked=len(dice))
    except Exception:  # noqa: BLE001 - a broken die already reported above
        prof = {}
    sheet["proficiency"] = {a: as_int(prof.get(a)) for a in allowed_attributes(rules)}
    hp, san = as_int(sheet.get("hp"), 0), as_int(sheet.get("sanity"), 0)
    total = as_int(creation_rules(profile).get("vitals"), 25)
    if hp + san != total:
        result.issue(f"Health and Sanity must add to {total} (they add to {hp + san}).")
    for label, value in (("Health", hp), ("Sanity", san)):
        if value < 1:
            result.issue(f"{label} must be at least 1.")
    sheet["max_hp"] = hp
    sheet["max_sanity"] = san
    sheet["traits"] = text_list(sheet, "traits")
    sheet["vitals_chosen"] = True
    return result
