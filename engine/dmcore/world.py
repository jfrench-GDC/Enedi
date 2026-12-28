"""Ruleset world catalog: climates, surfaces, clock types, trigger kinds, ops.

Pure data + normalisation. The engine and Studio read a merged ``world`` block
from the ruleset profile; overlays may replace or extend the defaults.
"""
from __future__ import annotations

import copy
from typing import Any

# ---------------------------------------------------------------------------
# Defaults (Dicebound / gothic horror seed — other rulesets overlay)
# ---------------------------------------------------------------------------

_DEFAULT_CLIMATES = {
    "lit": {
        "label": "Lit",
        "severity": -1,
        "vision": 0,
        "sanity": 0,
        "entry_heal": 1,
    },
    "dim": {"label": "Dim", "severity": 0, "vision": 0, "sanity": 0, "entry_heal": 0},
    "fog": {"label": "Fog", "severity": 1, "vision": 1, "sanity": -1, "entry_heal": 0,
            "weather": True},
    "darkness": {
        "label": "Darkness",
        "severity": 2,
        "vision": 2,
        "sanity": -2,
        "entry_heal": 0,
    },
    "pitch": {"label": "Pitch black", "severity": 3, "vision": 3, "sanity": -3, "entry_heal": 0},
}

_DEFAULT_SURFACES = ["wood", "stone", "gravel", "leaves", "mud"]

# Named conditions a play, a beat or a weak point can put on someone. The engine accepts any
# name; this list is what the builder offers in its dropdowns.
_DEFAULT_STATUSES = ["Bleeding", "Confused", "Frenzied", "Knocked Down", "Exposed", "Hunted"]

# Labels a check or a blow can carry, and that a foe can resist or be weak to (what the
# builder calls "tags"). The engine matches them by name; this list is what the builder offers
# in its dropdowns.
_DEFAULT_DAMAGE_TAGS = [
    "cut", "pierce", "blunt", "smash", "throw", "puzzle", "perception", "fire", "cold",
    "poison", "holy", "psychic",
]

_DEFAULT_UNLOCK = ["start", "read", "talk", "learn", "examine", "take", "arrive"]

_DEFAULT_NPC_LINES = [
    "ask",
    "stay",
    "plea_success",
    "plea_fail",
    "knife_resolve",
    "knife_force",
    "knife_force_fail",
    "knife_hold",
    "knife_fail",
]

_DEFAULT_TRIGGER_KINDS = {
    "place_round": {"label": "Place round", "params": []},
    "combat_round": {"label": "Combat round", "params": []},
    "world_round": {"label": "World round", "params": []},
    "status_tick": {"label": "Status tick", "params": ["status"]},
    "item_use": {"label": "Item used", "params": ["ability"]},
    "move": {"label": "Moved", "params": ["from", "to", "arrive", "leave"]},
    "attack": {"label": "Attack", "params": ["role"]},
    "attack_count": {"label": "Attack count", "params": ["role", "n", "compare"]},
    "stat_below": {"label": "Stat below", "params": ["stat", "value", "who"]},
    "stat_above": {"label": "Stat above", "params": ["stat", "value", "who"]},
    "stat_equals": {"label": "Stat equals", "params": ["stat", "value", "who"]},
    "event": {"label": "Named event", "params": ["event"]},
    "manual": {"label": "Manual", "params": []},
    "threat": {"label": "Threat live", "params": []},
}

_DEFAULT_CLOCK_TYPES = {
    "place": {
        "label": "Place",
        "attach": ["place"],
        "default_when": {"kind": "place_round"},
    },
    "battle": {
        "label": "Battle",
        "attach": ["enemy"],
        "default_when": {"kind": "combat_round"},
    },
    "narrative": {
        "label": "Narrative",
        "attach": ["world", "place", "npc", "pc"],
        "default_when": {"kind": "event"},
    },
    "status": {
        "label": "Status",
        "attach": ["pc", "enemy", "npc"],
        "default_when": {"kind": "status_tick"},
    },
    "item": {
        "label": "Item",
        "attach": ["item"],
        "default_when": {"kind": "item_use"},
    },
}

_DEFAULT_CLOCK_OPS = {
    "note": {"label": "Note", "params": ["text"]},
    "cast_off": {"label": "Cast off", "params": []},
    "close_in": {"label": "Close in", "params": []},
    "draw": {"label": "Draw encounter", "params": ["encounter"]},
    "wake": {"label": "Wake encounter", "params": []},
    "climate": {"label": "Set climate", "params": ["climate"]},
    "status": {"label": "Apply status", "params": ["status", "rounds"]},
    "break_item": {"label": "Break item", "params": ["text"]},
    "unlock_ability": {"label": "Unlock ability", "params": ["ability"]},
    "emit_event": {"label": "Emit event", "params": ["event"]},
    "effect": {"label": "Run effects", "params": ["effect"]},
}


