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
    baked = _baked_reaction(proc)
    current = _current_reaction(mechanics or {})
    recorded = digest_of({"reactions_per_round": baked}) if baked is not None else None
    live = digest_of({"reactions_per_round": current}) if current is not None else None
    file_digest = _file_digest() if procedure_id in NATIVE else ""
    stale = bool(recorded and live and recorded != live)
    if recorded_file is not None and recorded_file != file_digest:
        stale = True
    if procedure_id in NATIVE:
        path, symbol = RELATIVE_PATH, SYMBOL
    else:
        path, symbol = f"procedures.{procedure_id}", procedure_id
    return {
        "id": procedure_id,
        "package": PACKAGE if procedure_id in NATIVE else "",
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


def _current_reaction(mechanics: dict) -> int | None:
    value = mechanics.get("reactions_per_round")
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value


def _file_digest() -> str:
    path = Path(__file__).resolve().parent / "procedure_sets.py"
    try:
        raw = path.read_bytes()
    except OSError:
        return ""
    return hashlib.sha256(raw).hexdigest()
