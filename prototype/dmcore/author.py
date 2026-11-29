"""Load, check, and save a scenario file for the editor.

The editor may change the world the creator is building: the intro, places,
things, people, secrets, aims, and threats. It does not rewrite the rules of
the character — party dice and defence reactions stay as they are in the file.

A save with a hard problem (a missing start, a place nothing can reach) is
refused and the file is left untouched. A warning is advice, and it still saves.
"""
from __future__ import annotations

import os
import shutil
from typing import Any

from .scenario import SUPPORTED_RULESETS, Scenario, load_scenario

try:
    import yaml  # type: ignore
    _HAVE_YAML = True
except Exception:  # pragma: no cover
    yaml = None
    _HAVE_YAML = False

# Fields the editor is allowed to replace. Everything else on the file is kept.
EDITABLE = (
    "title", "description", "setup", "starting_location",
    "npcs", "locations", "items", "facts", "objectives", "encounters",
)


def read_document(path: str) -> dict:
    """The scenario file as a plain document."""
    return load_scenario(path).raw


def _split(issues: list[str]) -> tuple[list[str], list[str]]:
    hard, warn = [], []
    for issue in issues:
        (warn if str(issue).startswith("warning:") else hard).append(issue)
    return hard, warn


def design_notes(doc: dict) -> list[str]:
    """Advice about how a look will actually reveal this place.

    These are warnings. They do not block a save.
    """
    notes: list[str] = []
    locations = {}
    for loc in doc.get("locations") or []:
        if isinstance(loc, dict) and loc.get("id"):
            locations[loc["id"]] = loc
    open_at: dict[str, list[str]] = {}
    for item in doc.get("items") or []:
        if not isinstance(item, dict):
            continue
        name = item.get("name") or item.get("id") or "an item"
        at = item.get("at")
        feature = item.get("feature") or ""
        if not at:
            continue
        loc = locations.get(at)
        if loc is None:
            notes.append(f"warning: {name} is at {at!r}, which is not a location")
            continue
        places = [f.get("id") for f in (loc.get("features") or []) if isinstance(f, dict)]
        if feature and feature not in places:
            notes.append(
                f"warning: {name} is at place {feature!r}, which is not on {loc.get('name', at)}"
            )
        if item.get("tucked") and not feature:
            notes.append(
                f"warning: {name} is tucked away but not at a place, so a closer look cannot find it"
            )
        if places and not feature:
            notes.append(
                f"warning: {name} is at {loc.get('name', at)} but not at a place, so a look cannot reveal it"
            )
        if not item.get("tucked"):
            open_at.setdefault(at, []).append(str(name))
    for at, names in open_at.items():
        if len(names) > 1:
            locname = (locations.get(at) or {}).get("name") or at
            notes.append(
                f"warning: {locname} has {len(names)} things in the open "
                f"({', '.join(names)}). A successful look would put all of them within reach."
            )
    return notes


def check_document(doc: dict) -> dict[str, Any]:
    """Validate a document without writing it."""
    try:
        scenario = Scenario.from_dict(doc)
    except (TypeError, ValueError) as e:
        return {"ok": False, "issues": [str(e)], "warnings": []}
    hard, warn = _split(scenario.validate())
    warn.extend(design_notes(doc))
    return {"ok": not hard, "issues": hard, "warnings": warn}


def _merge(current: dict, posted: dict) -> dict:
    merged = dict(current)
    for key in EDITABLE:
        if key in posted:
            merged[key] = posted[key]
    if "ruleset" in posted:
        name = str(posted.get("ruleset") or "").strip()
        if name not in SUPPORTED_RULESETS:
            merged["ruleset"] = name or current.get("ruleset")
        else:
            merged["ruleset"] = name
    return merged


def _dump(doc: dict) -> str:
    if not _HAVE_YAML:
        raise RuntimeError("PyYAML is required to save a scenario")

    class Dumper(yaml.SafeDumper):
        pass

    def _str(dumper, data):
        style = "|" if "\n" in data else None
        return dumper.represent_scalar("tag:yaml.org,2002:str", data, style=style)

    Dumper.add_representer(str, _str)
    Dumper.ignore_aliases = lambda self, data: True  # type: ignore[method-assign]
    body = yaml.dump(
        doc, Dumper=Dumper, sort_keys=False, allow_unicode=True,
        default_flow_style=False, width=88,
    )
    return "# Written by the scenario editor.\n" + body


def save_document(path: str, posted: dict) -> dict[str, Any]:
    """Merge the editor's changes, check them, and write the file.

    Refused when the result has a hard problem. The first successful save
    keeps the previous file beside it as ``<name>.bak``.
    """
    if not isinstance(posted, dict):
        return {"ok": False, "issues": ["the editor sent no scenario"], "warnings": []}
    current = read_document(path)
    merged = _merge(current, posted)
    checked = check_document(merged)
    checked["document"] = merged
    if not checked["ok"]:
        return checked
    bak = path + ".bak"
    if not os.path.exists(bak):
        shutil.copyfile(path, bak)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as fh:
        fh.write(_dump(merged))
    os.replace(tmp, path)
    checked["document"] = read_document(path)
    return checked
