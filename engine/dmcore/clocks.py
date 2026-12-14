"""Entity-attached clocks: triggers, schedule/progress advance, chance gates.

The engine owns campaign state; this module decides whether a clock matches an
event context and how to bump schedule/progress counters. Ops stay in the engine.
"""
from __future__ import annotations

import copy
from typing import Any


def legacy_place_clocks(raw) -> list[dict]:
    """Map old place ``clock: [{after_round, do, ...}]`` to one schedule clock."""
    if not isinstance(raw, list) or not raw:
        return []
    # Already new-shaped if first row has type/shape/beats.
    first = raw[0] if isinstance(raw[0], dict) else {}
    if first.get("beats") is not None or first.get("shape") in ("schedule", "progress"):
        return [dict(row) for row in raw if isinstance(row, dict)]
    beats = []
    for row in raw:
        if not isinstance(row, dict):
            continue
        after = row.get("after_round", row.get("after", 0))
        try:
            after_n = int(after or 0)
        except (TypeError, ValueError):
            after_n = 0
        beat = {
            "after": after_n,
            "op": str(row.get("do") or row.get("op") or "note").strip() or "note",
            "text": str(row.get("text") or "").strip(),
        }
        if row.get("encounter"):
            beat["encounter"] = str(row.get("encounter") or "").strip()
        if row.get("climate"):
            beat["climate"] = str(row.get("climate") or "").strip()
        if row.get("stinger") or row.get("sfx"):
            beat["stinger"] = str(row.get("stinger") or row.get("sfx") or "").strip()
        if row.get("chance") is not None:
            beat["chance"] = row.get("chance")
        if row.get("chance_die"):
            beat["chance_die"] = row.get("chance_die")
        if row.get("chance_on") is not None:
            beat["chance_on"] = row.get("chance_on")
        if row.get("miss_text"):
            beat["miss_text"] = str(row.get("miss_text") or "")
        if isinstance(row.get("effect"), dict):
            beat["effect"] = dict(row["effect"])
        beats.append(beat)
    if not beats:
        return []
    return [{
        "id": "place-schedule",
        "type": "place",
        "shape": "schedule",
        "label": "Place clock",
        "when": {"kind": "place_round"},
        "visibility": "gm",
        "beats": beats,
    }]


def entity_clocks(ent_data: dict | None) -> list[dict]:
    """Clocks on an entity, migrating legacy ``clock`` lists when needed."""
    data = ent_data if isinstance(ent_data, dict) else {}
    raw = data.get("clocks")
    if isinstance(raw, list) and raw:
        return [dict(row) for row in raw if isinstance(row, dict)]
    legacy = data.get("clock")
    return legacy_place_clocks(legacy)


def _as_dict(value) -> dict:
    return dict(value) if isinstance(value, dict) else {}


