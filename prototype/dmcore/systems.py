"""Ruleset profiles: the small contract shared by the UI, the GM, and the engine.

The prototype runs more than one game system. Rather than let the phone grow a
branch per ruleset (``if CoC … else …``), the server publishes a *profile*: the
capabilities this ruleset has and the labels its table uses. The UI renders from
those capabilities, and shared components — dialogue bubbles, item callouts — sit
above them and never change.

A profile is descriptive, not authoritative. The engine still validates every
action; a profile only tells the interface which controls to offer. Edits from
the rules editor are stored as JSON overlays and merged here on every read.
"""
from __future__ import annotations

import json
import re
from pathlib import Path

from . import book as books
from .rulings import catalog_for, merge_rules

# Every profile has the same keys, so the client can read them without guessing.
# ``sheet`` picks the character block: a dice-bound pool, a percentile sheet, or
# the simple d20 attributes of Ember-Lite.
_BASE = {
    "pool": False,
    "hands": False,
    "improvised": False,
    "reactions": False,
    "sanity": True,
    "conditions": True,
    "attributes": [],
    "labels": {},
}

PROFILES = {
    "dicebound": {
        **_BASE,
        "id": "dicebound",
        "name": "Dicebound",
        "family": "dicebound",
        "sheet": "dice",
        "pool": True,
        "hands": True,
        "improvised": True,
        "reactions": True,
        "attributes": ["Brawn", "Finesse", "Vision", "Resolve"],
        "labels": {
            "pool": "Pool",
            "round": "Roll the round",
            "look": "Look harder",
            "strike": "Bare fist",
            "hands": "Hands",
            "improvised": "Within reach",
            "sanity": "Sanity",
        },
    },
    "coc7": {
        **_BASE,
        "id": "coc7",
        "name": "Call of Cthulhu",
        "family": "brp",
        "sheet": "percentile",
        "attributes": [],
        "labels": {
            "sanity": "Sanity",
            "luck": "Luck",
            "look": "Search",
        },
    },
    "ember-lite": {
        **_BASE,
        "id": "ember-lite",
        "name": "Ember-Lite",
        "family": "ember",
        "sheet": "d20",
        "attributes": ["STR", "DEX", "WIS", "INT", "CHA"],
        "labels": {
            "look": "Search",
        },
    },
}


# Saved from the rules editor. A file overlays the built-in profile of the same id,
# or defines a profile the engine does not implement yet.
OVERLAY_DIR = Path(__file__).resolve().parent.parent / "rulesets"
# ``written`` is a ruleset the engine has no resolution model for.
_SHEETS = {"dice", "percentile", "d20", "written"}
_BOOL_KEYS = ("pool", "hands", "improvised", "reactions", "sanity", "conditions")
_ID = re.compile(r"^[a-z][a-z0-9-]{0,31}$")

# Blocks the GM and player screens are built from. ``when`` is the mechanic that
# puts the block on the table. ``zone`` is where it sits until someone drags it.
_PLAYER_ZONES = ("play", "hero", "pack", "off")
_GM_ZONES = ("scene", "table", "off")
_BLOCKS = (
    {"id": "scene", "face": "player", "zone": "play", "title": "Scene", "when": lambda p: True},
    {"id": "seen", "face": "player", "zone": "play", "title": "What you can see", "when": lambda p: True},
    {"id": "hands", "face": "player", "zone": "play", "title": "Hands", "when": lambda p: bool(p.get("hands"))},
    {"id": "improvised", "face": "player", "zone": "play", "title": "Improvised", "when": lambda p: bool(p.get("improvised"))},
    {"id": "actions", "face": "player", "zone": "play", "title": "Actions", "when": lambda p: True},
    {"id": "reactions", "face": "player", "zone": "play", "title": "Reactions", "when": lambda p: bool(p.get("reactions"))},
    {"id": "sheet", "face": "player", "zone": "hero", "title": "Character sheet", "when": lambda p: True},
    {"id": "conditions", "face": "player", "zone": "hero", "title": "Conditions", "when": lambda p: bool(p.get("conditions"))},
    {"id": "pack", "face": "player", "zone": "pack", "title": "Pack", "when": lambda p: True},
    {"id": "narration", "face": "gm", "zone": "scene", "title": "Narration", "when": lambda p: True},
    {"id": "advance", "face": "gm", "zone": "scene", "title": "Advance", "when": lambda p: True},
    {"id": "sheet", "face": "gm", "zone": "table", "title": "Character sheet", "when": lambda p: True},
    {"id": "readouts", "face": "gm", "zone": "table", "title": "Readouts", "when": lambda p: True},
    {"id": "combatants", "face": "gm", "zone": "table", "title": "Combatants", "when": lambda p: True},
)


