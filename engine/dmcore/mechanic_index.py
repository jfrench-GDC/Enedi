"""Mechanics the engine already runs that are not yet procedures.

A compiled procedure lives in the ruleset document and is what Try It runs.
This catalogue is only the remainder: a row whose id is already a procedure
is not listed again.
"""

from __future__ import annotations

import inspect
import json
import re
from pathlib import Path

from .procedure_sets import group_of

_DATA = Path(__file__).resolve().parents[1] / "data" / "dicebound-mechanics.json"
_ENGINE = Path(__file__).resolve().parents[1]
# A citation is resolved once per file. Rebuilding a ruleset must not re-read
# the engine for every procedure.
_DEF_LINES: dict[str, dict[str, int]] = {}


def for_profile(profile: dict) -> list[dict]:
    """Reference procedures for this ruleset. Nothing here is copied onto another family."""
    if not isinstance(profile, dict):
        return []
    family = str(profile.get("family") or "")
    runnable = _runnable(profile)
    if family == "dicebound":
        rows = _dicebound(runnable)
    else:
        rows = _from_module(family, runnable)
    return rows


def _runnable(profile: dict) -> dict[str, str]:
    document = profile.get("procedures") if isinstance(profile.get("procedures"), dict) else {}
    found = {}
    for row in document.get("procedures") or []:
        if isinstance(row, dict) and row.get("id"):
            found[str(row["id"])] = str(row.get("label") or row["id"])
    return found


_MAP: tuple | None = None


def _mechanic_map() -> dict:
    global _MAP
    try:
        stat = _DATA.stat()
        stamp = (stat.st_mtime_ns, stat.st_size)
    except OSError:
        return {}
    if _MAP is not None and _MAP[0] == stamp:
        return _MAP[1]
    try:
        raw = json.loads(_DATA.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        raw = {}
    if not isinstance(raw, dict):
        raw = {}
    _MAP = (stamp, raw)
    return raw


def _dicebound(runnable: dict[str, str]) -> list[dict]:
    raw = _mechanic_map()
    if not raw:
        return []
    rows = []
    for item in raw.values():
        if not isinstance(item, dict) or not item.get("id"):
            continue
        built = _from_map(item)
        ident = built["id"]
        if ident in runnable or built["label"] in runnable.values():
            continue
        rows.append(built)
    return rows


def _from_map(item: dict) -> dict:
    steps = []
    for line in item.get("steps") or []:
        text = str(line or "").strip()
        if text:
            steps.append({"op": "note", "text": text})
    sources = []
    for source in item.get("sources") or []:
        if isinstance(source, dict) and source.get("symbol"):
            sources.append(_locate(source))
    return {
        "id": str(item["id"]),
        "label": str(item.get("title") or item["id"]),
        "group": str(item.get("group") or ""),
        "when": str(item.get("when") or ""),
        "reference": True,
        "player_action": False,
        "steps": steps,
        "sources": sources,
        "native_boundary": str(item.get("native_boundary") or ""),
    }


def _def_lines(file: str) -> dict[str, int]:
    """The first line of every function in ``file``. Missing files are empty."""
    # Every action reads its rules profile, so a known file must cost no path work.
    key = file
    cached = _DEF_LINES.get(key)
    if cached is not None:
        return cached
    path = _ENGINE.parent / file
    found: dict[str, int] = {}
    try:
        text = path.read_text(encoding="utf-8")
    except OSError:
        _DEF_LINES[key] = found
        return found
    for number, line in enumerate(text.splitlines(), 1):
        match = re.match(r"\s*(?:async\s+)?def\s+(\w+)\s*\(", line)
        if match and match.group(1) not in found:
            found[match.group(1)] = number
    _DEF_LINES[key] = found
    return found


def _locate(source: dict) -> dict:
    """Point a recorded citation at the symbol's current line."""
    recorded = dict(source)
    file = str(recorded.get("file") or "").replace("prototype/dmcore/", "engine/dmcore/")
    recorded["file"] = file
    symbol = str(recorded.get("symbol") or "")
    start = _def_lines(file).get(symbol)
    if not start:
        return recorded
    try:
        span = int(recorded.get("end") or start) - int(recorded.get("line") or start)
    except (TypeError, ValueError):
        span = 0
    if span < 0:
        span = 0
    recorded["line"] = start
    recorded["end"] = start + span
    return recorded


def _from_module(family: str, runnable: dict[str, str]) -> list[dict]:
    from .engines import module_for

    module = module_for(family)
    if module is None:
        return []
    path = Path(inspect.getfile(module)).resolve()
    try:
        relative = str(path.relative_to(_ENGINE.parent))
    except ValueError:
        relative = path.name
    rows = []
    for name, fn in inspect.getmembers(module, inspect.isfunction):
        if name.startswith("_") or name in runnable:
            continue
        if Path(inspect.getfile(fn)).resolve() != path:
            continue
        doc = inspect.getdoc(fn) or ""
        first = doc.split("\n", 1)[0].strip()
        label = _words(name)
        line = inspect.getsourcelines(fn)[1]
        paragraphs = [part.strip() for part in re.split(r"\n\s*\n", doc) if part.strip()] or [
            f"Implemented by {name}."
        ]
        rows.append({
            "id": name,
            "label": label.rstrip("."),
            "group": group_of({"id": name}, family),
            "when": first.rstrip("."),
            "reference": True,
            "player_action": False,
            "steps": [{"op": "note", "text": part} for part in paragraphs],
            "sources": [{"file": relative, "symbol": name, "line": line, "end": line}],
            "native_boundary": "",
        })
    rows.sort(key=lambda row: (row["group"], row["label"]))
    return rows


def _words(name: str) -> str:
    return " ".join(part.capitalize() for part in name.split("_") if part)