def match_trigger(when: Any, ctx: dict) -> bool:
    """Whether ``when`` matches the event context ``ctx``.

    ``ctx`` always carries ``kind``. Optional fields depend on the kind
    (``status``, ``from``, ``to``, ``stat``, ``value``, ``n``, ``event``, …).
    """
    if when is None:
        return True
    if isinstance(when, dict) and "all" in when:
        rows = when.get("all") or []
        return all(match_trigger(row, ctx) for row in rows if row is not None)
    if isinstance(when, dict) and "any" in when:
        rows = when.get("any") or []
        return any(match_trigger(row, ctx) for row in rows if row is not None)
    cond = _as_dict(when)
    kind = str(cond.get("kind") or "").strip().lower()
    event_kind = str(ctx.get("kind") or "").strip().lower()
    if not kind:
        return True
    if kind == "event":
        want = str(cond.get("event") or "").strip()
        got = str(ctx.get("event") or ctx.get("id") or "").strip()
        return event_kind == "event" and (not want or want == got)
    if kind != event_kind:
        # threat is a soft flag some clocks use as while/unless
        if kind == "threat":
            return bool(ctx.get("threat"))
        return False
    if kind == "status_tick":
        want = str(cond.get("status") or "").strip().lower()
        got = str(ctx.get("status") or "").strip().lower()
        return not want or want == got
    if kind == "item_use":
        want = str(cond.get("ability") or "").strip().lower()
        got = str(ctx.get("ability") or "").strip().lower()
        return not want or want == got
    if kind == "move":
        if cond.get("to") and str(cond.get("to")) != str(ctx.get("to") or ""):
            return False
        if cond.get("from") and str(cond.get("from")) != str(ctx.get("from") or ""):
            return False
        if cond.get("arrive") and str(cond.get("arrive")) != str(ctx.get("to") or ""):
            return False
        if cond.get("leave") and str(cond.get("leave")) != str(ctx.get("from") or ""):
            return False
        return True
    if kind == "attack":
        want = str(cond.get("role") or "").strip().lower()
        got = str(ctx.get("role") or "").strip().lower()
        return not want or want == got
    if kind == "attack_count":
        try:
            need = int(cond.get("n") or 0)
        except (TypeError, ValueError):
            need = 0
        try:
            have = int(ctx.get("n") or ctx.get("count") or 0)
        except (TypeError, ValueError):
            have = 0
        compare = str(cond.get("compare") or "gte").strip().lower()
        if compare in ("gt", ">"):
            return have > need
        if compare in ("eq", "==", "equals"):
            return have == need
        return have >= need
    if kind in ("stat_below", "stat_above", "stat_equals"):
        # Edge evaluation happens in the engine; here we only match kind+stat.
        want_stat = str(cond.get("stat") or "").strip().lower()
        got_stat = str(ctx.get("stat") or "").strip().lower()
        if want_stat and got_stat and want_stat != got_stat:
            return False
        try:
            threshold = float(cond.get("value"))
        except (TypeError, ValueError):
            threshold = None
        try:
            current = float(ctx.get("value"))
        except (TypeError, ValueError):
            current = None
        if threshold is None or current is None:
            return kind == event_kind
        if kind == "stat_below":
            return current < threshold
        if kind == "stat_above":
            return current > threshold
        return current == threshold
    return True


def clock_when(clock: dict, clock_types: dict | None = None) -> dict:
    """Resolved ``when`` for a clock (explicit, else type default, else place_round)."""
    explicit = clock.get("when")
    if isinstance(explicit, dict) and explicit:
        return dict(explicit)
    types = clock_types if isinstance(clock_types, dict) else {}
    ctype = str(clock.get("type") or "").strip()
    default = (types.get(ctype) or {}).get("default_when")
    if isinstance(default, dict) and default.get("kind"):
        return dict(default)
    return {"kind": "place_round"}


def gated_out(clock: dict, ctx: dict) -> bool:
    """True when ``unless`` matches or ``while`` fails — clock should not advance."""
    unless = clock.get("unless")
    if unless is not None and match_trigger(unless, ctx):
        return True
    while_cond = clock.get("while")
    if while_cond is not None and not match_trigger(while_cond, ctx):
        return True
    return False


def resolve_chance(beat: dict, roller) -> dict:
    """Roll optional chance; return ``{ok, roll, detail}``.

    ``chance`` may be 0–1 float or 0–100 percent (>1 treated as percent).
    ``chance_die`` + ``chance_on`` is an alternate die-band gate.
    """
    if not isinstance(beat, dict):
        return {"ok": True, "roll": None, "detail": ""}
    if beat.get("chance_die"):
        formula = str(beat.get("chance_die") or "1d100").strip() or "1d100"
        rec = roller.roll(formula)
        face = int(rec.dice[0]) if rec.dice else 0
        on = beat.get("chance_on")
        if isinstance(on, list) and on:
            ok = face in {int(x) for x in on}
        elif isinstance(on, (int, float)):
            ok = face >= int(on)
        else:
            ok = face >= 50
        return {"ok": ok, "roll": face, "detail": f"{formula}→{face}"}
    if beat.get("chance") is None:
        return {"ok": True, "roll": None, "detail": ""}
    try:
        raw = float(beat.get("chance"))
    except (TypeError, ValueError):
        return {"ok": True, "roll": None, "detail": ""}
    # Values > 1 are percent; 0–1 are fractions.
    threshold = raw / 100.0 if raw > 1.0 else raw
    threshold = max(0.0, min(1.0, threshold))
    rec = roller.roll("1d100")
    face = int(rec.dice[0]) if rec.dice else 100
    ok = face <= int(round(threshold * 100))
    return {"ok": ok, "roll": face, "detail": f"d100≤{int(round(threshold * 100))}→{face}"}


