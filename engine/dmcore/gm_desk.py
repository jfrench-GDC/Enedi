"""The human GM's screen: an all-seeing world view, GM powers, and GM-only desk data.

Three parts:

* :func:`world` — everything in the campaign, linked by id, for the GM only.
* :func:`act` — one structured GM power (move the party, spawn a foe, reveal a
  secret, tick a clock, show a card to the players …). Engine changes go
  through the engine so they are logged and saved like any other play.
* :class:`Desk` — GM-only material that is not game state (notes, roll
  tables, calendar, weather, map pins, battle tokens and fog, initiative,
  what the players are being shown). It lives in a sidecar beside the
  campaign database. Its rules are in ``core/src/gm_desk.rs``.

Players only ever see :func:`public_show`, which is redacted.
"""
from __future__ import annotations

import json
import os
from copy import deepcopy
from pathlib import Path
from typing import Any

from . import kit as kits
from .clocks import entity_clocks, runtime_bucket
from .engine import EngineError
from .state import Entity, new_id

GENRES = {
    "dicebound": "gothic",
    "ember-lite": "fantasy",
    "coc7": "1920s",
    "vampire-masquerade": "modern",
    "year-zero": "wasteland",
    "quorum": "scifi",
    "contextbound": "scifi",
}
ENVIRONMENTS = ("", "lit", "dim", "fog", "darkness")


def _core(call: str, **request) -> dict:
    """The desk's own rules are in Rust, shared with tables that have no Python worker."""
    from . import core_bridge

    decide = getattr(core_bridge._core(), "gm_desk", None)
    if not callable(decide):
        raise core_bridge.ProcedureError("EXECUTOR_UNAVAILABLE: rebuild the core for the GM desk")
    return core_bridge._call(decide, json.dumps(dict(request, call=call), default=str))


def genre_for(ruleset: str) -> str:
    return GENRES.get(str(ruleset or "").strip().lower(), "fantasy")


