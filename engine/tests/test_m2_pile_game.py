"""Live table play of a Studio-authored blank pile game.

The document is the one Studio saved. Catalogue lantern books do not stand in
for this route. Python evaluation stays off.
"""

import json
import os
import subprocess
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.contract import compile_profile
from dmcore.engine import Engine, EngineError
from dmcore.procedure_play import panel
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller


def _pile(engine, actor, zone):
    stored = engine.campaign.procedure_state.get("zones") or {}
    return stored.get(f"{actor}/{zone}")


def _live_margin(played):
    """The rolling seat's margin. The piles are private, so the shared part has none."""
    if (played or {}).get("margin") is not None:
        raise AssertionError(f"the shared receipt gives away a private pile: {played}")
    played = (played or {}).get("own")
    if isinstance(played, dict) and played.get("margin") is not None:
        return played.get("margin")
    outputs = (played or {}).get("outputs") if isinstance(played, dict) else None
    if isinstance(outputs, dict):
        return outputs.get("margin")
    return None


def _rename(doc, mapping):
    names = dict(mapping)
    prefixes = ("card.", "zone.", "aim.zone.", "aim.resource.", "resource.", "track.")

    def rewrite(value):
        if isinstance(value, str):
            if value in names:
                return names[value]
            for prefix in prefixes:
                rest = value[len(prefix):] if value.startswith(prefix) else None
                if rest in names:
                    return prefix + names[rest]
            return value
        if isinstance(value, list):
            return [rewrite(item) for item in value]
        if isinstance(value, dict):
            return {rewrite(key) if isinstance(key, str) else key: rewrite(item)
                    for key, item in value.items()}
        return value

    return rewrite(doc)


