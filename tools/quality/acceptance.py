"""Acceptance register. The locked text is the requirement. Status is not.

``locks.json`` in the worktree is not the authority. ``check`` compares the
worktree with the trusted base, ``origin/main`` (the pull-request base on
GitHub). Rewriting a requirement and its lock together is rejected. A new
approval can name the replacement hash, the approver, and the reason. That
file is still the same change; code-owner review is what makes it independent.

A requirement may be marked complete only when every required evidence
category collects a different test that names the requirement, and each of
those tests passes. Two evidence strings that collect the same test do not
count. A skip, an empty file, or a missing test id does not count.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import yaml

from tools.quality.evidence import (
    EvidenceResult,
    collect_identities,
    identities_overlap,
    looks_like_test,
    run_evidence,
    split_spec,
)

ROOT = Path(__file__).resolve().parents[2]
_REV = re.compile(r"[A-Za-z0-9._/-]+")
EVIDENCE_WORKERS = os.cpu_count() or 1


class BaseUnavailable(RuntimeError):
    pass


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


def _normal_approval(item: dict) -> tuple:
    return (
        str(item.get("id") or ""),
        str(item.get("action") or "replace"),
        str(item.get("acceptance_sha256") or ""),
        str(item.get("approver") or ""),
        str(item.get("reason") or ""),
        bool(item.get("evidence_change")),
    )


def _fresh_approvals(current: list, base: list) -> tuple[list[tuple], list[str]]:
    """Approvals that are not already on the trusted base.

    A copy of a historical approval does not count as a new review. Editing
    or deleting a historical approval is rejected.
    """
    base_keys = {_normal_approval(item) for item in base}
    current_keys = {_normal_approval(item) for item in current}
    errors: list[str] = []
    seen: set[str] = set()
    for item in base:
        if _normal_approval(item) in current_keys:
            continue
        message = f"{item.get('id') or '?'}: approval record was changed"
        if message not in seen:
            seen.add(message)
            errors.append(message)
    fresh = [item for item in current_keys if item not in base_keys]
    return fresh, errors


def _grants_wording(fresh: list[tuple], ident: str, digest: str) -> bool:
    return any(
        item[0] == ident and item[1] != "remove" and item[2] == digest and item[3] and item[4]
        for item in fresh
    )


def _grants_evidence(fresh: list[tuple], ident: str, digest: str) -> bool:
    return any(
        item[0] == ident and item[5] and item[2] == digest and item[3] and item[4]
        for item in fresh
    )


def _grants_removal(fresh: list[tuple], ident: str) -> bool:
    return any(item[0] == ident and item[1] == "remove" and item[3] and item[4] for item in fresh)


def _against_base(
    requirements: dict,
    locks: dict,
    approvals: dict,
    base: tuple[dict, dict, dict],
) -> list[str]:
    base_requirements, base_locks, base_approvals = base
    fresh, errors = _fresh_approvals(
        list(approvals.get("approvals") or []),
        list(base_approvals.get("approvals") or []),
    )
    current = {
        str(item.get("id")): item
        for item in (requirements.get("requirements") or [])
        if item.get("id")
    }
    base_ids = set(base_locks) | {
        str(item.get("id"))
        for item in (base_requirements.get("requirements") or [])
        if item.get("id")
    }
    for ident in sorted(base_ids):
        if ident not in current:
            if not _grants_removal(fresh, ident):
                errors.append(f"{ident}: requirement was removed without approval")
            continue
        base_lock = _lock(base_locks, ident)
        if base_lock is None:
            errors.append(f"{ident}: trusted base lock is missing")
            continue
        lines = current[ident].get("acceptance") or []
        if not lines:
            continue
        digest = acceptance_sha(lines)
        categories = [str(kind) for kind in (current[ident].get("required_evidence") or [])]
        base_categories = [str(kind) for kind in base_lock["required_evidence"]]
        if digest != base_lock["acceptance_sha256"] and not _grants_wording(fresh, ident, digest):
            errors.append(
                f"{ident}: acceptance text does not match the trusted base and has no new approval"
            )
        if categories != base_categories and not _grants_evidence(fresh, ident, digest):
            errors.append(f"{ident}: required evidence categories do not match the trusted base")
        current_lock = _lock(locks, ident)
        if current_lock is None:
            errors.append(f"{ident}: acceptance text does not match the lock and has no approval")
        elif current_lock["acceptance_sha256"] != digest:
            errors.append(f"{ident}: lock hash does not match the acceptance text")
    return errors


def _evidence_file(root: Path, file: str) -> Path | None:
    if not file or file.startswith(("/", "\\")) or ".." in Path(file).parts:
        return None
    candidate = (root / file).resolve()
    if not candidate.is_relative_to(root.resolve()) or not candidate.is_file():
        return None
    return candidate


def _evidence_error(ident: str, kind: str, spec: str, root: Path) -> str | None:
    runner, file = split_spec(spec)
    if runner not in {"pytest", "cargo", "playwright"} or not looks_like_test(runner, file):
        return f"{ident}: {kind} must be a test file that names {ident}"
    if runner == "cargo" and (
        "::" not in spec or not (root / Path(file).parts[0] / "Cargo.toml").is_file()
    ):
        return f"{ident}: {kind} needs a crate test name"
    found = _evidence_file(root, file)
    if found is None:
        return f"{ident}: marked complete without {kind}"
    text = found.read_text(encoding="utf-8", errors="replace")
    if ident not in text:
        return f"{ident}: {kind} does not name {ident}"
    return None


def _as_result(value: EvidenceResult | bool) -> EvidenceResult:
    if isinstance(value, EvidenceResult):
        return value
    if value:
        return EvidenceResult(True, "")
    return EvidenceResult(False, "failed")


def _run_named_evidence(
    complete: list[tuple[str, list[tuple[str, str]]]],
    root: Path,
    run_test,
) -> list[str]:
    """Collect every named test, then run each one that no other category uses.

    Each piece of evidence is its own process, so several wait side by side.
    The browser evidence shares one pair of web servers and runs on its own.
    """
    errors: list[str] = []
    specs = sorted({spec for _ident, named in complete for _kind, spec in named})
    with ThreadPoolExecutor(max_workers=EVIDENCE_WORKERS) as pool:
        nodes = dict(zip(specs, pool.map(lambda spec: collect_identities(root, spec), specs)))
        wanted: list[tuple[str, str, str]] = []
        for ident, named in complete:
            collected: list[tuple[str, set[str]]] = []
            for kind, spec in named:
                prior = next(
                    (name for name, earlier in collected if identities_overlap(nodes[spec], earlier)),
                    None,
                )
                if prior:
                    errors.append(f"{ident}: {kind} reuses a test already collected for {prior}")
                    continue
                collected.append((kind, nodes[spec]))
                wanted.append((ident, kind, spec))
        # Two requirements may name one test. It is the same run for both.
        once = list(dict.fromkeys(spec for _ident, _kind, spec in wanted))
        browser = [spec for spec in once if split_spec(spec)[0] == "playwright"]
        others = [spec for spec in once if spec not in browser]
        results = dict(zip(others, pool.map(lambda spec: _as_result(run_test(root, spec)), others)))
    for spec in browser:
        results[spec] = _as_result(run_test(root, spec))
    for ident, kind, spec in wanted:
        if not results[spec].ok:
            errors.append(f"{ident}: {kind} {results[spec].detail}".rstrip())
    return errors


def validate(
    requirements: dict,
    locks: dict,
    approvals: dict,
    root: Path,
    run_test=run_evidence,
    base: tuple[dict, dict, dict] | None = None,
) -> list[str]:
    errors: list[str] = []
    usable, approval_errors = _usable_approvals(approvals)
    errors.extend(approval_errors)
    if base is not None:
        errors.extend(_against_base(requirements, locks, approvals, base))
    wording = {
        (item["id"], item.get("acceptance_sha256"))
        for item in usable
        if item.get("action") != "remove"
    }
    seen: set[str] = set()
    complete: list[tuple[str, list[tuple[str, str]]]] = []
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
        seen_specs: set[str] = set()
        named: list[tuple[str, str]] = []
        for kind in categories:
            spec = evidence.get(kind)
            if not spec:
                errors.append(f"{ident}: marked complete without {kind}")
                continue
            if spec in seen_specs:
                errors.append(f"{ident}: {kind} reuses evidence already used for another category")
                continue
            seen_specs.add(spec)
            problem = _evidence_error(ident, kind, spec, root)
            if problem:
                errors.append(problem)
                continue
            named.append((kind, spec))
        complete.append((ident, named))
    if run_test is not None:
        errors.extend(_run_named_evidence(complete, root, run_test))
    if base is None:
        for ident in locks:
            if ident in seen:
                continue
            allowed = any(
                item.get("id") == ident and item.get("action") == "remove" for item in usable
            )
            if not allowed:
                errors.append(f"{ident}: requirement was removed without approval")
    return errors


def load(root: Path = ROOT) -> tuple[dict, dict, dict]:
    requirements = yaml.safe_load((root / "docs/acceptance/requirements.yaml").read_text())
    locks = json.loads((root / "docs/acceptance/locks.json").read_text())
    approvals = yaml.safe_load((root / "docs/acceptance/approvals.yaml").read_text()) or {}
    return requirements, locks, approvals


def _read_register(text_for) -> tuple[dict, dict, dict]:
    requirements = yaml.safe_load(text_for("docs/acceptance/requirements.yaml"))
    locks = json.loads(text_for("docs/acceptance/locks.json"))
    approvals = yaml.safe_load(text_for("docs/acceptance/approvals.yaml")) or {}
    return requirements, locks, approvals


def load_index(root: Path) -> tuple[dict, dict, dict]:
    """The index blobs, including a file whose worktree copy was restored."""

    def text_for(path: str) -> str:
        return _git_index(root, path)

    try:
        return _read_register(text_for)
    except (yaml.YAMLError, json.JSONDecodeError) as exc:
        raise BaseUnavailable(f"staged acceptance register could not be read: {exc}") from exc


def load_revision(root: Path, rev: str) -> tuple[dict, dict, dict]:
    """Acceptance files in one commit, not the working tree."""
    revision = _safe_rev(rev)

    def text_for(path: str) -> str:
        return _git_show(root, revision, path)

    try:
        return _read_register(text_for)
    except (yaml.YAMLError, json.JSONDecodeError) as exc:
        raise BaseUnavailable(f"acceptance register at {revision} could not be read: {exc}") from exc


def _safe_rev(rev: str) -> str:
    if not _REV.fullmatch(rev) or rev.startswith("-") or ".." in rev:
        raise BaseUnavailable("trusted base revision is unavailable")
    return rev


def _rev_exists(root: Path, rev: str) -> bool:
    result = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", rev],
        cwd=root,
        capture_output=True,
        text=True,
    )
    return result.returncode == 0


def resolve_base(root: Path) -> str:
    """The revision a lock change is judged against.

    ``origin/main`` wins over ``ACCEPTANCE_BASE`` so a local override cannot
    point the checker at the commit that contains the rewrite. GitHub Actions
    uses the pull-request base when that ref exists in this checkout.
    ``ACCEPTANCE_BASE`` is only for a repository that has no ``origin/main``.
    """
    github_base = os.environ.get("GITHUB_BASE_REF")
    if github_base:
        candidate = _safe_rev(f"origin/{github_base}")
        if _rev_exists(root, candidate):
            return candidate
    if _rev_exists(root, "origin/main"):
        return "origin/main"
    override = os.environ.get("ACCEPTANCE_BASE")
    if override:
        return _safe_rev(override)
    if _rev_exists(root, "main"):
        return "main"
    raise BaseUnavailable("trusted base revision is unavailable")


def _git_index(root: Path, path: str) -> str:
    result = subprocess.run(
        ["git", "show", f":{path}"],
        cwd=root,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        detail = (result.stderr or result.stdout).strip()
        raise BaseUnavailable(f"staged acceptance file is unavailable: {path}: {detail}")
    return result.stdout


def _git_show(root: Path, rev: str, path: str) -> str:
    result = subprocess.run(
        ["git", "show", f"{rev}:{path}"],
        cwd=root,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        detail = (result.stderr or result.stdout).strip()
        raise BaseUnavailable(f"trusted base revision is unavailable: {detail}")
    return result.stdout


def load_base(root: Path) -> tuple[dict, dict, dict]:
    rev = resolve_base(root)
    try:
        requirements = yaml.safe_load(_git_show(root, rev, "docs/acceptance/requirements.yaml"))
        locks = json.loads(_git_show(root, rev, "docs/acceptance/locks.json"))
        approvals = yaml.safe_load(_git_show(root, rev, "docs/acceptance/approvals.yaml")) or {}
    except (yaml.YAMLError, json.JSONDecodeError) as exc:
        raise BaseUnavailable(f"trusted base revision is unavailable: {exc}") from exc
    return requirements, locks, approvals


def check(
    root: Path = ROOT,
    *,
    from_index: bool = False,
    revision: str | None = None,
    record_only: bool = False,
) -> list[str]:
    """Every problem with the register. ``record_only`` reads the wording, locks,
    approvals and evidence names, and leaves the evidence tests to another run."""
    if from_index and revision:
        return ["acceptance check cannot read the index and a revision together"]
    try:
        if from_index:
            requirements, locks, approvals = load_index(root)
        elif revision:
            requirements, locks, approvals = load_revision(root, revision)
        else:
            requirements, locks, approvals = load(root)
        base = load_base(root)
    except BaseUnavailable as exc:
        return [str(exc)]
    except (OSError, yaml.YAMLError, json.JSONDecodeError) as exc:
        return [f"acceptance register could not be read: {exc}"]
    run_test = None if record_only else run_evidence
    return validate(requirements, locks, approvals, root, run_test=run_test, base=base)


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    root = ROOT
    from_index = False
    revision: str | None = None
    record_only = False
    index = 0
    while index < len(args):
        arg = args[index]
        if arg == "--index":
            from_index = True
        elif arg == "--record-only":
            record_only = True
        elif arg == "--root":
            index += 1
            if index >= len(args):
                print("acceptance: --root needs a path", file=sys.stderr)
                return 2
            root = Path(args[index])
        elif arg == "--revision":
            index += 1
            if index >= len(args):
                print("acceptance: --revision needs a commit", file=sys.stderr)
                return 2
            revision = args[index]
        else:
            print(f"acceptance: unknown argument {arg}", file=sys.stderr)
            return 2
        index += 1
    errors = check(root, from_index=from_index, revision=revision, record_only=record_only)
    if errors:
        print("\n".join(errors))
        return 1
    print("acceptance record holds, evidence not run" if record_only else "acceptance register holds")
    return 0


if __name__ == "__main__":
    sys.exit(main())
