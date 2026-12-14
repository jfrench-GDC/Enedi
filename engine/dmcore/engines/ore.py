"""One-Roll Engine: roll a pool of d10s and read matching sets (width × height).

Width is how many dice match (speed / damage). Height is the face value
(quality / hit location). Difficulty is a minimum height. No set is a miss.
A penalty removes dice from the pool before the roll.

Party YAML keys: ``stats`` (Body, Coordination, Sense, Knowledge, Command,
Charm as 1–5 dice), ``skills`` (0–5 under a stat). ``system_check`` treats the
named rating as the full pool (stat + skill already summed), capped at 10.
Optional ``locations`` wound map is for shock/killing helpers only.

Deferred: growth/xp (session spends that buy dice; not a resolution procedure).
"""
from __future__ import annotations

from collections import Counter
from copy import deepcopy
from typing import Any

from .common import Outcome

LOCATIONS = {
    1: "Left leg",
    2: "Right leg",
    3: "Left arm",
    4: "Left arm",
    5: "Right arm",
    6: "Right arm",
    7: "Torso",
    8: "Torso",
    9: "Torso",
    10: "Head",
}

# Default wound-box capacities (Wild Talents / Godlike lineage).
DEFAULT_BOXES = {
    "Left leg": 5,
    "Right leg": 5,
    "Left arm": 5,
    "Right arm": 5,
    "Torso": 10,
    "Head": 4,
}

POOL_CAP = 10


def pool_size(stat: int, skill: int = 0, *, penalty: int = 0, cap: int = POOL_CAP) -> int:
    """Dice in the pool after a penalty, capped (ten at most by default)."""
    n = max(0, int(stat) + int(skill) - max(0, int(penalty)))
    return min(int(cap), n)


def apply_penalty(pool: int, penalty: int = 0, *, cap: int = POOL_CAP) -> int:
    """Take dice out of the pool before the roll."""
    return pool_size(int(pool), 0, penalty=penalty, cap=cap)


def sets_from(dice: list[int]) -> list[tuple[int, int]]:
    """Return ``(width, height)`` sets, widest first, then tallest."""
    counts = Counter(int(d) for d in dice if 1 <= int(d) <= 10)
    found = [(width, height) for height, width in counts.items() if width >= 2]
    found.sort(key=lambda pair: (pair[0], pair[1]), reverse=True)
    return found


def hit_location(height: int) -> str:
    """Where a blow lands from set height (1–10)."""
    h = max(1, min(10, int(height)))
    return LOCATIONS.get(h, "Torso")


def resolve(dice: list[int], *, difficulty: int = 0) -> Outcome:
    """Pick the best set that clears ``difficulty`` height."""
    dice = [int(d) for d in dice]
    difficulty = max(0, int(difficulty or 0))
    all_sets = sets_from(dice)
    candidates = [pair for pair in all_sets if pair[1] >= difficulty]
    if not candidates:
        return Outcome(
            success=False, natural=0, total=0, difficulty=difficulty,
            level="fail", margin=-difficulty,
            detail={"dice": dice, "sets": all_sets, "width": 0, "height": 0},
        )
    width, height = candidates[0]
    return Outcome(
        success=True, natural=height, total=width, modifier=0,
        difficulty=difficulty, level="set", margin=height - difficulty,
        detail={
            "dice": dice, "sets": all_sets,
            "width": width, "height": height,
            "location": hit_location(height),
            "damage": width,
        },
    )


def strike(dice: list[int], *, difficulty: int = 0) -> Outcome:
    """Fighting read of a roll: width is damage, height picks the hit location."""
    out = resolve(dice, difficulty=difficulty)
    level = "hit" if out.success else "miss"
    detail = dict(out.detail)
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=out.difficulty, level=level,
        margin=out.margin, detail=detail,
    )


def empty_locations(capacities: dict[str, int] | None = None) -> dict[str, dict[str, int]]:
    """Fresh wound map: each location starts with zero shock and killing."""
    caps = dict(DEFAULT_BOXES if capacities is None else capacities)
    return {
        name: {"boxes": int(boxes), "shock": 0, "killing": 0}
        for name, boxes in caps.items()
    }


