"""Read a release artefact for a runtime the Rust distribution must not require.

The check only reads an existing application directory or a runtime listing.
It does not build an application, launch it, mount a disk image, sign, or notarize.
An empty result means this read found none of the dependencies it knows how to name.
It does not mean the Rust distribution is complete. The inventory names the gaps
this read still cannot decide, and that command stays non-zero while they remain.
"""

from __future__ import annotations

import json
import plistlib
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

_BUNDLED = "bundled interpreter"
_FALLBACK = "python fallback"
_SCRIPT = "script"
_BRIDGE = "bridge"
_HIDDEN = "hidden fallback"
_NODE = "node runtime"
_MANIFEST = "package manifest"
_ROLES = {
    "bundled interpreter": _BUNDLED,
    "python fallback": _FALLBACK,
    "script": _SCRIPT,
    "bridge": _BRIDGE,
    "python bridge": _BRIDGE,
    "hidden fallback": _HIDDEN,
    "node runtime": _NODE,
    "node": _NODE,
    "package manifest": _MANIFEST,
}

# Interpreter executables the macOS packager extracts under Contents/Resources/python.
# python3 is often a symlink; python3.13 is the binary that link points at.
_INTERPRETERS = (
    "Contents/Resources/python/bin/python3",
    "Contents/Resources/python/bin/python",
    "Contents/Resources/python/python.exe",
    "Contents/Resources/python/python3.exe",
)
_VERSIONED = re.compile(r"^python3\.\d+$")
_VERSIONED_EXE = re.compile(r"^python3\.\d+\.exe$")
_PYTHON_TREE = "Contents/Resources/python/"

# Machine interpreters Studio searches when the bundle does not use its own.
# These are the absolute paths in studio/src/hold.rs python_candidates.
_MACHINE_PYTHONS = (
    "/opt/homebrew/bin/python3",
    "/usr/local/bin/python3",
    "/Library/Frameworks/Python.framework/Versions/Current/bin/python3",
)
_NODE_BINARIES = (
    "Contents/Resources/node/bin/node",
    "Contents/Resources/node/bin/node.exe",
    "Contents/Resources/node/node.exe",
)
# Dependency lists the packager copies in. Cargo.toml is the Rust manifest and is not one of these.
_MANIFEST_NAMES = frozenset(
    {"requirements.txt", "Pipfile", "pyproject.toml", "package.json"}
)

_DISK_IMAGE = "this check does not mount or notarize a disk image"

# Gaps this read cannot close. Empty findings do not remove them.
_UNSEEN = (
    "this check does not launch the process",
    "this check does not mount or notarize a disk image",
    "this check does not read a Windows or Linux package",
    "this check does not build on a clean machine with no Python or Node installed",
    "this check does not read a package manifest outside the release artefact",
    "this check does not classify executable paths in the source tree",
    "an empty result leaves the distribution unsigned",
)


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


def _versioned_interpreter(name: str) -> bool:
    return _VERSIONED.match(name) is not None or _VERSIONED_EXE.match(name) is not None


def _interpreter_files(app: Path) -> list[str]:
    found: list[str] = []
    seen: set[str] = set()
    for relative in _INTERPRETERS:
        if (app / relative).is_file():
            found.append(_hit(_BUNDLED, relative))
            seen.add(relative)
    python_root = app / "Contents" / "Resources" / "python"
    if not python_root.is_dir():
        return found
    names: list[Path] = []
    bindir = python_root / "bin"
    if bindir.is_dir():
        names.extend(sorted(path for path in bindir.iterdir() if path.is_file()))
    names.extend(sorted(path for path in python_root.glob("python3.*.exe") if path.is_file()))
    for path in names:
        if not _versioned_interpreter(path.name):
            continue
        relative = path.relative_to(app).as_posix()
        if relative in seen:
            continue
        found.append(_hit(_BUNDLED, relative))
        seen.add(relative)
    if not seen:
        found.append(_hit(_BUNDLED, "Contents/Resources/python"))
    return found


def _bridge_name(name: str) -> bool:
    if name == "core_bridge.py":
        return True
    return name.startswith("enedi_core") and name.endswith((".so", ".pyd"))


