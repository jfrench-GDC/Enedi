"""Load, check, and save a scenario file for the editor.

The editor may change the world the creator is building: the intro, places,
things, people, secrets, aims, and threats. It may also edit the ruleset, the
default character sheets, and the defence reactions. An empty party is ignored,
so a scenario-only save cannot wipe those sheets.

A save with a hard problem (a missing start, a place nothing can reach) is
refused and the file is left untouched. A warning is advice, and it still saves.
"""
from __future__ import annotations

import hashlib
import json
import os
import shutil
from contextlib import contextmanager
from typing import Any

from .filelock import exclusive
from .scenario import Scenario, _as_list, load_scenario


def _assist_gate(kind: str, ops) -> dict | None:
    try:
        import enedi_core
    except ImportError:
        return None
    call = getattr(enedi_core, "assist_call", None)
    if not callable(call):
        return None
    return json.loads(call(json.dumps({"op": "gate_ops", "kind": kind, "ops": ops or []})))

try:
    import yaml  # type: ignore
    _HAVE_YAML = True
except Exception:  # pragma: no cover
    yaml = None
    _HAVE_YAML = False

# Fields the editor is allowed to replace. Everything else on the file is kept.
EDITABLE = (
    "title", "description", "setup", "voice", "starting_location",
    "ending_location",
    "designer", "author", "publisher", "developer", "built_in",
    "npcs", "locations", "items", "facts", "objectives", "encounters",
    "journal",
)

# Row collections AI assist may upsert / patch / remove (design-ai-authoring §3.1).
ASSIST_COLLECTIONS = frozenset({
    "locations", "items", "npcs", "facts", "objectives", "encounters",
})

# Scalar (and journal) paths AI assist may ``set``; collections use row ops instead.
ASSIST_SET_PATHS = frozenset({
    "title", "description", "setup", "voice", "starting_location",
    "ending_location", "journal", "ruleset",
    "designer", "author", "publisher", "developer", "built_in",
})


def read_document(path: str) -> dict:
    """The scenario file as a plain document."""
    return load_scenario(path).raw


def document_revision(path: str, document: dict) -> str:
    """Bind the editor's visible document, including its loaded journal, to its file."""
    digest = hashlib.sha256(os.fsencode(os.path.realpath(path)) + b"\0")
    digest.update(json.dumps(document, sort_keys=True, default=str).encode("utf-8"))
    return digest.hexdigest()


def _split(issues: list[str]) -> tuple[list[str], list[str]]:
    hard, warn = [], []
    for issue in issues:
        (warn if str(issue).startswith("warning:") else hard).append(issue)
    return hard, warn


def _reference_notes(doc: dict) -> list[str]:
    """Warn about ids that collide or references that point at nothing.

    These are advice, not hard errors: a save still goes through. They exist so a
    rename or a delete does not silently orphan the graph.
    """
    notes: list[str] = []
    tables = {
        "locations": "place", "items": "thing", "npcs": "person",
        "facts": "secret", "encounters": "threat",
    }
    ids: dict[str, dict] = {}
    for key, label in tables.items():
        seen: set[str] = set()
        ids[key] = {}
        for row in doc.get(key) or []:
            if not isinstance(row, dict):
                continue
            rid = row.get("id")
            if not rid:
                continue
            if rid in seen:
                notes.append(f"warning: duplicate {label} id {rid!r}")
            seen.add(rid)
            ids[key][rid] = row

    locations = ids["locations"]
    for loc in locations.values():
        for to in loc.get("exits") or []:
            if to not in locations:
                notes.append(
                    f"warning: {loc.get('name', loc.get('id'))} has an exit to {to!r}, "
                    f"which is not a place"
                )

    for item in ids["items"].values():
        at = item.get("at")
        feature = item.get("feature")
        if at and at not in locations:
            notes.append(
                f"warning: {item.get('name', item.get('id'))} is at {at!r}, "
                f"which is not a place"
            )
        if at in locations and feature:
            places = {f.get("id") for f in locations[at].get("features") or []
                      if isinstance(f, dict)}
            if feature not in places:
                notes.append(
                    f"warning: {item.get('name', item.get('id'))} is at place "
                    f"{feature!r}, which is not on {locations[at].get('name', at)}"
                )

    for fact in ids["facts"].values():
        for who in _as_list(fact.get("known_by")):
            if who not in ids["npcs"]:
                notes.append(
                    f"warning: secret {fact.get('id')!r} is known by {who!r}, "
                    f"which is not a person"
                )

    for npc in ids["npcs"].values():
        location = npc.get("location") or npc.get("at")
        if location and location not in locations:
            notes.append(
                f"warning: {npc.get('name', npc.get('id'))} is at {location!r}, "
                "which is not a place"
            )
        for fid in _as_list(npc.get("reacts_to")):
            if fid not in ids["facts"]:
                notes.append(
                    f"warning: {npc.get('name', npc.get('id'))} reacts to {fid!r}, "
                    f"which is not a secret"
                )
    for threat in ids["encounters"].values():
        location = threat.get("location") or threat.get("at")
        if location and location not in locations:
            notes.append(
                f"warning: {threat.get('name', threat.get('id'))} is at {location!r}, "
                "which is not a place"
            )
    return notes


