"""Command-line entry point.

    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml            # AI GM (local, falls back to scripted)
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --manual   # human GM, typed
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --resume <id>
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --validate  # just check the scenario
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --rust-import  # Rust reader only
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --print-state
    python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --demo      # scripted, non-interactive

Environment (see .env.example): DM_PROVIDER, DM_MODEL, DM_OLLAMA_URL, DM_OPENAI_*
"""
from __future__ import annotations

import argparse
import json
import os
import sys

from .dice import Roller
from .engine import Engine
from .provider import build_provider, ScriptedProvider
from .scenario import load_scenario
from .session import Session
from .session_host import CLI_CONNECTION, open_cli_presence
from .state import StateStore

DEFAULT_DB = os.environ.get("DM_DB", os.path.join("data", "session.sqlite"))


def _build(args) -> tuple:
    if getattr(args, "rust_import", False):
        from .content_import import import_path
        report = import_path(args.scenario)
        if not report.get("ok"):
            print(f"Rust import refused {args.scenario!r}. Nothing was imported.")
            for diagnostic in report.get("diagnostics") or []:
                path = diagnostic.get("path") or "/"
                message = diagnostic.get("message") or diagnostic.get("code") or "refused"
                print(f"  - {path}: {message}")
            raise SystemExit(1)
        document = report.get("document") or {}
        print(f"Rust import kept {document.get('id')!r}.")
        return

    scenario = load_scenario(args.scenario)

    issues = scenario.validate()
    if args.validate:
        if issues:
            print(f"Scenario {scenario.id!r}: {len(issues)} issue(s)")
            for i in issues:
                print(f"  - {i}")
        else:
            print(f"Scenario {scenario.id!r} is play-ready. "
                  f"{len(scenario.npcs)} NPC(s), {len(scenario.locations)} location(s), "
                  f"{len(scenario.encounters)} encounter(s).")
        return

    if issues and not args.force:
        print(f"Scenario {scenario.id!r} has {len(issues)} issue(s):")
        for i in issues:
            print(f"  - {i}")
        print("Fix them, or pass --force to run anyway.")
        sys.exit(1)
    if issues and args.force:
        print(f"[warning] running with {len(issues)} unresolved issue(s)")

    # state store
    if args.db == ":memory:":
        store = StateStore(":memory:")
    else:
        os.makedirs(os.path.dirname(os.path.abspath(args.db)), exist_ok=True)
        store = StateStore(args.db)

    seed = args.seed
    campaign_id = args.resume or args.campaign or f"campaign-{os.getpid()}"
    engine: Engine

    if args.resume:
        campaign = store.load_campaign(args.resume)
        engine = Engine(campaign, store=store, roller=Roller(seed=seed))
        print(f"Resumed campaign {campaign.id} ({campaign.scenario_id}). "
              f"Location: {campaign.current_location}; "
              f"{len(campaign.roll_log)} rolls, {len(campaign.event_log)} events logged.")
    else:
        campaign = scenario.build_campaign(campaign_id, seed=seed)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=Roller(seed=seed))
        print(f"Started campaign {campaign.id} from scenario {scenario.id!r}.")

    if args.print_state:
        print(json.dumps(engine.view(), indent=2))
        return

    presence = open_cli_presence(engine)

    # Interactive path (the demo returns early above). Only the AI-GM mode needs a
    # live provider; a human GM just types @-commands, so we don't build/print one.
    if not args.demo:
        manual = args.manual or args.provider == "scripted"
        if manual:
            session = Session(
                scenario, engine, provider=None, manual=True, out=print,
                presence=presence, connection_id=CLI_CONNECTION,
            )
        else:
            if args.provider == "scripted":
                provider = ScriptedProvider()
            else:
                provider = build_provider(args.provider, model=args.model, auto_local=True)
                print(f"Using provider: {provider.name}" +
                      (f" (model {provider.model})" if hasattr(provider, "model") else ""))
            session = Session(
                scenario, engine, provider=provider, manual=False, out=print,
                presence=presence, connection_id=CLI_CONNECTION,
            )

    if args.demo:
        # A scripted, non-interactive run so the slice is demoable with no model.
        # It exercises BOTH ways of running a scenario (the concept's "two ways to
        # run, same authoring"), and the engine-is-source-of-truth principle.
        engine.clear_results()

        print("\n--- DEMO PHASE 1: human-GM mode (typed @-commands = the commit button) ---")
        human = Session(
            scenario, engine, manual=True, out=print,
            presence=presence, connection_id=CLI_CONNECTION,
        )
        for line in [
            "@move the-bridge",
            "@check pc WIS 15",
            "@transfer pc halven ring",
            "@attack pc ashward",
        ]:
            print(f">>> {line}")
            tr = human.turn(line)
            for r in tr.results:
                print(f"   [engine: {r}]")
            for r in tr.rejections:
                print(f"   [engine REJECTED, state unchanged: {r['reason']}]")

        print("\n--- DEMO PHASE 2: AI-GM mode (model *proposes*, engine *resolves*) ---")
        # A deterministic stand-in for the LLM: one reply that narrates and emits a
        # fenced-JSON action block, exactly as a real model would. The session routes
        # the proposed action through the engine — the model never writes state itself.
        ai_provider = ScriptedProvider(responses=[
            "Halven's hand drifts to his sword hilt, but he studies you a moment "
            "longer, as if remembering someone. 'You carry the Hollow's signet,' he "
            "says slowly. 'That changes things.'\n\n"
            "```json\n"
            '{"actions": [{"type": "check", "actor": "pc", "ability": "CHA", "dc": 13, '
            '"purpose": "persuade Halven to grant passage"}]}\n'
            "```",
            # The second reply proves a *rejected* action changes nothing: try to give
            # Halven the ring again after the party already handed it over.
            "The party, misreading the moment, offers Halven the ring once more — but "
            "they already gave it away.\n\n"
            "```json\n"
            '{"actions": [{"type": "transfer", "from": "pc", "to": "halven", "item": "ring"}]}\n'
            "```",
        ])
        ai = Session(
            scenario, engine, provider=ai_provider, manual=False, out=print,
            presence=presence, connection_id=CLI_CONNECTION,
        )
        for line in [
            "We show Halven the signet and ask for passage to the Hollow.",
            "We try to give Halven the ring again, but we already gave it to him.",
        ]:
            print(f">>> {line}")
            tr = ai.turn(line)
            if tr.narration:
                print("   " + tr.narration)
            for r in tr.results:
                print(f"   [engine: {r}]")
            for r in tr.rejections:
                print(f"   [engine REJECTED, state unchanged: {r['reason']}]")

        print("\n--- FINAL STATE (the source of truth) ---")
        print(json.dumps(engine.view(), indent=2))
        return

    session.interactive()


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(prog="dmcore", description="DungeonMaster engine")
    p.add_argument("--scenario", required=True, help="path to a scenario YAML/JSON")
    p.add_argument("--db", default=DEFAULT_DB, help="SQLite state store (default data/session.sqlite)")
    p.add_argument("--campaign", help="id for a new campaign")
    p.add_argument("--resume", metavar="ID", help="resume an existing campaign by id")
    p.add_argument("--provider", choices=["auto", "ollama", "openai", "scripted"], default="auto")
    p.add_argument("--model", help="override the model name")
    p.add_argument("--seed", type=int, default=None, help="seed dice for reproducible runs")
    p.add_argument("--manual", action="store_true", help="human-GM mode (typed @-commands)")
    p.add_argument("--validate", action="store_true", help="validate the scenario and exit")
    p.add_argument("--rust-import", action="store_true",
                   help="read the file with the Rust importer and exit")
    p.add_argument("--print-state", action="store_true", help="print current state and exit")
    p.add_argument("--demo", action="store_true", help="run a scripted, non-interactive demo")
    p.add_argument("--force", action="store_true", help="run despite validation warnings")
    args = p.parse_args(argv)
    if not (args.validate or args.rust_import or args.print_state or args.demo):
        from .serve import start_native_live, table_ai_env

        campaign = args.resume or args.campaign or f"campaign-{os.getpid()}"
        native = start_native_live(
            scenario=args.scenario,
            db=args.db,
            campaign=campaign,
            host="127.0.0.1",
            port=0,
            reset=not bool(args.resume),
            seed=args.seed,
            token=None,
            guest_token=None,
            ai=table_ai_env(args.provider, model=args.model, manual=args.manual),
        )
        if native is not None:
            return native
        print("build enedi_host before starting a live table", file=sys.stderr)
        return 1
    _build(args)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
