"""Fate: 4dF + skill vs opposition; invoke an aspect for +2 or a reroll.

Outcomes by shifts: fail / tie / succeed / succeed with style (≥3).
One stress box may absorb a hit's shifts (box value ≥ amount); mild / moderate /
severe consequences absorb 2 / 4 / 6. Shifts that cannot be absorbed take the
target out. Conceding before that lets the loser say how they leave.

Party YAML keys: ``skills`` (name → ladder bonus), ``aspects`` (list of phrases),
``stunts`` (optional list), ``fate_points``, ``refresh``, optional stress as
``physical_stress`` / ``mental_stress`` open box values (default ``[1, 2]``),
optional ``consequences`` (map of severity → aspect text or null if free).

Deferred (runs=False — table fiction / campaign pacing, not dice procedures):
milestones (growth), zones and situation aspects (scene), the fractal (scene).
"""
from __future__ import annotations

from typing import Sequence

from .common import Outcome

# Fate dice faces: −, blank, +
FACES = (-1, 0, 1)

CONSEQUENCE_ABSORB = {"mild": 2, "moderate": 4, "severe": 6}
DEFAULT_STRESS = (1, 2)


def roll_total(dice: list[int]) -> int:
    return sum(max(-1, min(1, int(d))) for d in dice)


def _faces(dice: list[int]) -> list[int]:
    faces = [max(-1, min(1, int(d))) for d in dice]
    while len(faces) < 4:
        faces.append(0)
    return faces[:4]


def shifts_level(shifts: int) -> tuple[str, bool]:
    """Map shift count to outcome level and coarse success."""
    shifts = int(shifts)
    if shifts < 0:
        return "fail", False
    if shifts == 0:
        return "tie", True
    if shifts >= 3:
        return "style", True
    return "success", True


def resolve(dice: list[int], skill: int, opposition: int, *,
            invokes: int = 0) -> Outcome:
    """4dF + skill + 2×invokes vs opposition. Margin is shifts."""
    faces = _faces(dice)
    skill = int(skill)
    opposition = int(opposition)
    invokes = max(0, int(invokes))
    natural = roll_total(faces)
    total = natural + skill + (2 * invokes)
    shifts = total - opposition
    level, success = shifts_level(shifts)
    return Outcome(
        success=success, natural=natural, total=total, modifier=skill + 2 * invokes,
        difficulty=opposition, level=level, margin=shifts,
        detail={"dice": faces, "skill": skill, "invokes": invokes, "shifts": shifts},
    )


def invoke(dice: list[int], skill: int, opposition: int, *,
           mode: str = "plus2", new_dice: list[int] | None = None) -> Outcome:
    """Spend one fate point: ``plus2`` adds an invoke, ``reroll`` replaces the dice.

    Pure helper — the caller decrements ``fate_points``. Detail includes
    ``fate_point_cost`` and ``mode``.
    """
    mode = str(mode or "plus2").lower().strip()
    if mode in ("reroll", "re-roll", "roll"):
        faces = _faces(new_dice if new_dice is not None else dice)
        out = resolve(faces, skill, opposition, invokes=0)
        detail = dict(out.detail)
        detail.update({"mode": "reroll", "fate_point_cost": 1})
        return Outcome(
            success=out.success, natural=out.natural, total=out.total,
            modifier=out.modifier, difficulty=out.difficulty, level=out.level,
            margin=out.margin, detail=detail,
        )
    out = resolve(dice, skill, opposition, invokes=1)
    detail = dict(out.detail)
    detail.update({"mode": "plus2", "fate_point_cost": 1})
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=out.difficulty, level=out.level,
        margin=out.margin, detail=detail,
    )


def absorb_stress(amount: int, open_boxes: Sequence[int] | None = None) -> dict:
    """Check one open stress box whose value is ≥ ``amount``.

    ``open_boxes`` lists unchecked box values (default physical/mental ``[1, 2]``).
    Returns ``absorbed``, ``box`` (or None), ``open_boxes`` left, and ``ok``.
    """
    amount = max(0, int(amount))
    boxes = sorted(int(b) for b in (open_boxes if open_boxes is not None else DEFAULT_STRESS))
    if amount <= 0:
        return {"ok": True, "absorbed": 0, "box": None, "open_boxes": boxes, "remaining": 0}
    chosen = None
    for value in boxes:
        if value >= amount:
            chosen = value
            break
    if chosen is None:
        return {
            "ok": False, "absorbed": 0, "box": None,
            "open_boxes": boxes, "remaining": amount,
        }
    left = list(boxes)
    left.remove(chosen)
    return {
        "ok": True, "absorbed": amount, "box": chosen,
        "open_boxes": left, "remaining": 0,
    }


