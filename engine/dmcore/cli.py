"""Command-line entry point. The native host does the work.

    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml            # AI GM (Ollama when it runs)
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --manual   # human GM
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --resume <id>
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --validate  # just check the scenario
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --rust-import  # Rust reader only
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --print-state
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --demo      # scripted, non-interactive

Environment (see .env.example): DM_PROVIDER, DM_MODEL, DM_OLLAMA_URL, DM_OPENAI_*
"""
from __future__ import annotations

import argparse
import os
import subprocess
import sys

from .serve import native_host_command, start_native_live, table_ai_env

DEFAULT_DB = os.environ.get("DM_DB", os.path.join("data", "session.sqlite"))
MISSING = "build enedi_host before starting a live table"


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(prog="dmcore", description="DungeonMaster engine")
    p.add_argument("--scenario", required=True, help="path to a scenario YAML/JSON")
    p.add_argument("--db", default=DEFAULT_DB, help="SQLite state store (default data/session.sqlite)")
    p.add_argument("--campaign", help="id for a new campaign")
    p.add_argument("--resume", metavar="ID", help="resume an existing campaign by id")
    p.add_argument("--provider", choices=["auto", "ollama", "openai", "scripted"],
                   default=os.environ.get("DM_PROVIDER") or "auto")
    p.add_argument("--model", help="override the model name")
    p.add_argument("--seed", type=int, default=None, help="seed dice for reproducible runs")
    p.add_argument("--manual", action="store_true", help="human-GM mode")
    p.add_argument("--validate", action="store_true", help="validate the scenario and exit")
    p.add_argument("--rust-import", action="store_true",
                   help="read the file with the Rust importer and exit")
    p.add_argument("--print-state", action="store_true", help="print current state and exit")
    p.add_argument("--demo", action="store_true", help="run a scripted, non-interactive demo")
    p.add_argument("--force", action="store_true", help="run despite validation warnings")
    args = p.parse_args(argv)
    campaign = args.resume or args.campaign or f"campaign-{os.getpid()}"
    flags = ["--resume" if args.resume else "--reset"]
    if args.force:
        flags.append("--force")
    mode = next((flag for flag, on in (
        ("--import", args.rust_import), ("--validate", args.validate),
        ("--print-state", args.print_state), ("--demo", args.demo)) if on), None)
    if mode is None:
        served = start_native_live(
            *flags, scenario=args.scenario, db=args.db, campaign=campaign,
            host="127.0.0.1", port=0, seed=args.seed, token=None,
            ai=table_ai_env(args.provider, model=args.model, manual=args.manual))
        if served is not None:
            return served
        print(MISSING, file=sys.stderr)
        return 1
    if mode == "--print-state":
        os.makedirs(os.path.dirname(os.path.abspath(args.db)), exist_ok=True)
        flags += ["--db", args.db, "--campaign", campaign]
    try:
        command, env = native_host_command(
            mode, *flags, scenario=args.scenario, seed=args.seed,
            ai=table_ai_env("scripted", manual=True))
    except FileNotFoundError:
        print(MISSING, file=sys.stderr)
        return 1
    return subprocess.run(command, env=env).returncode


if __name__ == "__main__":
    raise SystemExit(main())
