"""Where a procedure came from.

The id is the identity. A display name is not a source link. A step keeps the
same identity when it moves. The recorded hash is the profile value baked into
the rule, and the file hash is the implementation's bytes. A mismatch is stale.
A stale record names the symbol and does not claim a line number.
"""

from __future__ import annotations

import hashlib
from pathlib import Path

from .contract import digest_of

PACKAGE = "dmcore"
RELATIVE_PATH = "dmcore/procedure_sets.py"
SYMBOL = "dicebound_set"
NATIVE = frozenset({
    "open_pool", "check", "gate", "attack", "boss_attack", "counter", "sanity_toll",
})


def step_identity(step: dict) -> str:
    """The step's calculation, independent of its position and its label."""
    return digest_of(_bare(step))


def resolve_source(document: dict, procedure_id: str, *, mechanics: dict | None = None,
                   step: str | None = None, recorded_file: str | None = None) -> dict:
    """The source of one procedure. Lookup is by id, never by label."""
    rows = document.get("procedures") if isinstance(document, dict) else None
    proc = None
    if isinstance(rows, list):
        proc = next((row for row in rows if isinstance(row, dict) and row.get("id") == procedure_id), None)
    if proc is None:
        return {"error": "no procedure", "id": procedure_id}
    listed = []
    chosen = None
    for index, item in enumerate(proc.get("steps") or []):
        if not isinstance(item, dict):
            continue
        row = {
            "identity": step_identity(item),
            "index": index,
            "op": item.get("op"),
            "resource": item.get("resource") if isinstance(item.get("resource"), str) else "",
        }
        listed.append(row)
        if step and row["identity"] == step:
            chosen = row
    native = document.get("revision") == "dicebound-full-1" and procedure_id in NATIVE
    values = {row["id"]: row.get("initial") for row in document.get("values") or []
              if isinstance(row, dict) and row.get("id")}
    recorded_values = {}
    for index, item in enumerate(proc.get("steps") or []):
        if not isinstance(item, dict) or not isinstance(item.get("set"), dict):
            continue
        ref = item["set"].get("ref")
        if isinstance(ref, str) and ref.startswith("value.") and ref[6:] in values:
            recorded_values[ref[6:]] = values[ref[6:]]
            listed[index]["setting"] = ref[6:]
    if native and not recorded_values:
        baked = _baked_reaction(proc)
        if baked is not None:
            recorded_values["reactions_per_round"] = baked
    recorded = digest_of(recorded_values) if recorded_values else None
    live = digest_of({key: mechanics.get(key) for key in recorded_values}) if recorded_values and mechanics else None
    file_digest = _file_digest() if native else ""
    stale = bool(recorded and live and recorded != live)
    if recorded_file is not None and recorded_file != file_digest:
        stale = True
    if native:
        path, symbol = RELATIVE_PATH, SYMBOL
    else:
        path, symbol = f"procedures.{procedure_id}", procedure_id
    return {
        "id": procedure_id,
        "package": PACKAGE if native else "",
        "path": path,
        "symbol": symbol,
        "steps": listed,
        "step": chosen,
        "recorded": recorded,
        "current": live,
        "file": file_digest,
        "stale": stale,
    }


def _bare(step: dict) -> dict:
    cleaned = {}
    for key, value in step.items():
        if key in ("label", "source"):
            continue
        if key in ("steps", "then", "else") and isinstance(value, list):
            cleaned[key] = [_bare(item) if isinstance(item, dict) else item for item in value]
        else:
            cleaned[key] = value
    return cleaned


def _baked_reaction(proc: dict) -> int | None:
    for step in proc.get("steps") or []:
        if not isinstance(step, dict):
            continue
        if step.get("op") == "adjust" and step.get("resource") == "reaction":
            lit = (step.get("set") or {}).get("lit") if isinstance(step.get("set"), dict) else None
            if isinstance(lit, int) and not isinstance(lit, bool):
                return lit
    return None


def _file_digest() -> str:
    path = Path(__file__).resolve().parent / "procedure_sets.py"
    try:
        raw = path.read_bytes()
    except OSError:
        return ""
    return hashlib.sha256(raw).hexdigest()
