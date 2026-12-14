"""Environment light: how a place's Light bends Vision and drains Sanity (D-018).

Pure rules — given a place's status, its weather, and the active light sources,
compute the Light value, the level it plays at, and that level's Vision and
Sanity effects. The engine applies them; this module never touches state (the
same boundary as :mod:`dmcore.rules` and :mod:`dmcore.gate`).

**Light is additive.** Each status is a Light value — the negated severity:

    lit +1   dim 0   fog -1   darkness -2   pitch -3

A place's Light is its base status plus every weather layer on it (fog over
darkness is -3, pitch black). Weather smothers daylight: under a layer, a lit or
dim base counts as 0, so fog over a lit dock is -1, the same as plain fog.
Sources then add on top:

* each lit source **in the player's hands** adds its value (lantern +2 and a
  candle +1 in the other hand = +3);
* of the lit sources **burning in the room**, only the strongest adds;
* a source in the pack, or put out, adds nothing.

The total names the level: 0 dim, -1 fog, -2 darkness, -3 or less pitch (the
ladder's darkest rung; lower totals play as it). Carried light lifts a place no
higher than ``dim`` — **lit** is a property of the room, not of your flame. So
fog with a lantern is Light 1 and still plays as dim, and a lantern in a lit room
is no better than the room. A lit place (Light +1 or more before sources) imposes
nothing and heals a flat amount of Sanity on entry.
"""
from __future__ import annotations

# The severity ladder (drain/vision axis), darkest last. ``lit`` is its own case.
SEVERITY = {"pitch": 3, "darkness": 2, "fog": 1, "dim": 0}

# Vision difficulty-class shift each level imposes on perception checks.
VISION = {"pitch": 3, "darkness": 2, "fog": 1, "dim": 0, "lit": 0}

# Sanity delta each level inflicts per round. ``lit`` inflicts none (it heals on
# entry instead — see :data:`LIT_ENTRY_HEAL`).
SANITY_PER_ROUND = {"pitch": -3, "darkness": -2, "fog": -1, "dim": 0, "lit": 0}

# Statuses that layer on a place's base light instead of replacing it.
WEATHER = frozenset({"fog"})

# A lit room restores this much Sanity, flat, once when the player enters it.
LIT_ENTRY_HEAL = 1


def known_status(value, world: dict | None = None) -> bool:
    """Whether ``value`` names a recognised environment status."""
    if world is not None:
        from . import world as worlds
        return worlds.known_climate(world, value)
    return str(value or "").strip().lower() in ("pitch", "darkness", "fog", "dim", "lit")


def tables_from_world(world: dict | None = None):
    """Severity / vision / sanity tables derived from a ruleset ``world`` block."""
    from . import world as worlds
    return worlds.climate_tables(world)


def _ladder(severity: dict | None) -> dict:
    return SEVERITY if severity is None else {str(k): int(v) for k, v in severity.items()}


def _norm(status) -> str:
    return str(status or "").strip().lower()


def light_value(status, severity: dict | None = None) -> int | None:
    """A status on the additive Light scale (negated severity; ``lit`` one above
    the brightest rung). ``None`` when the status is unset or unknown."""
    s = _norm(status)
    ladder = _ladder(severity)
    if s == "lit":
        return 1 - (min(ladder.values()) if ladder else 0)
    if s in ladder:
        return -int(ladder[s])
    return None


def place_light(status, weather=(), severity: dict | None = None) -> int:
    """A place's own Light: its base status plus each weather layer on it."""
    total = light_value(status, severity) or 0
    layers = _layers(status, weather)
    if layers:
        total = min(0, total)
    for layer in layers:
        total += min(0, light_value(layer, severity) or 0)
    return total


def _layers(status, weather) -> list[str]:
    """Weather layers that count (fog over a place already authored as fog counts once)."""
    s = _norm(status)
    out = []
    for layer in weather or ():
        w = _norm(layer)
        if w and not (w == s and s in WEATHER):
            out.append(w)
    return out


