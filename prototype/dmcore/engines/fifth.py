"""5th Edition: d20 + modifier + proficiency vs DC/AC; advantage keeps the higher die.

A natural 20 on an attack always hits and doubles damage dice. A natural 1 misses.
Advantage and disadvantage cancel. Death saves and concentration are Con-adjacent
d20 tests with fixed DCs.

Party YAML keys: ``skills`` (name → total check/attack bonus), optional
``abilities`` / ``modifiers`` (ability scores; use :func:`ability_mod`),
``hp`` / ``max_hp`` / ``ac`` / ``level``.

Deferred (runs=False — scenario/table bookkeeping, not dice procedures):
hit-dice spending, short/long rests, named conditions, turn economy
(initiative/move/action/bonus/reaction), level-up features, enemy CR blocks, light.
"""
from __future__ import annotations

from .common import Outcome

# Proficiency by character level (PHB-style bands).
_PROF_BY_LEVEL = (
    (1, 2), (5, 3), (9, 4), (13, 5), (17, 6),
)


def ability_mod(score: int) -> int:
    """Ability modifier from a score: (score − 10) // 2."""
    return (int(score) - 10) // 2


def proficiency_bonus(level: int = 1) -> int:
    """Proficiency bonus for a character level (+2 … +6)."""
    level = max(1, int(level))
    bonus = 2
    for threshold, value in _PROF_BY_LEVEL:
        if level >= threshold:
            bonus = value
    return bonus


def check(natural: int, modifier: int, dc: int, *,
          advantage: bool = False, disadvantage: bool = False,
          other: int | None = None) -> Outcome:
    """d20 test (check or save): natural + modifier vs DC; adv/dis keep high/low."""
    a = int(natural)
    if advantage and disadvantage:
        advantage = disadvantage = False
    if (advantage or disadvantage) and other is not None:
        b = int(other)
        natural = max(a, b) if advantage else min(a, b)
    else:
        natural = a
    modifier = int(modifier)
    dc = int(dc)
    total = natural + modifier
    success = total >= dc
    return Outcome(
        success=success, natural=natural, total=total, modifier=modifier,
        difficulty=dc, level="success" if success else "fail",
        margin=total - dc,
        detail={
            "advantage": advantage, "disadvantage": disadvantage,
            "dice": [a] + ([int(other)] if other is not None and (advantage or disadvantage) else []),
        },
    )


def attack(natural: int, modifier: int, ac: int, *,
           advantage: bool = False, disadvantage: bool = False,
           other: int | None = None) -> Outcome:
    """Attack roll vs AC. Nat 20 always hits (critical); nat 1 always misses."""
    a = int(natural)
    if advantage and disadvantage:
        advantage = disadvantage = False
    if (advantage or disadvantage) and other is not None:
        b = int(other)
        natural = max(a, b) if advantage else min(a, b)
    else:
        natural = a
    modifier = int(modifier)
    ac = int(ac)
    total = natural + modifier
    detail = {
        "critical": False,
        "advantage": advantage,
        "disadvantage": disadvantage,
        "dice": [a] + ([int(other)] if other is not None and (advantage or disadvantage) else []),
    }
    if natural <= 1:
        return Outcome(
            success=False, natural=natural, total=total, modifier=modifier,
            difficulty=ac, level="fumble", margin=total - ac, detail=detail,
        )
    if natural >= 20:
        detail = {**detail, "critical": True}
        return Outcome(
            success=True, natural=natural, total=total, modifier=modifier,
            difficulty=ac, level="critical", margin=total - ac, detail=detail,
        )
    hit = total >= ac
    return Outcome(
        success=hit, natural=natural, total=total, modifier=modifier,
        difficulty=ac, level="hit" if hit else "miss", margin=total - ac,
        detail=detail,
    )


def damage(dice_total: int, *, modifier: int = 0, critical: bool = False) -> Outcome:
    """Weapon or spell damage. A critical doubles the dice portion only."""
    dice_total = max(0, int(dice_total))
    modifier = int(modifier)
    rolled = dice_total * 2 if critical else dice_total
    total = rolled + modifier
    return Outcome(
        success=True, natural=dice_total, total=total, modifier=modifier,
        difficulty="damage", level="critical" if critical else "hit",
        margin=total,
        detail={"dice": dice_total, "critical": bool(critical), "damage": total},
    )


def death_save(natural: int) -> Outcome:
    """Death saving throw: 10+ success, 1 counts as two failures, 20 revives."""
    natural = int(natural)
    if natural >= 20:
        level = "revive"
        success = True
    elif natural >= 10:
        level = "success"
        success = True
    elif natural <= 1:
        level = "critical-fail"
        success = False
    else:
        level = "fail"
        success = False
    return Outcome(
        success=success, natural=natural, total=natural, difficulty=10,
        level=level, margin=natural - 10,
        detail={"failures": 2 if level == "critical-fail" else (0 if success else 1),
                "successes": 1 if success and level != "revive" else (3 if level == "revive" else 0)},
    )


def concentration(natural: int, modifier: int, damage_taken: int, *,
                  advantage: bool = False, disadvantage: bool = False,
                  other: int | None = None) -> Outcome:
    """Constitution save to keep concentration after damage. DC = max(10, half damage)."""
    damage_taken = max(0, int(damage_taken))
    dc = max(10, damage_taken // 2)
    out = check(
        natural, modifier, dc,
        advantage=advantage, disadvantage=disadvantage, other=other,
    )
    detail = dict(out.detail)
    detail.update({"damage": damage_taken, "held": out.success})
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=dc,
        level="hold" if out.success else "break",
        margin=out.margin, detail=detail,
    )