def location_full(loc: dict[str, int]) -> bool:
    """True when every box already holds shock or killing."""
    boxes = max(0, int(loc.get("boxes") or 0))
    filled = max(0, int(loc.get("shock") or 0)) + max(0, int(loc.get("killing") or 0))
    return boxes <= 0 or filled >= boxes


def _norm_loc(loc: dict[str, int], *, boxes: int | None = None) -> dict[str, int]:
    b = int(boxes if boxes is not None else loc.get("boxes") or 0)
    killing = max(0, min(b, int(loc.get("killing") or 0)))
    shock = max(0, min(b - killing, int(loc.get("shock") or 0)))
    return {"boxes": b, "shock": shock, "killing": killing}


def apply_shock(
    locations: dict[str, dict[str, int]],
    location: str,
    amount: int = 1,
    *,
    capacities: dict[str, int] | None = None,
) -> dict[str, dict[str, int]]:
    """Fill boxes with shock. A full location turns further shock into killing."""
    out = deepcopy(locations) if locations else empty_locations(capacities)
    name = str(location)
    caps = capacities or DEFAULT_BOXES
    if name not in out:
        out[name] = {"boxes": int(caps.get(name, DEFAULT_BOXES.get(name, 5))),
                     "shock": 0, "killing": 0}
    loc = _norm_loc(out[name])
    for _ in range(max(0, int(amount))):
        free = loc["boxes"] - loc["shock"] - loc["killing"]
        if free > 0:
            loc["shock"] += 1
        elif loc["killing"] < loc["boxes"]:
            # Full of shock: convert one shock box into killing, or add killing.
            if loc["shock"] > 0:
                loc["shock"] -= 1
            loc["killing"] += 1
        # else: location already destroyed; further shock does nothing
    out[name] = loc
    return out


def apply_killing(
    locations: dict[str, dict[str, int]],
    location: str,
    amount: int = 1,
    *,
    capacities: dict[str, int] | None = None,
) -> dict[str, dict[str, int]]:
    """Cross boxes out with killing. Killing upgrades an existing shock box first."""
    out = deepcopy(locations) if locations else empty_locations(capacities)
    name = str(location)
    caps = capacities or DEFAULT_BOXES
    if name not in out:
        out[name] = {"boxes": int(caps.get(name, DEFAULT_BOXES.get(name, 5))),
                     "shock": 0, "killing": 0}
    loc = _norm_loc(out[name])
    for _ in range(max(0, int(amount))):
        if loc["killing"] >= loc["boxes"]:
            break
        if loc["shock"] > 0:
            loc["shock"] -= 1
            loc["killing"] += 1
        else:
            free = loc["boxes"] - loc["killing"]
            if free <= 0:
                break
            loc["killing"] += 1
    out[name] = loc
    return out


def declare_order(actors: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Declare order: lowest Sense first. Ties keep stable input order."""
    indexed = list(enumerate(actors))

    def sense_of(row: dict[str, Any]) -> int:
        if "sense" in row and row["sense"] is not None:
            return int(row["sense"])
        if "Sense" in row and row["Sense"] is not None:
            return int(row["Sense"])
        stats = row.get("stats") if isinstance(row.get("stats"), dict) else {}
        for key in ("Sense", "sense"):
            if key in stats and stats[key] is not None:
                return int(stats[key])
        return 0

    indexed.sort(key=lambda item: (sense_of(item[1]), item[0]))
    return [row for _, row in indexed]


def resolve_order(sets: list[tuple[int, int]]) -> list[tuple[int, int]]:
    """Sets resolve widest first; height breaks a tie."""
    return sorted(
        [(int(w), int(h)) for w, h in sets],
        key=lambda pair: (pair[0], pair[1]),
        reverse=True,
    )


def knock_die(
    sets: list[tuple[int, int]],
    height: int,
    *,
    count: int = 1,
) -> list[tuple[int, int]]:
    """A hit knocks dice out of an unresolved set of that height.

    Width drops by ``count``. A set below width 2 is gone. Remaining sets are
    re-ordered for the next resolution step.
    """
    height = int(height)
    count = max(0, int(count))
    remaining: list[tuple[int, int]] = []
    knocked = False
    for width, h in sets:
        if not knocked and int(h) == height and count > 0:
            width = int(width) - count
            knocked = True
            if width >= 2:
                remaining.append((width, int(h)))
            continue
        remaining.append((int(width), int(h)))
    return resolve_order(remaining)