def _strip_layout(doc: dict) -> dict:
    """Drop the editor's on-screen positions before a file is written.

    The board needs ``pos``/``pool_pos`` to lay nodes out, but they are not part of
    the scenario. Keeping them out of the saved YAML stops the file accumulating
    geometry every time it is edited.
    """
    cleaned = dict(doc)
    editor_only = ("pos", "pool_pos", "_virtual", "_loc")

    def clean(row):
        if not isinstance(row, dict):
            return row
        row = dict(row)
        for key in editor_only:
            row.pop(key, None)
        return row

    for key in ("locations", "items", "npcs", "facts", "objectives", "encounters"):
        rows = cleaned.get(key)
        if isinstance(rows, list):
            cleaned[key] = [clean(row) for row in rows]
    for loc in cleaned.get("locations") or []:
        if not isinstance(loc, dict):
            continue
        for key in ("features", "doors"):
            rows = loc.get(key)
            if isinstance(rows, list):
                loc[key] = [clean(row) for row in rows]
    return cleaned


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
    notes.extend(_reference_notes(doc))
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


def _copy_rows(rows: Any) -> list:
    if not isinstance(rows, list):
        return []
    return [dict(row) if isinstance(row, dict) else row for row in rows]


def _find_row(rows: list, rid: str) -> int:
    for i, row in enumerate(rows):
        if isinstance(row, dict) and row.get("id") == rid:
            return i
    return -1


def _materialize_ops(current: dict, ops: list) -> tuple[dict, dict, list[str]]:
    """Apply assist ops onto ``current``; return (merged, posted, op_issues).

    ``posted`` is the partial editor payload (changed EDITABLE keys only) so
    ``save_document`` can reuse the same merge path the Save button uses.
    """
    if not isinstance(ops, list):
        return dict(current), {}, ["ops must be a list"]
    posted: dict[str, Any] = {}
    collections: dict[str, list] = {}
    issues: list[str] = []

    def collection(name: str) -> list:
        if name not in collections:
            if name in posted and isinstance(posted[name], list):
                base = posted[name]
            else:
                base = current.get(name)
            collections[name] = _copy_rows(base)
            posted[name] = collections[name]
        return collections[name]

    for i, op in enumerate(ops):
        label = f"op {i}"
        if not isinstance(op, dict):
            issues.append(f"{label}: must be a mapping")
            continue
        kind = str(op.get("op") or "").strip().lower()
        if kind == "set":
            path = str(op.get("path") or "").strip()
            if path not in ASSIST_SET_PATHS:
                issues.append(
                    f"{label}: set path {path!r} is not allowed "
                    f"(use upsert/patch/remove for collections)"
                )
                continue
            if "value" not in op:
                issues.append(f"{label}: set requires value")
                continue
            posted[path] = op.get("value")
        elif kind in ("upsert", "patch", "remove"):
            name = str(op.get("collection") or "").strip()
            if name not in ASSIST_COLLECTIONS:
                issues.append(f"{label}: collection {name!r} is not allowed")
                continue
            rid = op.get("id")
            if not rid or not isinstance(rid, str):
                issues.append(f"{label}: {kind} requires a string id")
                continue
            rows = collection(name)
            idx = _find_row(rows, rid)
            if kind == "remove":
                if idx >= 0:
                    rows.pop(idx)
                continue
            if kind == "upsert":
                value = op.get("value")
                if not isinstance(value, dict):
                    issues.append(f"{label}: upsert requires a mapping value")
                    continue
                row = dict(value)
                row["id"] = rid
                if idx >= 0:
                    rows[idx] = row
                else:
                    rows.append(row)
            else:  # patch
                fields = op.get("fields")
                if not isinstance(fields, dict):
                    issues.append(f"{label}: patch requires a mapping fields")
                    continue
                if idx < 0:
                    issues.append(f"{label}: no {name} row with id {rid!r}")
                    continue
                row = dict(rows[idx])
                row.update(fields)
                row["id"] = rid
                rows[idx] = row
        else:
            issues.append(f"{label}: unknown op {kind!r}")

    merged = _merge(current, posted)
    return merged, posted, issues


