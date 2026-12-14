"""4th-edition line: d20 + ability + ½ level vs a defence; powers say hit/miss/effect.

Also covers the later degree pattern (margin ±10) used by Pathfinder 2e-style reads,
plus the Draw Steel 2d10 tiers and Trespasser spark/shadow ladders named in the book.

Party YAML keys used by resolution:
  ``skills`` (or ``abilities`` / ``modifiers``) — attack or skill bonus already
  including ability + half level; ``level``; ``hp`` / ``max_hp``; optional
  ``surges`` / ``max_surges``; optional ``defences`` map (AC / Fortitude / Reflex / Will).

Turn / skill-challenge / grid / growth are pacing helpers, not campaign mutators.
"""
from __future__ import annotations

from .common import Outcome


def half_level(level: int) -> int:
    return max(0, int(level)) // 2


def attack_bonus(ability_mod: int, level: int = 1) -> int:
    """d20 modifier: ability modifier + one-half level (4e / PF2e-style)."""
    return int(ability_mod) + half_level(level)


def degree(margin: int) -> str:
    """Pathfinder 2e-style degrees from the margin vs DC/defence."""
    margin = int(margin)
    if margin >= 10:
        return "critical"
    if margin >= 0:
        return "success"
    if margin <= -10:
        return "critical-fail"
    return "fail"


def attack(natural: int, bonus: int, defence: int, *, degrees: bool = False) -> Outcome:
    """Roll vs a defence (or AC). Classic: hit / miss / critical on nat 20 that hits."""
    natural = int(natural)
    bonus = int(bonus)
    defence = int(defence)
    total = natural + bonus
    margin = total - defence
    if degrees:
        level = degree(margin)
        success = level in ("critical", "success")
    else:
        if natural <= 1:
            success = False
            level = "miss"
        else:
            success = total >= defence
            level = "critical" if natural >= 20 and success else ("hit" if success else "miss")
    return Outcome(
        success=success, natural=natural, total=total, modifier=bonus,
        difficulty=defence, level=level, margin=margin,
        detail={"defence": defence, "degrees": degrees},
    )


def skill(natural: int, bonus: int, dc: int, *, degrees: bool = False) -> Outcome:
    """Skill check vs a level-set DC. Same math as attack; label via degrees flag."""
    out = attack(natural, bonus, dc, degrees=degrees)
    detail = dict(out.detail)
    detail["dc"] = int(dc)
    detail.pop("defence", None)
    if not degrees:
        level = "success" if out.success else "fail"
        if out.natural >= 20 and out.success:
            level = "critical"
        elif out.natural <= 1:
            level = "fail"
        return Outcome(
            success=out.success, natural=out.natural, total=out.total,
            modifier=out.modifier, difficulty=int(dc), level=level,
            margin=out.margin, detail={**detail, "degrees": degrees},
        )
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=int(dc), level=out.level,
        margin=out.margin, detail={**detail, "degrees": True},
    )


def hit_miss_effect(level: str, *, hit: str = "", miss: str = "",
                    effect: str = "") -> dict:
    """Pick which power lines fire: hit, miss, and the always-on effect."""
    level = str(level or "").lower()
    landed = level in ("hit", "critical", "success")
    lines: list[str] = []
    if effect:
        lines.append(effect)
    if landed and hit:
        lines.append(hit)
    if not landed and miss:
        lines.append(miss)
    return {
        "hit": landed,
        "miss": not landed,
        "effect": effect or None,
        "lines": lines,
        "level": level,
    }


def draw_steel(total: int) -> Outcome:
    """Draw Steel tier read: ≤11 low, 12–16 mid, ≥17 high (2d10 + characteristic)."""
    total = int(total)
    if total >= 17:
        level, success = "high", True
    elif total >= 12:
        level, success = "mid", True
    else:
        level, success = "low", False
    return Outcome(
        success=success, natural=total, total=total, difficulty=12,
        level=level, margin=total - 12,
        detail={"tiers": (11, 16), "band": level},
    )


def trespasser(margin: int) -> Outcome:
    """Trespasser: every 5 over adds a spark; every 5 under a shadow."""
    margin = int(margin)
    sparks = max(0, margin) // 5
    shadows = max(0, -margin) // 5
    success = margin >= 0
    if sparks:
        level = "spark"
    elif shadows:
        level = "shadow"
    else:
        level = "success" if success else "fail"
    return Outcome(
        success=success, natural=margin, total=margin, difficulty=0,
        level=level, margin=margin,
        detail={"sparks": sparks, "shadows": shadows},
    )


def bloodied(hp: int, max_hp: int) -> bool:
    max_hp = max(1, int(max_hp))
    return int(hp) <= max_hp // 2


def surge_heal(max_hp: int) -> int:
    """One healing surge restores a quarter of hit points (rounded down, min 1)."""
    max_hp = max(0, int(max_hp))
    return max(1, max_hp // 4) if max_hp else 0


def spend_surge(hp: int, max_hp: int, surges: int) -> Outcome:
    """Spend one surge if any remain; heal toward max_hp."""
    hp = int(hp)
    max_hp = max(0, int(max_hp))
    surges = int(surges)
    heal = surge_heal(max_hp) if surges > 0 else 0
    if surges <= 0 or heal <= 0:
        return Outcome(
            success=False, natural=0, total=hp, modifier=0,
            difficulty=max_hp, level="no-surge", margin=0,
            detail={"hp": hp, "max_hp": max_hp, "surges": surges, "healed": 0},
        )
    new_hp = min(max_hp, hp + heal)
    new_surges = surges - 1
    return Outcome(
        success=True, natural=heal, total=new_hp, modifier=heal,
        difficulty=max_hp, level="surge", margin=new_hp - hp,
        detail={
            "hp": new_hp, "max_hp": max_hp, "surges": new_surges,
            "healed": new_hp - hp, "bloodied": bloodied(new_hp, max_hp),
        },
    )


def turn_budget(style: str = "4e") -> dict:
    """Action economy named by the family's turn rule (no state mutation)."""
    key = str(style or "4e").lower().replace(" ", "")
    if key in ("pf2e", "pathfinder", "pathfinder2e"):
        return {"style": "pf2e", "actions": ["action", "action", "action"]}
    if key in ("drawsteel", "draw-steel"):
        return {"style": "draw_steel", "actions": ["main", "maneuver", "move"]}
    return {
        "style": "4e",
        "actions": ["standard", "move", "minor"],
        "out_of_turn": ["immediate"],
    }


def skill_challenge(successes: int, failures: int, *, need: int = 0,
                    fail_at: int = 3) -> Outcome:
    """Count successes before three failures (clock helper)."""
    successes = max(0, int(successes))
    failures = max(0, int(failures))
    fail_at = max(1, int(fail_at))
    need = max(0, int(need))
    if failures >= fail_at:
        level, success = "failed", False
    elif need and successes >= need:
        level, success = "complete", True
    else:
        level, success = "ongoing", True
    return Outcome(
        success=success, natural=successes, total=successes,
        difficulty=need or fail_at, level=level, margin=successes - failures,
        detail={
            "successes": successes, "failures": failures,
            "need": need, "fail_at": fail_at,
        },
    )
