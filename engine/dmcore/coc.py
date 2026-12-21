"""Percentile resolution for a Call of Cthulhu–style ruleset.

This is our own statement of the dice procedure, so a scenario can select it.
It does not include the published rulebook, its examples, or its adventure.

A skill or characteristic is a percentage. Roll 1–100. Equal to or under the
rating is a regular success, equal to or under half is hard, equal to or under
one fifth is extreme. 01 is a critical success. 00 is always a fumble; 96–00
is a fumble when the rating is under 50.

A bonus die rolls an extra tens digit and keeps the lower one. A penalty die
keeps the higher one. One bonus and one penalty cancel.

Party YAML keys (full investigator sheet): ``occupation``, ``age``, ``sex``,
``residence``, ``birthplace``, ``characteristics`` (STR CON SIZ DEX APP INT
POW EDU), ``skills`` (percent map; standard 7e list plus extras),
``occupation_skills``, ``hp`` / ``max_hp``, ``sanity`` / ``max_sanity``,
``luck``, ``magic_points`` / ``max_magic_points``, ``mov``, ``build``,
``damage_bonus``, ``weapons`` (name/skill/damage/range/attacks/ammo/malf),
``gear``, ``spending_level`` / ``cash`` / ``assets``, ``backstory`` (personal,
ideology, people, locations, possessions, traits, injuries, phobias, arcane,
encounters). Combat is a Fighting/Firearms check plus flat damage (no AC path).

Deferred (runs=False): ``chase`` — line-of-locations MOV chase needs a scene
runner the table does not yet drive; keep as authored text until then.
"""
from __future__ import annotations

from dataclasses import dataclass

LEVELS = ("fumble", "fail", "regular", "hard", "extreme", "critical")
_RANK = {name: i for i, name in enumerate(LEVELS)}
DIFFICULTIES = ("regular", "hard", "extreme")
DEFENCE_MODES = ("dodge", "fight_back")

# STR + SIZ, then the damage adjustment and Build those totals use.
_DAMAGE_BONUS = (
    (2, 64, "-2", -2),
    (65, 84, "-1", -1),
    (85, 124, "0", 0),
    (125, 164, "1d4", 1),
    (165, 204, "1d6", 2),
    (205, 284, "2d6", 3),
    (285, 364, "3d6", 4),
    (365, 444, "4d6", 5),
)


def threshold(value: int, difficulty: str, *, hard: int = 2, extreme: int = 5) -> int:
    """The highest roll that still meets ``difficulty``."""
    if difficulty not in DIFFICULTIES:
        raise ValueError(f"difficulty must be one of {DIFFICULTIES}")
    value = int(value)
    if difficulty == "hard":
        return value // int(hard)
    if difficulty == "extreme":
        return value // int(extreme)
    return value


def percentile(tens: int, units: int) -> int:
    """Combine a tens digit and a units digit. 0 and 0 read as 100."""
    tens = int(tens) % 10
    units = int(units) % 10
    if tens == 0 and units == 0:
        return 100
    return tens * 10 + units


def choose_tens(digits: list[int], *, bonus: int = 0, penalty: int = 0) -> int:
    """Pick the tens digit after bonus and penalty dice cancel."""
    if not digits:
        raise ValueError("a percentile roll needs a tens digit")
    net = int(bonus) - int(penalty)
    if net > 0:
        return min(int(d) % 10 for d in digits)
    if net < 0:
        return max(int(d) % 10 for d in digits)
    return int(digits[0]) % 10


def grade(roll: int, value: int, *, critical: int = 1, fumble: int = 100,
          fumble_from: int = 96, fumble_below: int = 50,
          hard: int = 2, extreme: int = 5) -> str:
    """The success level of a percentile roll against ``value``."""
    roll = int(roll)
    value = int(value)
    if roll == int(critical):
        return "critical"
    if roll == int(fumble) or (value < int(fumble_below) and roll >= int(fumble_from)):
        return "fumble"
    if value > 0 and int(extreme) and roll <= value // int(extreme):
        return "extreme"
    if value > 0 and int(hard) and roll <= value // int(hard):
        return "hard"
    if roll <= value:
        return "regular"
    return "fail"


def meets(level: str, difficulty: str = "regular") -> bool:
    """Whether ``level`` is enough for the asked difficulty. A critical is enough."""
    if level not in _RANK:
        raise ValueError(f"unknown level {level!r}")
    return _RANK[level] >= _RANK[threshold_level(difficulty)]


def threshold_level(difficulty: str) -> str:
    if difficulty not in DIFFICULTIES:
        raise ValueError(f"difficulty must be one of {DIFFICULTIES}")
    return difficulty