def consequence(severity: str) -> dict:
    """Mild / moderate / severe consequence absorbs 2 / 4 / 6 shifts.

    The consequence is a new aspect; the attacker gets one free invoke.
    """
    key = str(severity or "").lower().strip()
    absorbs = CONSEQUENCE_ABSORB.get(key)
    if absorbs is None:
        raise ValueError(f"unknown consequence severity {severity!r}")
    return {
        "severity": key,
        "absorbs": absorbs,
        "free_invoke": True,
        "aspect": True,
    }


def absorb_hit(shifts: int, open_boxes: Sequence[int] | None = None,
               available: Sequence[str] | None = None,
               *, use_stress: bool = True) -> dict:
    """Absorb a hit's shifts with at most one stress box, then consequences.

    Auto stress: if one open box covers the whole hit, check the smallest such
    box; otherwise check the largest open box to reduce the remainder.
    ``available`` lists free consequence slots (``mild`` / ``moderate`` /
    ``severe``). Leftover shifts mean ``taken_out``. Does not mutate inputs.
    """
    remaining = max(0, int(shifts))
    boxes = sorted(int(b) for b in (open_boxes if open_boxes is not None else DEFAULT_STRESS))
    slots = [str(s).lower() for s in (
        available if available is not None else ("mild", "moderate", "severe"))]
    used_box = None
    used_consequences: list[dict] = []

    if use_stress and remaining > 0 and boxes:
        cover = [b for b in boxes if b >= remaining]
        amount = remaining if cover else max(boxes)
        stress = absorb_stress(amount, boxes)
        if stress["ok"]:
            remaining -= stress["box"]  # box value is what the track absorbs
            used_box = stress["box"]
            boxes = list(stress["open_boxes"])
            if remaining < 0:
                remaining = 0

    for sev in ("mild", "moderate", "severe"):
        if remaining <= 0:
            break
        if sev not in slots:
            continue
        slot = consequence(sev)
        used_consequences.append(slot)
        slots = [s for s in slots if s != sev]
        remaining -= slot["absorbs"]
        if remaining < 0:
            remaining = 0

    taken_out = remaining > 0
    return {
        "ok": not taken_out,
        "taken_out": taken_out,
        "shifts": int(shifts),
        "stress_box": used_box,
        "open_boxes": boxes,
        "consequences": used_consequences,
        "available": slots,
        "remaining": remaining,
    }


def concede(*, before_roll: bool = False) -> Outcome:
    """Concede the conflict. The conceding side says how they lose.

    Must happen before being taken out. ``before_roll`` marks a concession
    offered prior to the exchange's roll (still a clean exit).
    """
    return Outcome(
        success=False, natural=0, total=0, modifier=0,
        difficulty="concede", level="concede", margin=0,
        detail={
            "conceded": True,
            "narrate": "loser",
            "before_roll": bool(before_roll),
            "taken_out": False,
        },
    )


def taken_out(shifts_left: int = 0) -> Outcome:
    """Hit could not be absorbed — attacker says how the target leaves."""
    return Outcome(
        success=False, natural=0, total=max(0, int(shifts_left)),
        modifier=0, difficulty="taken-out", level="taken-out",
        margin=-max(0, int(shifts_left)),
        detail={"taken_out": True, "narrate": "attacker", "remaining": max(0, int(shifts_left))},
    )


def exchange_order(ratings: dict[str, int]) -> list[str]:
    """Order actors for an exchange: higher Notice/Empathy rating acts first.

    ``ratings`` maps actor id → relevant skill (Notice physical, Empathy mental).
    Ties keep insertion order.
    """
    items = [(str(aid), int(val)) for aid, val in (ratings or {}).items()]
    # Stable: Python sort is stable; negate rating for descending.
    items.sort(key=lambda pair: -pair[1])
    return [aid for aid, _ in items]
