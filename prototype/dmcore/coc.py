"""Percentile resolution for a Call of Cthulhu–style ruleset.

This is our own statement of the dice procedure, so a scenario can select it.
It does not include the published rulebook, its examples, or its adventure.

A skill or characteristic is a percentage. Roll 1–100. Equal to or under the
rating is a regular success, equal to or under half is hard, equal to or under
one fifth is extreme. 01 is a critical success. 00 is always a fumble; 96–00
is a fumble when the rating is under 50.

A bonus die rolls an extra tens digit and keeps the lower one. A penalty die
keeps the higher one. One bonus and one penalty cancel.
"""
from __future__ import annotations

from dataclasses import dataclass

LEVELS = ("fumble", "fail", "regular", "hard", "extreme", "critical")
_RANK = {name: i for i, name in enumerate(LEVELS)}
DIFFICULTIES = ("regular", "hard", "extreme")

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

    @property
    def success(self) -> bool:
        return meets(self.level, self.difficulty)

    @property
    def total(self) -> int:
        return self.roll

    @property
    def dc(self) -> int:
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
