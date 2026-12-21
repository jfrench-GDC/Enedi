"""The situational D20 gate (decision D-013; the design of open question O-019).

The dicebound *economy* decides **what you may attempt**: you spend attribute-dice
(Brawn / Finesse / Vision / Resolve) from your rolled pool to play a card. This layer
decides **how it goes**: a single D20, *modified by the situation*, resolves the
attempt into ``crit`` / ``success`` / ``partial`` / ``fail``.

The difficulty is **derived, not static**. The effective difficulty class is::

    effective_dc = base
                 + environment   (fog, smoke, low light make a perception harder)
                 + target        (a solid door; an enemy that resists cut)
                 - choice        (the action you poured dice into; or per-point)

A modifier is looked up by the gate's *tag* (the action's "kind": ``cut``, ``pry``,
``perception`` …) or, failing that, its *ability* (the attribute, e.g. ``Vision``). So
one small table expresses both "fog hampers Vision" and "this enemy resists cut".

Everything is optional and additive, so a gate with no modifiers reduces to the old
flat ``1d20``-vs-``dc`` — which is why this stays fork-robust to the open questions:
the economy (together-vs-separate, O-018) and the gate's exact shape (O-019) can both
be decided later without rewriting this layer.
"""
from __future__ import annotations

from dataclasses import dataclass, field

# The near-miss band width used when a gate asks for ``partial: true`` without a number.
PARTIAL_DEFAULT = 3
# A modified total at or above this, or a natural 20, is a critical success (D-016).
CRIT_AT = 20
# Pouring points past an ability's requirement adds this much to the d20, and no more.
EXCESS_CAP = 3


def modifier_for(table, *keys) -> int:
    """Additive lookup: the first key found in ``table`` wins; missing keys add 0.

    ``table`` is a ``{key: int}`` of situational modifiers. We try each key in order
    (tag first, then ability) and return the first hit. This is what lets a single
    location/target table shift *many* different gates — each by its own tag.
    """
    if not table:
        return 0
    for k in keys:
        if k and k in table:
            return int(table[k])
    return 0


@dataclass(frozen=True)
class Gate:
    """A single situational D20 check, fully described by its modifiers.

    ``base``        the action's own difficulty (from ``check.dc``).
    ``ability``     the attribute the d20 is *skilled* by (its proficiency bonus).
    ``tag``         the action's "kind" — the join key for environment/target tables.
    ``environment`` the location's ``modifies`` table (fog, smoke, …).
    ``target``      the thing acted on, folded to {tag: net modifier}
                    (resist is +DC, vuln is -DC, raw ``modifies`` is +DC).
    ``choice``      a flat DC shift the action itself carries (``check.choice``).
    ``per_point``   DC reduction *per point of ``ability`` spent* on this attempt.
    ``spent``       how many points of ``ability`` this attempt paid.
    ``proficiency`` the actor's d20 bonus for ``ability`` (derived from face totals).
    ``partial``     near-miss band width (0 = no partial tier).
    ``excess``      bonus added to the d20 for points spent *above* the requirement,
                    already capped (D-016). Separate from ``per_point``, which still
                    lowers the DC when an ability asks for it.
    ``crit_at``     modified total at which the attempt crits. A natural 20 also crits.
    """
    base: int
    ability: str = ""
    tag: str = ""
    environment: dict = field(default_factory=dict)
    target: dict = field(default_factory=dict)
    choice: int = 0
    per_point: int = 0
    proficiency: int = 0
    partial: int = 0
    spent: int = 0
    excess: int = 0
    omen: int = 0
    crit_at: int = CRIT_AT

    @property
    def env_mod(self) -> int:
        """How much the *situation* shifts the difficulty (fog, smoke, low light…)."""
        return modifier_for(self.environment, self.tag, self.ability)

    @property
    def target_mod(self) -> int:
        """How much the *target* shifts the difficulty (resist +, vuln −)."""
        return modifier_for(self.target, self.tag, self.ability)

    @property
    def spent_mod(self) -> int:
        """How much *pouring dice in* shifts the difficulty (spend more, better odds)."""
        return -self.per_point * self.spent

    @property
    def effective_dc(self) -> int:
        """The DC the d20 is resolved against, after every modifier. Floor of 1."""
        return max(1, self.base + self.env_mod + self.target_mod - self.choice + self.spent_mod)

    def resolve(self, natural: int) -> "GateOutcome":
        """Resolve a raw d20 ``natural`` (1..20) against this gate.

        Resistance and the room shift the DC (the hit threshold). They do not
        change the damage. A natural 20, or a modified total at ``crit_at``,
        is a critical success even when it also clears the DC.
        """
        total = natural + self.proficiency + self.excess - self.omen
        dc = self.effective_dc
        low = dc - self.partial
        if natural == 20 or total >= self.crit_at:
            outcome = "crit"
        elif self.partial and low <= total < dc:
            outcome = "partial"
        elif total >= dc:
            outcome = "success"
        else:
            outcome = "fail"
        return GateOutcome(
            outcome=outcome, natural=natural, total=total, dc=dc,
            env_mod=self.env_mod, target_mod=self.target_mod,
            choice=self.choice, spent_mod=self.spent_mod,
            proficiency=self.proficiency, excess=self.excess, omen=self.omen, base=self.base,
            tag=self.tag, ability=self.ability,
        )

    def breakdown(self, natural: int, resolved: "GateOutcome | None" = None) -> dict:
        """A human-readable record of *why* the gate came out as it did, for the GM."""
        o = resolved if resolved is not None else self.resolve(natural)
        return {
            "tag": self.tag or None,
            "ability": self.ability or None,
            "base_dc": self.base,
            "env_mod": o.env_mod,
            "target_mod": o.target_mod,
            "choice": o.choice,
            "spent_mod": o.spent_mod,
            "effective_dc": o.dc,
            "d20": o.natural,
            "proficiency": o.proficiency,
            "excess": o.excess,
            "omen": self.omen,
            "partial": self.partial,
            "total": o.total,
            "crit_at": self.crit_at,
            "outcome": o.outcome,
        }


@dataclass(frozen=True)
class GateOutcome:
    """The result of a gate resolution, with enough context to narrate it."""
    outcome: str  # "crit" | "success" | "partial" | "fail"
    natural: int
    total: int
    dc: int
    env_mod: int
    target_mod: int
    choice: int
    spent_mod: int
    proficiency: int
    excess: int
    omen: int
    base: int
    tag: str
    ability: str

    @property
    def success(self) -> bool:
        """Whether the attempt achieved *something* (success or a partial success)."""
        return self.outcome in ("success", "partial")
