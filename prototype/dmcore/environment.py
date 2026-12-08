"""Environment status: how a place's light level bends Vision and drains Sanity.

Pure rules — given a status and a light tier, compute the Vision modifier and the
per-round Sanity delta. The engine applies them; this module never touches state
(the same boundary as :mod:`dmcore.rules` and :mod:`dmcore.gate`).

The light of a place sits on a *severity ladder*, higher = darker = worse:

    darkness (2)  >  fog (1)  >  dim (0)

A **lit** room is its own case: it imposes no Vision penalty and no drain, but it is
a place the mind can rest — it heals a flat amount of Sanity the moment you step in.

A **lightsource** (a candle, a lantern) *downgrades* the bad statuses by its tier,
floored at ``dim`` — but only when it is *active*: readied in a hand, or burning
in the room beside the player. An open (not tucked) flame counts even before the
player looks; a tucked light waits until it is found. Sitting in the pack does not
count. Light makes a dark place easier to bear and clearer to see; it does **not**
make a dark place *lit* — that is a property of the room, not of your flame. So a
lantern in a lit room is no better than the room itself, and a candle in darkness
only lifts it to fog.
"""
from __future__ import annotations

# The severity ladder (drain/vision axis). ``lit`` is handled separately below.
SEVERITY = {"darkness": 2, "fog": 1, "dim": 0}
_STATUS_BY_SEVERITY = {2: "darkness", 1: "fog", 0: "dim"}

# Base Vision difficulty-class shift a status imposes on perception checks, before
# the player's light is considered.
VISION = {"darkness": 2, "fog": 1, "dim": 0, "lit": 0}

# Base Sanity delta per round a status inflicts, before light. ``lit`` inflicts none
# (it heals on entry instead — see :data:`LIT_ENTRY_HEAL`).
SANITY_PER_ROUND = {"darkness": -2, "fog": -1, "dim": 0, "lit": 0}

# A lit room restores this much Sanity, flat, once when the player enters it.
LIT_ENTRY_HEAL = 1


def known_status(value, world: dict | None = None) -> bool:
    """Whether ``value`` names a recognised environment status."""
    if world is not None:
        from . import world as worlds
        return worlds.known_climate(world, value)
    return str(value or "").strip().lower() in ("darkness", "fog", "dim", "lit")


def tables_from_world(world: dict | None = None):
    """Severity / vision / sanity tables derived from a ruleset ``world`` block."""
    from . import world as worlds
    return worlds.climate_tables(world)


def effective_status(status, light_tier: int, severity: dict | None = None) -> str:
    """The status a place *feels like* once the player's light is folded in.

    ``light_tier`` downgrades the severity by that many steps, floored at ``dim``.
    A ``lit`` room is unaffected by the player's light (it is already the best).
    """
    s = str(status or "").strip().lower()
    if s == "lit":
        return "lit"
    ladder = SEVERITY if severity is None else {str(k): int(v) for k, v in severity.items()}
    by_severity = {value: name for name, value in ladder.items()}
    base = ladder.get(s, 0)
    floor = min(ladder.values()) if ladder else 0
    return by_severity.get(max(floor, base - max(0, int(light_tier or 0))), "dim")


def vision_modifier(status, light_tier: int, severity: dict | None = None,
                    vision: dict | None = None) -> int:
    """How much the place shifts a Vision/perception DC, after the player's light."""
    table = VISION if vision is None else vision
    return int(table.get(effective_status(status, light_tier, severity), 0))


def sanity_per_round(status, light_tier: int, severity: dict | None = None,
                     sanity: dict | None = None) -> int:
    """The Sanity delta the place inflicts each round, after the player's light."""
    table = SANITY_PER_ROUND if sanity is None else sanity
    return int(table.get(effective_status(status, light_tier, severity), 0))


def lit_entry_heal(status, amount: int | None = None) -> int:
    """The flat Sanity heal a place grants on entry (only ``lit`` rooms grant one)."""
    heal = LIT_ENTRY_HEAL if amount is None else int(amount)
    return heal if str(status or "").strip().lower() == "lit" else 0


def light_tier_of_item(item) -> int:
    """The light tier a single item carries (its ``light`` value, or 0 if none)."""
    tier = item.get("light") if isinstance(item, dict) else None
    try:
        return max(0, int(tier))
    except (TypeError, ValueError):
        return 0
