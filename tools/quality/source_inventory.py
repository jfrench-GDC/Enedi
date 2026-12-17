"""List first-party Python and Node paths in a source tree.

Nothing in that list is approved interoperation. Build output is skipped so
a generated tree is not mistaken for source. This does not read a release
artefact, wire the agent gate, or sign the distribution off.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

_EXECUTABLE_SUFFIXES = {".py", ".pyw"}
_EXECUTABLE_NAMES = frozenset(
    {"requirements.txt", "Pipfile", "pyproject.toml", "package.json"}
)
# Generated trees. Skipping them is not an allow-list of source.
_SKIP_DIRS = frozenset(
    {".git", "node_modules", "target", "dist", "__pycache__", ".venv", "venv"}
)
_UNSEEN = (
    "this listing does not record supported profiles, migrated callers, test results, or skipped cases",
    "this listing does not decide whether a browser script depends on Node",
    "this listing does not read a release artefact",
    "this listing is not wired into the agent gate",
    "an empty finding list leaves the distribution unsigned",
)


def unseen() -> list[str]:
    return list(_UNSEEN)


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


def _files(root: Path) -> list[Path]:
    found: list[Path] = []
    for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
        dirnames[:] = sorted(name for name in dirnames if name not in _SKIP_DIRS)
        for name in sorted(filenames):
            found.append(Path(dirpath) / name)
    return found


def _executable(path: Path) -> bool:
    return path.suffix.lower() in _EXECUTABLE_SUFFIXES or path.name in _EXECUTABLE_NAMES


def inventory(root: Path, commit: str) -> dict[str, object]:
    """Commit-specific source listing. A missing tree is a finding."""
    if not root.is_dir():
        return {
            "commit": commit,
            "root": str(root),
            "findings": [f"no source tree at {root}"],
            "allowed_interoperation": [],
            "non_rust_suffixes": {},
            "unseen": unseen(),
        }
    findings: list[str] = []
    suffixes: dict[str, int] = {}
    for path in _files(root):
        if not path.is_file():
            continue
        relative = path.relative_to(root).as_posix()
        suffix = path.suffix.lower() if path.suffix else "(none)"
        if suffix != ".rs":
            suffixes[suffix] = suffixes.get(suffix, 0) + 1
        if _executable(path):
            findings.append(f"unclassified executable path: {relative}")
    findings.sort()
    return {
        "commit": commit,
        "root": str(root),
        "findings": findings,
        "allowed_interoperation": [],
        "non_rust_suffixes": dict(sorted(suffixes.items())),
        "unseen": unseen(),
    }


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv if argv is None else argv)
    target = Path(args[1]) if len(args) > 1 else ROOT
    payload = inventory(target, _commit())
    print(json.dumps(payload, indent=2) + "\n")
    if payload["findings"] or payload["unseen"] or payload["allowed_interoperation"]:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
