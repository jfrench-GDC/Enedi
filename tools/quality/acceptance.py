"""Acceptance register. The locked text is the requirement. Status is not.

A requirement may be marked complete only when every required evidence file
is a test that names the requirement, the paths are distinct, and the
behavioural test passes. Changing the acceptance lines requires an approval
that names a person and a reason. Removing a requirement, or its evidence
categories, is rejected unless that approval says so.
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
TEST_KINDS = {"behavioural_test", "negative_control", "persistence_test"}


def acceptance_sha(lines: list[str]) -> str:
    text = "\n".join(lines).strip().encode("utf-8")
    return hashlib.sha256(text).hexdigest()


def _lock(locks: dict, ident: str) -> dict | None:
    raw = locks.get(ident)
    if isinstance(raw, dict) and raw.get("acceptance_sha256") and raw.get("required_evidence"):
        return raw
    return None


def _usable_approvals(approvals: dict) -> tuple[list[dict], list[str]]:
    usable: list[dict] = []
    errors: list[str] = []
    for item in approvals.get("approvals") or []:
        ident = item.get("id") or "?"
        if not item.get("approver") or not item.get("reason"):
            errors.append(f"{ident}: approval needs an approver and a reason")
            continue
        if item.get("action") == "remove":
            usable.append(item)
            continue
        if not item.get("acceptance_sha256"):
            errors.append(f"{ident}: approval needs the new acceptance hash")
            continue
        usable.append(item)
    return usable, errors


def _evidence_error(ident: str, kind: str, path: str, root: Path) -> str | None:
    file = root / path
    if not file.is_file():
        return f"{ident}: marked complete without {kind}"
    if kind not in TEST_KINDS:
        return f"{ident}: unknown evidence category {kind}"
    name = file.name.lower()
    if name in {"readme.md", "readme"} or "test" not in name:
        return f"{ident}: {kind} must be a test file that names {ident}"
    text = file.read_text(encoding="utf-8", errors="replace")
    if ident not in text:
        return f"{ident}: {kind} does not name {ident}"
    return None


def _run_pytest(root: Path, path: str) -> bool:
    env = os.environ.copy()
    env["PYTHONPATH"] = os.pathsep.join([str(root / "engine"), env.get("PYTHONPATH", "")])
    result = subprocess.run(
        [sys.executable, "-m", "pytest", "-q", path],
        cwd=root,
        env=env,
        capture_output=True,
        text=True,
    )
    return result.returncode == 0


def validate(
    requirements: dict,
    locks: dict,
    approvals: dict,
    root: Path,
    run_test=_run_pytest,
) -> list[str]:
    errors: list[str] = []
    usable, approval_errors = _usable_approvals(approvals)
    errors.extend(approval_errors)
    wording = {
        (item["id"], item.get("acceptance_sha256"))
        for item in usable
        if item.get("action") != "remove"
    }
    seen: set[str] = set()
    for req in requirements.get("requirements") or []:
        ident = str(req.get("id") or "?")
        if ident in seen:
            errors.append(f"{ident}: duplicate id")
        seen.add(ident)
        lines = req.get("acceptance") or []
        if not lines:
            errors.append(f"{ident}: acceptance text is missing")
            continue
        locked = _lock(locks, ident)
        if locked is None:
            errors.append(f"{ident}: acceptance text does not match the lock and has no approval")
            continue
        digest = acceptance_sha(lines)
        if locked["acceptance_sha256"] != digest and (ident, digest) not in wording:
            errors.append(
                f"{ident}: acceptance text does not match the lock and has no approval"
            )
        categories = [str(kind) for kind in (req.get("required_evidence") or [])]
        if not categories:
            errors.append(f"{ident}: required evidence categories are missing")
        elif categories != [str(kind) for kind in locked["required_evidence"]]:
            allowed = any(
                item.get("id") == ident and item.get("evidence_change") for item in usable
            )
            if not allowed:
                errors.append(f"{ident}: required evidence categories do not match the lock")
        if req.get("status") != "complete":
            continue
        evidence = req.get("evidence") or {}
        seen_paths: set[str] = set()
        behavioural: str | None = None
        for kind in categories:
            path = evidence.get(kind)
            if not path:
                errors.append(f"{ident}: marked complete without {kind}")
                continue
            if path in seen_paths:
                errors.append(f"{ident}: {kind} reuses evidence already used for another category")
                continue
            seen_paths.add(path)
            problem = _evidence_error(ident, kind, path, root)
            if problem:
                errors.append(problem)
                continue
            if kind == "behavioural_test":
                behavioural = path
        if behavioural and run_test is not None and not run_test(root, behavioural):
            errors.append(f"{ident}: behavioural test failed")
    for ident in locks:
        if ident in seen:
            continue
        allowed = any(item.get("id") == ident and item.get("action") == "remove" for item in usable)
        if not allowed:
            errors.append(f"{ident}: requirement was removed without approval")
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
