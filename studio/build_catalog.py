"""Write the rules shelf the studio reads. The source is the same book the rules editor opens."""

import json
import sys

from dmcore import kernels
from dmcore.book import CHAPTERS, family_list
from dmcore.systems import (
    PROFILES, delete_profile, list_profiles, profile_for, profile_revision as revision, save_profile,
)


def entry_text(entry: dict) -> str:
    kind = str(entry.get("kind") or "rule")
    bits = []
    text = str(entry.get("text") or "").strip()
    if text:
        bits.append(text)
    names = entry.get("names") if isinstance(entry.get("names"), list) else []
    if names:
        bits.append(", ".join(str(name) for name in names))
    line = " · ".join(
        part
        for part in (
            str(entry.get("dice") or "").strip(),
            str(entry.get("shape") or "").strip(),
            str(entry.get("job") or "").strip(),
        )
        if part
    )
    if line:
        bits.append(line)
    rows = entry.get("rows") if isinstance(entry.get("rows"), list) else []
    lines = []
    for row in rows:
        if not isinstance(row, dict):
            continue
        name = str(row.get("name") or row.get("band") or "").strip()
        effect = str(row.get("effect") or row.get("line") or "").strip()
        if name or effect:
            lines.append(f"{name}: {effect}".strip(": "))
    if lines:
        bits.append("\n".join(lines))
    if kind == "bound" and not bits:
        section = str(entry.get("section") or entry.get("id") or "section")
        bits.append(f"The engine owns the {section} numbers.")
    return "\n\n".join(bits)


def entry_title(entry: dict) -> str:
    title = str(entry.get("title") or "").strip()
    if title:
        return title
    raw = str(entry.get("section") or entry.get("id") or "Entry")
    return raw.replace("-", " ").capitalize()


PLAYER_ZONES = [
    ("play", "Play"),
    ("hero", "You"),
    ("pack", "Pack"),
    ("journal", "Journal"),
    ("hands", "Hands"),
    ("off", "Off the screen"),
]
GM_ZONES = [
    ("scene", "The scene"),
    ("table", "The table"),
    ("off", "Off the screen"),
]
BLOCK_TITLES = {
    ("player", "scene"): "Scene",
    ("player", "seen"): "What you can see",
    ("player", "improvised"): "Improvised",
    ("player", "actions"): "Actions",
    ("player", "reactions"): "Reactions",
    ("player", "sheet"): "Character sheet",
    ("player", "conditions"): "Conditions",
    ("player", "pack"): "Pack",
    ("player", "journal"): "Journal",
    ("player", "hands"): "Hands",
    ("gm", "narration"): "Narration",
    ("gm", "advance"): "Advance",
    ("gm", "sheet"): "Character sheet",
    ("gm", "readouts"): "Readouts",
    ("gm", "combatants"): "Combatants",
}


def screen_zones(layout: dict, face: str, zones: list) -> list:
    source = layout.get(face) if isinstance(layout.get(face), dict) else {}
    out = []
    for zone_id, title in zones:
        blocks = []
        for block_id in source.get(zone_id) or []:
            key = str(block_id)
            blocks.append({"id": key, "title": BLOCK_TITLES.get((face, key), key)})
        out.append({"id": zone_id, "title": title, "blocks": blocks})
    return out


def screens_of(profile: dict) -> dict:
    layout = profile.get("layout") if isinstance(profile.get("layout"), dict) else {}
    rail = profile.get("rail") if isinstance(profile.get("rail"), dict) else {}
    tabs = []
    for key, fallback in (
        ("play", "Play"),
        ("you", "You"),
        ("pack", "Pack"),
        ("journal", "Journal"),
        ("hands", "Hands"),
    ):
        label = rail.get(key)
        if label:
            tabs.append({"id": key, "label": str(label)})
        elif key != "hands":
            tabs.append({"id": key, "label": fallback})
    return {
        "rail": tabs,
        "player": screen_zones(layout, "player", PLAYER_ZONES),
        "gm": screen_zones(layout, "gm", GM_ZONES),
    }