def empty_world() -> dict[str, Any]:
    """A full default world catalog (deep copy)."""
    return {
        "climates": copy.deepcopy(_DEFAULT_CLIMATES),
        "surfaces": list(_DEFAULT_SURFACES),
        "statuses": list(_DEFAULT_STATUSES),
        "damage_tags": list(_DEFAULT_DAMAGE_TAGS),
        "unlock_triggers": list(_DEFAULT_UNLOCK),
        "npc_line_keys": list(_DEFAULT_NPC_LINES),
        "trigger_kinds": copy.deepcopy(_DEFAULT_TRIGGER_KINDS),
        "clock_types": copy.deepcopy(_DEFAULT_CLOCK_TYPES),
        "clock_ops": copy.deepcopy(_DEFAULT_CLOCK_OPS),
    }


def _slug(value: Any, *, fallback: str = "") -> str:
    text = str(value or "").strip().lower().replace(" ", "-")
    cleaned = "".join(ch for ch in text if ch.isalnum() or ch in "-_")
    return cleaned[:40] or fallback


def _normalize_params(raw) -> list[str]:
    if not isinstance(raw, list):
        return []
    out = []
    for item in raw:
        name = str(item or "").strip()
        if name and name not in out:
            out.append(name[:32])
    return out[:16]


def _normalize_climate_row(key: str, raw: Any) -> dict[str, Any]:
    row = raw if isinstance(raw, dict) else {}
    try:
        severity = int(row.get("severity", 0) or 0)
    except (TypeError, ValueError):
        severity = 0
    try:
        vision = int(row.get("vision", 0) or 0)
    except (TypeError, ValueError):
        vision = 0
    try:
        sanity = int(row.get("sanity", 0) or 0)
    except (TypeError, ValueError):
        sanity = 0
    try:
        entry_heal = int(row.get("entry_heal", 0) or 0)
    except (TypeError, ValueError):
        entry_heal = 0
    label = str(row.get("label") or key).strip()[:40] or key
    out = {
        "label": label,
        "severity": severity,
        "vision": vision,
        "sanity": sanity,
        "entry_heal": max(0, entry_heal),
    }
    if row.get("weather"):
        out["weather"] = True
    return out


def _normalize_labeled_map(raw: Any, *, default: dict, param_key: str = "params") -> dict:
    base = copy.deepcopy(default)
    if not isinstance(raw, dict):
        return base
    for key, value in raw.items():
        kid = _slug(key, fallback="")
        if not kid:
            continue
        row = value if isinstance(value, dict) else {}
        prior = base.get(kid) or {}
        label = str(row.get("label") or prior.get("label") or kid).strip()[:40] or kid
        entry = {"label": label, param_key: _normalize_params(row.get(param_key, prior.get(param_key)))}
        if "attach" in row or "attach" in prior:
            attach = row.get("attach", prior.get("attach") or [])
            entry["attach"] = [
                str(a).strip()[:24]
                for a in (attach if isinstance(attach, list) else [])
                if str(a).strip()
            ][:12]
        if "default_when" in row or "default_when" in prior:
            when = row.get("default_when", prior.get("default_when"))
            if isinstance(when, dict) and when.get("kind"):
                entry["default_when"] = dict(when)
        base[kid] = entry
    return base


