"""Project checks an agent can run by name.

`verify` runs the gates that exist and records the ones that do not.
`verify-release` requires every stage, so an unbuilt gate fails it.
`review` lists the register and exits non-zero while any requirement is
still open. A command whose tooling is not built fails instead of reporting
success. Results are written as JSON under ``build/quality/``.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
_NAME = re.compile(r"[a-z0-9-]+")

UNBUILT = {
    "verify-studio": "The Studio inspection CLI is not extracted from studio/src/main.rs.",
    "verify-visual": "There are no approved Studio screenshot baselines to compare.",
    "verify-accessibility": "Axe runs on a fixture. The player and GM surfaces are not scanned.",
    "verify-architecture": "There is no automated architecture gate yet.",
    "capture-studio": "Native screenshot capture is still the ignored shoot_* tests.",
    "compare-reference": "Application baselines are separate from the v1.3 captures and are not stored yet.",
}

STEPS = {
    "quality-tests": [sys.executable, "-m", "pytest", "-q", "tools/quality"],
    "acceptance": [sys.executable, "-m", "tools.quality.acceptance"],
    "contrast": [sys.executable, "-m", "tools.quality.contrast"],
    "engine": ["cargo", "test", "--locked", "--manifest-path", "core/Cargo.toml"],
    "browser": ["npx", "playwright", "test"],
}

_RUNNABLE = ["quality-tests", "acceptance", "contrast", "engine", "browser"]

PLANS = {
    "verify-acceptance": ["quality-tests", "acceptance", "contrast"],
    "verify": list(_RUNNABLE),
    "verify-release": list(_RUNNABLE),
    "verify-engine": ["engine"],
    "verify-browser": ["browser"],
}


def _spawn(command: list[str], cwd: Path) -> int:
    result = subprocess.run(command, cwd=cwd)
    return result.returncode


def _cwd(step: str, root: Path) -> Path:
    if step == "browser":
        return root / "e2e"
    return root


def _run_steps(
    names: list[str],
    root: Path,
    spawn: Callable[[list[str], Path], int],
) -> list[dict]:
    results = []
    for name in names:
        try:
            code = spawn(STEPS[name], _cwd(name, root))
        except OSError as exc:
            results.append({"name": name, "status": "failed", "detail": str(exc)})
            continue
        results.append(
            {
                "name": name,
                "status": "passed" if code == 0 else "failed",
                "detail": "" if code == 0 else f"exit {code}",
            }
        )
    return results


def _review(root: Path) -> dict:
    from tools.quality.acceptance import check, load

    errors = check(root)
    if errors:
        return {"name": "review", "status": "failed", "detail": "\n".join(errors)}
    requirements, _, _ = load(root)
    open_items = [item for item in requirements["requirements"] if item["status"] != "complete"]
    lines = [f"{item['id']}\t{item['status']}\t{item['title']}" for item in open_items]
    lines.append(f"{len(open_items)} requirements are not complete")
    return {
        "name": "review",
        "status": "failed" if open_items else "passed",
        "detail": "\n".join(lines),
    }


def _ok(results: list[dict], allow_unbuilt: bool) -> bool:
    saw_pass = False
    for item in results:
        status = item["status"]
        if status == "passed":
            saw_pass = True
            continue
        if allow_unbuilt and status == "unbuilt":
            continue
        return False
    return saw_pass


def _print_result(item: dict) -> None:
    detail = item.get("detail") or ""
    if "\n" in detail:
        print(f"{item['status']}\t{item['name']}")
        print(detail)
        return
    if detail:
        print(f"{item['status']}\t{item['name']}\t{detail}")
        return
    print(f"{item['status']}\t{item['name']}")


def _write(command: str, results: list[dict], ok: bool, report_dir: Path) -> Path:
    report_dir.mkdir(parents=True, exist_ok=True)
    safe = command if _NAME.fullmatch(command) else "unknown"
    path = report_dir / f"{safe}.json"
    payload = {"command": command, "ok": ok, "results": results}
    path.write_text(json.dumps(payload, indent=2) + "\n")
    return path


def execute(
    name: str,
    root: Path = ROOT,
    spawn: Callable[[list[str], Path], int] = _spawn,
    report_dir: Path | None = None,
) -> int:
    destination = report_dir or (root / "build" / "quality")
    allow_unbuilt = False
    exit_code = 1
    if name in UNBUILT:
        results = [{"name": name, "status": "unbuilt", "detail": UNBUILT[name]}]
    elif name in PLANS:
        results = _run_steps(PLANS[name], root, spawn)
        if name in {"verify", "verify-release"}:
            if name == "verify":
                allow_unbuilt = True
            for unbuilt, detail in UNBUILT.items():
                results.append({"name": unbuilt, "status": "unbuilt", "detail": detail})
        exit_code = 0
    elif name == "review":
        results = [_review(root)]
        exit_code = 0
    else:
        results = [{"name": name, "status": "failed", "detail": f"unknown command {name}"}]
        exit_code = 2
    ok = _ok(results, allow_unbuilt)
    path = _write(name, results, ok, destination)
    for item in results:
        _print_result(item)
    print(f"record\t{path}")
    if exit_code == 2:
        return 2
    return 0 if ok else 1


def main(argv: list[str]) -> int:
    name = argv[1] if len(argv) > 1 else "verify"
    return execute(name)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