def _shebang_script(path: Path) -> bool:
    if path.suffix not in {".sh", ".command"} and path.parent.name != "MacOS":
        return False
    try:
        head = path.read_bytes()[:256]
    except OSError:
        return False
    if not head.startswith(b"#!"):
        return False
    line = head.split(b"\n", 1)[0].decode("utf-8", "replace").lower()
    return "python" in line or "node" in line


def _scripts_and_bridges(app: Path) -> list[str]:
    contents = app / "Contents"
    if not contents.is_dir():
        return []
    scripts: list[str] = []
    bridges: list[str] = []
    for path in sorted(contents.rglob("*")):
        if not path.is_file():
            continue
        relative = path.relative_to(app).as_posix()
        in_python = relative.startswith(_PYTHON_TREE)
        if _bridge_name(path.name):
            bridges.append(_hit(_BRIDGE, relative))
            continue
        if in_python:
            continue
        if path.suffix == ".py" or _shebang_script(path):
            scripts.append(_hit(_SCRIPT, relative))
    return scripts + bridges


def _manifests(app: Path) -> list[str]:
    contents = app / "Contents"
    if not contents.is_dir():
        return []
    found: list[str] = []
    for path in sorted(contents.rglob("*")):
        if path.is_file() and path.name in _MANIFEST_NAMES:
            found.append(_hit(_MANIFEST, path.relative_to(app).as_posix()))
    return found


def _node_binaries(app: Path) -> list[str]:
    found: list[str] = []
    for relative in _NODE_BINARIES:
        if (app / relative).is_file():
            found.append(_hit(_NODE, relative))
    return found


def _hidden_fallbacks(app: Path) -> list[str]:
    macos = app / "Contents" / "MacOS"
    if not macos.is_dir():
        return []
    found: list[str] = []
    seen: set[str] = set()
    for path in sorted(macos.iterdir()):
        if not path.is_file():
            continue
        try:
            data = path.read_bytes()
        except OSError:
            continue
        where = path.relative_to(app).as_posix()
        for needle in _MACHINE_PYTHONS:
            if needle in seen or needle.encode() not in data:
                continue
            found.append(_hit(_HIDDEN, f"{where}: {needle}"))
            seen.add(needle)
    return found


def _app(app: Path) -> list[str]:
    found = _interpreter_files(app)
    found.extend(_scripts_and_bridges(app))
    found.extend(_manifests(app))
    found.extend(_node_binaries(app))
    found.extend(_hidden_fallbacks(app))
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
    """Problems that mean a release still depends on a runtime this read can name.

    A disk image is refused unread. A missing path is not a pass. The process
    is not launched.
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


def unseen() -> list[str]:
    """What this read still cannot decide."""
    return list(_UNSEEN)


def inventory(path: Path, commit: str) -> dict[str, object]:
    """Commit-specific findings plus the gaps this read does not decide.

    A missing artefact is a finding. The unseen list stays either way.
    """
    return {
        "commit": commit,
        "artefact": str(path),
        "findings": check(path),
        "unseen": unseen(),
    }


def _commit() -> str:
    try:
        result = subprocess.run(
            ["git", "-C", str(ROOT), "rev-parse", "HEAD"],
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError:
        return "unknown"
    if result.returncode != 0:
        return "unknown"
    return result.stdout.strip() or "unknown"


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv if argv is None else argv)
    listing = False
    positional: list[str] = []
    for arg in args[1:]:
        if arg == "--inventory":
            listing = True
            continue
        positional.append(arg)
    target = Path(positional[0]) if positional else ROOT / "dist" / "Enedi.app"
    if listing:
        payload = inventory(target, _commit())
        print(json.dumps(payload, indent=2) + "\n")
        # Unseen work remains, so the inventory is not a pass.
        return 1 if payload["findings"] or payload["unseen"] else 0
    found = check(target)
    if found:
        print("\n".join(found))
        return 1
    print(
        "this artefact does not list a bundled interpreter, a Python fallback, "
        "a script, a bridge, a hidden fallback, a Node runtime, or a package manifest "
        "as required"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