def advance_schedule(clock: dict, runtime: dict) -> list[dict]:
    """Bump schedule counter; return newly due beats (not yet marked fired)."""
    fired = {str(x) for x in (runtime.get("fired") or [])}
    try:
        token = int(runtime.get("token") or 0) + 1
    except (TypeError, ValueError):
        token = 1
    runtime["token"] = token
    due = []
    for index, beat in enumerate(clock.get("beats") or []):
        if not isinstance(beat, dict):
            continue
        try:
            after = int(
                beat.get("after")
                if beat.get("after") is not None
                else beat.get("after_round") or 0
            )
        except (TypeError, ValueError):
            after = 0
        op = beat.get("op") or beat.get("do") or "note"
        key = f"{after}:{op}"
        if after == token and key not in fired:
            due.append((key, dict(beat)))
    return due


def mark_fired(runtime: dict, keys: list[str]) -> None:
    fired = [str(x) for x in (runtime.get("fired") or [])]
    for key in keys:
        if key not in fired:
            fired.append(key)
    runtime["fired"] = fired


def advance_progress(clock: dict, runtime: dict, *, amount: int = 1) -> dict:
    """Bump progress; return ``{current, maximum, filled, milestones}``."""
    try:
        maximum = max(1, int(clock.get("maximum") or runtime.get("maximum") or 1))
    except (TypeError, ValueError):
        maximum = 1
    try:
        current = int(runtime.get("current", clock.get("current", 0)) or 0)
    except (TypeError, ValueError):
        current = 0
    before = current
    current = min(maximum, current + max(0, int(amount)))
    runtime["current"] = current
    runtime["maximum"] = maximum
    milestones = []
    seen = {str(x) for x in (runtime.get("milestones_fired") or [])}
    for row in clock.get("on") or []:
        if not isinstance(row, dict):
            continue
        try:
            at = int(row.get("at") or 0)
        except (TypeError, ValueError):
            at = 0
        key = f"at:{at}"
        if before < at <= current and key not in seen:
            milestones.append((key, dict(row)))
    filled = before < maximum <= current
    return {
        "current": current,
        "maximum": maximum,
        "filled": filled,
        "milestones": milestones,
        "on_fill": dict(clock.get("on_fill") or {}) if filled else None,
    }


def runtime_bucket(owner_data: dict, clock_id: str) -> dict:
    """Mutable per-clock runtime stored on the owner entity."""
    store = owner_data.setdefault("clock_runtime", {})
    if not isinstance(store, dict):
        store = {}
        owner_data["clock_runtime"] = store
    bucket = store.get(clock_id)
    if not isinstance(bucket, dict):
        bucket = {}
        store[clock_id] = bucket
    return bucket


def normalize_clock_row(row: dict) -> dict:
    """Author-facing cleanup for one clock dict."""
    out = copy.deepcopy(row) if isinstance(row, dict) else {}
    out["id"] = str(out.get("id") or "clock").strip() or "clock"
    out["type"] = str(out.get("type") or "place").strip() or "place"
    shape = str(out.get("shape") or "schedule").strip().lower()
    out["shape"] = shape if shape in ("schedule", "progress") else "schedule"
    out["label"] = str(out.get("label") or out["id"]).strip()
    vis = str(out.get("visibility") or "gm").strip().lower()
    out["visibility"] = vis if vis in ("player", "gm", "hidden") else "gm"
    if isinstance(out.get("when"), dict):
        out["when"] = dict(out["when"])
    return out
