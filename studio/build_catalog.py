"""Write the rules shelf the studio reads. The source is the same book the rules editor opens."""

import json
import re
import sys
from copy import deepcopy

from dmcore import creation, guides, kernels
from dmcore.book import CHAPTERS, LANDS_ON, SHAPES, compose, family_list, family_sheet
from dmcore.kit import BUILTIN_KINDS as KIT_KINDS, empty_kit, normalize_kit
from dmcore.rulings import normalize_ruling_sections
from dmcore.systems import (
    PROFILES, component_catalog, delete_profile, layout_zones, list_profiles,
    profile_for, profile_revision as revision, rules_catalog, save_profile,
)
from dmcore.systems import _normalize_credit
from dmcore.contract import PRESENTATION
from dmcore.world import empty_world, normalize_world


def _whole_text(value):
    if type(value) is int and not isinstance(value, bool):
        return value
    if type(value) is str and value.strip().lstrip("-").isdigit():
        return int(value)
    return None


def _slug(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", text.strip().lower()).strip("-")


def promote_resolution(entry: dict) -> dict:
    """Die, count, and rating become the dice object the compiler accepts.

    A leftover dice phrase is kept when those three are absent, so an
    ambiguous string is not replaced with a default roll.
    """
    sides = _whole_text(entry.get("die_sides"))
    count = _whole_text(entry.get("die_count"))
    rating_text = str(entry.get("rating") or "").strip()
    if sides is not None and count is not None:
        dice = {"die": sides, "count": count}
        if rating_text.lstrip("-").isdigit():
            dice["rating"] = int(rating_text)
        elif rating_text:
            dice["rating"] = _slug(rating_text)
        entry["dice"] = dice
    for key in ("die_sides", "die_count"):
        entry.pop(key, None)
    target = _whole_text(entry.get("target"))
    if target is not None:
        entry["target"] = target
    elif isinstance(entry.get("target"), str) and not entry["target"].strip():
        entry.pop("target", None)
    bands = entry.get("bands")
    if isinstance(bands, list):
        cleaned = []
        for band in bands:
            if not isinstance(band, dict):
                continue
            item = {
                "name": str(band.get("name") or ""),
                "consumer": str(band.get("consumer") or ""),
            }
            low = _whole_text(band.get("min"))
            high = _whole_text(band.get("max"))
            item["min"] = low if low is not None else band.get("min")
            item["max"] = high if high is not None else band.get("max")
            cleaned.append(item)
        entry["bands"] = cleaned
    return entry


def studio_entry(entry: dict) -> dict:
    """The editor's fields. A dice object comes back as die, count, and rating."""
    row = {"text": "", **deepcopy(entry)}
    dice = row.get("dice")
    if isinstance(dice, dict):
        if dice.get("die") is not None:
            row["die_sides"] = str(dice.get("die"))
        if dice.get("count") is not None:
            row["die_count"] = str(dice.get("count"))
        if dice.get("rating") is not None and not str(row.get("rating") or "").strip():
            row["rating"] = str(dice.get("rating"))
        row["dice"] = ""
    target = row.get("target")
    if isinstance(target, bool):
        pass
    elif isinstance(target, int):
        row["target"] = str(target)
    elif isinstance(target, dict):
        row["target"] = str(target.get("ref") or "")
    bands = row.get("bands")
    if isinstance(bands, list):
        shown = []
        for band in bands:
            if not isinstance(band, dict):
                continue
            shown.append({
                "name": str(band.get("name") or ""),
                "min": "" if band.get("min") is None else str(band.get("min")),
                "max": "" if band.get("max") is None else str(band.get("max")),
                "consumer": str(band.get("consumer") or ""),
            })
        row["bands"] = shown
    return row


ENTRY_FIELDS = {
    "rule": {},
    "resolution": {
        "shape": str, "dice": str, "job": str, "rating": str,
        "die_sides": str, "die_count": str, "target": str, "bands": list,
    },
    "stats": {"rating": str, "names": list},
    "track": {"size": int},
    "clock": {"size": int},
    "card": {"type": str, "plays": list, "cure": str},
    "table": {"die": str, "when": str, "ailments": bool, "rows": list},
}
ROW_FIELDS = {key: str for key in ("band", "name", "effect", "to", "cure")}
PLAY_FIELDS = {key: str for key in ("name", "cost", "effect")}
ENTRY_ID = re.compile(r"[a-z0-9][a-z0-9-]{0,39}")
CHAPTER_BY_ID = {row["id"]: row for row in CHAPTERS}


def screen_zones(layout: dict, face: str, zones: dict, catalog: list[dict]) -> list:
    source = layout.get(face) if isinstance(layout.get(face), dict) else {}
    available = {row["id"]: row for row in catalog if face in row["faces"]}
    return [
        {"id": zone, "title": title, "blocks": [
            {"id": block_id, "title": available[block_id]["title"],
             "group": available[block_id]["group"], "zones": available[block_id]["faces"][face]["zones"]}
            for block_id in source.get(zone, []) if block_id in available
        ]}
        for zone, title in zones.items()
    ]


_RAIL_ORDER = (
    ("play", "Play"),
    ("you", "You"),
    ("pack", "Pack"),
    ("journal", "Journal"),
    ("hands", "Hands"),
)
_RAIL_KNOWN = {key for key, _ in _RAIL_ORDER}


def screens_of(profile: dict, catalog: list[dict]) -> dict:
    layout = profile.get("layout") if isinstance(profile.get("layout"), dict) else {}
    rail = profile.get("rail") if isinstance(profile.get("rail"), dict) else {}
    icons = profile.get("rail_icons") if isinstance(profile.get("rail_icons"), dict) else {}
    tabs = []
    seen = set()
    for key, fallback in _RAIL_ORDER:
        label = rail.get(key)
        if label:
            tabs.append({
                "id": key,
                "label": str(label),
                "icon": str(icons.get(key) or ""),
            })
            seen.add(key)
        elif key != "hands":
            tabs.append({"id": key, "label": fallback, "icon": str(icons.get(key) or "")})
            seen.add(key)
    for key, label in rail.items():
        if key in seen or not label:
            continue
        tabs.append({
            "id": str(key),
            "label": str(label),
            "icon": str(icons.get(key) or ""),
        })
        seen.add(key)
    faces = {}
    for face, zones in layout_zones().items():
        zone_titles = dict(zones)
        if face == "player":
            layout_player = layout.get("player") if isinstance(layout.get("player"), dict) else {}
            for key in layout_player:
                if key not in zone_titles and key != "off":
                    zone_titles[key] = str(key).replace("-", " ").title()
            for tab in tabs:
                zone_id = "hero" if tab["id"] == "you" else tab["id"]
                if zone_id not in zone_titles and zone_id != "off":
                    zone_titles[zone_id] = tab["label"]
        faces[face] = screen_zones(layout, face, zone_titles, catalog)
    return {"rail": tabs, **faces}


def project_chapters(source: dict, family: str, order: list | None = None) -> list:
    required = guides.book_chapters(family)
    if order is None:
        order = [chapter for chapter in CHAPTER_BY_ID if source.get(chapter)]
    return [
        {**CHAPTER_BY_ID[chapter], "required": bool(required.get(chapter)),
         "entries": [studio_entry(entry) for entry in source.get(chapter, [])]}
        for chapter in order
    ]


def ruling_groups(profile: dict) -> dict:
    """The sheet's groups, or the grouping this ruleset has saved over them."""
    family = str(profile.get("family") or "")
    sheet = str(profile.get("sheet") or family_sheet(family) or "d20")
    stored = profile.get("ruling_sections")
    if isinstance(stored, list) and stored:
        try:
            return {"ruling_sections": normalize_ruling_sections(stored, sheet), "ruling_custom": True}
        except ValueError:
            pass
    return {"ruling_sections": rules_catalog(sheet), "ruling_custom": False}


def project(profile: dict, says: dict) -> dict:
    family = str(profile.get("family") or "")
    components = component_catalog(profile)
    return {
        "id": profile["id"],
        "name": profile["name"],
        "family": family,
        "says": says.get(family) or str(profile.get("voice") or ""),
        "art": str(profile.get("art") or ""),
        "credit": _normalize_credit(profile.get("credit")),
        "runs": bool(profile.get("engine")),
        "built_in": profile["id"] in PROFILES,
        "chapters": project_chapters(profile.get("book") or {}, family, profile.get("chapter_order")),
        "screens": screens_of(profile, components),
        "component_catalog": components,
        "revision": revision(profile),
        "flags": sync_capability_flags(profile),
        "mechanics": {
            **(profile.get("rules") or {}),
            **({"procedures": profile["procedures"]} if isinstance(profile.get("procedures"), dict) else {}),
            **({"catalogue": profile["mechanic_catalogue"]} if isinstance(profile.get("mechanic_catalogue"), list) and profile["mechanic_catalogue"] else {}),
            **({"pinned_check": profile["pinned_check"]} if isinstance(profile.get("pinned_check"), dict) else {}),
        },
        "wait_lines": profile.get("wait") or {},
        **ruling_groups(profile),
        "kernels": profile.get("kernels"),
        "runtime_status": profile["runtime_status"],
        "procedures_origin": str(profile.get("procedures_origin") or "none"),
        "procedures_revision": str(profile.get("procedures_revision") or ""),
        "kit": normalize_kit(profile.get("kit")),
        "world": normalize_world(profile.get("world")),
        "forked_from": str(profile.get("forked_from") or ""),
        "characters": [row for row in profile.get("characters") or [] if isinstance(row, dict)],
        "character_library": character_library(profile),
        **({"creation": profile["creation"]}
           if isinstance(profile.get("creation"), dict) and profile["creation"] else {}),
        **({"character": profile["character"]}
           if isinstance(profile.get("character"), dict) and profile["character"] else {}),
        "presentation": list(PRESENTATION),
    }


def character_library(profile: dict) -> dict:
    """The ruleset's character sheet and the premades it ships (read-only)."""
    ruleset = profile["id"]
    fields = ("id", "name", "concept", "draft", "sheet")
    shipped = creation.premades(ruleset, {**profile, "characters": []})
    own = creation.premades(ruleset, {**profile, "characters_replace": True})
    return {
        "schema": creation.schema(ruleset, profile),
        "shipped": [{key: row[key] for key in fields} for row in shipped],
        "own": [{key: row[key] for key in fields} for row in own],
    }


def check_character(request: dict) -> dict:
    """Check one builder draft against a saved ruleset (rolling a section when asked)."""
    profile = next((p for p in list_profiles() if p["id"] == request.get("id")), None)
    if profile is None:
        raise ValueError("Save this ruleset before building characters for it.")
    roll = request.get("roll") if isinstance(request.get("roll"), str) else None
    draft, result = creation.check_draft(profile["id"], request.get("sheet"), roll=roll,
                                         profile=profile)
    return {"rev": int(request.get("rev") or 0), "rolled": bool(roll), "sheet": draft,
            "result": result}


def light_reading(request: dict) -> dict:
    """What a place plays at, for the World page's test panel.

    The rules are the engine's (``dmcore.environment``); Studio only supplies the ruleset's
    world catalogue and the situation: a base climate, weather layers and a held light.
    """
    from dmcore import environment, world as worlds

    world = request.get("world") if isinstance(request.get("world"), dict) else {}
    severity, vision, sanity, entry = worlds.climate_tables(world)
    status = str(request.get("status") or "").strip().lower()
    if status not in (world.get("climates") or {}) and not environment.known_status(status):
        raise ValueError("Choose a climate from this ruleset's World.")
    weather = [str(w).strip().lower() for w in request.get("weather") or [] if str(w).strip()]
    try:
        held = max(0, int(request.get("held") or 0))
    except (TypeError, ValueError):
        held = 0
    sources = [{"name": "Held light", "light": held, "held": True, "lit": True}] if held else []
    reading = environment.light_reading(status, sources, severity, weather)
    level = reading["level"]
    return {
        **reading,
        "raw": {"vision": int(vision.get(status, 0)), "sanity": int(sanity.get(status, 0)),
                "entry_heal": int(entry.get(status, 0))},
        "effective": {"vision": int(vision.get(level, 0)), "sanity": int(sanity.get(level, 0)),
                      "entry_heal": environment.lit_entry_heal(status, entry.get(status), weather,
                                                               severity)},
    }


def sync_capability_flags(profile: dict) -> dict:
    """Prefer engine rule bools when both flag and rules carry the same switch."""
    rules = profile.get("rules") if isinstance(profile.get("rules"), dict) else {}
    flags = {
        key: bool(profile.get(key))
        for key in ("hands", "reactions", "improvised", "sanity", "conditions")
    }
    for key in ("reactions", "improvised", "sanity", "conditions"):
        if key in rules:
            flags[key] = bool(rules[key])
    if "hand_slots" in rules:
        try:
            slots = int(rules.get("hand_slots") or 0)
        except (TypeError, ValueError):
            slots = 0
        # Slots are authoritative when present — Off with 0 slots must stick.
        flags["hands"] = slots > 0
    return flags


def _studio_play(play: dict) -> dict:
    """A card play keeps a versioned effect. An unreadable shape is refused."""
    from dmcore.book import _clean_play
    from dmcore.procedures import OPS

    if not isinstance(play, dict):
        raise ValueError("a play is an ability")
    effect = play.get("effect")
    if isinstance(effect, dict) and effect.get("operation") is None and effect.get("kind") is None:
        if not any(key in effect for key in ("damage", "status", "status_rounds")):
            raise ValueError("unsupported effect")
    operation = effect.get("operation") if isinstance(effect, dict) else None
    if operation is not None and operation not in OPS:
        raise ValueError("unsupported effect")
    if "name" in play and not isinstance(play.get("name"), str):
        raise ValueError("Incorrect rulebook field type: name")
    return _clean_play(play)


def typed_fields(source: dict, schema: dict) -> dict:
    if not isinstance(source, dict):
        raise ValueError("Expected a rulebook object.")
    for key, value in source.items():
        if key in schema and type(value) is not schema[key]:
            raise ValueError(f"Incorrect rulebook field type: {key}")
    return {key: source[key] for key in schema if key in source}


def written_book(chapters: list, current: dict, *, fresh: bool = False) -> dict:
    """Translate a full draft, preserving engine-owned entries by reference only."""
    fixed = {row["id"]: chapter for chapter, rows in current.items()
             for row in rows if row.get("locked")}
    written = {}
    seen = set()
    if not isinstance(chapters, list):
        raise ValueError("Expected a list of chapters.")
    for chapter in chapters:
        chapter_id = chapter["id"]
        rows = chapter["entries"]
        if chapter_id not in CHAPTER_BY_ID or chapter_id in written:
            raise ValueError(f"Unknown or repeated chapter: {chapter_id}")
        if not isinstance(rows, list) or len(rows) > 60:
            raise ValueError("A chapter can contain at most 60 entries.")
        entries = written[chapter_id] = []
        for edit in rows:
            entry_id = edit["id"]
            if not isinstance(entry_id, str) or not ENTRY_ID.fullmatch(entry_id) or entry_id in seen:
                raise ValueError(f"Invalid or repeated entry ID: {entry_id}")
            seen.add(entry_id)
            if entry_id in fixed:
                if fixed[entry_id] != chapter_id:
                    raise ValueError(f"Cannot move protected entry {entry_id} to another chapter.")
                entries.append({"ref": entry_id})
                continue
            kind = edit["kind"]
            if kind not in ENTRY_FIELDS or edit.get("locked") or edit.get("runs") or "ref" in edit:
                raise ValueError(f"Unknown or protected entry kind: {kind}")
            entry = {"id": entry_id, "kind": kind, **typed_fields(
                edit, {"title": str, "text": str, **ENTRY_FIELDS[kind]})}
            if "names" in entry and any(type(name) is not str for name in entry["names"]):
                raise ValueError("Stat names must be strings.")
            if "plays" in entry:
                entry["plays"] = [_studio_play(play) for play in entry["plays"]]
            if "rows" in entry:
                entry["rows"] = [typed_fields(row, {**ROW_FIELDS, "does": str, "line": str,
                                                    "tier": str, "cost": dict})
                                 for row in entry["rows"]]
                for row in entry["rows"]:
                    if any(type(value) is not int for value in row.get("cost", {}).values()):
                        raise ValueError("Table row spend must use whole numbers.")
            if kind == "resolution":
                entry = promote_resolution(entry)
            if "shape" in entry and entry["shape"] not in {shape["id"] for shape in SHAPES}:
                raise ValueError("Pick a known resolution shape.")
            if any(row.get("to", "") not in LANDS_ON for row in entry.get("rows", [])):
                raise ValueError("Pick a known ailment destination.")
            entries.append(entry)
    for entry_id, chapter_id in fixed.items():
        # A first Engine save may only supply the profile shell. The core
        # inserts its family references automatically; none can be lost yet.
        if not fresh and entry_id not in seen:
            raise ValueError(f"Cannot remove protected entry {entry_id} from {chapter_id}.")
    return written


def _author_setting(value) -> bool:
    """A number, switch, list, die, or table an author added on a new ruleset."""
    if isinstance(value, bool) or isinstance(value, int):
        return True
    if isinstance(value, list) and all(isinstance(item, str) for item in value):
        return True
    if isinstance(value, str):
        count, _, sides = value.partition("d")
        return count.isdigit() and sides.isdigit() and int(count) >= 1 and int(sides) >= 2
    if isinstance(value, dict) and value and all(
        isinstance(item, int) and not isinstance(item, bool) for item in value.values()
    ):
        return True
    return False


def save_studio_book(draft: dict, says: dict) -> dict:
    """Apply exposed fields to the shared profile; the core rechecks under its write lock."""
    from dmcore.book import family_ids, family_sheet
    from dmcore.systems import PROFILES

    current = next((p for p in list_profiles() if p["id"] == draft["id"]), None)
    expected = draft["revision"]
    if not isinstance(expected, str) or (revision(current) if current is not None else "") != expected:
        raise ValueError("This ruleset changed on disk. Reopen Studio to load the latest version.")
    # A copy's first save starts from the ruleset it was copied from: its sheet,
    # tuned rules, protected chapters and creation rules come with it.
    source = None
    if current is None and isinstance(draft.get("forked_from"), str):
        source = next((p for p in list_profiles() if p["id"] == draft["forked_from"]), None)
    if current is not None:
        profile = dict(current)
    elif source is not None:
        profile = {key: deepcopy(value) for key, value in source.items()
                   if key not in ("revision", "runtime_status", "engine", "kernels")}
        profile.update(id=draft["id"], name=draft["name"],
                       forked_from=source.get("forked_from") or source["id"])
    else:
        profile = {key: draft[key] for key in ("id", "name", "family")}
    current_or_source = current if current is not None else source
    if isinstance(draft.get("name"), str) and draft["name"].strip():
        profile["name"] = draft["name"].strip()[:80]
    # Custom books can switch onto an authored resolution family (e.g. blank → pool).
    if (
        isinstance(draft.get("family"), str)
        and draft["family"] in family_ids()
        and (current is None or current.get("id") not in PROFILES)
    ):
        next_family = draft["family"]
        if next_family != profile.get("family"):
            profile["family"] = next_family
            profile["sheet"] = family_sheet(next_family)
            if next_family == "pool":
                profile.pop("kernels", None)
    baseline = current_or_source["book"] if current_or_source is not None else compose(
        profile["family"], family_sheet(profile["family"]), False)
    if current is None and not draft["chapters"]:
        # Legacy profile clients can create a book by passing its shell only.
        draft_chapters = project_chapters(baseline, profile["family"])
    else:
        draft_chapters = draft["chapters"]
    profile["book"] = written_book(draft_chapters, baseline, fresh=current is None)
    profile["chapter_order"] = list(profile["book"])
    screen = draft["screens"]
    if any(screen[face] for face in ("player", "gm")):
        profile["layout"] = {
            face: {zone["id"]: [block["id"] for block in zone["blocks"]] for zone in screen[face]}
            for face in ("player", "gm")
        }
    if "rail" in screen:
        if not isinstance(screen["rail"], list):
            raise ValueError("screens.rail must be a list of tabs.")
        posted = {}
        icons = {}
        for tab in screen["rail"]:
            if not isinstance(tab, dict):
                raise ValueError("Each rail tab must be an object.")
            tab_id = str(tab.get("id") or "").strip()
            label = str(tab.get("label") or "").strip()
            if not tab_id or not label:
                continue
            posted[tab_id] = label
            icon = str(tab.get("icon") or "").strip()
            if icon:
                icons[tab_id] = icon
        for key in _RAIL_KNOWN:
            if key not in posted:
                posted[key] = None
        # Clear customs that left the draft so systems can drop them.
        for key in list((profile.get("rail") or {})):
            if key not in posted and key not in _RAIL_KNOWN:
                posted[key] = None
        profile["rail"] = posted
        profile["rail_icons"] = icons
    for key in ("hands", "reactions", "improvised", "sanity", "conditions"):
        if key in draft.get("flags", {}):
            profile[key] = bool(draft["flags"][key])
    for field, target in (("mechanics", "rules"), ("wait_lines", "wait")):
        if field not in draft:
            continue
        if not isinstance(draft[field], dict):
            raise ValueError(f"{field} must be a mapping.")
        values = dict(draft[field])
        if field == "mechanics" and isinstance(values.get("procedures"), dict):
            profile["procedures"] = values.pop("procedures")
        if field == "mechanics":
            values.pop("catalogue", None)
            if "pinned_check" in values:
                pinned = values.pop("pinned_check")
                if pinned is None:
                    profile["pinned_check"] = None
                elif not isinstance(pinned, dict) or pinned.get("version") != 1:
                    raise ValueError("The pinned check must be a version 1 program.")
                else:
                    profile["pinned_check"] = pinned
        defaults = dict((current_or_source or {}).get(target) or {})
        author_sheet = str(profile.get("sheet") or family_sheet(str(profile.get("family") or "")) or "")
        # Allow die_kinds when the sheet's ruling defaults include them (Dicebound).
        if field == "mechanics" and "die_kinds" not in defaults:
            from dmcore.rulings import DEFAULTS
            sheet = str(profile.get("sheet") or family_sheet(profile.get("family") or "") or "")
            sample = (DEFAULTS.get(sheet) or {}).get("die_kinds")
            if isinstance(sample, dict) and isinstance(values.get("die_kinds"), dict):
                defaults["die_kinds"] = sample
        for key, value in values.items():
            if key not in defaults:
                if field == "mechanics" and author_sheet == "written" and _author_setting(value):
                    continue
                raise ValueError(f"Unknown or incorrectly typed {field} field: {key}")
            if type(value) is not type(defaults[key]):
                raise ValueError(f"Unknown or incorrectly typed {field} field: {key}")
        if values:
            profile[target] = {**defaults, **values}
    intent = draft.get("procedures_intent")
    if isinstance(intent, str) and intent.strip():
        intent = intent.strip()
        if intent not in ("keep", "replace", "clear"):
            raise ValueError("A procedures intent is keep, replace, or clear.")
        profile["procedures_intent"] = intent
    if draft.get("kernels") is not None:
        profile["kernels"] = draft["kernels"]
    if "kit" in draft:
        kit = draft["kit"]
        if not isinstance(kit, dict):
            raise ValueError("kit must be a mapping of template tables.")
        for kind in KIT_KINDS:
            if kind in kit and not isinstance(kit[kind], dict):
                raise ValueError(f"kit.{kind} must be a mapping of templates.")
        if "tables" in kit and not isinstance(kit.get("tables"), dict):
            raise ValueError("kit.tables must be a mapping of custom libraries.")
        if "kinds" in kit and not isinstance(kit.get("kinds"), list):
            raise ValueError("kit.kinds must be a list of library specs.")
        if "faces" in kit and not isinstance(kit.get("faces"), dict):
            raise ValueError("kit.faces must be a mapping of card layouts.")
        profile["kit"] = normalize_kit(kit)
    if "world" in draft:
        world = draft["world"]
        if world is None:
            profile["world"] = empty_world()
        elif not isinstance(world, dict):
            raise ValueError("world must be a mapping.")
        else:
            profile["world"] = normalize_world(world)
    if "art" in draft:
        art = draft["art"]
        if not isinstance(art, str):
            raise ValueError("art must be a string.")
        profile["art"] = art
    if "credit" in draft:
        profile["credit"] = _normalize_credit(draft.get("credit"))
    # The signed-in builder owns the catalog and saves it in place. Anyone else copies first.
    if draft.get("built_in") and not draft.get("as_owner"):
        raise ValueError("Catalog rulesets are read-only. Make a copy to edit.")
    if "characters" in draft:
        profile["characters"] = draft["characters"]
    if isinstance(draft.get("creation"), dict):
        profile["creation"] = draft["creation"]
    if isinstance(draft.get("character"), dict):
        profile["character"] = draft["character"]
    sheet = str(profile.get("sheet") or family_sheet(str(profile.get("family") or "")) or "d20")
    if draft.get("ruling_custom"):
        profile["ruling_sections"] = normalize_ruling_sections(draft.get("ruling_sections") or [], sheet)
    elif "ruling_custom" in draft:
        # This client owns the grouping. False means the sheet guide, not a frozen copy.
        profile["ruling_sections"] = None
    profile["revision"] = expected
    return project(save_profile(profile), says)


def main() -> None:
    families = [
        {"id": row["id"], "name": row["name"], "says": row["says"],
         "chapters": project_chapters(compose(row["id"], row["sheet"], False), row["id"])}
        for row in family_list()
    ]
    says = {row["id"]: row["says"] for row in families}
    if sys.argv[1:] in (["--save"], ["--reset"], ["--check-kernels"], ["--preview-kernels"],
                        ["--preview-quorum"], ["--check-character"], ["--light-reading"]):
        try:
            draft = json.load(sys.stdin)
            if sys.argv[1] == "--check-character":
                result = check_character(draft)
            elif sys.argv[1] == "--light-reading":
                result = light_reading(draft)
            elif sys.argv[1] == "--check-kernels":
                result = kernels.validate(draft.get("kernels"))
            elif sys.argv[1] == "--preview-kernels":
                result = kernels.preview(draft.get("kernels"), draft.get("action"), draft.get("face", 1))
            elif sys.argv[1] == "--preview-quorum":
                result = preview_quorum(draft)
            elif sys.argv[1] == "--reset":
                result = reset_studio_book(draft, says)
            else:
                result = save_studio_book(draft, says)
            json.dump(result, sys.stdout)
        except (KeyError, OSError, TypeError, ValueError) as err:
            raise SystemExit(str(err)) from None
        return
    books = [project(profile, says) for profile in list_profiles()]
    books.sort(key=lambda book: (not book["runs"], book["name"].lower()))
    json.dump({"families": families, "books": books, "kernel_catalog": kernels.vocabulary(),
               "component_catalog": component_catalog(), "layout_zones": layout_zones()}, sys.stdout)


def runtime_dump() -> dict:
    """Built-in profiles and family books Studio can project without Python."""
    import hashlib
    import tempfile
    from pathlib import Path

    from dmcore.book import compose, family_sheet
    from dmcore.creation import premades, schema
    from dmcore.systems import OVERLAY_DIR, PROFILES, _SHEETS, rules_catalog

    families = [
        {"id": row["id"], "name": row["name"], "says": row["says"],
         "sheet": row["sheet"],
         "chapters": project_chapters(compose(row["id"], row["sheet"], False), row["id"])}
        for row in family_list()
    ]
    says = {row["id"]: row["says"] for row in families}
    overlay_hashes = {}
    overlay_text = {}
    if OVERLAY_DIR.is_dir():
        for path in sorted(OVERLAY_DIR.glob("*.json")):
            raw = path.read_bytes()
            overlay_hashes[path.stem] = hashlib.sha256(raw).hexdigest()
            overlay_text[path.stem] = raw.decode("utf-8")
    projected = [project(profile, says) for profile in list_profiles()]
    projected.sort(key=lambda book: (not book["runs"], book["name"].lower()))
    from dmcore import systems
    previous = systems.OVERLAY_DIR
    with tempfile.TemporaryDirectory() as empty:
        systems.OVERLAY_DIR = Path(empty)
        try:
            profiles = {key: profile_for(key, book=True) for key in sorted(PROFILES)}
            creation = {}
            shipped = {}
            for key, profile in profiles.items():
                creation[key] = schema(key, profile)
                shipped[key] = premades(key, {**profile, "characters": []})
        finally:
            systems.OVERLAY_DIR = previous
    return {
        "profiles": profiles,
        "families": families,
        "says": says,
        "family_books": {
            row["id"]: compose(row["id"], family_sheet(row["id"]), False)
            for row in family_list()
        },
        "kernel_catalog": kernels.vocabulary(),
        "component_catalog": component_catalog(),
        "layout_zones": layout_zones(),
        "creation": creation,
        "shipped": shipped,
        "builtin_ids": sorted(PROFILES),
        "rulings": {sheet: rules_catalog(sheet) for sheet in sorted(_SHEETS)},
        "presentation": list(PRESENTATION),
        "overlay_hashes": overlay_hashes,
        "overlay_text": overlay_text,
        "books": projected,
    }

def preview_quorum(draft: dict) -> dict:
    """One Quorum move on an isolated sample Pulse, with the draft pinned directly onto it.
    The catalog's pool preview has no campaign, so the real engine runs on sample seats."""
    from dmcore.dice import Roller
    from dmcore.engine import Engine, EngineError
    from dmcore.engines.quorum import DEFAULT_ATTENTION, DEFAULT_TICKS, ROLES
    from dmcore.frame_play import catalogue_program
    from dmcore.state import Campaign, Entity, _spec_digest, pin_declarative_runtime
    from dmcore import kernels

    move, role = draft["action"], draft["role"]
    spec = kernels.validate(draft["kernels"])
    rows = {row["id"]: row for row in spec["protocol"]["moves"]}
    if move not in rows or role not in ROLES:
        raise ValueError("Choose a Quorum move and role to preview.")
    op = rows[move].get("op") or {
        "cite": "add_cites", "challenge": "open_challenge", "revise": "amend_warrant",
        "propose": "insert_warrant", "retrieve": "reveal_fact", "seal": "seal_frame",
        "pass": "wait",
    }.get(move)
    check = None
    if any("op" in row for row in spec["protocol"]["moves"]):
        from pathlib import Path

        absorb = json.loads((Path(__file__).resolve().parents[1] / "engine" / "dmcore" / "checks" / "absorb.json").read_text(encoding="utf-8"))
        pinned = {
            "ruleset": "studio-quorum-preview", "family": "quorum",
            "program": absorb["program"], "receipt": absorb.get("receipt", "outcome"),
            "rules": dict(absorb["defaults"]),
            "frame": catalogue_program("frame-v1", spec),
        }
        check = {"kind": "checks", "executor": "rust", "spec": pinned, "digest": _spec_digest(pinned)}
    campaign = Campaign("studio-preview", "studio-preview", "studio-quorum-preview",
                        runtime=pin_declarative_runtime(spec, "studio-preview", check=check))
    seat = Entity("sample", "pc", "Sample seat", {"role": role, "attention": DEFAULT_ATTENTION})
    partner = Entity("partner", "pc", "Partner seat", {"role": "composer"})
    fact = {"id": "signal", "text": "The relay is online."}
    warrant = {"id": "relay", "text": "The relay answered.", "author": "partner",
               "cites": ["signal"]}
    state = {"frame": [warrant], "ledger": [fact], "ticks": DEFAULT_TICKS, "opacity": 1,
             "max_drift": 3, "drift": 0, "pulse": 1, "locked": False, "failed": False,
             "fail_reason": "", "seals": {}, "challenges": [],
             "cache": [{"id": "relay-log", "text": "The relay logged an arrival."}],
             "acted_this_pulse": ["partner"]}
    if op in ("add_cites", "amend_warrant"):
        state["challenges"] = [{"warrant": "relay", "by": "partner", "due_pulse": 1}]
    meta = Entity("__quorum__", "meta", "Quorum", state)
    campaign.entities = {entity.id: entity for entity in (seat, partner, meta)}
    engine = Engine(campaign, roller=Roller(seed=0), persist=False)

    def snapshot():
        view = engine.quorum_snapshot()
        return {"attention": seat.data["attention"], "ticks": view["ticks"], "drift": view["drift"],
                "seals": len(view["seals"]), "open_challenges": len(view["challenges"]),
                "status": campaign.status}

    before = snapshot()
    blocked = None
    fields = {
        "insert_warrant": {"id": "arrival", "text": "An arrival was logged.", "cites": ["signal"]},
        "open_challenge": {"warrant": "relay"},
        "add_cites": {"warrant": "relay", "cites": ["signal"]},
        "amend_warrant": {"warrant": "relay", "text": "The relay is online."},
    }
    try:
        engine.quorum_move(seat.id, move, **fields.get(op, {}))
    except EngineError as exc:
        blocked = str(exc)
    return {"before": before, "after": snapshot(), "blocked": blocked}


def reset_studio_book(draft: dict, says: dict) -> dict:
    key = draft["id"]
    if key not in PROFILES:
        raise ValueError("Only built-in rules profiles have defaults to restore.")
    current = profile_for(key, book=True)
    if revision(current) != draft["revision"]:
        raise ValueError("This ruleset changed on disk. Reload it before restoring defaults.")
    delete_profile(key, expected_revision=draft["revision"])
    return project(profile_for(key, book=True), says)


def table_rules() -> dict:
    """What the table host needs to play a ruleset by the older built-in rules.

    A shipped ruleset plays by its own file, so these come from the copies kept from before that.
    """
    from pathlib import Path

    from dmcore import systems

    shipped = systems.OVERLAY_DIR
    systems.OVERLAY_DIR = Path(__file__).resolve().parents[1] / "engine" / "tests" / "python_games" / "rulesets"
    try:
        return _table_rules()
    finally:
        systems.OVERLAY_DIR = shipped


def _table_rules() -> dict:
    import hashlib

    from dmcore import creation
    from dmcore.gm_desk import genre_for
    from dmcore.scenario import Location, Scenario
    from dmcore.systems import OVERLAY_DIR

    held = {}
    for key in sorted({*PROFILES, *(path.stem for path in OVERLAY_DIR.glob("*.json"))}):
        blank = Scenario(id=key, title=key, ruleset=key, starting_location="here",
                         locations={"here": Location(id="here", name="Here")})
        try:
            runtime = blank.build_campaign(key, seed=1).runtime or {}
        except ValueError:  # a book with no table of its own
            continue
        if runtime.get("kind") != "checks" and "check" not in runtime:
            continue
        profile, overlay = profile_for(key), OVERLAY_DIR / f"{key}.json"
        if profile.get("pool"):
            # A pool of dice is hurt by the omens its book lists.
            profile["book"] = profile_for(key, book=True)["book"]
        held[key] = {
            # The host works an edited ruleset out again from these.
            "shipped": key in PROFILES,
            "kit": shipped_kit(key, profile["sheet"]),
            **({"bare": bare_rules(key)[0]} if key in PROFILES and overlay.is_file() else {}),
            "edited": hashlib.sha256(overlay.read_bytes().replace(b"\r", b"")).hexdigest() if overlay.is_file() else "",
            "profile": profile,
            "runtime": runtime,
            "genre": genre_for(key),
            "sheet_schema": creation.schema(key, profile),
            "premades": [{name: row[name] for name in ("id", "name", "concept", "draft", "sheet")}
                         for row in creation.premades(key, profile) if not row["issues"]],
        }
    held["_families"] = family_rules(held)
    return held


def shipped_kit(key: str, sheet: str) -> dict:
    """The templates a ruleset has when its author wrote none."""
    from dmcore import kit, systems

    return kit.apply_engine_sheet(systems._with_catalog_kit(key, kit.normalize_kit({})), sheet)


def bare_rules(key: str, book: dict | None = None) -> tuple[dict, dict | None]:
    """A ruleset's rules and check pin when its folder holds only ``book``."""
    import tempfile
    from pathlib import Path

    from dmcore import systems

    kept = systems.OVERLAY_DIR
    with tempfile.TemporaryDirectory() as folder:
        systems.OVERLAY_DIR = Path(folder)
        try:
            if book is not None:
                (Path(folder) / f"{key}.json").write_text(json.dumps(book), encoding="utf-8")
            return systems.profile_for(key), systems.check_snapshot(key)
        finally:
            systems.OVERLAY_DIR = kept


def family_rules(held: dict) -> dict:
    """What a copied or written rulebook starts from, for each family that runs one."""
    from dmcore import systems, world

    families = {}
    for family, sheet in {**systems._AUTHORED_FAMILIES, "blank": "written"}.items():
        source = next((row["profile"]["id"] for row in held.values()
                       if row["profile"]["family"] == family and row["shipped"]), None)
        if family == "brp":
            source = "coc7"
        if family == "pool":
            source = "year-zero"
        book = {"family": family, "sheet": sheet}
        if source:
            program = {**systems.PROFILES, "year-zero": {"check_program": "thresholds"}}[source]
            book.update({name: program[name] for name in ("check_program", "action_programs")
                         if name in program})
        profile, runtime = bare_rules("own-book", book)
        families[family] = {"profile": profile, "genre": "fantasy", "premades": [],
                            "kit": shipped_kit("", sheet),
                            "runtime": runtime or {"kind": "checks", "executor": "rust", "spec": {}},
                            "sheet_schema": creation_schema(profile)}
    return {"families": families, "usual": {
        "world": world.normalize_world(world.normalize_world({})), "wait": dict(systems._WAIT_PLAIN),
        "journal": list(systems._JOURNAL_SECTIONS)}}


def creation_schema(profile: dict) -> dict:
    from dmcore import creation

    return creation.schema(profile["id"], profile)


def write_shipped() -> None:
    """Refresh the files Studio and the table host unpack instead of starting Python."""
    import gzip
    import zipfile
    import io
    from contextlib import redirect_stdout
    from pathlib import Path

    shelf = io.StringIO()
    sys.argv = sys.argv[:1]
    with redirect_stdout(shelf):
        main()
    folder = Path(__file__).resolve().parent / "catalog"
    for name, text in (("rules", shelf.getvalue()), ("catalog_runtime", json.dumps(runtime_dump()))):
        (folder / f"{name}.json.gz").write_bytes(gzip.compress(text.encode("utf-8"), mtime=0))
    with zipfile.ZipFile(folder.parents[1] / "core" / "data" / "table_rules.zip", "w") as shelf:
        for key, held in table_rules().items():
            entry = zipfile.ZipInfo(f"{key}.json", (1980, 1, 1, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            shelf.writestr(entry, json.dumps(held))


if __name__ == "__main__":
    if sys.argv[1:] == ["--runtime-dump"]:
        json.dump(runtime_dump(), sys.stdout)
    elif sys.argv[1:] == ["--write-shipped"]:
        write_shipped()
    else:
        main()
