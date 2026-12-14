"""Gumshoe: investigative spends find clues; general abilities spend then roll 1d6.

Party YAML keys: ``investigative`` / ``general`` (or ``skills`` / ``pools``) for
ability ratings; Health and Stability live among general abilities. Spends are
caller-tracked; these functions only resolve the dice/ladder maths.

Deferred (runs=False): ``growth.build`` session build-points; ``price.pools``
refresh timing (campaign state); ``scene.scene-clue`` / ``scene.enemy`` fiction
framing — author those in the scenario, not as dice procedures.
"""
from __future__ import annotations

from .common import Outcome

# Difficulty is usually 2–8; 4 is the default (book reading.difficulty).
DEFAULT_DIFFICULTY = 4
DIFFICULTY_MIN = 2
DIFFICULTY_MAX = 8


def clamp_difficulty(difficulty: int = DEFAULT_DIFFICULTY) -> int:
    return max(DIFFICULTY_MIN, min(DIFFICULTY_MAX, int(difficulty)))


def clue(rating: int, *, spend: int = 0) -> Outcome:
    """Core clue with no roll when rating ≥ 1; spend 1–2 buys extras."""
    rating = int(rating)
    spend = max(0, int(spend))
    if rating <= 0:
        return Outcome(
            success=False, natural=0, total=0, difficulty="clue",
            level="untrained", margin=-1,
            detail={"rating": rating, "spend": spend, "extra": False},
        )
    return Outcome(
        success=True, natural=rating, total=rating + spend, modifier=spend,
        difficulty="clue", level="extra" if spend else "core",
        margin=spend,
        detail={"rating": rating, "spend": spend, "extra": spend > 0},
    )


def test(die: int, spend: int, difficulty: int = DEFAULT_DIFFICULTY) -> Outcome:
    """General ability: spend pool points, roll 1d6, meet the difficulty."""
    die = max(1, min(6, int(die)))
    spend = max(0, int(spend))
    difficulty = clamp_difficulty(difficulty)
    total = die + spend
    success = total >= difficulty
    return Outcome(
        success=success, natural=die, total=total, modifier=spend,
        difficulty=difficulty, level="success" if success else "fail",
        margin=total - difficulty,
        detail={"spend": spend},
    )


def contest(
    side_a: list[tuple[int, int]],
    side_b: list[tuple[int, int]],
    difficulty: int = DEFAULT_DIFFICULTY,
) -> Outcome:
    """Alternating tests A then B. The first side to fail a test loses.

    Each entry is ``(die, spend)``. Extra rolls after a decided loser are ignored.
    If every supplied exchange succeeds, ``level`` is ``continue``.
    """
    difficulty = clamp_difficulty(difficulty)
    exchanges: list[dict] = []
    winner = "continue"
    loser = None
    n = max(len(side_a), len(side_b))
    for i in range(n):
        if i < len(side_a):
            die_a, spend_a = side_a[i]
            a = test(die_a, spend_a, difficulty)
            exchanges.append({"side": "a", "round": i + 1, **a.to_dict()})
            if not a.success:
                winner, loser = "b", "a"
                break
        if i < len(side_b):
            die_b, spend_b = side_b[i]
            b = test(die_b, spend_b, difficulty)
            exchanges.append({"side": "b", "round": i + 1, **b.to_dict()})
            if not b.success:
                winner, loser = "a", "b"
                break
    return Outcome(
        success=winner == "a",
        natural=exchanges[0]["natural"] if exchanges else 0,
        total=exchanges[0]["total"] if exchanges else 0,
        modifier=difficulty,
        difficulty=difficulty,
        level=winner,
        margin=0 if winner == "continue" else (1 if winner == "a" else -1),
        detail={
            "exchanges": exchanges,
            "winner": winner,
            "loser": loser,
            "difficulty": difficulty,
        },
    )


def damage(die: int, modifier: int = 0) -> Outcome:
    """A hit deals 1d6 plus the weapon modifier (−2 fist … +1 heavy firearm)."""
    die = max(1, min(6, int(die)))
    modifier = int(modifier)
    total = die + modifier
    return Outcome(
        success=True, natural=die, total=total, modifier=modifier,
        difficulty="damage", level="hit", margin=total,
        detail={"damage": total},
    )


def health_ladder(current: int) -> Outcome:
    """Health track: ok → hurt (0…−5, +1 difficulty) → seriously wounded → dead."""
    current = int(current)
    if current <= -12:
        level, difficulty_mod = "dead", 0
    elif current <= -6:
        level, difficulty_mod = "seriously_wounded", 1
    elif current <= 0:
        level, difficulty_mod = "hurt", 1
    else:
        level, difficulty_mod = "ok", 0
    return Outcome(
        success=level not in ("dead", "seriously_wounded"),
        natural=current, total=current, modifier=difficulty_mod,
        difficulty="health", level=level, margin=current,
        detail={
            "track": "health",
            "current": current,
            "difficulty_mod": difficulty_mod,
            "label": level,
        },
    )


def stability_ladder(current: int) -> Outcome:
    """Stability track: ok → shaken (0…−5) → blasted → gone."""
    current = int(current)
    if current <= -12:
        level = "gone"
    elif current <= -6:
        level = "blasted"
    elif current <= 0:
        level = "shaken"
    else:
        level = "ok"
    return Outcome(
        success=level not in ("gone", "blasted"),
        natural=current, total=current, modifier=0,
        difficulty="stability", level=level, margin=current,
        detail={
            "track": "stability",
            "current": current,
            "label": level,
        },
    )


def fight_order(ratings: list[int]) -> list[int]:
    """Indices in act order: higher fighting-ability rating goes first."""
    indexed = list(enumerate(int(r) for r in ratings))
    indexed.sort(key=lambda pair: (-pair[1], pair[0]))
    return [i for i, _ in indexed]