def play_studio_pile_game(book):
    """Save the Studio book, seat Mara and Guest, play, refuse, and reload."""
    folder = tempfile.TemporaryDirectory()
    try:
        with patch.object(systems, "OVERLAY_DIR", Path(folder.name)):
            studio = Path(__file__).resolve().parents[2] / "studio"
            import sys
            if str(studio) not in sys.path:
                sys.path.insert(0, str(studio))
            from build_catalog import save_studio_book

            saved = save_studio_book(book, {})
            saved = save_studio_book(saved, {})
            ruleset = saved["id"]
            document = systems.profile_for(ruleset, book=True)["procedures"]
            host = compile_profile(systems.profile_for(ruleset, book=True))
            if not host.get("ok"):
                raise AssertionError(host.get("diagnostics"))
            move = next(
                step
                for step in document["procedures"][0]["steps"]
                if step.get("op") == "move"
            )
            compare = next(
                step
                for step in document["procedures"][0]["steps"]
                if step.get("op") == "compare"
            )
            if any(step.get("op") == "roll" for step in document["procedures"][0]["steps"]):
                raise AssertionError("the blank still plays the default Check")
            if compare["right"].get("ref") != "aim.zone.pile-1":
                raise AssertionError(compare)

            store = StateStore(enable_mirror=False)
            scene = {
                "id": ruleset + "-scene",
                "title": "Pile table",
                "ruleset": ruleset,
                "starting_location": "room",
                "locations": [{"id": "room", "name": "Room"}],
                "party": [{"id": "mara", "name": "Mara", "hp": 10}],
                "npcs": [{"id": "guest", "name": "Guest", "location": "room"}],
            }
            built = Scenario.from_dict(scene).build_campaign(ruleset + "-table", seed=7)
            built.seed = 7
            built.deterministic = True
            built.play_source = "human"
            built.scenario_revision = store.upsert_scenario_version(
                scene["id"], scene, source="play",
            )
            store.create_campaign(built)
            engine = Engine(built, store=store, roller=FakeRoller())
            action = document["procedures"][0]["id"]
            shown = panel(engine, engine.campaign.entities["mara"])
            counts = {row["id"]: row["count"] for row in shown.get("zones") or []}
            if counts.get("pile-1") != 1:
                raise AssertionError(shown.get("zones"))

            with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
                with core_bridge.python_gameplay_disabled():
                    before = engine.campaign.state_signature()
                    with unittest.TestCase().assertRaises(EngineError):
                        execute_action(
                            {"type": "kernel_action", "actor": "mara", "action": action,
                             "target": "mara", "command_id": "self"},
                            engine,
                        )
                    if engine.campaign.state_signature() != before:
                        raise AssertionError("a refused self-target changed the table")

                    played = execute_action(
                        {"type": "kernel_action", "actor": "mara", "action": action,
                         "target": "guest", "command_id": "play-guest"},
                        engine,
                    )
                    if _pile(engine, "mara", "pile-1") != []:
                        raise AssertionError(_pile(engine, "mara", "pile-1"))
                    if _pile(engine, "mara", "pile-2") != ["card-1"]:
                        raise AssertionError(_pile(engine, "mara", "pile-2"))
                    if _pile(engine, "guest", "pile-1") != ["card-2"]:
                        raise AssertionError(_pile(engine, "guest", "pile-1"))
                    live_margin = _live_margin(played)
                    if live_margin != 1:
                        raise AssertionError(f"the live table receipt margin was {live_margin}: {played}")

            restored = Engine(store.load_campaign(engine.campaign.id), store=store, roller=FakeRoller())
            if _pile(restored, "mara", "pile-2") != ["card-1"]:
                raise AssertionError(_pile(restored, "mara", "pile-2"))
            if _pile(restored, "guest", "pile-1") != ["card-2"]:
                raise AssertionError(_pile(restored, "guest", "pile-1"))

            renamed = _rename(document, [
                ("pile-1", "grip"),
                ("pile-2", "used"),
                ("card-1", "note"),
                ("card-2", "mark"),
                ("scroll", "glyph"),
            ])
            systems.save_profile({
                "id": "pile-renamed", "name": "Pile renamed", "family": "blank",
                "procedures": renamed, "procedures_intent": "replace",
            })
            renamed_scene = dict(scene, id="pile-renamed-scene", ruleset="pile-renamed")
            renamed_built = Scenario.from_dict(renamed_scene).build_campaign("pile-renamed-table", seed=7)
            renamed_built.seed = 7
            renamed_built.deterministic = True
            renamed_built.play_source = "human"
            renamed_built.scenario_revision = store.upsert_scenario_version(
                renamed_scene["id"], renamed_scene, source="play",
            )
            store.create_campaign(renamed_built)
            renamed_engine = Engine(renamed_built, store=store, roller=FakeRoller())
            with core_bridge.python_gameplay_disabled():
                execute_action(
                    {"type": "kernel_action", "actor": "mara", "action": action,
                     "target": "guest", "command_id": "play-renamed"},
                    renamed_engine,
                )
            if _pile(renamed_engine, "mara", "used") != ["note"]:
                raise AssertionError(_pile(renamed_engine, "mara", "used"))

            reused = deepcopy(document)
            reused.setdefault("resources", []).append({
                "id": "scroll", "label": "Scroll", "min": 0, "max": 9,
                "initial": 9, "owner": "personal",
            })
            systems.save_profile({
                "id": "pile-reuse", "name": "Pile reuse", "family": "blank",
                "procedures": reused, "procedures_intent": "replace",
            })
            reuse_scene = dict(scene, id="pile-reuse-scene", ruleset="pile-reuse")
            reuse_built = Scenario.from_dict(reuse_scene).build_campaign("pile-reuse-table", seed=7)
            reuse_built.seed = 7
            reuse_built.deterministic = True
            reuse_built.play_source = "human"
            reuse_built.scenario_revision = store.upsert_scenario_version(
                reuse_scene["id"], reuse_scene, source="play",
            )
            store.create_campaign(reuse_built)
            reuse_engine = Engine(reuse_built, store=store, roller=FakeRoller())
            with core_bridge.python_gameplay_disabled():
                reuse_played = execute_action(
                    {"type": "kernel_action", "actor": "mara", "action": action,
                     "target": "guest", "command_id": "play-reuse"},
                    reuse_engine,
                )
            if _pile(reuse_engine, "mara", "pile-2") != ["card-1"]:
                raise AssertionError("an unrelated scroll resource changed the pile move")
            played_margin = _live_margin(played)
            reuse_margin = _live_margin(reuse_played)
            if played_margin != 1:
                raise AssertionError(f"the live Studio blank compare margin was {played_margin}")
            if reuse_margin != played_margin:
                raise AssertionError(
                    f"an unrelated scroll resource changed the live compare from {played_margin} to {reuse_margin}"
                )

            changed = deepcopy(document)
            for card in changed.get("cards") or []:
                if card.get("id") == "card-1":
                    card["icons"]["scroll"] = 1
                if card.get("id") == "card-2":
                    card["icons"]["scroll"] = 2
            systems.save_profile({
                "id": "pile-changed", "name": "Pile changed", "family": "blank",
                "procedures": changed, "procedures_intent": "replace",
            })
            changed_scene = dict(scene, id="pile-changed-scene", ruleset="pile-changed")
            changed_built = Scenario.from_dict(changed_scene).build_campaign("pile-changed-table", seed=7)
            changed_built.seed = 7
            changed_built.deterministic = True
            changed_built.play_source = "human"
            changed_built.scenario_revision = store.upsert_scenario_version(
                changed_scene["id"], changed_scene, source="play",
            )
            store.create_campaign(changed_built)
            changed_engine = Engine(changed_built, store=store, roller=FakeRoller())
            with core_bridge.python_gameplay_disabled():
                changed_played = execute_action(
                    {"type": "kernel_action", "actor": "mara", "action": action,
                     "target": "guest", "command_id": "play-changed"},
                    changed_engine,
                )
            high = _live_margin(played)
            low = _live_margin(changed_played)
            if high == low:
                raise AssertionError(f"changed icon counts left the live compare at {high}")

            hidden = Engine(store.load_campaign(engine.campaign.id), store=store, roller=FakeRoller())
            # Fresh table for the hidden refusal.
            hidden_built = Scenario.from_dict(scene).build_campaign(ruleset + "-hidden", seed=7)
            hidden_built.seed = 7
            hidden_built.deterministic = True
            hidden_built.play_source = "human"
            hidden_built.scenario_revision = store.upsert_scenario_version(
                scene["id"] + "-hidden", scene, source="play",
            )
            store.create_campaign(hidden_built)
            hidden = Engine(hidden_built, store=store, roller=FakeRoller())
            panel(hidden, hidden.campaign.entities["mara"])
            hidden.campaign.entities["guest"].data["hidden"] = True
            before = hidden.campaign.state_signature()
            with core_bridge.python_gameplay_disabled():
                try:
                    execute_action(
                        {"type": "kernel_action", "actor": "mara", "action": action,
                         "target": "guest", "command_id": "hidden"},
                        hidden,
                    )
                except EngineError:
                    pass
                else:
                    raise AssertionError("a hidden target was accepted")
            if hidden.campaign.state_signature() != before:
                raise AssertionError("a hidden refusal changed the table")

            return {
                "played": True,
                "move": move,
                "margin": played_margin,
                "live_margin": played_margin,
                "reuse_margin": reuse_margin,
                "high": high,
                "low": low,
                "reloaded": _pile(restored, "mara", "pile-2"),
            }
    finally:
        folder.cleanup()


def _studio_authored_book():
    folder = tempfile.TemporaryDirectory()
    path = Path(folder.name) / "pile-game-book.json"
    root = Path(__file__).resolve().parents[2]
    env = os.environ.copy()
    env["ENEDI_WRITE_PILE_BOOK"] = str(path)
    env.setdefault("RUNE_PERF_WARN", "0")
    subprocess.check_call(
        [
            "cargo", "test", "--manifest-path", str(root / "studio" / "Cargo.toml"),
            "write_pile_game_book", "--", "--exact", "tests::write_pile_game_book",
        ],
        cwd=root,
        env=env,
    )
    book = json.loads(path.read_text())
    folder.cleanup()
    return book


class StudioPileGameDocument(unittest.TestCase):
    def test_live_play_starts_from_the_studio_book(self):
        played = play_studio_pile_game(_studio_authored_book())
        self.assertTrue(played["played"], played)
        self.assertEqual(played["live_margin"], 1, played)
        self.assertEqual(played["reuse_margin"], played["live_margin"], played)
        self.assertEqual(played["reloaded"], ["card-1"], played)
        self.assertNotEqual(played["high"], played["low"], played)
