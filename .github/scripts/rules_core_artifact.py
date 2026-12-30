"""Publish the rules-core check as a pull request artifact.

The body is the pytest and tape output from this run. It does not restate
counts that those logs do not contain.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import tempfile
from pathlib import Path


def _tail(path: Path, limit: int = 30) -> str:
    if not path.is_file():
        return "(no output captured)"
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    return "\n".join(lines[-limit:]) or "(no output captured)"


def build_body(pytest_log: Path, tapes_log: Path, sha: str, runner: str) -> str:
    short = sha[:12]
    return "\n".join([
        "# Rules core",
        "",
        f"Installed Rust bridge on `{runner}`, commit `{short}`.",
        "",
        "## Seated procedures",
        "",
        "```",
        _tail(pytest_log),
        "```",
        "",
        "## Reference tapes",
        "",
        "```",
        _tail(tapes_log),
        "```",
        "",
        "Windows runs the same checks. This note is the Linux run that built the wheel.",
        "",
    ])


def publish(repo: str, number: str, name: str, body: str, sha: str) -> None:
    with tempfile.NamedTemporaryFile("w", encoding="utf-8", suffix=".md", delete=False) as handle:
        handle.write(body)
        path = handle.name
    try:
        result = subprocess.run(
            [
                "gh", "api", "--method", "PUT",
                f"repos/{repo}/pulls/{number}/artifacts/{name}",
                "-f", "type=generic",
                "-f", f"commit_oid={sha}",
                "-F", f"body=@{path}",
            ],
            capture_output=True,
            text=True,
        )
    finally:
        os.unlink(path)
    if result.returncode == 0:
        print(result.stdout.strip())
        return
    detail = (result.stderr or result.stdout or "").strip()
    lowered = detail.lower()
    if any(token in lowered for token in ("404", "403", "resource not found", "not found")):
        print(
            "Pull request artifacts are not available for this token yet. "
            "Enable Pull Request Artifacts in GitHub Feature Preview.",
            file=sys.stderr,
        )
        print(detail, file=sys.stderr)
        return
    print(detail, file=sys.stderr)
    raise SystemExit(result.returncode)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--pytest", type=Path, required=True)
    parser.add_argument("--tapes", type=Path, required=True)
    parser.add_argument("--sha", required=True)
    parser.add_argument("--runner", default="ubuntu-latest")
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", ""))
    parser.add_argument("--pr", default="")
    parser.add_argument("--name", default="Rules core")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    body = build_body(args.pytest, args.tapes, args.sha, args.runner)
    if args.dry_run or not args.pr:
        sys.stdout.write(body)
        return
    if not args.repo:
        raise SystemExit("GITHUB_REPOSITORY is required to publish")
    publish(args.repo, args.pr, args.name, body, args.sha)


if __name__ == "__main__":
    main()
