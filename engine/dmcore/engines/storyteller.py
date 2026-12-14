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

The engine page owns difficulty, again, whether 1s cancel, botches, the success
bands, the health table, Willpower's automatic successes, soak, and initiative.
Still not run here: blood-pool spend, humanity degeneration, experience
multipliers, splitting a pool, and Vampire 5th hunger dice.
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


def health_penalty(levels_marked: int, table=None) -> int | None:
    """Dice penalty from the deepest marked health level.

    Levels follow the book table (1 Bruised … 7 Incapacitated) unless ``table``
    is the engine's authored rows ``[level, penalty, name, _]``. ``0`` is uninjured.
    Returns ``None`` when the character is Incapacitated and cannot act.
    A penalty of -99, or the name Incapacitated, means the character cannot act.
    """
    n = max(0, int(levels_marked))
    if table:
        found = _penalty_from_table(n, table)
        if found is not _TABLE_MISS:
            return found
    n = max(0, min(7, n))
    return _HEALTH[n][2]


_TABLE_MISS = object()


def _penalty_from_table(n: int, table):
    if n <= 0:
        return 0
    rows = []
    for row in table:
        if isinstance(row, (list, tuple)) and len(row) >= 3:
            try:
                rows.append((int(row[0]), int(row[1]), str(row[2])))
            except (TypeError, ValueError):
                continue
    if not rows:
        return _TABLE_MISS
    rows.sort()
    chosen = None
    for level, pen, name in rows:
        if level <= n:
            chosen = (pen, name)
    if chosen is None:
        return 0
    pen, name = chosen
    if name.strip().lower() == "incapacitated" or pen <= -99:
        return None
    return pen


def _band(net: int, *, marginal_at: int, complete_at: int, exceptional_at: int):
    """Map a net success count onto fail / marginal / complete / exceptional."""
    net = max(0, int(net))
    marginal_at = max(1, int(marginal_at))
    complete_at = max(marginal_at, int(complete_at))
    exceptional_at = max(complete_at, int(exceptional_at))
    if net <= 0 or net < marginal_at:
        return "fail", False, 0
    if net >= exceptional_at:
        return "exceptional", True, net
    if net >= complete_at:
        return "complete", True, net
    return "marginal", True, net


def health_level_name(levels_marked: int) -> str:
    n = max(0, min(7, int(levels_marked)))
    return _HEALTH[n][1]


def roll(dice: list[int], *, difficulty: int = 6, again: int | None = None,
         extra_successes: int = 0, ones_cancel: bool | None = None,
         botch_on_ones: bool | None = None, marginal_at: int = 1,
         complete_at: int = 3, exceptional_at: int = 5) -> Outcome:
    """Count successes on a d10 pool.

    Classic (``again`` unset): each die ≥ difficulty is a success; each 1 cancels
    one success; zero net successes with any 1 is a botch.

    When ``again`` is set (usually 10), tens are marked to explode and, unless the
    caller says otherwise, 1s do not cancel. Pass ``ones_cancel`` / ``botch_on_ones``
    to author that pair independently of exploding dice. The caller supplies any
    re-rolled faces in ``dice`` (system_check expands them before calling).
    """
    faces = [max(1, min(10, int(d))) for d in dice]
    difficulty = max(2, min(10, int(difficulty)))
    again_n = int(again) if again not in (None, "", False, 0) else None
    if again_n is not None:
        again_n = max(2, min(10, again_n))
    extra = max(0, int(extra_successes))
    # Unset flags follow the edition: classic cancels and botches; exploding dice do not.
    cancel = again_n is None if ones_cancel is None else bool(ones_cancel)
    do_botch = cancel if botch_on_ones is None else bool(botch_on_ones)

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

    cancelled = max(0, successes - ones) if cancel else successes
    if do_botch and cancelled <= 0 and ones > 0 and extra == 0:
        level = "botch"
        success = False
        net = 0
    else:
        level, success, net = _band(
            cancelled + extra, marginal_at=marginal_at, complete_at=complete_at,
            exceptional_at=exceptional_at)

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


def willpower_success(successes: int = 0, *, spent: int = 1, marginal_at: int = 1,
                      complete_at: int = 3, exceptional_at: int = 5) -> Outcome:
    """Spend Willpower: each point adds one automatic success to the total."""
    spent = max(0, int(spent))
    level, success, net = _band(
        max(0, int(successes)) + spent, marginal_at=marginal_at,
        complete_at=complete_at, exceptional_at=exceptional_at)
    return Outcome(
        success=success, natural=0, total=net, modifier=spent,
        difficulty=None, level=level, margin=net,
        detail={"successes": net, "willpower_spent": spent, "prior": int(successes)},
    )


def apply_willpower(outcome: Outcome, *, spent: int = 1, marginal_at: int = 1,
                    complete_at: int = 3, exceptional_at: int = 5) -> Outcome:
    """Add Willpower automatic successes onto an existing roll outcome."""
    spent = max(0, int(spent))
    if spent <= 0:
        return outcome
    prior = int(outcome.total) if isinstance(outcome.total, (int, float)) else 0
    boosted = willpower_success(
        prior, spent=spent, marginal_at=marginal_at, complete_at=complete_at,
        exceptional_at=exceptional_at)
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


def initiative_result(face: int, bonus: int, ratings) -> Outcome:
    """1d10 plus the authored initiative ratings."""
    total = initiative(face, bonus, 0)
    return Outcome(
        success=True, natural=int(face), total=total, modifier=int(bonus),
        difficulty=None, level="initiative", margin=total,
        detail={"dice": [int(face)], "bonus": int(bonus), "ratings": list(ratings),
                "successes": total},
    )