def normalize_world(raw: Any = None) -> dict[str, Any]:
    """Merge ``raw`` onto defaults and return a clean world catalog."""
    out = empty_world()
    if not isinstance(raw, dict):
        return out

    if isinstance(raw.get("climates"), dict) and raw["climates"]:
        climates = {}
        for key, value in raw["climates"].items():
            kid = _slug(key, fallback="")
            if not kid:
                continue
            climates[kid] = _normalize_climate_row(kid, value)
        if climates:
            out["climates"] = climates

    if isinstance(raw.get("surfaces"), list):
        surfaces = []
        for item in raw["surfaces"]:
            name = str(item or "").strip().lower()[:24]
            if name and name not in surfaces:
                surfaces.append(name)
        if surfaces:
            out["surfaces"] = surfaces

    if isinstance(raw.get("statuses"), list):
        statuses = []
        for item in raw["statuses"]:
            name = str(item or "").strip()[:32]
            if name and name.lower() not in [seen.lower() for seen in statuses]:
                statuses.append(name)
        if statuses:
            out["statuses"] = statuses[:40]

    if isinstance(raw.get("damage_tags"), list):
        tags = []
        for item in raw["damage_tags"]:
            name = str(item or "").strip().lower().replace(" ", "_")[:24]
            if name and name not in tags:
                tags.append(name)
        if tags:
            out["damage_tags"] = tags[:30]

    if isinstance(raw.get("unlock_triggers"), list):
        unlocks = []
        for item in raw["unlock_triggers"]:
            name = str(item or "").strip().lower()[:24]
            if name and name not in unlocks:
                unlocks.append(name)
        if unlocks:
            out["unlock_triggers"] = unlocks

    if isinstance(raw.get("npc_line_keys"), list):
        lines = []
        for item in raw["npc_line_keys"]:
            name = str(item or "").strip()[:40]
            if name and name not in lines:
                lines.append(name)
        if lines:
            out["npc_line_keys"] = lines

    out["trigger_kinds"] = _normalize_labeled_map(
        raw.get("trigger_kinds"), default=_DEFAULT_TRIGGER_KINDS
    )
    out["clock_types"] = _normalize_labeled_map(
        raw.get("clock_types"), default=_DEFAULT_CLOCK_TYPES
    )
    out["clock_ops"] = _normalize_labeled_map(
        raw.get("clock_ops"), default=_DEFAULT_CLOCK_OPS
    )
    places = _normalize_places(raw.get("places"))
    if places:
        _attach_connections(places, raw.get("connections"))
        out["places"] = places
    conditions = _normalize_conditions(raw.get("conditions"))
    if conditions:
        out["conditions"] = conditions
    clocks = _normalize_clocks(raw.get("clocks"))
    if clocks:
        out["clocks"] = clocks
    tables = _normalize_tables(raw.get("tables"))
    if tables:
        out["tables"] = tables
    return out


def _normalize_places(raw: Any) -> dict[str, dict]:
    if not isinstance(raw, dict):
        return {}
    places: dict[str, dict] = {}
    for key, row in raw.items():
        if not isinstance(row, dict):
            continue
        ident = _slug(row.get("id") or key, fallback="")
        if not ident:
            continue
        place: dict[str, Any] = {"name": str(row.get("name") or ident).strip()[:80] or ident}
        climate = _slug(row.get("climate"), fallback="")
        if climate:
            place["climate"] = climate
        links = _connection_rows(row.get("connections"))
        if links:
            place["connections"] = links
        if isinstance(row.get("enter"), list) and row["enter"]:
            place["enter"] = copy.deepcopy(row["enter"])
        if isinstance(row.get("holds"), dict) and row["holds"]:
            place["holds"] = copy.deepcopy(row["holds"])
        places[ident] = place
        if len(places) >= 40:
            break
    return places


# What a way asks, costs and rolls. The Rust core reads and checks these.
_WAY_KEYS = ("label", "needs", "cost", "boost", "check", "gives", "success", "failure", "says")


def _connection_rows(raw: Any) -> list[dict]:
    links = []
    for edge in raw or []:
        if isinstance(edge, str):
            dest = _slug(edge, fallback="")
            edge = {"to": dest} if dest else None
        if not isinstance(edge, dict):
            continue
        dest = _slug(edge.get("to"), fallback="")
        if not dest:
            continue
        link = {"to": dest}
        if edge.get("directed"):
            link["directed"] = True
        link.update({key: copy.deepcopy(edge[key]) for key in _WAY_KEYS if edge.get(key)})
        if not any(seen["to"] == dest for seen in links):
            links.append(link)
        if len(links) >= 12:
            break
    return links


def _attach_connections(places: dict, raw: Any) -> None:
    for edge in raw or []:
        if not isinstance(edge, dict):
            continue
        origin = _slug(edge.get("from") or edge.get("place"), fallback="")
        dest = _slug(edge.get("to"), fallback="")
        if not origin or not dest or origin not in places:
            continue
        links = places[origin].setdefault("connections", [])
        if any(link.get("to") == dest for link in links):
            continue
        link = {"to": dest}
        if edge.get("directed"):
            link["directed"] = True
        links.append(link)


def _normalize_conditions(raw: Any) -> dict[str, dict]:
    if not isinstance(raw, dict):
        return {}
    conditions = {}
    for key, row in raw.items():
        if not isinstance(row, dict):
            continue
        ident = _slug(row.get("id") or key, fallback="")
        if not ident:
            continue
        item: dict[str, Any] = {"label": str(row.get("label") or ident).strip()[:40] or ident}
        modifier = row.get("modifier")
        if isinstance(modifier, int) and not isinstance(modifier, bool):
            item["modifier"] = modifier
        conditions[ident] = item
        if len(conditions) >= 40:
            break
    return conditions