def source_light(sources) -> int:
    """Light the sources add: every lit held source, plus the strongest lit room one."""
    held = 0
    room = 0
    for src in sources or ():
        value = int(src.get("light") or 0)
        if value <= 0 or src.get("lit") is False:
            continue
        if src.get("held"):
            held += value
        else:
            room = max(room, value)
    return held + room


def level_for(place: int, added: int, severity: dict | None = None) -> str:
    """The level a place plays at: lit stays lit; otherwise the total, capped at dim
    and floored at the ladder's darkest rung."""
    ladder = _ladder(severity)
    if place >= (light_value("lit", ladder) or 1):
        return "lit"
    by_light = {-int(v): name for name, v in ladder.items()}
    floor = min(by_light) if by_light else 0
    top = max(by_light) if by_light else 0
    total = max(floor, min(top, place + max(0, int(added or 0))))
    while total not in by_light and total < top:
        total += 1
    return by_light.get(total, "dim")


def effective_status(status, light_tier: int, severity: dict | None = None,
                     weather=()) -> str:
    """The level a place plays at once ``light_tier`` of source light is added."""
    return level_for(place_light(status, weather, severity), light_tier, severity)


def vision_modifier(status, light_tier: int, severity: dict | None = None,
                    vision: dict | None = None, weather=()) -> int:
    """How much the place shifts a Vision/perception DC, after the player's light."""
    table = VISION if vision is None else vision
    return int(table.get(effective_status(status, light_tier, severity, weather), 0))


def sanity_per_round(status, light_tier: int, severity: dict | None = None,
                     sanity: dict | None = None, weather=()) -> int:
    """The Sanity delta the place inflicts each round, after the player's light."""
    table = SANITY_PER_ROUND if sanity is None else sanity
    return int(table.get(effective_status(status, light_tier, severity, weather), 0))


def lit_entry_heal(status, amount: int | None = None, weather=(),
                   severity: dict | None = None) -> int:
    """The flat Sanity heal a place grants on entry (only a place that is lit)."""
    heal = LIT_ENTRY_HEAL if amount is None else int(amount)
    if _norm(status) != "lit":
        return 0
    return heal if level_for(place_light(status, weather, severity), 0, severity) == "lit" else 0


def light_reading(status, sources: list, severity: dict | None = None, weather=()) -> dict:
    """The place's Light with its parts, for the table and the desk.

    ``sources`` rows are ``{"name", "light", "held", "lit"}``. ``parts`` lists
    what was summed, in order: the base, each weather layer, then each source —
    unlit sources and room sources past the strongest carry a ``note``.
    """
    s = _norm(status)
    ladder = _ladder(severity)
    base = light_value(s, ladder)
    layers = _layers(s, weather)
    parts: list[dict] = []
    if base is not None:
        part = {"label": s, "light": base}
        if layers and base > 0:
            part.update(light=0, note="smothered")
        parts.append(part)
    for layer in layers:
        parts.append({"label": layer, "light": min(0, light_value(layer, ladder) or 0)})
    place = place_light(s, layers, ladder)
    rows = [dict(src) for src in (sources or ()) if int(src.get("light") or 0) > 0]
    strongest_room = max((r for r in rows if not r.get("held") and r.get("lit") is not False),
                         key=lambda r: int(r["light"]), default=None)
    for row in rows:
        part = {"label": str(row.get("name") or "light"), "light": int(row["light"]),
                "held": bool(row.get("held"))}
        if row.get("lit") is False:
            part.update(light=0, note="unlit")
        elif not row.get("held") and row is not strongest_room:
            part.update(light=0, note="outshone")
        parts.append(part)
    added = source_light(rows)
    known = base is not None or bool(layers)
    return {
        "status": s,
        "weather": layers,
        "base": base,
        "place": place if known else None,
        "sources": rows,
        "source": max(rows, key=lambda r: int(r["light"]), default=None),
        "added": added,
        "parts": parts,
        "light": place + added if known else None,
        "level": level_for(place, added, ladder) if known else "",
    }


def light_tier_of_item(item) -> int:
    """The Light a single item adds while burning (0 if none, or put out)."""
    if not isinstance(item, dict) or item.get("lit") is False:
        return 0
    try:
        return max(0, int(item.get("light")))
    except (TypeError, ValueError):
        return 0
