"""TinyD6: roll 2d6 (3 with advantage, 1 with disadvantage); any 5–6 succeeds.

Focus lowers the success face to 4+. Disadvantage overrides advantage.
Evade is a test to avoid each hit until the character's next turn.

Party YAML keys: ``hp``, ``max_hp``, ``heritage``, ``traits`` (list of names),
``weapon_group`` (light melee | heavy melee | ranged). Tests do not read a
numeric rating — traits are fiction tags (``system_check`` allows a missing
ability value).

Deferred (no dice procedure / campaign mutation elsewhere):
- sheet heritage & weapon groups: authoring, not resolution
- price/hp: subtracting HP and the fallen state live on the campaign; the
  per-turn survive roll reuses ``test``
- growth/new trait: session pacing
- scene/enemy: scenario content
"""
from __future__ import annotations

from .common import Outcome

SUCCESS_ON = 5
FOCUS_ON = 4
DEFAULT_DICE = 2


def dice_count(*, advantage: bool = False, disadvantage: bool = False) -> int:
    """How many d6 to roll. Disadvantage overrides advantage."""
    if disadvantage:
        return 1
    if advantage:
        return 3
    return DEFAULT_DICE


def test(dice: list[int], *, focus: bool = False) -> Outcome:
    """Any die at or over the success face (5, or 4 with focus) succeeds."""
    faces = [max(1, min(6, int(d))) for d in dice] or [1, 1]
    need = FOCUS_ON if focus else SUCCESS_ON
    hits = [d for d in faces if d >= need]
    success = bool(hits)
    return Outcome(
        success=success, natural=max(faces), total=len(hits), modifier=0,
        difficulty=need, level="success" if success else "fail",
        margin=len(hits),
        detail={"dice": faces, "focus": focus, "hits": hits, "kind": "test"},
    )


def focus(dice: list[int]) -> Outcome:
    """Focused attack or test: succeed on 4, 5, or 6."""
    out = test(dice, focus=True)
    detail = dict(out.detail)
    detail["kind"] = "focus"
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=out.difficulty, level=out.level,
        margin=out.margin, detail=detail,
    )


def advantage(dice: list[int], *, focus: bool = False) -> Outcome:
    """Resolve a test rolled with advantage (caller supplies the 3d6 faces)."""
    faces = [max(1, min(6, int(d))) for d in dice] or [1, 1, 1]
    out = test(faces, focus=focus)
    detail = dict(out.detail)
    detail["kind"] = "advantage"
    detail["advantage"] = True
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=out.difficulty, level=out.level,
        margin=out.margin, detail=detail,
    )


def disadvantage(dice: list[int], *, focus: bool = False) -> Outcome:
    """Resolve a test rolled with disadvantage (1d6; extras ignored)."""
    faces = [max(1, min(6, int(dice[0])))] if dice else [1]
    out = test(faces, focus=focus)
    detail = dict(out.detail)
    detail["kind"] = "disadvantage"
    detail["disadvantage"] = True
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=out.difficulty, level=out.level,
        margin=out.margin, detail=detail,
    )


def evade(dice: list[int], *, focus: bool = False) -> Outcome:
    """Test to avoid a hit while the character is evading."""
    out = test(dice, focus=focus)
    detail = dict(out.detail)
    detail["kind"] = "evade"
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=out.difficulty, level=out.level,
        margin=out.margin, detail=detail,
    )