def _normalize_clocks(raw: Any) -> dict[str, dict]:
    if not isinstance(raw, dict):
        return {}
    clocks = {}
    for key, row in raw.items():
        if not isinstance(row, dict):
            continue
        ident = _slug(row.get("id") or key, fallback="")
        if not ident:
            continue
        initial = row.get("initial")
        maximum = row.get("max")
        item: dict[str, Any] = {"label": str(row.get("label") or ident).strip()[:40] or ident}
        if isinstance(initial, int) and not isinstance(initial, bool):
            item["initial"] = initial
        if isinstance(maximum, int) and not isinstance(maximum, bool):
            item["max"] = maximum
        clocks[ident] = item
        if len(clocks) >= 40:
            break
    return clocks


def _normalize_tables(raw: Any) -> list[dict]:
    rows = list(raw.values()) if isinstance(raw, dict) else raw if isinstance(raw, list) else []
    tables = []
    for table in rows:
        if not isinstance(table, dict):
            continue
        ident = _slug(table.get("id") or table.get("name"), fallback="") or "table"
        item: dict[str, Any] = {"id": ident, "rows": []}
        for key in ("min", "max"):
            amount = table.get(key)
            if isinstance(amount, int) and not isinstance(amount, bool):
                item[key] = amount
        for row in table.get("rows") or []:
            if not isinstance(row, dict) or len(item["rows"]) >= 40:
                continue
            band: dict[str, Any] = {}
            name = str(row.get("name") or row.get("result") or "").strip()
            if name:
                band["name"] = name[:40]
            for key in ("min", "max"):
                amount = row.get(key)
                if isinstance(amount, int) and not isinstance(amount, bool):
                    band[key] = amount
            consumer = str(row.get("consumer") or row.get("output") or "").strip()
            if consumer:
                band["consumer"] = consumer[:64]
            if band:
                item["rows"].append(band)
        tables.append(item)
        if len(tables) >= 20:
            break
    return tables


def check_tables(world: dict | None) -> None:
    """A saved table covers its range once. A gap or an overlap is refused."""
    from .page_checks import coverage_messages

    if not isinstance(world, dict):
        return
    tables = world.get("tables") or []
    if isinstance(tables, dict):
        tables = list(tables.values())
    for table in tables:
        if not isinstance(table, dict):
            continue
        low, high = table.get("min"), table.get("max")
        if isinstance(low, bool) or isinstance(high, bool) or not isinstance(low, int) or not isinstance(high, int):
            continue
        bands = []
        for row in table.get("rows") or []:
            if not isinstance(row, dict):
                raise ValueError("every band needs a range")
            start, end = row.get("min"), row.get("max")
            if isinstance(start, bool) or isinstance(end, bool) or not isinstance(start, int) or not isinstance(end, int):
                raise ValueError("every band needs a range")
            bands.append(row)
        for _suffix, message in coverage_messages(bands, low, high):
            raise ValueError(message)


def climate_tables(world: dict | None = None) -> tuple[dict, dict, dict, dict]:
    """Severity / vision / sanity / entry-heal tables from a world catalog.

    Returns ``(severity, vision, sanity_per_round, entry_heal)``. Severity omits
    ``lit`` (handled as its own case by :mod:`dmcore.environment`).
    """
    catalog = normalize_world(world)
    severity: dict[str, int] = {}
    vision: dict[str, int] = {}
    sanity: dict[str, int] = {}
    entry: dict[str, int] = {}
    for key, row in (catalog.get("climates") or {}).items():
        kid = str(key)
        sev = int(row.get("severity", 0) or 0)
        if kid != "lit" and sev >= 0:
            severity[kid] = sev
        vision[kid] = int(row.get("vision", 0) or 0)
        sanity[kid] = int(row.get("sanity", 0) or 0)
        entry[kid] = int(row.get("entry_heal", 0) or 0)
    if not severity:
        severity = {"darkness": 2, "fog": 1, "dim": 0}
    if "lit" not in vision:
        vision["lit"] = 0
    return severity, vision, sanity, entry


def weather_climates(world: dict | None = None) -> frozenset:
    """Climate ids that layer on a place's base light instead of replacing it."""
    catalog = normalize_world(world)
    return frozenset(str(k) for k, row in (catalog.get("climates") or {}).items()
                     if isinstance(row, dict) and row.get("weather"))


def known_climate(world: dict | None, value: Any) -> bool:
    catalog = normalize_world(world)
    return str(value or "").strip().lower() in (catalog.get("climates") or {})


def dicebound_world() -> dict[str, Any]:
    """Explicit Dicebound seed (same as defaults today)."""
    return empty_world()
