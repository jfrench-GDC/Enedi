"""The human GM's screen: an all-seeing world view, GM powers, and GM-only desk data.

Three parts:

* :func:`world` — everything in the campaign, linked by id, for the GM only.
* :func:`act` — one structured GM power (move the party, spawn a foe, reveal a
  secret, tick a clock, show a card to the players …). Engine changes go
  through the engine so they are logged and saved like any other play.
* :class:`Desk` — GM-only material that is not game state (notes, roll
  tables, calendar, weather, map pins, battle tokens and fog, initiative,
  what the players are being shown). It lives in a sidecar beside the
  campaign database.

Players only ever see :func:`public_show`, which is redacted.
"""
from __future__ import annotations

import json
import os
import re
from copy import deepcopy
from pathlib import Path
from typing import Any

from . import kit as kits
from .clocks import entity_clocks, runtime_bucket
from .engine import EngineError
from .portraits import public_url
from .state import Entity, new_id

CALENDAR_MONTHS = [
    "Deepwinter", "Thaw", "Seedtime", "Rains", "Bloom", "Highsun",
    "Harvest", "Gold", "Leaffall", "Mist", "Frost", "Longnight",
]
CIVIL_MONTHS = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
]
DAY_MINUTES = 24 * 60
DAYS_PER_MONTH = 30

GENRES = {
    "dicebound": "gothic",
    "ember-lite": "fantasy",
    "coc7": "1920s",
    "vampire-masquerade": "modern",
    "year-zero": "wasteland",
    "quorum": "scifi",
    "contextbound": "scifi",
}

NAMES = {
    "gothic": (
        ["Ansel", "Brigid", "Corwin", "Dagny", "Elias", "Fenna", "Gideon", "Hester",
         "Isolde", "Jasper", "Katrin", "Lucan", "Mirela", "Nikolai", "Odile", "Pell",
         "Rosamund", "Silas", "Tamsin", "Ulric", "Vesna", "Wendel"],
        ["Ashgrove", "Blackwood", "Crane", "Dunmore", "Ebbridge", "Fallow", "Graves",
         "Holloway", "Ivers", "Kettle", "Lowmoor", "Marsh", "Nettle", "Rook", "Saltash",
         "Thorne", "Vane", "Wick"],
    ),
    "fantasy": (
        ["Aldric", "Brynn", "Cael", "Dara", "Eldon", "Faye", "Garrick", "Hollis",
         "Iona", "Joren", "Kesta", "Lorien", "Maelis", "Nerys", "Orin", "Perrin",
         "Quill", "Rhoswen", "Soren", "Tilda", "Vardan", "Wynn"],
        ["Amberly", "Brightwater", "Copperhand", "Dawnridge", "Emberfall", "Fairwind",
         "Greenhollow", "Hartwell", "Ironside", "Kestrel", "Longstride", "Mossbank",
         "Oakheart", "Ravensworth", "Stonebrook", "Thistledown", "Underhill"],
    ),
    "1920s": (
        ["Agnes", "Bernard", "Clara", "Desmond", "Edith", "Floyd", "Gertrude", "Harold",
         "Irene", "Jerome", "Louise", "Mabel", "Norman", "Opal", "Percy", "Ruth",
         "Stanley", "Thelma", "Vernon", "Wilbur"],
        ["Abbott", "Barlow", "Carver", "Doyle", "Ellery", "Fitch", "Garland", "Hobbs",
         "Ingram", "Jarvis", "Keller", "Lomax", "Mercer", "Nolan", "Osgood", "Pruitt",
         "Quincy", "Rowe", "Sterling", "Whately"],
    ),
    "modern": (
        ["Adrian", "Bianca", "Cyrus", "Delphine", "Elena", "Felix", "Gemma", "Hugo",
         "Ines", "Julian", "Lena", "Marco", "Nadia", "Oscar", "Petra", "Rafael",
         "Simone", "Theo", "Vera", "Zane"],
        ["Albescu", "Bellamy", "Castellan", "Draven", "Esterhazy", "Fontaine", "Grimaldi",
         "Halloran", "Ivanova", "Kessler", "Laurent", "Moreau", "Novak", "Orlov",
         "Petrakis", "Sinclair", "Vasquez", "Wolfe"],
    ),
    "wasteland": (
        ["Ash", "Boone", "Cinder", "Dusty", "Echo", "Flint", "Grit", "Hex", "Jinx",
         "Kit", "Lark", "Moss", "Nix", "Patch", "Rook", "Scrap", "Tin", "Vex", "Wren"],
        ["of the Ditch", "Ninefingers", "Rustwater", "the Quiet", "Oldroad", "Saltlick",
         "Two-Shoes", "the Mender", "Lastlight", "Burnside", "Dryhollow"],
    ),
    "scifi": (
        ["Ada", "Bex", "Cass", "Dov", "Eris", "Fen", "Galen", "Halo", "Ivo", "Juno",
         "Kai", "Lyra", "Milo", "Nova", "Orrin", "Pax", "Rhea", "Sol", "Tamsin", "Vega"],
        ["Achterberg", "Baptiste", "Chen-Okafor", "Delacroix", "Esposito", "Farrow",
         "Hale", "Ishikawa", "Kovacs", "Lindqvist", "Mbeki", "Nakamura", "Oyelaran",
         "Petrov", "Quaye", "Sorensen", "Tanaka", "Varga"],
    ),
}

