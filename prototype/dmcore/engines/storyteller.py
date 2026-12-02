"""Storyteller / Storytelling: attribute + ability in d10s; count successes vs difficulty.

Classic: success on difficulty (default 6); 1s cancel successes; no successes left
and any 1 is a botch. Chronicles of Darkness fixes the target at 8 and rerolls 10s —
tune ``difficulty: 8`` and ``again: 10`` on the profile rules (or pass ``again=10``).

Party YAML keys: ``attributes`` (dots), ``skills`` (Ability dots — talents / skills /
knowledges), optional ``pools`` (``willpower``, ``blood``, ``humanity``),
``health_marked`` (0–7 deepest wound for :func:`health_penalty`), ``hp`` / ``max_hp``.
Pass ``Ability`` alone when the skill rating is already the full pool, or
``Attribute+Ability`` (e.g. ``Dexterity+Athletics``) to sum dots. Optional ``pool``
overrides the size.

Deferred (``runs=False``): blood-pool spend/heal/discipline fuel; humanity
degeneration contest; experience multipliers; splitting a pool for multiple actions;
Vampire 5th hunger dice.
"""
from __future__ import annotations

from .common import Outcome

# Deepest marked health level → die penalty. ``None`` = cannot act.
_HEALTH = (
    (0, "uninjured", 0),
    (1, "bruised", 0),
    (2, "hurt", -1),
    (3, "injured", -1),
    (4, "wounded", -2),
    (5, "mauled", -2),
    (6, "crippled", -5),
    (7, "incapacitated", None),
)


def pool_size(attribute: int, ability: int) -> int:
    """Attribute dots + Ability dots → number of d10s (may be zero)."""
    return max(0, int(attribute) + int(ability))


def health_penalty(levels_marked: int) -> int | None:
    """Dice penalty from the deepest marked health level.

    Levels follow the book table (1 Bruised … 7 Incapacitated). ``0`` is uninjured.
    Returns ``None`` when the character is Incapacitated and cannot act.
    """
    n = max(0, min(7, int(levels_marked)))
    return _HEALTH[n][2]


def health_level_name(levels_marked: int) -> str:
    n = max(0, min(7, int(levels_marked)))
    return _HEALTH[n][1]


def roll(dice: list[int], *, difficulty: int = 6, again: int | None = None,
         extra_successes: int = 0) -> Outcome:
    """Count successes on a d10 pool.

    Classic (``again is None``): each die ≥ difficulty is a success; each 1 cancels
    one success; zero net successes with any 1 is a botch.

    CoD-style (``again`` set, usually 10): 1s do not cancel; caller supplies any
    re-rolled faces in ``dice`` (system_check expands 10-again before calling).
    """
    faces = [max(1, min(10, int(d))) for d in dice]
    difficulty = max(2, min(10, int(difficulty)))
    again_n = int(again) if again not in (None, "", False) else None
    if again_n is not None:
        again_n = max(2, min(10, again_n))
    extra = max(0, int(extra_successes))

    successes = 0
    ones = 0
    exploded: list[int] = []
    for face in faces:
        if face == 1:
            ones += 1
        if face >= difficulty:
            successes += 1
        if again_n is not None and face >= again_n:
            exploded.append(face)

    if again_n is None:
        cancelled = max(0, successes - ones)
        # After canceling: no successes left and any 1 → botch (unless WP saved it).
        if cancelled <= 0 and ones > 0 and extra == 0:
            level = "botch"
            success = False
            net = 0
        else:
            net = cancelled + extra
            if net <= 0:
                level = "fail"
                success = False
                net = 0
            elif net >= 5:
                level = "exceptional"
                success = True
            elif net >= 3:
                level = "complete"
                success = True
            else:
                level = "marginal"
                success = True
    else:
        net = successes + extra
        if net <= 0:
            level = "fail"
            success = False
        elif net >= 5:
            level = "exceptional"
            success = True
        elif net >= 3:
            level = "complete"
            success = True
        else:
            level = "marginal"
            success = True

    return Outcome(
        success=success, natural=max(faces) if faces else 0, total=net,
        modifier=len(faces), difficulty=difficulty, level=level, margin=net,
        detail={
            "dice": faces, "successes": net, "raw_successes": successes,
            "ones": ones, "again": again_n, "exploded": exploded,
            "extra_successes": extra,
        },
    )


def botch(dice: list[int], *, difficulty: int = 6) -> bool:
    """True when a classic pool is a botch (no net successes and at least one 1)."""
    return roll(dice, difficulty=difficulty).level == "botch"


def soak(dice: list[int], *, difficulty: int = 6) -> Outcome:
    """Stamina (etc.) pool rolled to cancel damage successes."""
    return roll(dice, difficulty=difficulty)


def willpower_success(successes: int = 0, *, spent: int = 1) -> Outcome:
    """Spend Willpower: each point adds one automatic success to the total."""
    spent = max(0, int(spent))
    net = max(0, int(successes)) + spent
    if net <= 0:
        level = "fail"
        success = False
    elif net >= 5:
        level = "exceptional"
        success = True
    elif net >= 3:
        level = "complete"
        success = True
    else:
        level = "marginal"
        success = True
    return Outcome(
        success=success, natural=0, total=net, modifier=spent,
        difficulty=None, level=level, margin=net,
        detail={"successes": net, "willpower_spent": spent, "prior": int(successes)},
    )


def apply_willpower(outcome: Outcome, *, spent: int = 1) -> Outcome:
    """Add Willpower automatic successes onto an existing roll outcome."""
    spent = max(0, int(spent))
    if spent <= 0:
        return outcome
    prior = int(outcome.total) if isinstance(outcome.total, (int, float)) else 0
    boosted = willpower_success(prior, spent=spent)
    detail = dict(outcome.detail or {})
    detail["willpower_spent"] = spent
    detail["successes"] = boosted.total
    detail["prior_successes"] = prior
    return Outcome(
        success=boosted.success, natural=outcome.natural, total=boosted.total,
        modifier=outcome.modifier, difficulty=outcome.difficulty,
        level=boosted.level, margin=boosted.total, detail=detail,
    )


def initiative(die: int, dexterity: int, wits: int) -> int:
    """Initiative total: d10 + Dexterity + Wits."""
    face = max(1, min(10, int(die)))
    return face + int(dexterity) + int(wits)