# --------------------------------------------------------------------------- #
# Desk data (GM-only, persisted per campaign)
# --------------------------------------------------------------------------- #
class Desk:
    """GM-only data for one campaign, saved as JSON beside the campaign store."""

    def __init__(self, campaign_id: str, path: Path | None, genre: str = "fantasy") -> None:
        self.campaign_id = campaign_id
        self.path = path
        loaded: Any = {}
        if path is not None and path.exists():
            try:
                loaded = json.loads(path.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                loaded = {}
        self.data = _core("open", desk=loaded, genre=genre)["desk"]

    def save(self) -> None:
        if self.path is None:
            return
        self.path.parent.mkdir(parents=True, exist_ok=True)
        tmp = self.path.with_suffix(".tmp")
        tmp.write_text(json.dumps(self.data, ensure_ascii=False, indent=1), encoding="utf-8")
        os.replace(tmp, self.path)


# --------------------------------------------------------------------------- #
# Reading the world
# --------------------------------------------------------------------------- #
def _pcs(campaign) -> list[Entity]:
    return [e for e in campaign.entities.values() if e.kind == "pc"]


def _known_places(campaign) -> set[str]:
    known: set[str] = set()
    for pc in _pcs(campaign):
        known.update(str(p) for p in (pc.data.get("known_places") or []) if str(p).strip())
    return known


def _held_items(campaign) -> dict[str, str]:
    held: dict[str, str] = {}
    for e in campaign.entities.values():
        for card in e.data.get("inventory") or []:
            item_id = str(card.get("id") if isinstance(card, dict) else card)
            if item_id:
                held[item_id] = e.id
    return held


def _revealed(campaign) -> set[str]:
    out: set[str] = set()
    for pc in _pcs(campaign):
        for scene in (pc.data.get("scenes") or {}).values() if isinstance(pc.data.get("scenes"), dict) else []:
            if isinstance(scene, dict):
                out.update(str(i) for i in (scene.get("revealed") or []))
        scene = pc.data.get("scene")
        if isinstance(scene, dict):
            out.update(str(i) for i in (scene.get("revealed") or []))
    return out


def _seen_enemies(campaign) -> set[str]:
    seen: set[str] = set()
    for pc in _pcs(campaign):
        seen.update(str(i) for i in (pc.data.get("seen_enemies") or []))
    return seen


def _clock_rows(owner: Entity) -> list[dict]:
    rows = []
    store = owner.data.get("clock_runtime") if isinstance(owner.data.get("clock_runtime"), dict) else {}
    for clock in entity_clocks(owner.data):
        cid = str(clock.get("id") or "")
        if not cid:
            continue
        runtime = store.get(cid) if isinstance(store.get(cid), dict) else {}
        shape = str(clock.get("shape") or "schedule")
        beats = [b for b in (clock.get("beats") or []) if isinstance(b, dict)]
        if shape == "progress":
            current = int(runtime.get("current", clock.get("current", 0)) or 0)
            maximum = int(clock.get("maximum") or runtime.get("maximum") or 1)
        else:
            current = int(runtime.get("token") or 0)
            maximum = max([int(b.get("after") or b.get("after_round") or 0) for b in beats] or [0])
        rows.append({
            "id": cid, "owner": owner.id, "label": str(clock.get("label") or cid),
            "shape": shape, "current": current, "maximum": maximum,
            "visibility": str(clock.get("visibility") or "gm"),
            "cleared": bool(runtime.get("cleared")),
            "beats": [{"after": int(b.get("after") or b.get("after_round") or 0),
                       "op": str(b.get("op") or b.get("do") or "note"),
                       "text": str(b.get("text") or "")} for b in beats],
        })
    return rows


def _kit_rows(kit: dict, kind: str) -> list[dict]:
    table = kit.get(kind) if isinstance(kit.get(kind), dict) else {}
    return [dict(row, id=key) for key, row in table.items() if isinstance(row, dict)]


def _scene(app, *, show: dict | None = None, stock: bool = False) -> dict:
    """Who and what is where, for the desk. ``stock`` adds what its tables and shops draw on."""
    c = app.engine.campaign
    known = _known_places(c)
    entities = []
    for e in c.entities.values():
        row = {"id": e.id, "name": e.name, "kind": e.kind}
        if e.kind == "location":
            row.update(art=str(e.data.get("art") or ""), known=e.id in known,
                       exits=[str(x) for x in e.data.get("exits") or []])
        elif e.kind in ("pc", "enemy", "npc"):
            row.update(location=str(e.data.get("location") or ""), alive=e.alive(), hp=e.hp, max_hp=e.max_hp,
                       art=str(e.data.get("portrait") or e.data.get("art") or ""))
        entities.append(row)
    here = c.current_location or ""
    start = getattr(getattr(app, "scenario", None), "starting_location", "")
    scene = {"genre": genre_for(c.ruleset), "here": here, "start": start if isinstance(start, str) and start else here,
             "entities": entities}
    if show and show.get("kind") == "card":
        ent = c.entities.get(str(show.get("ref") or ""))
        if ent is not None:
            scene["card"] = {
                "kind": {"enemy": "enemies", "npc": "npcs", "object": "items"}.get(ent.kind, "items"),
                "row": _public_card_row(ent),
            }
    if stock:
        from .systems import profile_for

        kit = profile_for(c.ruleset).get("kit") or kits.empty_kit()
        objects = [e for e in c.entities.values() if e.kind == "object" and not e.data.get("improvised")]
        kit_items = _kit_rows(kit, "items")
        shelf = {row["id"]: row for row in kit_items}
        for e in objects:
            shelf.setdefault(e.id, {"id": e.id, "name": e.name, "kind": e.data.get("kind") or ""})
        party = {pc.id for pc in _pcs(c)}
        scene.update(
            stock=[{key: str(row.get(key) or "") for key in ("id", "name", "kind")} for row in shelf.values()],
            foes=sorted({row.get("name") or row["id"] for row in _kit_rows(kit, "enemies")}
                        | {e.name for e in c.entities.values() if e.kind == "enemy"}),
            loot=sorted({row.get("name") or row["id"] for row in kit_items} | {e.name for e in objects}),
            rumours=[f.text for f in c.facts
                     if f.kind in ("world", "uncertain") and not (set(f.known_by or []) & party)],
        )
    return scene


def world(app) -> dict:
    """The whole campaign, linked by id, for the GM."""
    from .systems import profile_for

    c = app.engine.campaign
    desk = app.gm_desk()
    scenario = app.scenario
    profile = profile_for(c.ruleset)
    kit = profile.get("kit") if isinstance(profile.get("kit"), dict) else kits.empty_kit()
    board = _core("world", desk=desk.data, scene=_scene(app, show=desk.data["show"], stock=True))
    desk.data["battle"] = board["desk"]["battle"]
    here = c.current_location or ""
    pcs = _pcs(c)
    lead = pcs[0] if pcs else None
    scene = app.engine._scene(lead) if lead is not None else {}
    known = _known_places(c)
    held = _held_items(c)
    revealed = _revealed(c)
    seen = _seen_enemies(c)
    visited = {str(ev.payload.get("to")) for ev in c.event_log if ev.type == "move"} | ({here} if here else set())

    locations = []
    loc_ids = [e.id for e in c.entities.values() if e.kind == "location"]
    for e in sorted((c.entities[i] for i in loc_ids), key=lambda e: e.name):
        npcs = sorted(n.id for n in c.entities.values() if n.kind == "npc" and n.data.get("location") == e.id)
        foes = sorted(n.id for n in c.entities.values() if n.kind == "enemy" and n.data.get("location") == e.id)
        items = sorted(n.id for n in c.entities.values()
                       if n.kind == "object" and n.data.get("at") == e.id and n.id not in held)
        encounters = sorted(enc.id for enc in scenario.encounters.values() if enc.location == e.id)
        locations.append({
            "id": e.id, "name": e.name,
            "description": str(e.data.get("description") or ""),
            "art": str(e.data.get("art") or ""),
            "exits": [{"id": x, "name": c.entities[x].name if x in c.entities else x}
                      for x in e.data.get("exits") or []],
            "features": [{"id": str(f.get("id") or ""), "name": str(f.get("name") or f.get("id") or ""),
                          "text": str(f.get("text") or f.get("description") or "")}
                         for f in e.data.get("features") or [] if isinstance(f, dict)],
            "environment": str(e.data.get("environment") or ""),
            "ambience": str(e.data.get("ambience") or ""),
            "music": str(e.data.get("music") or ""),
            "clocks": _clock_rows(e),
            "npcs": npcs, "enemies": foes, "items": items, "encounters": encounters,
            "known": e.id in known, "visited": e.id in visited, "here": e.id == here,
            "pos": board["positions"][e.id],
        })

    def portrait(ent: Entity) -> str:
        return str(ent.data.get("portrait") or ent.data.get("art") or "")

    npcs = []
    for e in sorted((e for e in c.entities.values() if e.kind == "npc"), key=lambda e: e.name):
        npcs.append({
            "id": e.id, "name": e.name,
            "personality": str(e.data.get("personality") or ""),
            "motivations": str(e.data.get("motivations") or ""),
            "notes": str(e.data.get("notes") or ""),
            "knowledge": [str(k) for k in e.data.get("knowledge") or []],
            "relationships": [str(r) for r in e.data.get("relationships") or []],
            "location": str(e.data.get("location") or ""),
            "art": portrait(e), "template": str(e.data.get("template_id") or e.data.get("template") or ""),
            "hp": e.hp, "max_hp": e.max_hp, "alive": e.alive(),
            "conditions": list(e.conditions), "generated": bool(e.data.get("gm_made")),
        })

    enemies = []
    for e in sorted((e for e in c.entities.values() if e.kind == "enemy"), key=lambda e: (e.name, e.id)):
        enemies.append({
            "id": e.id, "name": e.name,
            "template": str(e.data.get("template") or ""),
            "tier": str(e.data.get("tier") or ""),
            "hp": e.hp, "max_hp": e.max_hp, "ac": e.ac,
            "to_hit": e.data.get("to_hit", 0), "damage": e.data.get("damage"),
            "location": str(e.data.get("location") or ""),
            "encounter": str(e.data.get("encounter") or ""),
            "alive": e.alive(), "conditions": list(e.conditions),
            "attack_table": [dict(r) for r in e.data.get("attack_table") or [] if isinstance(r, dict)],
            "weak_points": [dict(r) for r in e.data.get("weak_points") or [] if isinstance(r, dict)],
            "resist": dict(e.data.get("resist") or {}),
            "art": str(e.data.get("art") or ""),
            "journal": str(e.data.get("journal") or ""),
            "seen": e.id in seen or str(e.data.get("template") or "") in seen,
            "clocks": _clock_rows(e),
            "generated": bool(e.data.get("gm_made")),
        })
        if e.data.get("attacks"):
            enemies[-1]["attacks"] = [dict(r) for r in e.data["attacks"] if isinstance(r, dict)]
            if isinstance(e.data.get("attack_choice"), dict):
                enemies[-1]["attack_choice"] = deepcopy(e.data["attack_choice"])

    encounters = []
    for enc in scenario.encounters.values():
        members = sorted(e.id for e in c.entities.values()
                         if e.kind == "enemy" and e.data.get("encounter") == enc.id)
        living = [m for m in members if c.entities[m].alive()]
        fighting = bool(living) and bool(scene.get("threat")) and any(
            c.entities[m].data.get("location") == here for m in living)
        encounters.append({
            "id": enc.id, "name": enc.name, "location": enc.location or "",
            "trigger": str(enc.trigger or ""), "note": str(enc.note or ""),
            "tier": str(enc.tier or ""), "enemies": members,
            "state": "fighting" if fighting else ("waiting" if living else "defeated"),
        })

    items = []
    for e in sorted((e for e in c.entities.values() if e.kind == "object"), key=lambda e: e.name):
        items.append({
            "id": e.id, "name": e.name, "kind": str(e.data.get("kind") or ""),
            "notes": str(e.data.get("journal") or e.data.get("found") or e.data.get("description") or ""),
            "art": str(e.data.get("art") or ""),
            "abilities": [str(a.get("name") if isinstance(a, dict) else a)
                          for a in e.data.get("abilities") or []],
            "at": "" if e.id in held else str(e.data.get("at") or ""),
            "holder": held.get(e.id, ""),
            "revealed": e.id in revealed,
            "template": str(e.data.get("template_id") or e.data.get("template") or ""),
            "improvised": bool(e.data.get("improvised")),
        })

    party = []
    for pc in pcs:
        party.append({
            "id": pc.id, "name": pc.name, "hp": pc.hp, "max_hp": pc.max_hp, "ac": pc.ac,
            "sanity": pc.data.get("sanity"), "max_sanity": pc.data.get("max_sanity"),
            "conditions": list(pc.conditions), "dead": "dead" in (pc.conditions or []),
            "portrait": str(pc.data.get("portrait") or ""),
            "location": here,
            "inventory": [{"id": str(card.get("id") if isinstance(card, dict) else card),
                           "name": str(card.get("name") if isinstance(card, dict) else card)}
                          for card in pc.data.get("inventory") or []],
            "known_places": sorted(str(p) for p in pc.data.get("known_places") or []),
        })

    facts = [{
        "id": f.id, "kind": f.kind, "text": f.text,
        "known_by": [k for k in f.known_by or [] if k in c.entities],
        "secret": f.kind == "gm_secret",
    } for f in c.facts]
    objectives = [{"name": name, "status": str(meta.get("status") or "open"),
                   "description": str(meta.get("description") or ""),
                   "when": str(meta.get("when") or "start")}
                  for name, meta in c.objectives.items()]
    world_ent = c.entities.get("world")
    clocks = [row for loc in locations for row in loc["clocks"]]
    clocks += [row for foe in enemies for row in foe["clocks"]]
    if world_ent is not None:
        clocks += _clock_rows(world_ent)

    events = []
    for ev in c.event_log[-40:]:
        events.append({"type": ev.type, "ts": ev.ts, "text": _event_text(c, ev.type, ev.payload)})

    try:
        from .audio import list_loops
        audio = sorted({str(row.get("name") or row.get("id") if isinstance(row, dict) else row)
                        for row in list_loops(app.scenario_path)})
    except Exception:
        audio = []

    return {
        "ok": True,
        "campaign_id": c.id,
        "procedure_prompt": _desk_prompt(app, c),
        "scenario": scenario.title,
        "scenario_id": scenario.id,
        "ruleset": c.ruleset,
        "genre": board["genre"],
        "status": c.status,
        "here": here,
        "threat": bool(scene.get("threat")),
        "combat_round": app.engine.combat_round(lead.id) if lead is not None else 0,
        "party": party,
        "locations": locations,
        "npcs": npcs,
        "enemies": enemies,
        "encounters": encounters,
        "items": items,
        "facts": facts,
        "objectives": objectives,
        "clocks": clocks,
        "bestiary": _kit_rows(kit, "enemies"),
        "npc_library": _kit_rows(kit, "npcs"),
        "kit_items": _kit_rows(kit, "items"),
        "tables": board["tables"],
        "environments": board["environments"],
        "audio": audio,
        "events": events,
        "calendar_label": board["calendar_label"],
        "battles": board["battles"],
        "public": board["public"],
        "desk": desk.data,
    }


def _event_text(c, kind: str, payload: dict) -> str:
    def name(ref) -> str:
        ent = c.entities.get(str(ref or ""))
        return ent.name if ent is not None else str(ref or "")
    if kind == "move":
        return f"Party moved to {name(payload.get('to'))}"
    if kind == "damage":
        return f"{name(payload.get('target'))} took {payload.get('amount')} damage"
    if kind == "heal":
        return f"{name(payload.get('target'))} healed {payload.get('amount')}"
    if kind == "condition":
        verb = "gained" if payload.get("add") else "lost"
        return f"{name(payload.get('entity'))} {verb} {payload.get('add') or payload.get('remove')}"
    if kind == "fact_learned":
        return f"{name(payload.get('entity'))} learned a fact"
    if kind == "fact":
        return f"Fact recorded: {str(payload.get('text') or '')[:60]}"
    if kind == "objective":
        return f"Objective {payload.get('name')}: {payload.get('status')}"
    if kind == "objective_update":
        return f"Objective {payload.get('name')}: {payload.get('description')}"
    if kind.startswith("gm_"):
        return str(payload.get("text") or kind.replace("_", " "))
    return kind.replace("_", " ")


def calendar_label(cal: dict) -> str:
    return _core("label", calendar=cal)["label"]


# --------------------------------------------------------------------------- #
# What the players see
# --------------------------------------------------------------------------- #
def public_show(app) -> dict:
    """The redacted player screen. Never carries GM-only rows."""
    desk = app.gm_desk()
    seen = _core("shown", desk=desk.data, scene=_scene(app, show=desk.data["show"]))
    desk.data["battle"] = seen["battle"]
    return seen["shown"]


def _public_card_row(ent: Entity) -> dict:
    row = {"id": ent.id, "name": ent.name}
    for key in ("tier", "art", "kind", "notes", "journal", "personality", "portrait"):
        if ent.data.get(key):
            row[key] = ent.data[key]
    if ent.kind == "object":
        row["abilities"] = [dict(a) if isinstance(a, dict) else {"name": str(a)}
                            for a in ent.data.get("abilities") or []]
        row.setdefault("notes", ent.data.get("found") or "")
    if ent.kind == "enemy":
        row["text"] = ent.data.get("journal") or ""
    if ent.kind == "npc":
        row["text"] = ent.data.get("notes") or ent.data.get("personality") or ""
        row.setdefault("art", ent.data.get("portrait") or "")
    return row


def battle_board(app, location: str) -> dict:
    """The battle grid for a place, with default tokens for who is there."""
    desk = app.gm_desk()
    laid = _core("board", desk=desk.data, scene=_scene(app), location=location)
    desk.data["battle"] = laid["battle"]
    return laid["board"]


# --------------------------------------------------------------------------- #
# GM powers
# --------------------------------------------------------------------------- #
def _need(body: dict, key: str) -> str:
    value = str(body.get(key) or "").strip()
    if not value:
        raise EngineError(f"{key} is required")
    return value


def _entity(c, ref: str, kinds: tuple[str, ...] | None = None) -> Entity:
    ent = c.entity(ref)
    if ent is None or (kinds and ent.kind not in kinds):
        raise EngineError(f"there is nothing called {ref!r}")
    return ent


def _location(c, ref: str) -> Entity:
    return _entity(c, ref, ("location",))


def _say(app, text: str, role: str = "gm") -> None:
    if text:
        app.transcript.append({"role": role, "text": text})


def _arrive(app, loc: Entity, *, path: list[str] | None = None) -> dict:
    eng = app.engine
    c = eng.campaign
    before = c.current_location
    c.current_location = loc.id
    eng.record_event("move", {"from": before, "to": loc.id, "gm": True})
    for pc in _pcs(c):
        eng.learn_places(pc.id, list(path or []) + [loc.id])
        eng._reveal_adjacent(pc, loc.id)
        eng._unlock_journal(pc, on="enter", location=loc.id)
        eng._journal_see_enemies_here(pc)
    lead = _pcs(c)[0] if _pcs(c) else None
    woke = eng.wake_encounter_here(lead.id) if lead is not None else ""
    desc = str(loc.data.get("description") or "").strip()
    _say(app, " ".join(x for x in (f"You arrive at {loc.name}.", desc, woke) if x))
    return {"location": loc.id, "woke": woke}


def _path(c, start: str, goal: str) -> list[str]:
    if start == goal:
        return [goal]
    prev: dict[str, str] = {start: ""}
    queue = [start]
    while queue:
        cur = queue.pop(0)
        here = c.entities.get(cur)
        for nxt in (here.data.get("exits") if here is not None else []) or []:
            if nxt not in prev:
                prev[nxt] = cur
                if nxt == goal:
                    out = [goal]
                    while prev[out[-1]]:
                        out.append(prev[out[-1]])
                    return list(reversed(out))
                queue.append(nxt)
    return []


def _desk_act(app, desk: Desk, body: dict, *, stock: bool = False) -> dict:
    """Run one power that touches only the desk. The dice come from the campaign's own stream."""
    eng = app.engine
    c = eng.campaign
    scene = _scene(app, stock=stock)
    draws: list[dict] = []
    while True:
        done = _core("act", desk=desk.data, body=body, scene=scene, draws=draws)
        if done.get("error"):
            raise EngineError(done["error"])
        draw = done.get("draw")
        if draw is None:
            break
        formula = draw.get("formula") or f"1d{draw['sides']}"
        try:
            rec = eng.roll(formula, actor="gm", purpose=draw["purpose"])
        except Exception as exc:  # DiceError
            raise EngineError(f"cannot roll {formula!r}: {exc}") from exc
        draws.append({"total": int(rec.total), "dice": list(rec.dice)})
    desk.data = done["desk"]
    for line in done["say"]:
        _say(app, line["text"], role=line["role"])
    if done["climate"] and c.current_location:
        c.entities[c.current_location].data["environment"] = done["climate"]
    return done["out"]


def _spawn_from(eng, template: dict, location: str, *, name: str = "", template_id: str = "") -> Entity:
    resist = dict(template.get("resist") or {})
    for key, value in (template.get("vuln") or {}).items():
        resist[key] = resist.get(key, 0) - int(value)
    hp = int(template.get("max_hp") or template.get("hp") or 1)
    data = {
        "hp": hp, "max_hp": hp, "ac": template.get("ac", 10),
        "to_hit": template.get("to_hit", 0), "damage": template.get("damage"),
        "resist": resist, "location": location, "gm_made": True,
        "tier": str(template.get("tier") or ""),
    }
    for key in ("journal", "art", "attack_table", "attacks", "attack_choice", "weak_points", "body_shot"):
        if template.get(key):
            data[key] = deepcopy(template[key])
    for key in ("pool", "soak"):
        if template.get(key) not in (None, ""):
            data[key] = template[key]
    if template_id:
        data["template"] = template_id
    ent = Entity(id=new_id(kits.slug(template_id or name or "foe") or "foe"), kind="enemy",
                 name=name or str(template.get("name") or template_id or "Foe"), data=data)
    eng.campaign.entities[ent.id] = ent
    return ent


def _give(app, ref: str, to: Entity) -> dict:
    from .systems import profile_for

    c = app.engine.campaign
    ent = c.entities.get(ref) or c.entity(ref)
    if ent is not None and ent.kind != "object":
        raise EngineError(f"{ent.name} is not an item")
    if ent is None:
        kit = profile_for(c.ruleset).get("kit") or {}
        template = kits.lookup(kit, "items", ref)
        if template is None:
            raise EngineError(f"there is no item called {ref!r}")
        ent = Entity(id=new_id(kits.slug(ref) or "item"), kind="object",
                     name=str(template.get("name") or ref),
                     data={"kind": template.get("kind") or "generic", "abilities": list(template.get("abilities") or []),
                           "light": int(template.get("light") or 0), "template_id": ref,
                           **({"art": template["art"]} if template.get("art") else {}),
                           **({"found": template["notes"]} if template.get("notes") else {}),
                           "gm_made": True})
        c.entities[ent.id] = ent
    for other in c.entities.values():
        inv = other.data.get("inventory")
        if isinstance(inv, list):
            other.data["inventory"] = [card for card in inv
                                       if str(card.get("id") if isinstance(card, dict) else card) != ent.id]
            if ent.id in (other.data.get("hands") or []):
                other.data["hands"] = [h for h in other.data["hands"] if h != ent.id]
    ent.data.pop("at", None)
    to.data.setdefault("inventory", []).append({
        "id": ent.id, "name": ent.name, "kind": ent.data.get("kind"),
        "effect": ent.data.get("effect"), "abilities": ent.data.get("abilities") or [],
    })
    app.engine.record_event("item_transfer", {"from": "gm", "to": to.id, "item": ent.id})
    return {"item": ent.id, "name": ent.name, "to": to.id}


def _desk_prompt(app, campaign):
    """Deliver the GM prompt after the table connection is attached.

    A missing session returns no prompt. Rust names the waiting label. A Python
    pin still falls back to the host reader when Rust has no pause.
    """
    from .session_host import SessionHost, deliver_prompt

    presence = getattr(app, "presence", None)
    if isinstance(presence, SessionHost):
        from .serve import TABLE_CONNECTION
        return deliver_prompt(presence, TABLE_CONNECTION, campaign, role="gm")
    from .procedure_play import gm_prompt
    return gm_prompt(campaign)


def act(app, body: dict) -> dict:
    """Run one GM power. Returns ``{"message": str, ...}``. Raises EngineError."""
    from .session_host import SessionHost
    from .systems import profile_for

    # A Mock invents every attribute, including the gate. Only a real host asks.
    if isinstance(getattr(app, "presence", None), SessionHost):
        ask = getattr(app, "_refusal_for_command", None)
        if callable(ask):
            refusal = ask()
            if refusal is not None:
                from .serve import NoSession
                raise NoSession(refusal)

    op = str(body.get("op") or "").strip()
    eng = app.engine
    if op == "procedure_answer":
        from .procedure_play import answer
        result = answer(
            eng, body.get("decision"), body.get("value"), command_id=body.get("command_id"),
        )
        return {"message": result["label"] + " · " + result.get("outcome", {}).get("label", "Resolved"), "result": result}
    if op == "procedure_cancel":
        from .procedure_play import cancel
        result = cancel(eng, body.get("decision"), command_id=body.get("command_id"))
        return {"message": result["label"] + " · Cancelled", "result": result}
    if op == "end_turn":
        from .session import execute_action
        command = {"type": "advance_turn"}
        command_id = body.get("command_id")
        if isinstance(command_id, str) and command_id:
            command["command_id"] = command_id
        result = execute_action(command, eng, chooser="gm")
        return {"message": "Turn ended", "result": result}
    c = eng.campaign
    desk = app.gm_desk()
    kit = profile_for(c.ruleset).get("kit") or kits.empty_kit()
    pcs = _pcs(c)
    lead = pcs[0] if pcs else None
    out: dict[str, Any] = {"op": op}

    # -- the party and the map --------------------------------------------------
    if op == "teleport":
        loc = _location(c, _need(body, "location"))
        out.update(_arrive(app, loc))
        out["message"] = f"Party moved to {loc.name}."
    elif op == "travel":
        loc = _location(c, _need(body, "location"))
        path = _path(c, c.current_location or "", loc.id)
        if not path:
            raise EngineError(f"no road leads to {loc.name}; use Move party there instead")
        steps = max(0, len(path) - 1)
        minutes = steps * int(desk.data["calendar"].get("travel_minutes") or 30)
        _desk_act(app, desk, {"op": "time", "minutes": minutes})
        out.update(_arrive(app, loc, path=path[:-1]))
        out["message"] = f"Travelled to {loc.name}: {steps} legs, {minutes} minutes."
    elif op == "reveal_place":
        loc = _location(c, _need(body, "location"))
        for pc in pcs:
            eng.learn_places(pc.id, [loc.id])
        out["message"] = f"The party now knows {loc.name}."
    elif op == "environment":
        loc = _location(c, _need(body, "location"))
        env = str(body.get("environment") or "").strip().lower()
        if env not in ENVIRONMENTS:
            raise EngineError(f"climate must be one of {', '.join(e or 'none' for e in ENVIRONMENTS)}")
        loc.data["environment"] = env
        eng.record_event("gm_environment", {"location": loc.id, "text": f"{loc.name} is now {env or 'clear'}"})
        out["message"] = f"{loc.name}: {env or 'no special climate'}."
    # -- people and foes ---------------------------------------------------------
    elif op in ("damage", "heal"):
        target = _entity(c, _need(body, "target"))
        amount = int(body.get("amount") or 0)
        if amount <= 0:
            raise EngineError("amount must be positive")
        new = eng.apply_damage(target.id, amount, source="gm") if op == "damage" else eng.heal(target.id, amount, source="gm")
        out["message"] = f"{target.name}: {new} HP."
    elif op == "set_hp":
        target = _entity(c, _need(body, "target"))
        hp = int(body.get("hp") or 0)
        cap = target.max_hp if target.max_hp is not None else hp
        hp = max(0, min(int(cap), hp))
        cur = int(target.hp or 0)
        if hp < cur:
            eng.apply_damage(target.id, cur - hp, source="gm")
        elif hp > cur:
            eng.heal(target.id, hp - cur, source="gm")
        out["message"] = f"{target.name}: {hp} HP."
    elif op == "condition":
        target = _entity(c, _need(body, "target"))
        add = str(body.get("add") or "").strip()
        remove = str(body.get("remove") or "").strip()
        if add:
            eng.add_condition(target.id, add)
        elif remove:
            eng.clear_condition(target.id, remove)
        else:
            raise EngineError("name a condition to add or remove")
        out["message"] = f"{target.name}: {'+' + add if add else '−' + remove}."
    elif op == "spawn":
        location = str(body.get("location") or c.current_location or "")
        _location(c, location)
        count = max(1, min(12, int(body.get("count") or 1)))
        template_id = str(body.get("template") or "").strip()
        copy_of = str(body.get("copy") or "").strip()
        if template_id:
            template = kits.lookup(kit, "enemies", template_id)
            if template is None:
                raise EngineError(f"the bestiary has no {template_id!r}")
        elif copy_of:
            src = _entity(c, copy_of, ("enemy",))
            template = dict(src.data, name=src.name)
            template_id = str(src.data.get("template") or "")
        else:
            raise EngineError("pick a bestiary entry or a foe to copy")
        made = [_spawn_from(eng, template, location, template_id=template_id).id for _ in range(count)]
        eng.record_event("gm_spawn", {"location": location, "enemies": made,
                                      "text": f"{count} × {template.get('name') or template_id} placed"})
        out["spawned"] = made
        out["message"] = f"Placed {count} × {template.get('name') or template_id} at {c.entities[location].name}."
    elif op == "start_fight":
        if lead is None:
            raise EngineError("there is no party to fight")
        if not eng._living_enemies_here():
            raise EngineError("no living foe is here; place one first")
        eng._raise_threat(eng._scene(lead, create=True))
        line = eng._appearance_line()
        _say(app, line or "Steel is drawn. The fight begins.")
        out["message"] = "The fight is on."
    elif op == "end_fight":
        if lead is None:
            raise EngineError("there is no party")
        for pc in pcs:
            scene = eng._scene(pc)
            scene["threat"] = False
            scene.pop("combat_round", None)
            pc.data.pop("pending_attack", None)
        _desk_act(app, desk, {"op": "init_clear"})
        _say(app, "The fight is over.")
        out["message"] = "Fight ended."
    elif op == "defeat":
        foe = _entity(c, _need(body, "target"), ("enemy", "npc"))
        if foe.hp:
            eng.apply_damage(foe.id, int(foe.hp), source="gm")
        eng._settle_threat()
        out["message"] = f"{foe.name} is down."
    elif op == "revive":
        foe = _entity(c, _need(body, "target"), ("enemy", "npc", "pc"))
        foe.data["conditions"] = [x for x in foe.conditions if x not in ("down", "dead")]
        foe.data["hp"] = int(foe.max_hp or 1)
        out["message"] = f"{foe.name} is back at full strength."
    elif op == "remove":
        ent = _entity(c, _need(body, "target"), ("enemy", "npc", "object"))
        if ent.data.get("gm_made"):
            del c.entities[ent.id]
        else:
            ent.data["location"] = None
            ent.data.pop("at", None)
        out["message"] = f"{ent.name} removed from play."
    elif op == "place":
        ent = _entity(c, _need(body, "target"), ("enemy", "npc", "object"))
        loc = _location(c, _need(body, "location"))
        if ent.kind == "object":
            for other in c.entities.values():
                inv = other.data.get("inventory")
                if isinstance(inv, list):
                    other.data["inventory"] = [card for card in inv
                                               if str(card.get("id") if isinstance(card, dict) else card) != ent.id]
            ent.data["at"] = loc.id
        else:
            ent.data["location"] = loc.id
        if loc.id == c.current_location:
            for pc in pcs:
                eng._journal_see_enemies_here(pc) if eng._scene(pc).get("threat") else None
        out["message"] = f"{ent.name} is now at {loc.name}."
    elif op == "add_npc":
        name = _need(body, "name")
        location = str(body.get("location") or c.current_location or "")
        template_id = str(body.get("template") or "").strip()
        template = kits.lookup(kit, "npcs", template_id) if template_id else None
        data = {
            "personality": str(body.get("personality") or (template or {}).get("personality") or ""),
            "motivations": str(body.get("motivations") or (template or {}).get("motivations") or ""),
            "notes": str(body.get("notes") or (template or {}).get("notes") or ""),
            "knowledge": [], "relationships": [], "location": location, "gm_made": True,
        }
        if template and template.get("art"):
            data["portrait"] = template["art"]
        if template_id:
            data["template_id"] = template_id
        ent = Entity(id=new_id(kits.slug(name) or "npc"), kind="npc", name=name, data=data)
        c.entities[ent.id] = ent
        eng.record_event("gm_npc", {"npc": ent.id, "text": f"{name} joined the cast"})
        out["npc"] = ent.id
        out["message"] = f"{name} added."
    elif op == "give":
        to = _entity(c, _need(body, "to"), ("pc", "npc"))
        given = _give(app, _need(body, "item"), to)
        _say(app, f"{to.name} receives {given['name']}.")
        out.update(given)
        out["message"] = f"{given['name']} given to {to.name}."
    elif op == "take_away":
        frm = _entity(c, _need(body, "from"), ("pc", "npc"))
        item = _need(body, "item")
        before = len(frm.data.get("inventory") or [])
        frm.data["inventory"] = [card for card in frm.data.get("inventory") or []
                                 if str(card.get("id") if isinstance(card, dict) else card) != item]
        frm.data["hands"] = [h for h in frm.data.get("hands") or [] if h != item]
        if len(frm.data["inventory"]) == before:
            raise EngineError(f"{frm.name} is not carrying that")
        out["message"] = f"Taken from {frm.name}."

    # -- knowledge ---------------------------------------------------------------
    elif op == "reveal_fact":
        fact_id = _need(body, "fact")
        fact = next((f for f in c.facts if f.id == fact_id), None)
        if fact is None:
            raise EngineError("there is no such fact")
        to = str(body.get("to") or "all")
        targets = pcs if to == "all" else [_entity(c, to, ("pc",))]
        learned = [pc for pc in targets if eng._impart_fact_id(pc, fact.id)]
        for pc in learned:
            eng._on_facts_learned(pc, [fact.id])
        if fact.kind == "gm_secret" and learned:
            fact.kind = "character"
        _say(app, fact.text)
        out["message"] = f"Revealed to {len(learned)} player(s)." if learned else "They already knew it."
    elif op == "add_fact":
        text = _need(body, "text")
        kind = "gm_secret" if body.get("secret") else "world"
        known = [pc.id for pc in pcs] if body.get("reveal") else []
        eng.record_fact(kind, text, known)
        if known:
            _say(app, text)
        out["message"] = "Secret noted." if kind == "gm_secret" else "Fact recorded."
    elif op == "objective":
        name = _need(body, "name")
        status = str(body.get("status") or "open")
        if status not in ("open", "in_progress", "complete", "failed"):
            raise EngineError("status must be open, in_progress, complete or failed")
        eng.set_objective(name, status)
        if status in ("complete", "failed"):
            _say(app, f"Objective {status}: {name}.")
        out["message"] = f"{name}: {status.replace('_', ' ')}."

    # -- clocks ------------------------------------------------------------------
    elif op == "clock":
        owner = _entity(c, _need(body, "owner"))
        clock_id = _need(body, "clock")
        clock = next((k for k in entity_clocks(owner.data) if str(k.get("id")) == clock_id), None)
        if clock is None:
            raise EngineError("there is no such clock")
        amount = int(body.get("amount") or 1)
        runtime = runtime_bucket(owner.data, clock_id)
        if amount < 0:
            if str(clock.get("shape")) == "progress":
                runtime["current"] = max(0, int(runtime.get("current") or 0) + amount)
            else:
                runtime["token"] = max(0, int(runtime.get("token") or 0) + amount)
            out["fired"] = []
        else:
            actor = lead or owner
            fired = []
            for _ in range(max(1, amount)):
                fired += eng._advance_entity_clock(actor, owner, clock, runtime, {"kind": "manual", "amount": 1})
            out["fired"] = fired
            for row in fired:
                _say(app, str(row.get("text") or row.get("line") or ""))
        out["message"] = f"{clock.get('label') or clock_id} moved {amount:+d}."
    elif op == "clock_reset":
        owner = _entity(c, _need(body, "owner"))
        clock_id = _need(body, "clock")
        store = owner.data.get("clock_runtime")
        if isinstance(store, dict):
            store.pop(clock_id, None)
        out["message"] = "Clock reset."
    elif op == "export_log":
        path = _export_log(app)
        out["path"] = str(path) if path else ""
        out["message"] = f"Session log saved to {path}." if path else "This table has no save folder."

    # -- notes, calendar, dice, maps, the player screen, sound: Rust decides ------
    else:
        out = _desk_act(app, desk, body, stock=op in ("table_roll", "generate_shop"))

    eng._save()
    desk.save()
    return out


def _export_log(app) -> Path | None:
    from .seats import campaign_sidecar

    c = app.engine.campaign
    path = campaign_sidecar(getattr(app.store, "path", None), c.id, "session-log.md")
    if path is None:
        return None
    log = _core("log", title=app.scenario.title, desk=app.gm_desk().data, transcript=list(app.transcript))
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(log["text"], encoding="utf-8")
    return path
