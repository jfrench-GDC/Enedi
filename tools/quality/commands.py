"""Project checks an agent can run by name.

`verify` runs the gates that exist. `review` lists the register and exits
non-zero while any requirement is still open. Commands whose tooling is not
built yet fail instead of reporting success.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

UNBUILT = {
    "verify-studio": "The Studio inspection CLI is not extracted from studio/src/main.rs.",
    "verify-visual": "There are no approved Studio screenshot baselines to compare.",
    "verify-accessibility": "Axe runs on a fixture. The player and GM surfaces are not scanned.",
    "verify-architecture": "There is no automated architecture gate yet.",
    "capture-studio": "Native screenshot capture is still the ignored shoot_* tests.",
    "compare-reference": "Application baselines are separate from the v1.3 captures and are not stored yet.",
}


def _run(command: list[str], cwd: Path | None = None) -> int:
    result = subprocess.run(command, cwd=cwd or ROOT)
    return result.returncode


def _acceptance() -> int:
    code = _run([sys.executable, "-m", "pytest", "-q", "tools/quality"])
    if code:
        return code
    code = _run([sys.executable, "-m", "tools.quality.acceptance"])
    if code:
        return code
    return _run([sys.executable, "-m", "tools.quality.contrast"])


def _review() -> int:
    from tools.quality.acceptance import check, load

    errors = check(ROOT)
    if errors:
        print("\n".join(errors))
        return 1
    requirements, _, _ = load(ROOT)
    open_items = [item for item in requirements["requirements"] if item["status"] != "complete"]
    for item in open_items:
        print(f"{item['id']}\t{item['status']}\t{item['title']}")
    print(f"{len(open_items)} requirements are not complete")
    return 1 if open_items else 0


def main(argv: list[str]) -> int:
    name = argv[1] if len(argv) > 1 else "verify"
    if name in UNBUILT:
        print(UNBUILT[name])
        return 1
    if name == "verify-acceptance":
        return _acceptance()
    if name == "verify":
        return _acceptance()
    if name == "verify-engine":
        return _run(["cargo", "test", "--locked", "--manifest-path", "core/Cargo.toml"])
    if name == "verify-browser":
        return _run(["npx", "playwright", "test"], ROOT / "e2e")
    if name == "review":
        return _review()
    print(f"unknown command {name}")
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