def _blocks(profile: dict, face: str) -> list[dict]:
    return [block for block in _BLOCKS if block["face"] == face and block["when"](profile)]


def default_layout(profile: dict) -> dict:
    """Where each mechanic's block sits before anyone rearranges the screens."""
    layout = {
        "player": {zone: [] for zone in _PLAYER_ZONES},
        "gm": {zone: [] for zone in _GM_ZONES},
    }
    for block in _blocks(profile, "player"):
        layout["player"][block["zone"]].append(block["id"])
    for block in _blocks(profile, "gm"):
        layout["gm"][block["zone"]].append(block["id"])
    return layout


def normalize_layout(profile: dict, posted) -> dict:
    """Keep a saved arrangement, drop blocks the mechanics no longer offer, and
    append any new block to its default column.

    ``off`` is the shelf: a block the builder has taken off the screen. A block
    left there stays off. A block the mechanics just gained is placed, because
    nobody has shelved it yet.
    """
    base = default_layout(profile)
    raw = posted if isinstance(posted, dict) else {}
    result = {
        "player": {zone: [] for zone in _PLAYER_ZONES},
        "gm": {zone: [] for zone in _GM_ZONES},
    }
    for face, zones in (("player", _PLAYER_ZONES), ("gm", _GM_ZONES)):
        allowed = {block["id"] for block in _blocks(profile, face)}
        seen: set[str] = set()
        given = raw.get(face) if isinstance(raw.get(face), dict) else {}
        for zone in zones:
            items = given.get(zone) if isinstance(given.get(zone), list) else []
            for item in items:
                block_id = str(item)
                if block_id not in allowed or block_id in seen:
                    continue
                seen.add(block_id)
                result[face][zone].append(block_id)
        for zone, items in base[face].items():
            if zone == "off":
                continue
            for block_id in items:
                if block_id in seen:
                    continue
                seen.add(block_id)
                result[face][zone].append(block_id)
    return result


def _read_overlay(ruleset_id: str) -> dict | None:
    if not _ID.match(ruleset_id):
        return None
    path = OVERLAY_DIR / f"{ruleset_id}.json"
    if not path.is_file():
        return None
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    return data if isinstance(data, dict) else None