TRAITS = [
    "nervous, keeps glancing at the door", "warm and over-familiar", "curt and suspicious",
    "cheerful until money comes up", "grief-stricken and distracted", "proud, quick to take offence",
    "soft-spoken and precise", "loud, laughs at their own jokes", "pious, quotes scripture",
    "bored and half asleep", "watchful, says little", "kind, but hiding something",
    "greedy and blunt", "brave to the point of foolishness", "superstitious, wears charms",
]
MOTIVATIONS = [
    "wants to leave town before something happens", "owes money to the wrong people",
    "is protecting a family member", "wants revenge for an old wrong",
    "is looking for someone who went missing", "wants to be left alone",
    "is selling information to whoever pays", "believes the party can save them",
    "is secretly working for the enemy", "wants to prove themselves",
    "hopes to find a lost heirloom", "fears what they saw last night",
]
LOOKS = [
    "a scar through one eyebrow", "ink-stained fingers", "a too-large coat",
    "a missing front tooth", "immaculate gloves", "a limp they hide badly",
    "bright, tired eyes", "a heavy silver ring", "rain-soaked boots", "a smell of smoke",
]
VOICES = [
    "whispers", "talks fast", "drawls", "stammers when lying", "hums between sentences",
    "uses your name too often", "never finishes a sentence", "speaks in a flat monotone",
]
ROLES = {
    "gothic": ["innkeeper", "gravedigger", "priest", "fisher", "lamplighter", "watchman", "widow", "apothecary"],
    "fantasy": ["innkeeper", "smith", "guard", "merchant", "hedge witch", "farmer", "bard", "ranger"],
    "1920s": ["librarian", "bootlegger", "police sergeant", "reporter", "doctor", "socialite", "dock worker", "professor"],
    "modern": ["bartender", "detective", "night nurse", "art dealer", "cab driver", "priest", "club owner", "fixer"],
    "wasteland": ["scavenger", "trader", "medic", "raider", "mechanic", "water-seller", "preacher", "scout"],
    "scifi": ["engineer", "quartermaster", "pilot", "medic", "security chief", "broker", "archivist", "deckhand"],
}
WEATHER = {
    "gothic": [("Thick fog", "fog"), ("Cold drizzle", ""), ("Heavy rain", ""), ("Grey and still", "dim"),
               ("Storm over the water", ""), ("Clear, bitter night", "darkness"), ("Sea mist", "fog")],
    "fantasy": [("Clear and bright", "lit"), ("Light rain", ""), ("Overcast", "dim"), ("Thunderstorm", ""),
                ("Morning mist", "fog"), ("Gusting wind", ""), ("Snow flurries", "")],
    "1920s": [("Grey drizzle", ""), ("Clear autumn day", "lit"), ("Harbour fog", "fog"), ("Sleet", ""),
              ("Muggy heat", ""), ("Windy and cold", "")],
    "modern": [("Rain on neon", ""), ("Clear night", "darkness"), ("Smog", "dim"), ("Heatwave", ""),
               ("Fog off the river", "fog"), ("Thunderstorm", "")],
    "wasteland": [("Dust storm", "fog"), ("Blistering sun", "lit"), ("Acid drizzle", ""), ("Still and grey", "dim"),
                  ("Cold, clear night", "darkness"), ("Ash fall", "dim")],
    "scifi": [("Nominal", "lit"), ("Power brownout", "dim"), ("Coolant leak haze", "fog"),
              ("Lights out", "darkness"), ("Hull vibration", ""), ("Solar flare warning", "")],
}
SHOPS = {
    "gothic": ["chandlery", "apothecary", "pawnbroker", "fishmonger", "curio shop"],
    "fantasy": ["general store", "smithy", "alchemist", "fletcher", "curio stall"],
    "1920s": ["hardware store", "pharmacy", "pawn shop", "bookshop", "gun shop"],
    "modern": ["corner shop", "pawn shop", "pharmacy", "hardware store", "occult boutique"],
    "wasteland": ["scrap stall", "water trader", "arms bench", "med tent"],
    "scifi": ["supply depot", "parts broker", "med bay", "black-market stall"],
}

ENVIRONMENTS = ("", "lit", "dim", "fog", "darkness")
SHOW_KINDS = ("card", "handout", "map", "battle", "title", "image")


def genre_for(ruleset: str) -> str:
    return GENRES.get(str(ruleset or "").strip().lower(), "fantasy")


# --------------------------------------------------------------------------- #
# Desk data (GM-only, persisted per campaign)
# --------------------------------------------------------------------------- #
def months_for(genre: str) -> list[str]:
    """Invented fantasy months only for fantasy; period and modern play use civil months."""
    return list(CALENDAR_MONTHS if genre == "fantasy" else CIVIL_MONTHS)


