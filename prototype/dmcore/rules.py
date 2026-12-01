"""Ember-Lite: a deliberately small, *original* ruleset.

NOT D&D. The first slice avoids D&D/licensing questions (decision D-006) by using
a minimal original system. Rules are **pure functions**: given a roll and a
threshold, compute an outcome. They never touch state — mutating the world is the
engine's job, and it is the *only* place that does so.

Scope is intentionally tiny (the concept: "the smallest rules scope that permits a
satisfying session"). It can be extended, but the prototype must not depend on a
full system.
"""
from __future__ import annotations

from dataclasses import dataclass

# Ability-check difficulty classes.
DC_EASY = 10
DC_MEDIUM = 15
DC_HARD = 20

# Critical / fumble on a natural d20.
CRIT_NATURAL = 20
FUMBLE_NATURAL = 1

# Default starting character kit, so a session can run with no authoring.
DEFAULT_ABILITIES = ["STR", "DEX", "WIS", "INT", "CHA"]


@dataclass(frozen=True)
class CheckOutcome:
    success: bool
    natural: int  # the d20
    modifier: int
    dc: int

    @property
    def total(self) -> int:
        return self.natural + self.modifier

    @property
    def margin(self) -> int:
        """How far over (or under) the threshold — useful for a narrative."""
        return self.total - self.dc

    def to_dict(self) -> dict:
        return {
            "success": self.success,
            "natural": self.natural,
            "modifier": self.modifier,
            "total": self.total,
            "dc": self.dc,
            "margin": self.margin,
        }


@dataclass(frozen=True)
class AttackOutcome:
    natural: int
    to_hit: int
    ac: int
    hit: bool
    critical: bool
    fumble: bool
    damage: int
    damage_formula: "str | None"

    @property
    def total(self) -> int:
        return self.natural + self.to_hit

    def to_dict(self) -> dict:
        return {
            "natural": self.natural,
            "to_hit": self.to_hit,
            "total": self.total,
            "ac": self.ac,
            "hit": self.hit,
            "critical": self.critical,
            "fumble": self.fumble,
            "damage": self.damage,
            "damage_formula": self.damage_formula,
        }


def resolve_check(natural: int, modifier: int, dc: int) -> CheckOutcome:
    """A d20 + modifier meets a difficulty class."""
    return CheckOutcome(success=(natural + modifier >= dc), natural=natural, modifier=modifier, dc=dc)


def resolve_attack(
    natural: int,
    to_hit: int,
    ac: int,
    damage_total: int = 0,
    damage_formula: "str | None" = None,
    *,
    crit_on: int | None = None,
    fumble_on: int | None = None,
    crit_multiplier: int | None = None,
) -> AttackOutcome:
    """Resolve an attack.

    A natural 20 always hits (critical, damage doubled). A natural 1 always misses
    (a fumble). Otherwise it hits when total >= AC. ``damage_total`` is the already-
    rolled damage (computed by the engine via the session's RNG); rules stay pure
    and never roll dice themselves.
    """
    total = natural + to_hit
    critical = natural == (CRIT_NATURAL if crit_on is None else int(crit_on))
    fumble = natural == (FUMBLE_NATURAL if fumble_on is None else int(fumble_on))
    if critical:
        hit = True
    elif fumble:
        hit = False
    else:
        hit = total >= ac
    multiplier = 2 if crit_multiplier is None else int(crit_multiplier)
    damage = damage_total * (multiplier if critical else 1) if hit else 0
    return AttackOutcome(
        natural=natural,
        to_hit=to_hit,
        ac=ac,
        hit=hit,
        critical=critical,
        fumble=fumble,
        damage=damage,
        damage_formula=damage_formula,
    )
