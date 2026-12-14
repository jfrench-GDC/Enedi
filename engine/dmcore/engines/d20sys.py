"""d20 System (3.5-era): d20 + modifiers vs DC/AC; confirm critical threats.

Natural 20 on an attack is a threat — roll again to confirm. Natural 1 misses.
Take 10 / take 20 replace the roll when the fiction allows. Saves are the same
d20 + bonus vs a DC (Fortitude, Reflex, Will).

Party YAML keys: ``abilities`` (or ``modifiers``), ``skills`` (total bonuses —
ranks + ability + misc already summed), ``hp`` / ``max_hp``, ``ac``, ``to_hit``,
``damage``, ``level``. Put save bonuses under ``skills`` (Fortitude, Reflex,
Will) so ``Engine.system_check`` can read them via the shared rating lookup.

Deferred (runs=False):
- price.daily — spell slots / daily uses are campaign rest bookkeeping, not dice
- growth.level — XP and level-up accounting are scenario progression, not dice
- scene.enemy / scene.object — authoring shapes (CR, hardness); not roll procedures
"""
from __future__ import annotations

from .common import Outcome


def ability_mod(score: int) -> int:
    """Ability modifier from a 3.x ability score."""
    return (int(score) - 10) // 2


def check(natural: int, modifier: int, dc: int) -> Outcome:
    """Skill or ability check: d20 + modifiers vs DC."""
    natural = int(natural)
    modifier = int(modifier)
    dc = int(dc)
    total = natural + modifier
    success = total >= dc
    return Outcome(
        success=success, natural=natural, total=total, modifier=modifier,
        difficulty=dc, level="success" if success else "fail",
        margin=total - dc,
    )


def save(natural: int, bonus: int, dc: int) -> Outcome:
    """Fortitude / Reflex / Will: d20 + save bonus vs DC."""
    return check(natural, bonus, dc)


def attack(natural: int, to_hit: int, ac: int, *, confirm: int | None = None,
           threat: int = 20) -> Outcome:
    """Attack roll vs AC. Natural 1 misses; natural 20 (or threat range) threatens.

    When ``confirm`` is omitted and the roll threatens a hit, ``level`` is
    ``threat`` — call :func:`confirm` (or pass ``confirm=``) to resolve the crit.
    """
    natural = int(natural)
    to_hit = int(to_hit)
    ac = int(ac)
    total = natural + to_hit
    if natural <= 1:
        return Outcome(
            success=False, natural=natural, total=total, modifier=to_hit,
            difficulty=ac, level="fumble", margin=total - ac,
            detail={"critical": False, "threat": False},
        )
    threatened = natural >= int(threat)
    hit = natural >= 20 or total >= ac
    if not hit:
        return Outcome(
            success=False, natural=natural, total=total, modifier=to_hit,
            difficulty=ac, level="miss", margin=total - ac,
            detail={"critical": False, "threat": threatened},
        )
    if not threatened:
        return Outcome(
            success=True, natural=natural, total=total, modifier=to_hit,
            difficulty=ac, level="hit", margin=total - ac,
            detail={"critical": False, "threat": False},
        )
    if confirm is None:
        return Outcome(
            success=True, natural=natural, total=total, modifier=to_hit,
            difficulty=ac, level="threat", margin=total - ac,
            detail={"critical": False, "threat": True},
        )
    confirmed = confirm_hit(int(confirm), to_hit, ac)
    critical = confirmed.success
    return Outcome(
        success=True, natural=natural, total=total, modifier=to_hit,
        difficulty=ac, level="critical" if critical else "hit",
        margin=total - ac,
        detail={
            "critical": critical, "threat": True,
            "confirm": int(confirm), "confirm_total": confirmed.total,
        },
    )


def confirm_hit(natural: int, to_hit: int, ac: int) -> Outcome:
    """Critical confirmation roll: same to-hit vs AC (nat 20 confirms, nat 1 fails)."""
    natural = int(natural)
    to_hit = int(to_hit)
    ac = int(ac)
    total = natural + to_hit
    if natural <= 1:
        ok = False
    elif natural >= 20:
        ok = True
    else:
        ok = total >= ac
    return Outcome(
        success=ok, natural=natural, total=total, modifier=to_hit,
        difficulty=ac, level="critical" if ok else "unconfirmed",
        margin=total - ac,
        detail={"critical": ok, "confirm": True},
    )


# Public alias matching the completeness checklist name ``confirm``.
confirm = confirm_hit


def take10(modifier: int, dc: int) -> Outcome:
    """Take 10 in place of rolling (unhurried)."""
    return check(10, modifier, dc)


def take20(modifier: int, dc: int) -> Outcome:
    """Take 20 in place of rolling (time and no meaningful cost for failing)."""
    return check(20, modifier, dc)


def take(n: int, modifier: int, dc: int) -> Outcome:
    """Take 10 or take 20 in place of rolling."""
    return check(int(n), modifier, dc)


def damage(dice_total: int, modifier: int = 0, *, multiply: int = 1) -> Outcome:
    """Weapon damage: dice sum (× multiplier on a confirmed crit) + ability mod."""
    dice_total = int(dice_total)
    modifier = int(modifier)
    multiply = max(1, int(multiply))
    total = dice_total * multiply + modifier
    return Outcome(
        success=True, natural=dice_total, total=total, modifier=modifier,
        level="damage", margin=total,
        detail={"multiply": multiply, "dice": dice_total},
    )


def initiative(natural: int, dex_mod: int = 0) -> Outcome:
    """Initiative: d20 + DEX modifier."""
    natural = int(natural)
    dex_mod = int(dex_mod)
    total = natural + dex_mod
    return Outcome(
        success=True, natural=natural, total=total, modifier=dex_mod,
        level="initiative", margin=total,
        detail={"initiative": total},
    )


def opportunity(*, leaving_threatened: bool = False,
                casting_in_threatened: bool = False) -> Outcome:
    """Documented helper: whether the fiction draws an attack of opportunity.

    Leaving a threatened square, or casting in one, draws a free attack.
    Does not resolve the attack — call :func:`attack` for that.
    """
    reasons: list[str] = []
    if leaving_threatened:
        reasons.append("leaving-threatened")
    if casting_in_threatened:
        reasons.append("casting-threatened")
    draws = bool(reasons)
    return Outcome(
        success=draws, natural=0, total=0, difficulty="aoo",
        level="attack-of-opportunity" if draws else "none",
        detail={"draws": draws, "reasons": reasons},
    )


def hit_points(current: int) -> Outcome:
    """Hit-point track read: up, disabled (0), dying (<0), dead (≤ −10)."""
    current = int(current)
    if current <= -10:
        level = "dead"
    elif current < 0:
        level = "dying"
    elif current == 0:
        level = "disabled"
    else:
        level = "up"
    return Outcome(
        success=current > 0, natural=current, total=current,
        difficulty=0, level=level, margin=current,
        detail={"hp": current},
    )