def apply_scenario_ops(
    ops: list,
    *,
    document: dict | None = None,
    path: str | None = None,
    commit: bool = False,
    expected_revision: str | None = None,
) -> dict[str, Any]:
    """Propose scenario patches: materialize → ``check_document`` → optional save.

    Never writes when ops are malformed or ``check_document`` reports hard issues.
    Layout keys are stripped the same way as a normal editor save.
    """
    gated = _assist_gate("scenario", ops)
    if gated is not None and not gated.get("ok"):
        current = document
        if current is None and path:
            current = read_document(path)
        return {
            "ok": False,
            "issues": list(gated.get("issues") or []),
            "warnings": [],
            "document": dict(current or {}),
        }
    if document is None:
        if not path:
            return {
                "ok": False,
                "issues": ["apply_scenario_ops needs a document or path"],
                "warnings": [],
                "document": {},
            }
        current = read_document(path)
    else:
        if not isinstance(document, dict):
            return {
                "ok": False,
                "issues": ["document must be a mapping"],
                "warnings": [],
                "document": {},
            }
        current = dict(document)

    merged, posted, op_issues = _materialize_ops(current, ops)
    if op_issues:
        return {
            "ok": False,
            "issues": op_issues,
            "warnings": [],
            "document": merged,
        }

    if commit:
        if not path:
            return {
                "ok": False,
                "issues": ["commit requires a scenario path"],
                "warnings": [],
                "document": merged,
            }
        # save_document re-merges from disk and refuses hard issues without writing.
        return save_document(path, posted, expected_revision=expected_revision)

    checked = check_document(merged)
    checked["document"] = merged
    return checked


def _merge(current: dict, posted: dict) -> dict:
    merged = dict(current)
    for key in EDITABLE:
        if key in posted:
            merged[key] = posted[key]
    if "ruleset" in posted:
        # Admission is checked against the live runtime registry by check_document.
        merged["ruleset"] = str(posted.get("ruleset") or "").strip().lower() or current.get("ruleset")
    # Character sheets and defence reactions have their own editor pages. A blank
    # party is treated as "not editing sheets", so the scenario page cannot wipe them.
    party = posted.get("party")
    if isinstance(party, list) and party:
        merged["party"] = party
    reactions = posted.get("reactions")
    if isinstance(reactions, list):
        merged["reactions"] = reactions
    return _strip_layout(merged)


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


def _journal_file_path(scenario_path: str, rel: str) -> str:
    base = os.path.dirname(os.path.abspath(scenario_path))
    return rel if os.path.isabs(rel) else os.path.join(base, rel)


def _write_journal_file(scenario_path: str, rel: str, entries: list) -> None:
    """Persist authored journal entries to the sibling ``journal_file``."""
    jpath = _journal_file_path(scenario_path, rel)
    bak = jpath + ".bak"
    if os.path.isfile(jpath) and not os.path.exists(bak):
        shutil.copyfile(jpath, bak)
    payload = {"journal": list(entries or [])}
    tmp = jpath + ".tmp"
    with open(tmp, "w", encoding="utf-8") as fh:
        fh.write(_dump(payload).replace(
            "# Written by the scenario editor.\n",
            "# Written by the scenario editor (journal).\n",
            1,
        ))
    os.replace(tmp, jpath)


class RevisionConflict(ValueError):
    pass


@contextmanager
def _document_lock(path: str):
    """Serialize writes from a browser host and the standalone native editor."""
    with exclusive(os.path.realpath(path) + ".write.lock"):
        yield


def save_document(
    path: str, posted: dict, *, expected_revision: str | None = None,
    expected_source: str | None = None,
) -> dict[str, Any]:
    if not os.path.isfile(path):
        raise FileNotFoundError(path)
    with _document_lock(path):
        if expected_source is not None:
            with open(path, encoding="utf-8", newline="") as source:
                if source.read() != expected_source:
                    raise RevisionConflict("The scenario changed on disk. Reload it before applying this draft.")
        return _save_document(path, posted, expected_revision)


def _save_document(path: str, posted: dict, expected_revision: str | None) -> dict[str, Any]:
    """Merge the editor's changes, check them, and write the file.

    Refused when the result has a hard problem. The first successful save
    keeps the previous file beside it as ``<name>.bak``.

    When the scenario points at a ``journal_file``, journal rows are written
    there and stripped from the main YAML so the pointer stays the source of
    truth.
    """
    if not isinstance(posted, dict):
        return {"ok": False, "issues": ["the editor sent no scenario"], "warnings": []}
    current = read_document(path)
    if expected_revision is not None and document_revision(path, current) != expected_revision:
        raise RevisionConflict("The scenario changed. Copy any unsaved edits, then reopen the editor.")
    merged = _merge(current, posted)
    checked = check_document(merged)
    checked["document"] = merged
    if not checked["ok"]:
        return checked
    bak = path + ".bak"
    if not os.path.exists(bak):
        shutil.copyfile(path, bak)

    journal_rel = str(merged.get("journal_file") or "").strip()
    journal_rows = merged.get("journal") if isinstance(merged.get("journal"), list) else None
    main = dict(merged)
    if journal_rel and journal_rows is not None:
        if journal_rows != current.get("journal") or not os.path.isfile(_journal_file_path(path, journal_rel)):
            _write_journal_file(path, journal_rel, journal_rows)
        # Keep the pointer; do not inline the book into the scenario file.
        main.pop("journal", None)

    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as fh:
        fh.write(_dump(main))
    os.replace(tmp, path)
    checked["document"] = read_document(path)
    return checked
