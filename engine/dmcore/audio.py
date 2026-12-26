"""Looping place audio stored beside a scenario file.

A location names an ambience loop and a music loop by filename. The files
themselves live in a folder next to the scenario (``dock.yaml`` keeps its loops
in ``dock.audio``). The player asks for ``/audio/<name>`` and crossfades when
the place changes. Names are flattened to a single safe filename so a request
cannot leave that folder.
"""
from __future__ import annotations

import json
import re
from pathlib import Path


def _media(op: str, **fields):
    try:
        import enedi_core
    except ImportError:
        return None
    call = getattr(enedi_core, "media_call", None)
    if not callable(call):
        return None
    return json.loads(call(json.dumps({"op": op, **fields})))

MAX_LOOP_BYTES = 24 * 1024 * 1024
_EXT = {
    ".ogg": "audio/ogg",
    ".mp3": "audio/mpeg",
    ".wav": "audio/wav",
    ".m4a": "audio/mp4",
    ".aac": "audio/aac",
    ".flac": "audio/flac",
    ".webm": "audio/webm",
}


def audio_dir(scenario_path: str) -> Path:
    return Path(scenario_path).with_suffix(".audio")


def safe_name(name: str) -> str | None:
    """A single filename with an audio extension, or nothing."""
    report = _media("audio_safe_name", name=str(name or ""))
    if report is not None:
        found = report.get("name")
        return str(found) if found else None
    raw = str(name or "").replace("\\", "/").split("/")[-1].strip()
    ext = Path(raw).suffix.lower()
    if ext not in _EXT:
        return None
    stem = re.sub(r"[^A-Za-z0-9._-]+", "-", Path(raw).stem).strip(".-")[:60]
    if not stem:
        return None
    return f"{stem}{ext}"


def content_type(name: str) -> str:
    report = _media("audio_content_type", name=str(name or ""))
    if report is not None:
        return str(report.get("content_type") or "application/octet-stream")
    return _EXT.get(Path(name).suffix.lower(), "application/octet-stream")


def store_loop(scenario_path: str, name: str, data: bytes) -> dict:
    import base64
    report = _media(
        "store_loop",
        path=scenario_path,
        name=name,
        data_b64=base64.b64encode(data or b"").decode("ascii"),
    )
    if report is not None:
        if not report.get("ok"):
            raise ValueError(str(report.get("error") or "audio store refused"))
        return report
    safe = safe_name(name)
    if not safe:
        raise ValueError("use an audio file: ogg, mp3, wav, m4a, aac, flac, or webm")
    if not data:
        raise ValueError("the file was empty")
    if len(data) > MAX_LOOP_BYTES:
        raise ValueError("that loop is too large (24 MB max)")
    folder = audio_dir(scenario_path)
    folder.mkdir(parents=True, exist_ok=True)
    (folder / safe).write_bytes(data)
    return {"ok": True, "id": safe, "name": safe, "url": f"/audio/{safe}"}


def resolve_loop(scenario_path: str, name: str) -> Path | None:
    report = _media("resolve_loop", path=scenario_path or "", name=name or "")
    if report is not None:
        found = report.get("path")
        return Path(found) if found else None
    safe = safe_name(name)
    if not safe or not scenario_path or not Path(scenario_path).name:
        return None
    folder = audio_dir(scenario_path).resolve()
    path = (folder / safe).resolve()
    try:
        path.relative_to(folder)
    except ValueError:
        return None
    if not path.is_file():
        return None
    return path


def list_loops(scenario_path: str) -> list[dict]:
    report = _media("list_loops", path=scenario_path or "")
    if report is not None:
        return list(report.get("files") or [])
    if not scenario_path or not Path(scenario_path).name:
        return []
    folder = audio_dir(scenario_path)
    if not folder.is_dir():
        return []
    found = []
    for path in sorted(folder.iterdir()):
        if path.is_file() and safe_name(path.name) == path.name:
            found.append({"id": path.name, "name": path.name})
    return found
