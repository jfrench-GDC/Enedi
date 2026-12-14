"""Multi-attack enemies with an authored selection die (decision D-032).

An enemy (kit template or encounter row) may define several named attacks and a
rule that says which one a given blow uses::

    attacks:
      - {id: strike,     name: Strike,     damage: 1d4}
      - {id: heavy-blow, name: Heavy Blow, damage: 1d6+1}
    attack_choice:
      die: d6
      table:
        - {range: [1, 5], attack: strike}
        - {range: [6, 6], attack: heavy-blow}

When the foe stages a blow the engine rolls ``die`` through its own roller (so a
seed reproduces it and the roll lands in the roll log), finds the row whose
``range`` holds the face, and the blow carries that attack's name, line, sanity and
damage. An enemy with no ``attacks`` behaves exactly as before.

This module is pure: shape checks, normalising and the face lookup. The dice are
rolled in :mod:`dmcore.engine`.
"""
from __future__ import annotations

import re
from typing import Any

from .dice import DiceError, parse_formula

#: Dice an author may pick for the selection roll (same set the Studio dice picker offers).
SUPPORTED_SIDES: tuple[int, ...] = (4, 6, 8, 10, 12, 20, 100)

_ID = re.compile(r"^[a-z0-9][a-z0-9-]{0,39}$")
_RANGE_TEXT = re.compile(r"^\s*(\d+)\s*(?:[–-]\s*(\d+))?\s*$")


def die_label(sides: int) -> str:
    return f"d{int(sides)}"


def parse_die(value: Any) -> int | None:
    """``"d6"`` / ``"D6"`` / ``6`` -> 6, or None when it is not a supported die."""
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        sides = value
    else:
        match = re.match(r"^\s*1?d(\d+)\s*$", str(value or ""), re.IGNORECASE)
        if not match:
            return None
        sides = int(match.group(1))
    return sides if sides in SUPPORTED_SIDES else None


def parse_range(value: Any) -> tuple[int, int] | None:
    """``[1, 5]`` / ``[6]`` / ``6`` / ``"1-5"`` -> (lo, hi); None when malformed."""
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return value, value
    if isinstance(value, (list, tuple)):
        if len(value) not in (1, 2) or any(
                isinstance(v, bool) or not isinstance(v, int) for v in value):
            return None
        return int(value[0]), int(value[-1])
    match = _RANGE_TEXT.match(str(value or ""))
    if not match:
        return None
    lo = int(match.group(1))
    return lo, int(match.group(2) or lo)


def has_selection(enemy: dict | None) -> bool:
    """True when the enemy opts in to the multi-attack selection die."""
    if not isinstance(enemy, dict):
        return False
    return bool(enemy.get("attacks")) and isinstance(enemy.get("attack_choice"), dict)


def attack_by_id(enemy: dict, attack_id: str) -> dict | None:
    for row in enemy.get("attacks") or []:
        if isinstance(row, dict) and str(row.get("id") or "") == str(attack_id):
            return row
    return None


