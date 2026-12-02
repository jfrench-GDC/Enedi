"""Character portraits stored beside a scenario file.

PC and NPC rows name a portrait by filename. Files live in a folder next to the
scenario (``minster.yaml`` keeps art in ``minster.portraits``). The client asks
for ``/portrait/<name>``. Names are flattened to a single safe filename so a
request cannot leave that folder. Absolute ``http(s)`` URLs are allowed as-is
and are never written into that folder.
"""
from __future__ import annotations

import re
from pathlib import Path

MAX_PORTRAIT_BYTES = 8 * 1024 * 1024
_EXT = {
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".webp": "image/webp",
    ".gif": "image/gif",
}


def portraits_dir(scenario_path: str) -> Path:
    return Path(scenario_path).with_suffix(".portraits")


def safe_name(name: str) -> str | None:
    """A single filename with an image extension, or nothing."""
    raw = str(name or "").replace("\\", "/").split("/")[-1].strip()
    ext = Path(raw).suffix.lower()
    if ext not in _EXT:
        return None
    stem = re.sub(r"[^A-Za-z0-9._-]+", "-", Path(raw).stem).strip(".-")[:60]
    if not stem:
        return None
    return f"{stem}{ext}"


def content_type(name: str) -> str:
    return _EXT.get(Path(name).suffix.lower(), "application/octet-stream")


def is_remote_url(ref: str) -> bool:
    low = str(ref or "").strip().lower()
    return low.startswith("http://") or low.startswith("https://") or low.startswith("data:")


def public_url(ref: str) -> str:
    """URL the player can load, or empty if the ref is unusable."""
    raw = str(ref or "").strip()
    if not raw:
        return ""
    if is_remote_url(raw):
        return raw
    safe = safe_name(raw)
    return f"/portrait/{safe}" if safe else ""


def store_portrait(scenario_path: str, name: str, data: bytes) -> dict:
    safe = safe_name(name)
    if not safe:
        raise ValueError("use an image file: png, jpg, jpeg, webp, or gif")
    if not data:
        raise ValueError("the file was empty")
    if len(data) > MAX_PORTRAIT_BYTES:
        raise ValueError("that portrait is too large (8 MB max)")
    folder = portraits_dir(scenario_path)
    folder.mkdir(parents=True, exist_ok=True)
    (folder / safe).write_bytes(data)
    return {"ok": True, "id": safe, "name": safe, "url": f"/portrait/{safe}"}


def resolve_portrait(scenario_path: str, name: str) -> Path | None:
    safe = safe_name(name)
    if not safe:
        return None
    folder = portraits_dir(scenario_path).resolve()
    path = (folder / safe).resolve()
    try:
        path.relative_to(folder)
    except ValueError:
        return None
    if not path.is_file():
        return None
    return path


def list_portraits(scenario_path: str) -> list[dict]:
    folder = portraits_dir(scenario_path)
    if not folder.is_dir():
        return []
    found = []
    for path in sorted(folder.iterdir()):
        if not path.is_file():
            continue
        safe = safe_name(path.name)
        if not safe:
            continue
        found.append({"id": safe, "name": safe, "url": f"/portrait/{safe}"})
    return found