def _default_desk(genre: str = "fantasy") -> dict:
    return {
        "notes": [],
        "stickies": [],
        "tables": [],
        # The players see the date only once the GM shares it. An untouched
        # default calendar is not the scenario's date.
        "calendar": {"day": 1, "minute": 8 * 60, "months": months_for(genre),
                     "travel_minutes": 30, "share": False, "share_set": False},
        "weather": {"label": "", "climate": ""},
        "map": {"pos": {}},
        "battle": {},
        "initiative": {"order": [], "turn": 0, "round": 0},
        "show": {"kind": "", "ref": "", "title": "", "text": "", "art": ""},
        "curtain": False,
        "sets": [],
        "sound": {"ambience": "", "music": ""},
        "rolls": [],
        "generated": {"npc": None, "shop": None},
    }


class Desk:
    """GM-only data for one campaign, saved as JSON beside the campaign store."""

    def __init__(self, campaign_id: str, path: Path | None, genre: str = "fantasy") -> None:
        self.campaign_id = campaign_id
        self.path = path
        self.data = _default_desk(genre)
        if path is not None and path.exists():
            try:
                loaded = json.loads(path.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                loaded = {}
            if isinstance(loaded, dict):
                for key, value in loaded.items():
                    if key in self.data and isinstance(value, type(self.data[key])):
                        self.data[key] = value
                cal = self.data["calendar"]
                if "share_set" not in cal:
                    # Saved before sharing was a GM choice: it was on by default.
                    cal["share"] = False
                if genre != "fantasy" and cal.get("months") == CALENDAR_MONTHS:
                    cal["months"] = months_for(genre)
                for key, value in _default_desk(genre)["calendar"].items():
                    cal.setdefault(key, value)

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


def _layout(campaign, start: str) -> dict[str, list[float]]:
    """Breadth-first columns from the start; places nobody can reach go last."""
    locs = [e for e in campaign.entities.values() if e.kind == "location"]
    ids = {e.id for e in locs}
    depth: dict[str, int] = {}
    order: list[str] = []
    if start in ids:
        depth[start] = 0
        queue = [start]
        while queue:
            cur = queue.pop(0)
            order.append(cur)
            for nxt in campaign.entities[cur].data.get("exits") or []:
                if nxt in ids and nxt not in depth:
                    depth[nxt] = depth[cur] + 1
                    queue.append(nxt)
    deepest = max(depth.values(), default=0)
    for e in sorted(locs, key=lambda e: e.name):
        if e.id not in depth:
            deepest += 1 if not order or depth.get(order[-1], -1) != deepest else 0
            depth[e.id] = deepest + 1
            order.append(e.id)
    columns: dict[int, list[str]] = {}
    for loc_id in order:
        columns.setdefault(depth[loc_id], []).append(loc_id)
    width = max(1, len(columns) - 1)
    out: dict[str, list[float]] = {}
    for col_index, (level, members) in enumerate(sorted(columns.items())):
        for row_index, loc_id in enumerate(members):
            x = 0.08 + 0.84 * (col_index / width if len(columns) > 1 else 0.5)
            y = (row_index + 1) / (len(members) + 1)
            out[loc_id] = [round(x, 3), round(0.1 + 0.8 * y, 3)]
    return out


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


def _tables(app, desk: Desk, genre: str, kit: dict) -> list[dict]:
    c = app.engine.campaign
    first, last = NAMES.get(genre, NAMES["fantasy"])
    known = {pc.id for pc in _pcs(c)}
    rumours = [f.text for f in c.facts
               if f.kind in ("world", "uncertain") and not (set(f.known_by or []) & known)]
    foes = sorted({row.get("name") or row["id"] for row in _kit_rows(kit, "enemies")}
                  | {e.name for e in c.entities.values() if e.kind == "enemy"})
    loot = sorted({row.get("name") or row["id"] for row in _kit_rows(kit, "items")}
                  | {e.name for e in c.entities.values() if e.kind == "object" and not e.data.get("improvised")})
    built = [
        {"id": "names", "name": "Names", "rows": [f"{a} {b}" for a in first[:12] for b in last[:2]][:24]},
        {"id": "weather", "name": "Weather", "rows": [label for label, _ in WEATHER.get(genre, WEATHER["fantasy"])]},
        {"id": "traits", "name": "Personality", "rows": list(TRAITS)},
        {"id": "motives", "name": "Motivations", "rows": list(MOTIVATIONS)},
    ]
    if foes:
        built.append({"id": "encounters", "name": "Encounters", "rows": foes})
    if loot:
        built.append({"id": "loot", "name": "Loot", "rows": loot})
    if rumours:
        built.append({"id": "rumours", "name": "Rumours", "rows": rumours})
    out = [dict(t, source="built-in") for t in built]
    for t in desk.data["tables"]:
        if isinstance(t, dict) and t.get("id"):
            out.append({"id": t["id"], "name": t.get("name") or "Table",
                        "rows": [str(r) for r in t.get("rows") or [] if str(r).strip()], "source": "gm"})
    return out


def world(app) -> dict:
    """The whole campaign, linked by id, for the GM."""
    from .systems import profile_for

    c = app.engine.campaign
    desk = app.gm_desk()
    scenario = app.scenario
    profile = profile_for(c.ruleset)
    kit = profile.get("kit") if isinstance(profile.get("kit"), dict) else kits.empty_kit()
    genre = genre_for(c.ruleset)
    here = c.current_location or ""
    pcs = _pcs(c)
    lead = pcs[0] if pcs else None
    scene = app.engine._scene(lead) if lead is not None else {}
    known = _known_places(c)
    held = _held_items(c)
    revealed = _revealed(c)
    seen = _seen_enemies(c)
    visited = {str(ev.payload.get("to")) for ev in c.event_log if ev.type == "move"} | ({here} if here else set())
    layout = _layout(c, scenario.starting_location or here)
    pos = desk.data["map"].get("pos") or {}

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
            "pos": pos.get(e.id) or layout.get(e.id) or [0.5, 0.5],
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
        "genre": genre,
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
        "tables": _tables(app, desk, genre, kit),
        "environments": list(ENVIRONMENTS),
        "audio": audio,
        "events": events,
        "calendar_label": calendar_label(desk.data["calendar"]),
        "battles": {loc_id: battle_board(app, loc_id) for loc_id in loc_ids},
        "public": public_show(app),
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
    day = max(1, int(cal.get("day") or 1))
    minute = int(cal.get("minute") or 0) % DAY_MINUTES
    months = [str(m) for m in cal.get("months") or CALENDAR_MONTHS] or CALENDAR_MONTHS
    month = months[((day - 1) // DAYS_PER_MONTH) % len(months)]
    year = (day - 1) // (DAYS_PER_MONTH * len(months)) + 1
    dom = (day - 1) % DAYS_PER_MONTH + 1
    return f"{dom} {month}, year {year} · {minute // 60:02d}:{minute % 60:02d}"


# --------------------------------------------------------------------------- #
# What the players see
# --------------------------------------------------------------------------- #
def public_show(app) -> dict:
    """The redacted player screen. Never carries GM-only rows."""
    desk = app.gm_desk()
    d = desk.data
    cal = d["calendar"]
    out: dict[str, Any] = {"curtain": bool(d.get("curtain"))}
    if cal.get("share"):
        out["clock"] = calendar_label(cal)
        if d["weather"].get("label"):
            out["weather"] = d["weather"]["label"]
    if out["curtain"]:
        return out
    show = d.get("show") or {}
    kind = str(show.get("kind") or "")
    if kind not in SHOW_KINDS:
        return out
    c = app.engine.campaign
    view: dict[str, Any] = {"kind": kind, "title": str(show.get("title") or ""),
                            "text": str(show.get("text") or ""), "art": str(show.get("art") or "")}
    ref = str(show.get("ref") or "")
    if kind == "card":
        ent = c.entities.get(ref)
        if ent is not None:
            view["card_kind"] = {"enemy": "enemies", "npc": "npcs", "object": "items"}.get(ent.kind, "items")
            view["row"] = _public_card_row(ent)
            view["title"] = view["title"] or ent.name
    elif kind == "map":
        view["map"] = _public_map(app)
    elif kind == "battle":
        view["battle"] = _public_battle(app, ref or c.current_location or "")
    view["art_url"] = public_url(view["art"])
    if isinstance(view.get("row"), dict):
        view["row"]["art_url"] = public_url(str(view["row"].get("art") or ""))
    out["show"] = view
    return out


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


def _public_map(app) -> dict:
    c = app.engine.campaign
    known = _known_places(c)
    layout = _layout(c, app.scenario.starting_location or c.current_location or "")
    pos = app.gm_desk().data["map"].get("pos") or {}
    places = [e for e in c.entities.values() if e.kind == "location" and e.id in known]
    nodes = [{"id": e.id, "name": e.name, "pos": pos.get(e.id) or layout.get(e.id) or [0.5, 0.5],
              "here": e.id == c.current_location} for e in sorted(places, key=lambda e: e.name)]
    ids = {n["id"] for n in nodes}
    edges = sorted({tuple(sorted((e.id, x))) for e in places
                    for x in e.data.get("exits") or [] if x in ids})
    return {"nodes": nodes, "edges": [list(e) for e in edges]}


def _on_grid(value, size: int) -> int:
    """A token coordinate kept on the board after the grid shrinks."""
    return max(0, min(int(size) - 1, int(value or 0)))


def battle_board(app, location: str) -> dict:
    """The battle grid for a place, with default tokens for who is there."""
    c = app.engine.campaign
    desk = app.gm_desk()
    board = desk.data["battle"].setdefault(location, {})
    board.setdefault("cols", 16)
    board.setdefault("rows", 10)
    board.setdefault("cell_feet", 5)
    board.setdefault("fog", False)
    board.setdefault("revealed", [])
    board.setdefault("tokens", {})
    board.setdefault("markers", [])
    tokens = board["tokens"]
    here = c.current_location == location
    present = []
    if here:
        present += [("pc", e) for e in _pcs(c)]
    present += [("enemy", e) for e in c.entities.values()
                if e.kind == "enemy" and e.data.get("location") == location and e.alive()]
    present += [("npc", e) for e in c.entities.values()
                if e.kind == "npc" and e.data.get("location") == location]
    cols, rows = int(board["cols"]), int(board["rows"])
    slots = {"pc": (1, rows // 2), "enemy": (cols - 2, rows // 2), "npc": (cols // 2, 1)}
    counts: dict[str, int] = {}
    live = []
    for kind, ent in present:
        live.append(ent.id)
        if ent.id not in tokens:
            n = counts.get(kind, 0)
            counts[kind] = n + 1
            x0, y0 = slots[kind]
            tokens[ent.id] = {"x": max(0, min(cols - 1, x0 + (n // rows) * (1 if kind == "pc" else -1))),
                              "y": (y0 + n) % rows,
                              "hidden": kind == "enemy"}
    out_tokens = []
    for tid, tok in tokens.items():
        ent = c.entities.get(tid)
        if tid not in live:
            continue
        out_tokens.append({
            "id": tid, "name": ent.name if ent is not None else tid,
            "kind": ent.kind if ent is not None else "marker",
            "x": _on_grid(tok.get("x"), cols), "y": _on_grid(tok.get("y"), rows),
            "hidden": bool(tok.get("hidden")),
            "hp": ent.hp if ent is not None else None,
            "max_hp": ent.max_hp if ent is not None else None,
            "art": str((ent.data.get("portrait") or ent.data.get("art") or "") if ent is not None else ""),
        })
    for m in board["markers"]:
        if isinstance(m, dict):
            out_tokens.append({"id": m.get("id"), "name": m.get("label") or "Marker", "kind": "marker",
                               "x": _on_grid(m.get("x"), cols), "y": _on_grid(m.get("y"), rows),
                               "hidden": bool(m.get("hidden")), "hp": None, "max_hp": None, "art": ""})
    loc = c.entities.get(location)
    return {
        "location": location, "name": loc.name if loc is not None else location,
        "art": str(loc.data.get("art") or "") if loc is not None else "",
        "cols": cols, "rows": rows, "cell_feet": int(board["cell_feet"]),
        "fog": bool(board["fog"]), "revealed": [list(x) for x in board["revealed"]],
        "tokens": out_tokens,
    }


def _public_battle(app, location: str) -> dict:
    board = battle_board(app, location)
    shown = {tuple(x) for x in board["revealed"]}

    def visible(tok) -> bool:
        if tok["hidden"]:
            return False
        return not board["fog"] or (tok["x"], tok["y"]) in shown

    board["tokens"] = [dict(t, hp=None, max_hp=None) if t["kind"] == "enemy" else t
                       for t in board["tokens"] if visible(t)]
    return board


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


def _advance_time(desk: Desk, minutes: int) -> None:
    cal = desk.data["calendar"]
    total = (int(cal.get("day") or 1) - 1) * DAY_MINUTES + int(cal.get("minute") or 0) + int(minutes)
    total = max(0, total)
    cal["day"] = total // DAY_MINUTES + 1
    cal["minute"] = total % DAY_MINUTES


def _roll_index(app, n: int, purpose: str) -> int:
    if n <= 1:
        return 0
    rec = app.engine.roll(f"1d{n}", actor="gm", purpose=purpose)
    return max(0, min(n - 1, int(rec.total) - 1))


def _log_roll(desk: Desk, label: str, text: str, total=None) -> dict:
    row = {"id": new_id("gr"), "label": label, "text": text}
    if total is not None:
        row["total"] = total
    desk.data["rolls"] = ([row] + list(desk.data["rolls"]))[:40]
    return row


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


def generate_npc(app, genre: str) -> dict:
    first, last = NAMES.get(genre, NAMES["fantasy"])
    pick = lambda rows, why: rows[_roll_index(app, len(rows), why)]
    return {
        "name": f"{pick(first, 'npc name')} {pick(last, 'npc surname')}",
        "role": pick(ROLES.get(genre, ROLES["fantasy"]), "npc role"),
        "personality": pick(TRAITS, "npc trait"),
        "motivations": pick(MOTIVATIONS, "npc motive"),
        "look": pick(LOOKS, "npc look"),
        "voice": pick(VOICES, "npc voice"),
    }


def generate_shop(app, genre: str, kit: dict, size: int) -> dict:
    c = app.engine.campaign
    stock = {row["id"]: row for row in _kit_rows(kit, "items")}
    for e in c.entities.values():
        if e.kind == "object" and not e.data.get("improvised") and e.id not in stock:
            stock[e.id] = {"id": e.id, "name": e.name, "kind": e.data.get("kind") or ""}
    pool = sorted(stock.values(), key=lambda r: r["id"])
    first, last = NAMES.get(genre, NAMES["fantasy"])
    kind = SHOPS.get(genre, SHOPS["fantasy"])
    owner = f"{first[_roll_index(app, len(first), 'shopkeeper')]} {last[_roll_index(app, len(last), 'shopkeeper')]}"
    shop_kind = kind[_roll_index(app, len(kind), "shop kind")]
    rows = []
    taken: set[str] = set()
    for _ in range(min(max(1, size), len(pool))):
        row = pool[_roll_index(app, len(pool), "shop stock")]
        if row["id"] in taken:
            row = next((r for r in pool if r["id"] not in taken), row)
        taken.add(row["id"])
        base = {"weapon": 12, "armor": 20, "consumable": 3, "clue": 1, "light": 4}.get(str(row.get("kind") or ""), 6)
        price = base + _roll_index(app, max(2, base), "shop price")
        rows.append({"id": row["id"], "name": row.get("name") or row["id"],
                     "kind": str(row.get("kind") or ""), "price": price})
    return {"name": f"{owner}'s {shop_kind}", "owner": owner, "kind": shop_kind, "stock": rows}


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
    d = desk.data
    genre = genre_for(c.ruleset)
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
        minutes = steps * int(d["calendar"].get("travel_minutes") or 30)
        _advance_time(desk, minutes)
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
    elif op == "map_pos":
        loc = _location(c, _need(body, "location"))
        x = min(0.97, max(0.03, float(body.get("x") or 0)))
        y = min(0.95, max(0.05, float(body.get("y") or 0)))
        d["map"].setdefault("pos", {})[loc.id] = [round(x, 3), round(y, 3)]
        out["message"] = f"Moved {loc.name} on the map."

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
        d["initiative"] = {"order": [], "turn": 0, "round": 0}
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

    # -- clocks, time, weather ---------------------------------------------------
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
    elif op == "time":
        minutes = int(body.get("minutes") or 0)
        _advance_time(desk, minutes)
        out["message"] = calendar_label(d["calendar"])
    elif op == "calendar":
        cal = d["calendar"]
        for key in ("day", "minute", "travel_minutes"):
            if body.get(key) is not None:
                cal[key] = max(0 if key != "day" else 1, int(body[key]))
        if isinstance(body.get("months"), list) and body["months"]:
            cal["months"] = [str(m) for m in body["months"] if str(m).strip()][:24] or CALENDAR_MONTHS
        if body.get("share") is not None:
            cal["share"] = bool(body["share"])
            cal["share_set"] = True
        out["message"] = calendar_label(cal)
    elif op == "weather_roll":
        rows = WEATHER.get(genre, WEATHER["fantasy"])
        label, climate = rows[_roll_index(app, len(rows), "weather")]
        d["weather"] = {"label": label, "climate": climate}
        _log_roll(desk, "Weather", label)
        if body.get("apply") and climate and c.current_location:
            c.entities[c.current_location].data["environment"] = climate
        out["message"] = label
    elif op == "weather_set":
        d["weather"] = {"label": str(body.get("label") or ""), "climate": str(body.get("climate") or "")}
        out["message"] = d["weather"]["label"] or "Weather cleared."

    # -- dice, tables, generators ------------------------------------------------
    elif op == "roll":
        formula = _need(body, "formula")
        try:
            rec = eng.roll(formula, actor="gm", purpose=str(body.get("label") or "GM roll"))
        except Exception as exc:  # DiceError
            raise EngineError(f"cannot roll {formula!r}: {exc}") from exc
        row = _log_roll(desk, str(body.get("label") or formula), f"{formula} → {rec.total} {rec.dice}", rec.total)
        if body.get("public"):
            _say(app, f"The GM rolls {formula}: {rec.total}.", role="system")
        out["roll"] = row
        out["message"] = f"{formula} = {rec.total}"
    elif op == "table_roll":
        tid = _need(body, "table")
        table = next((t for t in _tables(app, desk, genre, kit) if t["id"] == tid), None)
        if table is None or not table["rows"]:
            raise EngineError("that table is empty")
        pick = table["rows"][_roll_index(app, len(table["rows"]), f"table {tid}")]
        out["roll"] = _log_roll(desk, table["name"], pick)
        out["message"] = pick
    elif op == "table_save":
        name = _need(body, "name")
        rows = [str(r).strip() for r in (body.get("rows") or []) if str(r).strip()]
        if not rows:
            raise EngineError("a table needs at least one row")
        tid = str(body.get("id") or "") or new_id("tbl")
        d["tables"] = [t for t in d["tables"] if t.get("id") != tid] + [{"id": tid, "name": name, "rows": rows}]
        out["table"] = tid
        out["message"] = f"Saved table {name}."
    elif op == "table_delete":
        tid = _need(body, "table")
        d["tables"] = [t for t in d["tables"] if t.get("id") != tid]
        out["message"] = "Table deleted."
    elif op == "generate_npc":
        d["generated"]["npc"] = generate_npc(app, genre)
        out["message"] = d["generated"]["npc"]["name"]
    elif op == "generate_shop":
        d["generated"]["shop"] = generate_shop(app, genre, kit, int(body.get("size") or 5))
        out["message"] = d["generated"]["shop"]["name"]

    # -- initiative --------------------------------------------------------------
    elif op == "init_roll":
        here = c.current_location
        fighters = [(pc, "pc") for pc in pcs if pc.alive()]
        fighters += [(e, "enemy") for e in c.entities.values()
                     if e.kind == "enemy" and e.alive() and e.data.get("location") == here]
        order = []
        for ent, kind in fighters:
            rec = eng.roll("1d20", actor="gm", purpose=f"initiative {ent.name}")
            order.append({"id": ent.id, "name": ent.name, "kind": kind, "value": int(rec.total)})
        order.sort(key=lambda r: (-r["value"], r["kind"] != "pc", r["name"]))
        d["initiative"] = {"order": order, "turn": 0, "round": 1 if order else 0}
        out["message"] = "Initiative rolled." if order else "Nobody here to fight."
    elif op == "init_set":
        rid = _need(body, "id")
        init = d["initiative"]
        row = next((r for r in init["order"] if r["id"] == rid), None)
        if row is None:
            ent = _entity(c, rid)
            row = {"id": ent.id, "name": ent.name, "kind": ent.kind, "value": 0}
            init["order"].append(row)
            init["round"] = init["round"] or 1
        row["value"] = int(body.get("value") or 0)
        current = init["order"][init["turn"]]["id"] if init["order"] and init["turn"] < len(init["order"]) else None
        init["order"].sort(key=lambda r: (-r["value"], r["kind"] != "pc", r["name"]))
        init["turn"] = next((i for i, r in enumerate(init["order"]) if r["id"] == current), 0)
        out["message"] = f"{row['name']}: {row['value']}."
    elif op == "init_drop":
        rid = _need(body, "id")
        init = d["initiative"]
        init["order"] = [r for r in init["order"] if r["id"] != rid]
        init["turn"] = min(init["turn"], max(0, len(init["order"]) - 1))
        out["message"] = "Removed from the order."
    elif op in ("init_next", "init_prev"):
        init = d["initiative"]
        n = len(init["order"])
        if not n:
            raise EngineError("roll initiative first")
        step = 1 if op == "init_next" else -1
        turn = int(init["turn"]) + step
        if turn >= n:
            turn = 0
            init["round"] = int(init["round"] or 1) + 1
        elif turn < 0:
            turn = n - 1
            init["round"] = max(1, int(init["round"] or 1) - 1)
        init["turn"] = turn
        out["message"] = f"Round {init['round']}: {init['order'][turn]['name']}."
    elif op == "init_clear":
        d["initiative"] = {"order": [], "turn": 0, "round": 0}
        out["message"] = "Initiative cleared."

    # -- notes ---------------------------------------------------------------------
    elif op == "note_save":
        title = str(body.get("title") or "").strip() or "Untitled note"
        text = str(body.get("body") or "")
        nid = str(body.get("id") or "") or new_id("note")
        notes = [n for n in d["notes"] if n.get("id") != nid]
        old = next((n for n in d["notes"] if n.get("id") == nid), None)
        notes.insert(0, {"id": nid, "title": title, "body": text,
                         "pinned": bool(body.get("pinned", (old or {}).get("pinned", False))),
                         "updated": calendar_label(d["calendar"])})
        d["notes"] = notes
        out["note"] = nid
        out["message"] = f"Saved {title}."
    elif op == "note_delete":
        nid = _need(body, "id")
        d["notes"] = [n for n in d["notes"] if n.get("id") != nid]
        out["message"] = "Note deleted."
    elif op == "sticky_save":
        text = _need(body, "text")
        sid = str(body.get("id") or "") or new_id("sticky")
        d["stickies"] = [s for s in d["stickies"] if s.get("id") != sid] + [
            {"id": sid, "text": text, "tone": str(body.get("tone") or "amber")}]
        out["message"] = "Sticky saved."
    elif op == "sticky_delete":
        sid = _need(body, "id")
        d["stickies"] = [s for s in d["stickies"] if s.get("id") != sid]
        out["message"] = "Sticky removed."
    elif op == "export_log":
        path = _export_log(app)
        out["path"] = str(path) if path else ""
        out["message"] = f"Session log saved to {path}." if path else "This table has no save folder."
    elif op == "narrate":
        text = _need(body, "text")
        _say(app, text)
        out["message"] = "Narrated."

    # -- battle map ----------------------------------------------------------------
    elif op.startswith("battle_"):
        location = str(body.get("location") or c.current_location or "")
        _location(c, location)
        battle_board(app, location)
        board = d["battle"][location]
        if op == "battle_grid":
            board["cols"] = max(4, min(40, int(body.get("cols") or board["cols"])))
            board["rows"] = max(4, min(30, int(body.get("rows") or board["rows"])))
            if body.get("cell_feet") is not None:
                board["cell_feet"] = max(1, int(body["cell_feet"]))
            out["message"] = f"Grid {board['cols']} × {board['rows']}."
        elif op == "battle_token":
            tid = _need(body, "token")
            x = max(0, min(int(board["cols"]) - 1, int(body.get("x") or 0)))
            y = max(0, min(int(board["rows"]) - 1, int(body.get("y") or 0)))
            marker = next((m for m in board["markers"] if m.get("id") == tid), None)
            if marker is not None:
                marker.update(x=x, y=y)
            else:
                board["tokens"].setdefault(tid, {}).update(x=x, y=y)
            out["message"] = "Token moved."
        elif op == "battle_hide":
            tid = _need(body, "token")
            hidden = bool(body.get("hidden"))
            marker = next((m for m in board["markers"] if m.get("id") == tid), None)
            (marker if marker is not None else board["tokens"].setdefault(tid, {}))["hidden"] = hidden
            out["message"] = "Hidden from players." if hidden else "Shown to players."
        elif op == "battle_fog":
            if body.get("enabled") is not None:
                board["fog"] = bool(body["enabled"])
            if body.get("clear"):
                board["revealed"] = []
            if body.get("reveal_all"):
                board["revealed"] = [[x, y] for x in range(int(board["cols"])) for y in range(int(board["rows"]))]
            cells = body.get("cells") or []
            reveal = bool(body.get("reveal", True))
            have = {tuple(x) for x in board["revealed"]}
            for cell in cells:
                if isinstance(cell, (list, tuple)) and len(cell) == 2:
                    key = (int(cell[0]), int(cell[1]))
                    if reveal:
                        have.add(key)
                    else:
                        have.discard(key)
            board["revealed"] = sorted([list(k) for k in have])
            out["message"] = "Fog updated."
        elif op == "battle_marker":
            label = _need(body, "label")
            board["markers"].append({"id": new_id("mk"), "label": label,
                                     "x": int(body.get("x") or 0), "y": int(body.get("y") or 0),
                                     "hidden": bool(body.get("hidden"))})
            out["message"] = f"Marker {label} placed."
        elif op == "battle_marker_remove":
            mid = _need(body, "token")
            board["markers"] = [m for m in board["markers"] if m.get("id") != mid]
            out["message"] = "Marker removed."
        else:
            raise EngineError(f"unknown battle action {op!r}")

    # -- what the players see ------------------------------------------------------
    elif op == "show":
        kind = _need(body, "kind")
        if kind not in SHOW_KINDS:
            raise EngineError(f"cannot show {kind!r}")
        ref = str(body.get("ref") or "")
        if kind == "card":
            _entity(c, ref)
        d["show"] = {"kind": kind, "ref": ref, "title": str(body.get("title") or ""),
                     "text": str(body.get("text") or ""), "art": str(body.get("art") or "")}
        out["message"] = "Showing it to the players."
    elif op == "show_clear":
        d["show"] = _default_desk()["show"]
        out["message"] = "Player screen cleared."
    elif op == "curtain":
        d["curtain"] = bool(body.get("on"))
        out["message"] = "Curtain down." if d["curtain"] else "Curtain up."
    elif op == "set_save":
        name = _need(body, "name")
        sid = str(body.get("id") or "") or new_id("set")
        d["sets"] = [s for s in d["sets"] if s.get("id") != sid] + [
            {"id": sid, "name": name, "show": deepcopy(d["show"])}]
        out["message"] = f"Saved set {name}."
    elif op == "set_apply":
        sid = _need(body, "id")
        found = next((s for s in d["sets"] if s.get("id") == sid), None)
        if found is None:
            raise EngineError("there is no such set")
        d["show"] = deepcopy(found.get("show") or _default_desk()["show"])
        d["curtain"] = False
        out["message"] = f"Showing {found.get('name')}."
    elif op == "set_delete":
        sid = _need(body, "id")
        d["sets"] = [s for s in d["sets"] if s.get("id") != sid]
        out["message"] = "Set deleted."

    # -- sound ---------------------------------------------------------------------
    elif op == "sound":
        for key in ("ambience", "music"):
            if key in body:
                name = str(body.get(key) or "").strip()
                if "/" in name or "\\" in name or name.startswith("."):
                    raise EngineError("pick a sound from the table's audio")
                d["sound"][key] = name
        out["message"] = "Sound updated."
    elif op == "sound_clear":
        d["sound"] = {"ambience": "", "music": ""}
        out["message"] = "Back to each place's own sound."
    else:
        raise EngineError(f"unknown GM action {op!r}")

    eng._save()
    desk.save()
    return out


def _export_log(app) -> Path | None:
    from .seats import campaign_sidecar

    c = app.engine.campaign
    path = campaign_sidecar(getattr(app.store, "path", None), c.id, "session-log.md")
    if path is None:
        return None
    lines = [f"# {app.scenario.title}", "", f"_{calendar_label(app.gm_desk().data['calendar'])}_", ""]
    for row in app.transcript:
        who = {"gm": "GM", "player": str(row.get("who") or "Player"), "system": "Table"}.get(
            str(row.get("role")), str(row.get("role") or ""))
        text = re.sub(r"\s+", " ", str(row.get("text") or "")).strip()
        if text:
            lines.append(f"**{who}:** {text}")
            lines.append("")
    notes = app.gm_desk().data["notes"]
    if notes:
        lines += ["## GM notes", ""]
        for note in notes:
            lines += [f"### {note.get('title')}", "", str(note.get("body") or ""), ""]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines), encoding="utf-8")
    return path
