"""Index Card RPG: one room target; d20 + stat meets it; effort wears hearts down.

Easy is target − 3, hard is target + 3. A natural 20 adds ultimate effort.
One heart is 10 hit points; at 0 HP the character is dying (d6 rounds left).
Timers are a d4 that ticks down one per round.

Party YAML keys: ``stats`` (STR/DEX/CON/INT/WIS/CHA bonuses), ``effort``
(Basic/Weapons/Guns/Magic/Ultimate die sizes as ints), ``hp``/``max_hp``
(hearts × 10), optional ``loot`` item cards.

Deferred (runs=False):
- milestones — growth is loot and milestone rewards with no dice procedure
"""
from __future__ import annotations

from .common import Outcome

HEART = 10
DISTANCES = ("close", "near", "far")
EFFORT_SIDES = (4, 6, 8, 10, 12)


def attempt(natural: int, stat: int, target: int, *, hard: bool = False,
            easy: bool = False) -> Outcome:
    natural = int(natural)
    stat = int(stat)
    target = int(target)
    if hard:
        target += 3
    elif easy:
        target -= 3
    total = natural + stat
    success = total >= target
    crit = natural >= 20
    return Outcome(
        success=success or crit, natural=natural, total=total, modifier=stat,
        difficulty=target, level="critical" if crit else ("success" if success else "fail"),
        margin=total - target,
        detail={"target": target, "ultimate": crit, "easy": easy, "hard": hard},
    )


def effort(die: int, bonus: int = 0, *, ultimate: bool = False,
           ultimate_die: int = 0) -> Outcome:
    die = int(die)
    bonus = int(bonus)
    ultimate_die = int(ultimate_die) if ultimate else 0
    total = die + bonus + ultimate_die
    return Outcome(
        success=True, natural=die, total=total, modifier=bonus,
        difficulty="effort", level="ultimate" if ultimate else "effort",
        margin=total,
        detail={"effort": total, "ultimate": ultimate, "ultimate_die": ultimate_die},
    )


def hearts_to_hp(hearts: int) -> int:
    return max(0, int(hearts)) * HEART


def hp_to_hearts(hp: int) -> int:
    """Whole hearts still standing (10 hp each); partial heart counts as standing."""
    hp = max(0, int(hp))
    if hp <= 0:
        return 0
    return (hp + HEART - 1) // HEART


def wear(hp: int, amount: int) -> Outcome:
    """Subtract effort (or damage) from a hearts track. At 0 the target is dying."""
    before = max(0, int(hp))
    amount = max(0, int(amount))
    remaining = max(0, before - amount)
    is_dying = remaining <= 0
    return Outcome(
        success=not is_dying, natural=amount, total=remaining, modifier=-amount,
        difficulty=before, level="dying" if is_dying else "hurt",
        margin=remaining,
        detail={
            "before": before, "after": remaining, "dealt": amount,
            "hearts": hp_to_hearts(remaining), "dying": is_dying,
        },
    )


def dying(die: int) -> Outcome:
    """At 0 HP, roll d6 for the rounds left before death."""
    die = max(1, min(6, int(die)))
    return Outcome(
        success=die > 0, natural=die, total=die, difficulty="dying",
        level="dying", margin=die,
        detail={"rounds": die},
    )


def timer(die: int) -> Outcome:
    """Start a timer from a d4 (or given face). It counts down one a round."""
    die = max(1, min(4, int(die)))
    return Outcome(
        success=True, natural=die, total=die, difficulty="timer",
        level="set", margin=die,
        detail={"remaining": die, "happens": False},
    )


def tick(remaining: int) -> Outcome:
    """Count a timer down by one. At zero the thing happens."""
    remaining = max(0, int(remaining) - 1)
    happens = remaining <= 0
    return Outcome(
        success=not happens, natural=remaining, total=remaining,
        difficulty="timer", level="happens" if happens else "tick",
        margin=remaining,
        detail={"remaining": remaining, "happens": happens},
    )


def distance(band: str) -> Outcome:
    """Close, near, or far."""
    key = str(band or "").strip().lower()
    if key not in DISTANCES:
        key = "near"
    return Outcome(
        success=True, natural=DISTANCES.index(key), total=DISTANCES.index(key),
        difficulty="distance", level=key, margin=0,
        detail={"distance": key, "bands": list(DISTANCES)},
    )


def turn_move(band: str, *, act: bool = False) -> Outcome:
    """On a turn: move near and act, or move far (no act). Close is already there."""
    dist = distance(band)
    key = dist.level
    if key == "far" and act:
        # Far move spends the turn; no act.
        act = False
        legal = False
    elif key == "near" and act:
        legal = True
    elif key == "far":
        legal = True
    elif key == "close":
        legal = True  # already close; acting is fine
    else:
        legal = bool(act) or key == "near"
    return Outcome(
        success=legal, natural=dist.natural, total=dist.total,
        difficulty="turn", level="act" if act else "move",
        margin=0,
        detail={"distance": key, "act": act, "legal": legal},
    )
