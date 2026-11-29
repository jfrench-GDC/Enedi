"""Dice: pure, validated, seedable.

A roll is a parsed formula evaluated against an optional seedable RNG, so the
same seed reproduces the same roll. Determinism is what makes combat and
save/resume *testable* — the acceptance tests in ``tests/`` rely on it.
"""
from __future__ import annotations

import random
import re
from dataclasses import dataclass

# d20, 1d20, 3d6, 2d6+3, 1d8-1, 4d6kh3 (keep-highest), 4d6kl2 (keep-lowest)
# The modifier captures its own sign; kh/kl may attach without a leading space.
_DICE_RE = re.compile(
    r"""^
    (?P<count>\d*)d(?P<sides>\d+)
    (?P<mod>[+-]?\d+)?            # optional signed modifier
    (?:\s*kh\s*(?P<kh>\d+))?      # keep highest N
    (?:\s*kl\s*(?P<kl>\d+))?      # keep lowest N
    \s*$
    """,
    re.IGNORECASE | re.VERBOSE,
)


class DiceError(ValueError):
    """Raised for a malformed or impossible dice formula."""


@dataclass(frozen=True)
class Roll:
    """The outcome of a roll: the dice faces, any modifier, and the total."""

    formula: str
    dice: tuple[int, ...]
    modifier: int = 0
    kept: tuple[int, ...] = ()  # the dice that counted (after kh/kl), if any

    @property
    def natural(self) -> int:
        """Sum of the dice that counted (excludes the modifier)."""
        return sum(self.kept or self.dice)

    @property
    def total(self) -> int:
        return self.natural + self.modifier

    def to_dict(self) -> dict:
        return {
            "formula": self.formula,
            "dice": list(self.dice),
            "modifier": self.modifier,
            "kept": list(self.kept),
            "natural": self.natural,
            "total": self.total,
        }


def parse_formula(formula: str) -> dict:
    """Parse ``formula`` into its components. Raises :class:`DiceError` if malformed."""
    m = _DICE_RE.match(formula or "")
    if not m:
        raise DiceError(f"Malformed dice formula: {formula!r}")
    d = m.groupdict()
    count = int(d["count"]) if d["count"] else 1
    sides = int(d["sides"])
    mod = int(d["mod"]) if d["mod"] is not None else 0
    kh = int(d["kh"]) if d["kh"] is not None else 0
    kl = int(d["kl"]) if d["kl"] is not None else 0
    if sides < 1:
        raise DiceError("Dice must have at least 1 side")
    if count < 1:
        raise DiceError("Must roll at least 1 die")
    if kh and kl:
        raise DiceError("Specify only one of kh (keep-highest) or kl (keep-lowest)")
    if kh and kh > count:
        raise DiceError(f"kh {kh} exceeds the number of dice ({count})")
    if kl and kl > count:
        raise DiceError(f"kl {kl} exceeds the number of dice ({count})")
    return {"count": count, "sides": sides, "mod": mod, "kh": kh, "kl": kl}


def roll_formula(formula: str, rng: "random.Random | None" = None) -> Roll:
    """Roll ``formula``. Pass a seeded ``random.Random`` for reproducible results."""
    if rng is None:
        rng = random.Random()
    spec = parse_formula(formula)
    faces = tuple(rng.randint(1, spec["sides"]) for _ in range(spec["count"]))
    kept = faces
    if spec["kh"]:
        kept = tuple(sorted(faces, reverse=True)[: spec["kh"]])
    elif spec["kl"]:
        kept = tuple(sorted(faces)[: spec["kl"]])
    return Roll(formula=formula, dice=faces, modifier=spec["mod"], kept=kept)


class Roller:
    """A named, optionally-seeded RNG so a whole session can be replayed."""

    def __init__(self, seed: "int | None" = None) -> None:
        self.seed = seed
        self._rng = random.Random(seed)
        self._history: list[Roll] = []

    def roll(self, formula: str) -> Roll:
        r = roll_formula(formula, self._rng)
        self._history.append(r)
        return r

    @property
    def history(self) -> list[Roll]:
        return list(self._history)
