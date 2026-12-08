"""Authored dice pool: attribute + skill (or a single rating) in NdS; count hits.

Authors tune ``die_sides``, ``success_on``, and optional ``need`` (successes
required) on the profile rules. Pass ``Attribute+Skill`` to sum two sheet
ratings into the pool, a bare skill name for a single rating, or an explicit
``pool`` size. Reading is success-count by default; ``read: any`` treats one
hit as a full success (binary), ``read: highest`` keeps the top face and
compares it to ``success_on``.

Party YAML keys: ``attributes``, ``skills`` (or ``abilities`` / ``stats`` —
the campaign engine's ``_rating`` already searches those maps).
"""
from __future__ import annotations

from .common import Outcome


def pool_size(left: int, right: int = 0) -> int:
    """Sum two ratings into a dice pool size (may be zero)."""
    return max(0, int(left) + int(right))


def roll(
    dice: list[int],
    *,
    sides: int = 6,
    success_on: int = 6,
    need: int = 1,
    read: str = "count",
) -> Outcome:
    """Resolve a pool of dice under an authored reading rule.

    ``count`` (default): each face ≥ ``success_on`` is a hit; succeed when hits
    ≥ ``need``. ``any`` is the same with ``need`` forced to 1. ``highest`` keeps
    the top face and succeeds when it meets ``success_on`` (``need`` unused).
    """
    sides = max(2, min(100, int(sides)))
    success_on = max(1, min(sides, int(success_on)))
    need = max(1, int(need))
    mode = str(read or "count").strip().lower()
    if mode not in ("count", "any", "highest"):
        mode = "count"
    if mode == "any":
        need = 1

    faces = [max(1, min(sides, int(d))) for d in dice]
    if not faces:
        return Outcome(
            success=False,
            natural=0,
            total=0,
            modifier=0,
            difficulty=success_on,
            level="fail",
            margin=0,
            detail={"dice": [], "hits": [], "need": need, "read": mode, "sides": sides},
        )

    if mode == "highest":
        top = max(faces)
        success = top >= success_on
        return Outcome(
            success=success,
            natural=top,
            total=top,
            modifier=0,
            difficulty=success_on,
            level="success" if success else "fail",
            margin=top - success_on if success else 0,
            detail={
                "dice": faces,
                "hits": [top] if success else [],
                "need": 1,
                "read": mode,
                "sides": sides,
            },
        )

    hits = [face for face in faces if face >= success_on]
    success = len(hits) >= need
    level = "fail"
    if success:
        level = "exceptional" if len(hits) >= need + 2 else "success"
    return Outcome(
        success=success,
        natural=max(faces),
        total=len(hits),
        modifier=0,
        difficulty=success_on,
        level=level,
        margin=len(hits) - need if success else 0,
        detail={
            "dice": faces,
            "hits": hits,
            "need": need,
            "read": mode,
            "sides": sides,
        },
    )
