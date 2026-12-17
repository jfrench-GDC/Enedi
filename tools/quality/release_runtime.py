"""Read a release artefact for a required bundled interpreter or Python fallback.

The check only reads an existing application directory or a runtime listing.
It does not build an application, mount a disk image, sign, or notarize.
An empty result means this listing is absent. It does not mean the Rust
distribution is complete.
"""

from __future__ import annotations

import json
import plistlib
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

_BUNDLED = "bundled interpreter"
_FALLBACK = "python fallback"
_ROLES = {
    "bundled interpreter": _BUNDLED,
    "python fallback": _FALLBACK,
}

# Interpreter executables the macOS packager extracts under Contents/Resources/python.
_INTERPRETERS = (
    "Contents/Resources/python/bin/python3",
    "Contents/Resources/python/bin/python",
    "Contents/Resources/python/python.exe",
    "Contents/Resources/python/python3.exe",
)

_DISK_IMAGE = "this check does not mount or notarize a disk image"


def _role(name: str) -> str | None:
    key = " ".join(name.strip().lower().replace("_", " ").replace("-", " ").split())
    return _ROLES.get(key)


def _required(value: object) -> bool:
    if value is True:
        return True
    if isinstance(value, str):
        return value.strip().lower() == "required"
    return False


def _hit(role: str, where: str) -> str:
    return f"{role} is required: {where}"


def _from_mapping(data: dict, where: str) -> list[str]:
    found: list[str] = []
    for key, value in data.items():
        role = _role(str(key))
        if role is not None and _required(value):
            found.append(_hit(role, where))
    rows = data.get("runtimes")
    if isinstance(rows, list):
        for row in rows:
            if not isinstance(row, dict):
                continue
            role = _role(str(row.get("role") or row.get("name") or ""))
            if role is None:
                continue
            if _required(row.get("required", row.get("status"))):
                found.append(_hit(role, where))
    return found


def _from_json(path: Path) -> list[str]:
    where = path.name
    try:
        data = json.loads(path.read_text())
    except json.JSONDecodeError as exc:
        return [f"unreadable runtime listing: {where} ({exc.msg})"]
    if isinstance(data, dict):
        return _from_mapping(data, where)
    return [f"unreadable runtime listing: {where}"]


def _from_text(path: Path) -> list[str]:
    found: list[str] = []
    for line in path.read_text().splitlines():
        body = line.split("#", 1)[0].strip()
        if ":" not in body:
            continue
        name, value = body.split(":", 1)
        role = _role(name)
        if role is not None and _required(value):
            found.append(_hit(role, path.name))
    return found


def _from_plist(path: Path) -> list[str]:
    try:
        data = plistlib.loads(path.read_bytes())
    except (plistlib.InvalidFileException, ValueError) as exc:
        return [f"unreadable runtime listing: {path.name} ({exc})"]
    if not isinstance(data, dict):
        return [f"unreadable runtime listing: {path.name}"]
    return _from_mapping(data, path.name)


def _app(app: Path) -> list[str]:
    found: list[str] = []
    for relative in _INTERPRETERS:
        if (app / relative).is_file():
            found.append(_hit(_BUNDLED, relative))
    resources = app / "Contents" / "Resources"
    listing = resources / "runtime.json"
    if listing.is_file():
        found.extend(_from_json(listing))
    text = resources / "runtime.txt"
    if text.is_file():
        found.extend(_from_text(text))
    plist = app / "Contents" / "Info.plist"
    if plist.is_file():
        found.extend(_from_plist(plist))
    return found


def check(path: Path) -> list[str]:
    """Problems that mean a bundled interpreter or Python fallback is required.

    A disk image is refused unread. A missing path is not a pass.
    """
    if path.suffix.lower() == ".dmg":
        return [_DISK_IMAGE]
    if not path.exists():
        return [f"no release artefact at {path}"]
    if path.is_file():
        if path.suffix.lower() == ".json":
            return _from_json(path)
        if path.name == "runtime.txt":
            return _from_text(path)
        if path.name == "Info.plist":
            return _from_plist(path)
        return [f"unsupported release artefact: {path.name}"]
    if (path / "Contents").is_dir():
        return _app(path)
    apps = sorted(item for item in path.glob("*.app") if (item / "Contents").is_dir())
    images = sorted(path.glob("*.dmg"))
    if images and not apps:
        return [_DISK_IMAGE]
    if not apps:
        return [f"no release artefact at {path}"]
    found: list[str] = []
    for app in apps:
        found.extend(_app(app))
    return found


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv if argv is None else argv)
    target = Path(args[1]) if len(args) > 1 else ROOT / "dist" / "Enedi.app"
    found = check(target)
    if found:
        print("\n".join(found))
        return 1
    print(
        "this artefact does not list a bundled interpreter or a Python fallback as required"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