def profile_for(ruleset: str, *, book: bool = False) -> dict:
    """The capability profile for ``ruleset``.

    ``book`` adds the written rulebook the rules editor shows. The table and the
    engine do not ask for it.

    An unknown ruleset gets a plain d20 sheet rather than a crash: the engine has
    already refused to load it, so this is only a defensive fallback for callers
    that build a payload before validation. A saved overlay wins over the built-in
    labels and toggles. ``engine`` is true only when this process can actually run
    a scenario that names the ruleset.
    """
    key = str(ruleset or "").strip().lower()
    overlay = _read_overlay(key) if key else None
    if key in PROFILES:
        base = dict(PROFILES[key])
    elif overlay:
        base = {**_BASE, "id": key, "name": key, "sheet": "d20"}
    else:
        base = {**_BASE, "id": key or "unknown", "name": key or "Unknown", "sheet": "d20"}
    if overlay:
        if overlay.get("name"):
            base["name"] = str(overlay["name"])[:80]
        if overlay.get("sheet") in _SHEETS:
            base["sheet"] = overlay["sheet"]
        for flag in _BOOL_KEYS:
            if flag in overlay:
                base[flag] = bool(overlay[flag])
        if isinstance(overlay.get("attributes"), list):
            base["attributes"] = [
                str(a).strip()[:24] for a in overlay["attributes"] if str(a).strip()
            ][:12]
        if isinstance(overlay.get("labels"), dict):
            labels = dict(base.get("labels") or {})
            for label, text in overlay["labels"].items():
                name = str(label).strip()[:32]
                if name:
                    labels[name] = str(text)[:80]
            base["labels"] = labels
        if isinstance(overlay.get("notes"), str):
            base["notes"] = overlay["notes"][:500]
    base["notes"] = str(base.get("notes") or "")
    base["engine"] = key in PROFILES
    if key not in PROFILES:
        family = (overlay or {}).get("family")
        base["family"] = family if family in books.family_ids() else books.family_for_sheet(base["sheet"])
    saved_layout = (overlay or {}).get("layout") if isinstance((overlay or {}).get("layout"), dict) else None
    # Copy the mutable bits so a caller cannot edit the module's tables.
    merged = {
        **base,
        "attributes": list(base.get("attributes") or []),
        "labels": dict(base.get("labels") or {}),
    }
    merged["rules"] = merge_rules(merged.get("sheet"), (overlay or {}).get("rules"))
    tuned = merged["rules"].get("attributes") or merged["rules"].get("abilities")
    if tuned and not (overlay and isinstance(overlay.get("attributes"), list)):
        merged["attributes"] = list(tuned)
    if isinstance((overlay or {}).get("rules"), dict):
        posted_rules = overlay["rules"]
        if posted_rules.get("attributes"):
            merged["attributes"] = list(merged["rules"]["attributes"])
        elif posted_rules.get("abilities"):
            merged["attributes"] = list(merged["rules"]["abilities"])
        if isinstance(posted_rules.get("labels"), dict):
            merged["labels"] = {**merged["labels"], **merged["rules"]["labels"]}
    merged["layout"] = normalize_layout(merged, saved_layout)
    if book:
        merged["book"] = books.compose(
            merged["family"], merged["sheet"], merged["engine"], (overlay or {}).get("book"))
    return merged


def rules_catalog(sheet: str) -> list[dict]:
    return catalog_for(sheet)


def list_profiles() -> list[dict]:
    """Built-in rulesets plus any profile saved from the rules editor."""
    ids = set(PROFILES)
    if OVERLAY_DIR.is_dir():
        for path in OVERLAY_DIR.glob("*.json"):
            if _ID.match(path.stem):
                ids.add(path.stem)
    return [profile_for(ruleset_id, book=True) for ruleset_id in sorted(ids)]


def rulesets_payload() -> dict:
    """Everything the rules editor reads: the books, and what a book can hold."""
    return {
        "ok": True,
        "profiles": list_profiles(),
        "catalog": {sheet: catalog_for(sheet) for sheet in sorted(_SHEETS)},
        "families": books.family_list(),
        "chapters": books.CHAPTERS,
        "shapes": books.SHAPES,
        "lands_on": books.LANDS_ON,
    }


def _exists(ruleset_id: str) -> bool:
    return ruleset_id in PROFILES or (OVERLAY_DIR / f"{ruleset_id}.json").is_file()


def _new_id(name: str) -> str:
    """An unused id for a ruleset that so far only has a name."""
    stem = books.slug(name)
    if not stem:
        raise ValueError("a ruleset needs a name")
    candidate, n = stem, 1
    while _exists(candidate):
        n += 1
        tail = f"-{n}"
        candidate = stem[: 32 - len(tail)].rstrip("-") + tail
    return candidate


def delete_profile(ruleset_id: str) -> bool:
    """Remove what the rules editor saved for ``ruleset_id``.

    A ruleset made in the editor is gone. A built-in one goes back to the rules
    it shipped with.
    """
    key = str(ruleset_id or "").strip().lower()
    if not _ID.match(key) or not _exists(key):
        raise ValueError("no such ruleset")
    path = OVERLAY_DIR / f"{key}.json"
    if not path.is_file():
        return False
    path.unlink()
    return True


