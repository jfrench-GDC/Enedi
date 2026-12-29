"""The plan of a rule book, and the prose written from a plan.

``core/src/book_plan.rs`` compiles the book. Prose does not become a rule, a
stored ``runs`` badge is not proof, and an entry that names a missing step is
not published. This module passes the book across and keeps the author's notes.
"""

from __future__ import annotations

from . import core_bridge
from .rulings import CATALOG


REVISION = "book-plan"
_CATALOG_OWNERS = {str(section.get("id") or "") for section in CATALOG}


def compile(book, *, revision: str = REVISION) -> dict:
    """The plan for ``book``. Rust compiles it. Nothing here evaluates an entry."""
    return core_bridge.plan_book(book, _CATALOG_OWNERS, revision)


def reading(compiled: dict) -> dict:
    """Prose for the book, written from the plan. It is not compiled back in."""
    document = compiled.get("document") if isinstance(compiled, dict) else None
    procedures = []
    values = []
    if isinstance(document, dict) and document.get("version") == 2:
        behaviour = document.get("behaviour") if isinstance(document.get("behaviour"), dict) else {}
        procedures = behaviour.get("procedures") or []
        values = document.get("values") or []
    elif isinstance(compiled, dict):
        plan = compiled.get("plan") if isinstance(compiled.get("plan"), dict) else {}
        body = plan.get("document") if isinstance(plan.get("document"), dict) else {}
        procedures = body.get("procedures") or []
    entries = []
    seen = set()
    for proc in procedures:
        if not isinstance(proc, dict) or not proc.get("id"):
            continue
        ident = str(proc["id"])
        if ident in seen:
            continue
        seen.add(ident)
        label = str(proc.get("label") or ident)
        text = label + "."
        entries.append({
            "id": ident,
            "kind": "rule",
            "title": label,
            "text": text,
            "generated": text,
            "owner": f"procedures.{ident}",
            "link": f"procedures.{ident}",
            "rule": _procedure_digest(proc),
            "stale": False,
        })
    for value in values:
        if not isinstance(value, dict) or not value.get("id"):
            continue
        ident = str(value["id"])
        if ident in seen:
            continue
        seen.add(ident)
        text = f"{ident} starts at {value.get('initial')}."
        entries.append({
            "id": ident,
            "kind": "value",
            "title": ident,
            "text": text,
            "generated": text,
            "owner": f"rules.{ident}",
            "link": f"rules.{ident}",
            "rule": _procedure_digest(value),
            "stale": False,
        })
    sources = compiled.get("sources") if isinstance(compiled, dict) and isinstance(compiled.get("sources"), dict) else {}
    for ident, owner in sources.items():
        ident = str(ident)
        if not ident or ident in seen:
            continue
        seen.add(ident)
        owner = str(owner)
        text = f"{ident} is read from {owner}."
        entries.append({
            "id": ident,
            "kind": "source",
            "title": ident,
            "text": text,
            "generated": text,
            "owner": owner,
            "link": owner,
            "rule": owner,
            "stale": False,
        })
    return {"reading": entries}


def keep_advice(sections: dict, notes) -> dict:
    """Keep an author's sentence. Advice is not a procedure, and a changed rule marks it stale."""
    rows = [dict(row) for row in (sections or {}).get("reading") or []]
    by_id = {row.get("id"): row for row in rows}
    for note in notes or []:
        if not isinstance(note, dict):
            continue
        ident = str(note.get("id") or "")
        if not ident:
            continue
        text = str(note.get("text") or "")
        if ident in by_id:
            section = by_id[ident]
            section["generated"] = section.get("generated") or section.get("text") or ""
            if text:
                section["text"] = text
            remembered = str(note.get("rule") or "")
            section["stale"] = bool(remembered) and remembered != str(section.get("rule") or "")
            continue
        rows.append({
            "id": ident,
            "kind": "advice",
            "title": str(note.get("title") or "Advice"),
            "text": text,
            "generated": "",
            "owner": "",
            "link": "",
            "compiled": False,
            "stale": False,
        })
    return {"reading": rows}


def freshness(before: dict, after: dict) -> list:
    """Keep the author's sentence. Flag it when the procedure it describes changed."""
    prior = {entry.get("id"): entry for entry in before.get("entries") or []}
    stale = []
    for entry in after.get("entries") or []:
        old = prior.get(entry.get("id"))
        entry["stale"] = bool(old) and old.get("procedure_digest") != entry.get("procedure_digest")
        if entry["stale"]:
            stale.append(entry["id"])
    return stale


def _procedure_digest(procedure: dict) -> str:
    import hashlib
    import json
    raw = json.dumps(procedure, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
    return hashlib.sha256(raw.encode("ascii")).hexdigest()
