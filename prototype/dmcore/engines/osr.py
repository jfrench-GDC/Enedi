"""Old-school (B/X lineage): d20 to-hit and saves, 1d6 dungeon chances, 2d6 tables.

Party YAML keys used by this engine:
  abilities / modifiers — STR, INT, WIS, DEX, CON, CHA (scores or derived bonuses)
  skills                — thief skill name → percentage; optional Attack → to-hit bonus
  stats                 — saving throw targets: Death, Wands, Paralysis, Breath, Spells
  level                 — character level (sheet fiction; class tables are author-time)
  hp / max_hp           — hit points
  ac / to_hit / damage  — combat numbers (``to_hit`` is the attack bonus; ``dc`` on an
                          attack check is the number to meet from class/level vs AC)

Attack rolls meet a target from class/level vs AC. Saves succeed at or over the
listed number. Dungeon chances succeed on 1 (or 1–2). Reaction and morale use 2d6.
A torch burns 6 exploration turns (lantern oil 24). Wandering monsters are checked
every 2 turns and appear on 1 in 6.

Deferred (runs=False):
  price.resources — counting torches, rations, spells, and arrows is inventory bookkeeping
  growth.xp — awarding treasure/monster XP and buying levels is campaign bookkeeping
  scene.monster — armour class, HD, attacks, morale live on scenario encounters
"""
from __future__ import annotations

from .common import Outcome

REACTION = (
    (2, 2, "attacks"),
    (3, 5, "hostile"),
    (6, 8, "uncertain"),
    (9, 11, "indifferent"),
    (12, 12, "friendly"),
)

TORCH_TURNS = 6
LANTERN_TURNS = 24
WANDERING_EVERY = 2
REST_EVERY = 6


def attack(natural: int, bonus: int, target: int) -> Outcome:
    natural = int(natural)
    total = natural + int(bonus)
    target = int(target)
    hit = natural > 1 and (natural >= 20 or total >= target)
    return Outcome(
        success=hit, natural=natural, total=total, modifier=bonus,
        difficulty=target, level="hit" if hit else "miss",
        margin=total - target,
        detail={"ac_target": target},
    )


def save(natural: int, target: int) -> Outcome:
    natural = int(natural)
    target = int(target)
    success = natural >= target
    return Outcome(
        success=success, natural=natural, total=natural, modifier=0,
        difficulty=target, level="success" if success else "fail",
        margin=natural - target,
    )


def chance(die: int, succeed_on: int = 1) -> Outcome:
    die = max(1, min(6, int(die)))
    succeed_on = max(1, int(succeed_on))
    success = die <= succeed_on
    return Outcome(
        success=success, natural=die, total=die, difficulty=succeed_on,
        level="success" if success else "fail", margin=succeed_on - die,
        detail={"die": "1d6"},
    )


def thief(roll: int, percent: int) -> Outcome:
    roll = int(roll)
    percent = int(percent)
    success = roll <= percent
    return Outcome(
        success=success, natural=roll, total=roll, difficulty=percent,
        level="success" if success else "fail", margin=percent - roll,
        detail={"percent": percent},
    )


def reaction_label(total: int) -> str:
    """Read the 2d6 reaction table without wrapping an Outcome."""
    total = int(total)
    for lo, hi, name in REACTION:
        if lo <= total <= hi:
            return name
    return "uncertain"


def reaction(total: int) -> Outcome:
    total = int(total)
    label = reaction_label(total)
    hostile = label in ("attacks", "hostile")
    return Outcome(
        success=not hostile, natural=total, total=total, difficulty="reaction",
        level=label, margin=total - 7,
        detail={"reaction": label, "table": "reaction"},
    )


def morale(total: int, score: int) -> Outcome:
    """2d6 vs morale score. Over the score, they flee or surrender."""
    total = int(total)
    score = int(score)
    breaks = total > score
    return Outcome(
        success=not breaks, natural=total, total=total, difficulty=score,
        level="flee" if breaks else "stand", margin=score - total,
        detail={"morale": score, "table": "morale"},
    )


def initiative(side_a: int, side_b: int) -> Outcome:
    """Combat round: each side rolls d6; the higher side acts first."""
    a = max(1, min(6, int(side_a)))
    b = max(1, min(6, int(side_b)))
    if a > b:
        level, success = "side_a", True
    elif b > a:
        level, success = "side_b", False
    else:
        level, success = "tie", True
    return Outcome(
        success=success, natural=a, total=a, modifier=b, difficulty=b,
        level=level, margin=a - b,
        detail={"side_a": a, "side_b": b, "winner": level},
    )


def exploration_turn(turn: int, *, rest_every: int = REST_EVERY) -> Outcome:
    """Ten-minute exploration turn. Rest is due every ``rest_every`` turns."""
    turn = max(0, int(turn))
    every = max(1, int(rest_every))
    rest_due = turn > 0 and turn % every == 0
    return Outcome(
        success=not rest_due, natural=turn, total=turn, difficulty=every,
        level="rest" if rest_due else "explore",
        margin=0 if rest_due else every - (turn % every),
        detail={"turn": turn, "rest_every": every, "rest_due": rest_due},
    )


def torch_clock(turns_burned: int, capacity: int = TORCH_TURNS) -> Outcome:
    """Torch or lantern fuel clock. Lit while burned turns are below capacity."""
    burned = max(0, int(turns_burned))
    capacity = max(1, int(capacity))
    remaining = max(0, capacity - burned)
    lit = remaining > 0
    return Outcome(
        success=lit, natural=burned, total=remaining, difficulty=capacity,
        level="lit" if lit else "out", margin=remaining,
        detail={
            "turns_burned": burned, "capacity": capacity,
            "remaining": remaining, "lit": lit,
        },
    )


def wandering_due(turn: int, every: int = WANDERING_EVERY) -> bool:
    """True on exploration turns that call for a wandering-monster check."""
    turn = int(turn)
    every = max(1, int(every))
    return turn > 0 and turn % every == 0


def wandering(die: int, turn: int = 0, *, every: int = WANDERING_EVERY) -> Outcome:
    """Wandering monsters: check every ``every`` turns; they come on 1 in 6.

    When ``turn`` is 0, the check always runs (caller already decided it is due).
    When ``turn`` > 0 and the clock is not due, returns level ``skip``.
    """
    turn = int(turn)
    every = max(1, int(every))
    if turn > 0 and not wandering_due(turn, every):
        return Outcome(
            success=False, natural=0, total=0, difficulty=every,
            level="skip", margin=0,
            detail={"due": False, "turn": turn, "every": every, "appeared": False},
        )
    out = chance(die, succeed_on=1)
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        difficulty=1, level="appear" if out.success else "quiet",
        margin=out.margin,
        detail={
            "due": True, "turn": turn, "every": every,
            "appeared": out.success, "die": "1d6",
        },
    )