def save_profile(posted: dict) -> dict:
    """Write a ruleset overlay and return the merged profile.

    The numbers in ``rules`` are what the engine runs for that resolution model.
    The ``book`` is the written rulebook. A ruleset posted with a name and a
    family but no id is new: it gets an id and the family's book. Saving never
    makes a ruleset the engine can run.
    """
    if not isinstance(posted, dict):
        raise ValueError("a profile is required")
    if "sheet" in posted and posted.get("sheet") not in _SHEETS:
        raise ValueError("sheet must be dice, percentile, d20, or written")
    family = posted.get("family")
    if family is not None and family not in books.family_ids():
        raise ValueError("pick a family for the ruleset")
    if posted.get("id"):
        ruleset_id = str(posted["id"]).strip().lower()
        if not _ID.match(ruleset_id):
            raise ValueError("a ruleset id is a short lowercase name, like dicebound")
    else:
        if family is None:
            raise ValueError("pick a family for the ruleset")
        ruleset_id = _new_id(posted.get("name"))
    fresh = not _exists(ruleset_id)
    current = profile_for(ruleset_id, book=True)
    if posted.get("sheet") in _SHEETS:
        sheet = posted["sheet"]
    elif fresh and family is not None:
        sheet = books.family_sheet(family)
    else:
        sheet = current.get("sheet")
    if ruleset_id in PROFILES:
        family = current["family"]
    elif family is None:
        # An overlay saved before books existed names a sheet and no family.
        kept = not fresh and sheet == current.get("sheet")
        family = current["family"] if kept else books.family_for_sheet(sheet)
    out = {
        "id": ruleset_id,
        "name": str(posted.get("name") or current.get("name") or ruleset_id).strip()[:80],
        "family": family,
        "sheet": sheet,
        "notes": str(posted.get("notes") or "")[:500],
    }
    for flag in _BOOL_KEYS:
        out[flag] = bool(posted[flag]) if flag in posted else bool(current.get(flag))
    attributes = posted.get("attributes", current.get("attributes"))
    if not isinstance(attributes, list):
        raise ValueError("attributes must be a list")
    out["attributes"] = [str(a).strip()[:24] for a in attributes if str(a).strip()][:12]
    labels = posted.get("labels", current.get("labels"))
    if not isinstance(labels, dict):
        raise ValueError("labels must be a map")
    out["labels"] = {
        str(k).strip()[:32]: str(v)[:80]
        for k, v in labels.items() if str(k).strip()
    }
    out["rules"] = merge_rules(out["sheet"], posted.get("rules") if isinstance(posted.get("rules"), dict) else current.get("rules"))
    tuned = out["rules"].get("attributes") or out["rules"].get("abilities")
    if tuned:
        out["attributes"] = [str(a).strip()[:24] for a in tuned if str(a).strip()][:12]
    if "hand_slots" in out["rules"] and "hands" not in posted:
        out["hands"] = int(out["rules"]["hand_slots"]) > 0
    for flag in ("improvised", "reactions", "sanity", "conditions"):
        if flag in out["rules"] and flag not in posted:
            out[flag] = bool(out["rules"][flag])
    if isinstance(out["rules"].get("labels"), dict):
        out["rules"]["labels"] = {**out["rules"]["labels"], **out["labels"]}
        out["labels"] = dict(out["rules"]["labels"])
    posted_layout = posted.get("layout") if isinstance(posted.get("layout"), dict) else current.get("layout")
    out["layout"] = normalize_layout(out, posted_layout)
    if isinstance(posted.get("book"), dict):
        written = posted["book"]
    elif fresh or sheet != current.get("sheet") or family != current.get("family"):
        written = None  # the family's own book
    else:
        written = current["book"]
    engine = ruleset_id in PROFILES
    out["book"] = books.to_store(books.compose(family, sheet, engine, written))
    OVERLAY_DIR.mkdir(parents=True, exist_ok=True)
    path = OVERLAY_DIR / f"{ruleset_id}.json"
    path.write_text(json.dumps(out, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return profile_for(ruleset_id, book=True)