def project(profile: dict, says: dict) -> dict:
    source = profile.get("book") or {}
    chapters = []
    for chapter in CHAPTERS:
        entries = [
            {
                "id": str(entry.get("id") or "entry"),
                "kind": str(entry.get("kind") or "rule"),
                "title": entry_title(entry),
                "text": entry_text(entry),
                "runs": bool(entry.get("runs")),
                "locked": bool(entry.get("locked")),
            }
            for entry in source.get(chapter["id"]) or []
            if isinstance(entry, dict)
        ]
        chapters.append({**chapter, "entries": entries})
    family = str(profile.get("family") or "")
    return {
        "id": profile["id"],
        "name": profile["name"],
        "family": family,
        "says": says.get(family) or str(profile.get("voice") or ""),
        "runs": bool(profile.get("engine")),
        "built_in": profile["id"] in PROFILES,
        "chapters": chapters,
        "screens": screens_of(profile),
        "revision": revision(profile),
        "flags": {key: bool(profile.get(key)) for key in ("hands", "reactions", "improvised", "sanity", "conditions")},
        "mechanics": profile.get("rules") or {},
        "wait_lines": profile.get("wait") or {},
        "kernels": profile.get("kernels"),
        "runtime_status": profile["runtime_status"],
    }


def save_studio_book(draft: dict, says: dict) -> dict:
    """Apply the fields Studio exposes to the full shared profile."""
    current = next((p for p in list_profiles() if p["id"] == draft["id"]), None)
    if (revision(current) if current is not None else "") != draft.get("revision", ""):
        raise ValueError("This ruleset changed on disk. Reopen Studio to load the latest version.")
    if current is None:
        profile = {key: draft[key] for key in ("id", "name", "family")}
        written = {}
    else:
        profile = dict(current)
        written = {
            chapter: [dict(row) for row in rows] for chapter, rows in current["book"].items()
        }
    for chapter in draft["chapters"]:
        rows = written.setdefault(chapter["id"], [])
        by_id = {row["id"]: row for row in rows}
        for edit in chapter["entries"]:
            row = by_id.get(edit["id"])
            if row is None:
                rows.append({key: edit[key] for key in ("id", "kind", "title", "text")})
            elif not row.get("locked"):
                if edit["title"] != entry_title(row):
                    row["title"] = edit["title"]
                if edit["text"] != entry_text(row):
                    details = entry_text({**row, "text": ""})
                    body = edit["text"]
                    row["text"] = body.removesuffix(f"\n\n{details}") if details else body
    profile["book"] = written
    screen = draft["screens"]
    if any(screen[face] for face in ("player", "gm")):
        profile["layout"] = {
            face: {zone["id"]: [block["id"] for block in zone["blocks"]] for zone in screen[face]}
            for face in ("player", "gm")
        }
    if "rail" in screen:
        profile["rail"] = {**(profile.get("rail") or {}), **{
            tab["id"]: tab["label"].strip() for tab in screen["rail"] if tab["label"].strip()
        }}
    for key in ("hands", "reactions", "improvised", "sanity", "conditions"):
        if key in draft.get("flags", {}):
            profile[key] = bool(draft["flags"][key])
    for field, target in (("mechanics", "rules"), ("wait_lines", "wait")):
        if field not in draft:
            continue
        values = draft[field]
        if not isinstance(values, dict):
            raise ValueError(f"{field} must be a mapping.")
        defaults = (current or {}).get(target) or {}
        for key, value in values.items():
            if key not in defaults or type(value) is not type(defaults[key]):
                raise ValueError(f"Unknown or incorrectly typed {field} field: {key}")
        if values:
            profile[target] = {**defaults, **values}
    if "kernels" in draft:
        profile["kernels"] = draft["kernels"]
    profile["revision"] = draft.get("revision", "")
    return project(save_profile(profile), says)


def main() -> None:
    families = [
        {"id": row["id"], "name": row["name"], "says": row["says"]}
        for row in family_list()
    ]
    says = {row["id"]: row["says"] for row in families}
    if sys.argv[1:] in (["--save"], ["--reset"], ["--check-kernels"], ["--preview-kernels"]):
        try:
            draft = json.load(sys.stdin)
            if sys.argv[1] == "--check-kernels":
                result = kernels.validate(draft.get("kernels"))
            elif sys.argv[1] == "--preview-kernels":
                result = kernels.preview(draft.get("kernels"), draft.get("action"), draft.get("face", 1))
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
    json.dump({"families": families, "books": books, "kernel_catalog": kernels.vocabulary()}, sys.stdout)

def reset_studio_book(draft: dict, says: dict) -> dict:
    key = draft["id"]
    if key not in PROFILES:
        raise ValueError("Only built-in rules profiles have defaults to restore.")
    current = profile_for(key, book=True)
    if revision(current) != draft["revision"]:
        raise ValueError("This ruleset changed on disk. Reload it before restoring defaults.")
    delete_profile(key, expected_revision=draft["revision"])
    return project(profile_for(key, book=True), says)


if __name__ == "__main__":
    main()