def validate(enemy: dict | None) -> list[str]:
    """Problems with an enemy's ``attacks`` / ``attack_choice``; empty when valid.

    Messages are self-contained sentences (no enemy-name prefix) so callers can
    prepend their own context.
    """
    if not isinstance(enemy, dict):
        return []
    attacks = enemy.get("attacks")
    choice = enemy.get("attack_choice")
    if attacks in (None, [], ()) and choice in (None, {}, []):
        return []
    issues: list[str] = []
    ids: list[str] = []
    if attacks in (None, [], ()):
        issues.append("attack_choice needs attacks to choose from")
    elif not isinstance(attacks, list):
        issues.append("attacks must be a list")
    else:
        for index, row in enumerate(attacks, start=1):
            if not isinstance(row, dict):
                issues.append(f"attack {index} must be a mapping")
                continue
            aid = str(row.get("id") or "").strip()
            if not aid:
                issues.append(f"attack {index} has no id")
            elif not _ID.match(aid):
                issues.append(
                    f"attack id {aid!r} must be lowercase letters, digits and dashes")
            elif aid in ids:
                issues.append(f"attack id {aid!r} is defined twice")
            else:
                ids.append(aid)
            label = aid or f"#{index}"
            damage = str(row.get("damage") or "").strip()
            if not damage:
                issues.append(f"attack {label!r} has no damage formula")
            else:
                try:
                    parse_formula(damage)
                except DiceError as exc:
                    issues.append(f"attack {label!r} damage: {exc}")
            if row.get("sanity") is not None and (
                    isinstance(row.get("sanity"), bool) or not isinstance(row.get("sanity"), int)):
                issues.append(f"attack {label!r} sanity must be a whole number")
    if isinstance(attacks, list) and attacks and choice in (None, {}, []):
        if len(attacks) > 1:
            issues.append("several attacks need an attack_choice to say which one is used")
    if choice in (None, {}, []):
        return issues
    if enemy.get("attack_table"):
        issues.append(
            "attack_choice and attack_table are two selection rules; keep one")
    if not isinstance(choice, dict):
        issues.append("attack_choice must be a mapping with a die and a table")
        return issues
    sides = parse_die(choice.get("die"))
    if sides is None:
        issues.append(
            f"attack_choice die {choice.get('die')!r} is not supported "
            f"(use one of {', '.join(die_label(s) for s in SUPPORTED_SIDES)})")
    table = choice.get("table")
    if not isinstance(table, list) or not table:
        issues.append("attack_choice table needs at least one row")
        return issues
    seen: dict[int, int] = {}
    for index, row in enumerate(table, start=1):
        if not isinstance(row, dict):
            issues.append(f"attack_choice row {index} must be a mapping")
            continue
        ref = str(row.get("attack") or "").strip()
        if not ref:
            issues.append(f"attack_choice row {index} names no attack")
        elif ref not in ids:
            issues.append(f"attack_choice row {index} names unknown attack {ref!r}")
        span = parse_range(row.get("range"))
        if span is None:
            issues.append(
                f"attack_choice row {index} range {row.get('range')!r} "
                "must be [from, to] whole numbers")
            continue
        lo, hi = span
        if lo > hi:
            issues.append(f"attack_choice row {index} range {lo}-{hi} runs backwards")
            continue
        if sides is not None and (lo < 1 or hi > sides):
            issues.append(
                f"attack_choice row {index} range {lo}-{hi} falls outside 1-{sides}")
        for face in range(max(lo, 1), (min(hi, sides) if sides else hi) + 1):
            if face in seen:
                issues.append(
                    f"attack_choice face {face} is covered by rows {seen[face]} and {index}")
            else:
                seen[face] = index
    if sides is not None:
        missing = [f for f in range(1, sides + 1) if f not in seen]
        if missing:
            issues.append(
                f"attack_choice leaves {'face' if len(missing) == 1 else 'faces'} "
                f"{_spans(missing)} uncovered on the {die_label(sides)}")
    return issues


def _spans(faces: list[int]) -> str:
    out: list[str] = []
    start = prev = faces[0]
    for face in faces[1:] + [None]:  # type: ignore[list-item]
        if face is not None and face == prev + 1:
            prev = face
            continue
        out.append(str(start) if start == prev else f"{start}-{prev}")
        if face is not None:
            start = prev = face
    return ", ".join(out)


def normalize_attacks(value: Any) -> list[dict]:
    """Clean an authored ``attacks`` list (kit / Studio input)."""
    if not isinstance(value, list):
        return []
    rows: list[dict] = []
    for row in value[:12]:
        if not isinstance(row, dict):
            continue
        entry: dict[str, Any] = {
            "id": str(row.get("id") or "").strip()[:40],
            "name": str(row.get("name") or "")[:80],
            "damage": str(row.get("damage") or "").strip()[:40],
        }
        line = str(row.get("line") or "")[:240]
        if line:
            entry["line"] = line
        sanity = row.get("sanity")
        if sanity is not None and not isinstance(sanity, bool):
            try:
                entry["sanity"] = int(sanity)
            except (TypeError, ValueError):
                pass
        rows.append(entry)
    return rows


def normalize_choice(value: Any) -> dict:
    """Clean an authored ``attack_choice``: canonical ``d6`` string and ``[lo, hi]`` ranges.

    Anything unparseable is kept verbatim so :func:`validate` can name it; the
    normaliser never invents a valid rule out of a broken one.
    """
    if not isinstance(value, dict):
        return {}
    sides = parse_die(value.get("die"))
    out: dict[str, Any] = {"die": die_label(sides) if sides else str(value.get("die") or "")}
    table = []
    for row in (value.get("table") if isinstance(value.get("table"), list) else [])[:100]:
        if not isinstance(row, dict):
            table.append(row)
            continue
        span = parse_range(row.get("range"))
        table.append({
            "range": [span[0], span[1]] if span else row.get("range"),
            "attack": str(row.get("attack") or "").strip(),
        })
    out["table"] = table
    return out


def pick(enemy: dict, face: int) -> tuple[dict, int] | None:
    """The attack whose row holds ``face`` -> ``(attack, row_index)``; None if none does."""
    choice = enemy.get("attack_choice")
    if not isinstance(choice, dict):
        return None
    for index, row in enumerate(choice.get("table") or []):
        if not isinstance(row, dict):
            continue
        span = parse_range(row.get("range"))
        if span is None or not (span[0] <= int(face) <= span[1]):
            continue
        attack = attack_by_id(enemy, str(row.get("attack") or ""))
        if attack is not None:
            return attack, index
    return None


def choice_sides(enemy: dict) -> int | None:
    choice = enemy.get("attack_choice")
    return parse_die(choice.get("die")) if isinstance(choice, dict) else None