def opposed(a_level: str, a_value: int, a_roll: int,
            b_level: str, b_value: int, b_roll: int) -> str:
    """Who wins an opposed roll: ``a``, ``b``, or ``tie``.

    Higher level wins. The same level goes to the higher rating. The same
    rating goes to the lower roll already made.
    """
    if a_level not in _RANK or b_level not in _RANK:
        raise ValueError(f"levels must be one of {LEVELS}")
    if _RANK[a_level] != _RANK[b_level]:
        return "a" if _RANK[a_level] > _RANK[b_level] else "b"
    if int(a_value) != int(b_value):
        return "a" if int(a_value) > int(b_value) else "b"
    if int(a_roll) != int(b_roll):
        return "a" if int(a_roll) < int(b_roll) else "b"
    return "tie"


def damage_bonus(strength: int, size: int, table=None) -> tuple[str, int]:
    """Return ``(damage formula, build)`` from STR + SIZ."""
    total = int(strength) + int(size)
    bands = _DAMAGE_BONUS if table is None else table
    for row in bands:
        lo, hi, formula, build = row[0], row[1], row[2], row[3]
        if int(lo) <= total <= int(hi):
            return str(formula), int(build)
    if total > 444:
        steps = (total - 365) // 80
        return f"{4 + steps}d6", 5 + steps
    return "-2", -2


def temporary_insanity(loss: int, *, threshold: int = 5) -> bool:
    """True when a single Sanity loss calls for an INT roll (temporary insanity).

    Losing 5 or more Sanity from one roll triggers the bout check.
    """
    return int(loss) >= int(threshold)


def indefinite_insanity(day_loss: int, current: int) -> bool:
    """True when day's Sanity loss is at least one fifth of current Sanity.

    Uses integer fifths: ``day_loss * 5 >= current`` when current > 0.
    """
    current = int(current)
    day_loss = int(day_loss)
    if current <= 0:
        return day_loss > 0
    return day_loss * 5 >= current


def skill_tick_check(roll: int, skill: int) -> bool:
    """True when the improvement d100 is strictly over the skill rating."""
    return int(roll) > int(skill)


def skill_tick_gain(die: int) -> int:
    """Points gained after a successful tick (a 1d10 face, clamped 1–10)."""
    return max(1, min(10, int(die)))


def act_order(combatants: list[tuple[str, int]]) -> list[str]:
    """Highest DEX acts first. Ties keep input order among equal DEX."""
    indexed = [(i, cid, int(dex)) for i, (cid, dex) in enumerate(combatants)]
    indexed.sort(key=lambda row: (-row[2], row[0]))
    return [cid for _, cid, _ in indexed]


def defence(attacker_level: str, attacker_value: int, attacker_roll: int,
            defender_level: str, defender_value: int, defender_roll: int,
            *, mode: str = "dodge") -> str:
    """Compare an attack against a dodge or fight-back.

    Returns ``attacker``, ``defender``, or ``tie``. ``mode`` is ``dodge`` or
    ``fight_back`` (same comparison; the Keeper applies the fiction).
    """
    mode = str(mode or "dodge").strip().lower()
    if mode not in DEFENCE_MODES:
        raise ValueError(f"mode must be one of {DEFENCE_MODES}")
    who = opposed(
        attacker_level, attacker_value, attacker_roll,
        defender_level, defender_value, defender_roll,
    )
    if who == "a":
        return "attacker"
    if who == "b":
        return "defender"
    return "tie"


@dataclass(frozen=True)
class PercentileOutcome:
    roll: int
    value: int
    difficulty: str
    level: str
    tens: tuple[int, ...]
    units: int
    hard_div: int = 2
    extreme_div: int = 5
    resolved_success: bool | None = None
    resolved_dc: int | None = None

    @property
    def success(self) -> bool:
        if self.resolved_success is not None:
            return self.resolved_success
        return meets(self.level, self.difficulty)

    @property
    def total(self) -> int:
        return self.roll

    @property
    def dc(self) -> int:
        if self.resolved_dc is not None:
            return self.resolved_dc
        return threshold(self.value, self.difficulty, hard=self.hard_div, extreme=self.extreme_div)

    def to_dict(self) -> dict:
        return {
            "success": self.success,
            "level": self.level,
            "roll": self.roll,
            "total": self.roll,
            "value": self.value,
            "difficulty": self.difficulty,
            "dc": self.dc,
            "natural": self.roll,
            "modifier": 0,
            "margin": self.dc - self.roll,
            "tens": list(self.tens),
            "units": self.units,
        }
