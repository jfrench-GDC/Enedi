"""Acceptance register. The locked text is the requirement. Status is not.

A requirement may be marked complete only when every required evidence file
exists. Changing the acceptance lines requires an approval record whose hash
matches the new text. A digest or an index is not one of those files.
"""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]


def acceptance_sha(lines: list[str]) -> str:
    text = "\n".join(lines).strip().encode("utf-8")
    return hashlib.sha256(text).hexdigest()


def validate(requirements: dict, locks: dict, approvals: dict, root: Path) -> list[str]:
    errors: list[str] = []
    approved = {
        (item["id"], item["acceptance_sha256"])
        for item in (approvals.get("approvals") or [])
    }
    seen: set[str] = set()
    for req in requirements.get("requirements") or []:
        ident = req.get("id") or "?"
        if ident in seen:
            errors.append(f"{ident}: duplicate id")
        seen.add(ident)
        lines = req.get("acceptance") or []
        if not lines:
            errors.append(f"{ident}: acceptance text is missing")
            continue
        digest = acceptance_sha(lines)
        locked = locks.get(ident)
        if locked != digest and (ident, digest) not in approved:
            errors.append(
                f"{ident}: acceptance text does not match the lock and has no approval"
            )
        if req.get("status") == "complete":
            evidence = req.get("evidence") or {}
            for kind in req.get("required_evidence") or []:
                path = evidence.get(kind)
                if not path or not (root / path).is_file():
                    errors.append(f"{ident}: marked complete without {kind}")
    return errors


def load(root: Path = ROOT) -> tuple[dict, dict, dict]:
    requirements = yaml.safe_load((root / "docs/acceptance/requirements.yaml").read_text())
    locks = json.loads((root / "docs/acceptance/locks.json").read_text())
    approvals = yaml.safe_load((root / "docs/acceptance/approvals.yaml").read_text()) or {}
    return requirements, locks, approvals


def check(root: Path = ROOT) -> list[str]:
    requirements, locks, approvals = load(root)
    return validate(requirements, locks, approvals, root)


def main() -> int:
    errors = check()
    if errors:
        print("\n".join(errors))
        return 1
    print("acceptance register holds")
    return 0


if __name__ == "__main__":
    sys.exit(main())
