"""Rust runs a supported campaign while Python gameplay evaluation is off.

The host may assemble the seat snapshot and keep the action log. It may not
decide eligibility, affordability, or whether a repeated command ticks again.
"""
import json
import os
import sqlite3
import sys
import tempfile
import threading
import unittest
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import Mock, patch

from dmcore import core_bridge, gm_desk, procedures, systems
from dmcore.contract import compile_profile
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import gm_prompt, panel
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import Entity, StateStore

from ._util import refused_unchanged

if sys.platform == "win32":
    import msvcrt
else:
    import resource


@contextmanager
def _locked_file_growth(path: str):
    """Windows has no file size limit. Lock every byte past the end of the file
    from a second handle, so the system refuses the write that would grow it."""
    wal = path + "-wal"
    target = wal if os.path.exists(wal) else path
    span = 0x7FFFFFFF
    with open(target, "r+b") as held:
        end = os.path.getsize(target)
        held.seek(end)
        msvcrt.locking(held.fileno(), msvcrt.LK_NBLCK, span)
        try:
            yield
        finally:
            held.seek(end)
            msvcrt.locking(held.fileno(), msvcrt.LK_UNLCK, span)


@contextmanager
def _disk_write_limit(path: str):
    """Refuse further file growth so the next SQLite write fails for real."""
    if sys.platform == "win32":
        with _locked_file_growth(path):
            yield
        return
    soft, hard = resource.getrlimit(resource.RLIMIT_FSIZE)
    wal = path + "-wal"
    limit = os.path.getsize(wal) if os.path.exists(wal) else os.path.getsize(path)
    resource.setrlimit(resource.RLIMIT_FSIZE, (limit, hard))
    try:
        yield
    finally:
        resource.setrlimit(resource.RLIMIT_FSIZE, (soft, hard))


def _book():
    mark = procedures.construct("mark", "Mark", [
        {"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 2}},
    ])
    mark["player_action"] = True
    spend = procedures.construct("spend", "Spend", [
        {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
    ], cost=[{"resource": "light", "amount": 1}])
    spend["player_action"] = True
    return procedures.document(
        [mark, spend],
        revision="authority",
        resources=[{"id": "light", "label": "Light", "initial": 0, "max": 2, "owner": "personal"}],
        conditions=[{
            "id": "frightened", "label": "Frightened",
            "modifiers": [{"target": "mark", "delta": -2}],
        }],
    )


def _reading_light_book():
    """The action reads the current Light balance and then spends one."""
    spend = procedures.construct(
        "spend", "Spend",
        [{"op": "set", "name": "seen", "type": "number", "value": {"ref": "input.light"}}],
        inputs=[{"name": "light", "type": "number"}],
        cost=[{"resource": "light", "amount": 1}],
    )
    spend["player_action"] = True
    mark = procedures.construct("mark", "Mark", [
        {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
    ])
    mark["player_action"] = True
    return procedures.document(
        [spend, mark],
        revision="read-light",
        resources=[{
            "id": "light", "label": "Light", "initial": 2, "max": 2, "owner": "personal",
        }],
    )


def _light_book():
    book = _book()
    gain = procedures.construct("gain", "Gain", [
        {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
    ])
    gain["player_action"] = True
    book["procedures"].append(gain)
    return book


def _die_book():
    cast = procedures.construct("cast", "Cast", [
        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
        {"op": "set", "name": "face", "type": "number", "value": {"read": "die", "reading": "sum"}},
    ])
    cast["player_action"] = True
    return procedures.document([cast], revision="dice")


def _nested_book():
    helper = procedures.construct("helper", "Helper", [
        {"op": "set", "name": "n", "type": "number", "value": {"lit": 2}},
    ], outputs=[{"name": "n", "type": "number"}])
    ask = procedures.construct("ask", "Ask", [
        {"op": "call", "procedure": "helper", "as": "part"},
        {"op": "advance", "track": "clues", "amount": {"ref": "part"}},
    ])
    ask["player_action"] = True
    return procedures.document(
        [ask, helper], revision="nested",
        tracks=[{"id": "clues", "label": "Clues", "initial": 0, "max": 5}],
    )


def _secret_book():
    learn = procedures.construct("learn", "Learn", [
        {"op": "emit", "for": "scenario", "event": "learn", "payload": {"fact": "map"}},
    ])
    learn["player_action"] = True
    follow = procedures.construct("follow", "Follow", [
        {"op": "set", "name": "went", "type": "boolean", "value": {"lit": True}},
    ], available={"fact": "map"})
    follow["player_action"] = True
    return procedures.document([learn, follow], revision="secrets")


def _card_book():
    draw = procedures.construct("draw", "Draw", [
        {"op": "draw", "from": "deck", "to": "hand", "as": "drawn"},
    ])
    draw["player_action"] = True
    use = procedures.construct("use", "Use", [
        {"op": "set", "name": "used", "type": "boolean", "value": {"lit": True}},
    ], available={"after": "draw"})
    use["player_action"] = True
    return procedures.document([draw, use], revision="cards", zones=[
        {"id": "deck", "initial": ["lantern"]},
        {"id": "hand", "initial": []},
    ])


def _blank_book():
    """One blank book: a cost, a guard, a nested call, a clock, and a reaction."""
    spend = procedures.construct("spend", "Spend", [
        {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
    ], cost=[{"resource": "light", "amount": 1}])
    spend["player_action"] = True
    learn = procedures.construct("learn", "Learn", [
        {"op": "emit", "for": "scenario", "event": "learn", "payload": {"fact": "map"}},
    ])
    learn["player_action"] = True
    helper = procedures.construct("helper", "Helper", [
        {"op": "advance", "track": "clues", "amount": 2},
    ])
    riposte = procedures.construct("riposte", "Riposte", [
        {"op": "advance", "track": "clues", "amount": 1},
    ])
    follow = procedures.construct("follow", "Follow", [
        {"op": "call", "procedure": "helper", "as": "part"},
        {"op": "wait", "kind": "reaction", "procedure": "riposte", "optional": True,
         "prompt": "Interrupt?"},
    ], available={"fact": "map"})
    follow["player_action"] = True
    mark = procedures.construct("mark", "Mark", [
        {"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 2}},
    ])
    mark["player_action"] = True
    mark["automation_level"] = "adjudicated"
    return procedures.document(
        [spend, learn, helper, riposte, follow, mark],
        revision="blank-proof",
        resources=[{"id": "light", "label": "Light", "initial": 0, "max": 2, "owner": "personal"}],
        tracks=[{"id": "clues", "label": "Clues", "initial": 0, "max": 5}],
        conditions=[{"id": "frightened", "label": "Frightened", "modifiers": []}],
    )


def _number_book():
    ask = procedures.construct("ask", "Ask", [
        {"op": "choice", "as": "n", "type": "number", "participant": "gm",
         "prompt": "How many?",
         "external": {
             "domain": {"type": "integer", "min": 1, "max": 6},
             "audience": "gm", "timeout": "hold", "continuation": "resume",
         }},
        {"op": "advance", "track": "clues", "amount": {"ref": "n"}},
    ])
    ask["player_action"] = True
    return procedures.document(
        [ask], revision="domain",
        tracks=[{"id": "clues", "label": "Clues", "initial": 0, "max": 6}],
    )


def _held(level):
    book = _book()
    book["procedures"][0]["automation_level"] = level
    book["revision"] = level
    return book


def _search_book(target, light):
    """Page 109, as Studio writes it: a sum, then Insight, then a separate comparison.

    The difficulty stays on ``value.target``. It is not folded onto the roll.
    """
    search = procedures.construct(
        "search", "Search a room",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "resource.insight"},
                ],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "clue", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "clues", "type": "number", "value": {"ref": "resource.clue"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "clues", "type": "number"},
        ],
        cost=[{"resource": "light", "amount": 1}],
    )
    search["player_action"] = True
    return procedures.document(
        [search],
        revision="paper-109",
        resources=[
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": int(light), "owner": "personal"},
            {"id": "insight", "label": "Insight", "min": 0, "max": 6, "initial": 1, "owner": "personal"},
            {"id": "clue", "label": "Clue", "min": 0, "max": 99, "initial": 0, "owner": "personal"},
        ],
        values=[{"id": "target", "type": "number", "initial": int(target)}],
    )


def _turns(engine) -> int | None:
    rows = engine.campaign.procedure_state.get("conditions") or []
    if not rows:
        return None
    return int((rows[0].get("duration") or {}).get("turns") or 0)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustAuthority(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)
        systems.save_profile({
            "id": "authority", "name": "Authority", "family": "blank",
            "procedures": _book(), "procedures_intent": "replace",
        })
        document = {
            "id": "room", "title": "Room", "ruleset": "authority", "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Charles", "hp": 10}],
            "facts": [],
        }
        scenario = Scenario.from_dict(document)
        campaign = scenario.build_campaign("authority", seed=7)
        campaign.seed = 7
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = self.store.upsert_scenario_version(
            "room", document, source="play",
        )
        self.store.create_campaign(campaign)
        self.engine = Engine(campaign, store=self.store, roller=Roller(seed=7))

    def test_a_new_seat_is_pinned_before_its_first_projection(self):
        """R4. The executor is stored before the first seat projection."""
        self.assertEqual(self.engine.campaign.procedure_state, {})
        captured = {}
        real_offers = core_bridge.offers

        def spy_offers(view):
            found = real_offers(view)
            captured["offers"] = found
            return found

        with patch.object(core_bridge, "offers", side_effect=spy_offers) as offers:
            view = panel(self.engine, self.engine.campaign.entities["pc"])
        self.assertGreaterEqual(offers.call_count, 1)
        self.assertEqual(self.engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
        saved = self.store.load_campaign(self.engine.campaign.id)
        self.assertEqual(saved.procedure_state.get("executor"), core_bridge.RUST)
        blocked = {row["id"]: row["blocked"] for row in view["actions"]}
        self.assertEqual(blocked["spend"], "Insufficient Light")
        self.assertFalse(blocked["mark"])
        self.assertFalse(blocked["end-turn"])
        projected = captured["offers"]
        self.assertEqual(view["actions"], projected["actions"])
        self.assertEqual(view["resources"], projected["resources"])
        self.assertEqual(view["tracks"], projected["tracks"])
        light = next(row for row in view["resources"] if row["id"] == "light")
        self.assertEqual(light["current"], 0)
        self.assertEqual(light["maximum"], 2)

        clocked = procedures.document(
            [procedures.construct("wait", "Wait", [
                {"op": "advance", "track": "tide", "amount": 1},
            ])],
            revision="clock-seat",
            tracks=[{"id": "tide", "label": "Tide", "initial": 1, "max": 4}],
        )
        clocked["procedures"][0]["player_action"] = True
        tide = self._open(clocked, "clock-seat")
        clock_captured = {}

        def spy_clocks(view):
            found = real_offers(view)
            clock_captured["offers"] = found
            return found

        with patch("dmcore.procedure_play._panel_actions", side_effect=AssertionError("python")), \
             patch.object(core_bridge, "offers", side_effect=spy_clocks) as clock_offers:
            clocks = panel(tide, tide.campaign.entities["pc"])
        self.assertGreaterEqual(clock_offers.call_count, 1)
        self.assertEqual(clocks["tracks"], clock_captured["offers"]["tracks"])
        tide_row = next(row for row in clocks["tracks"] if row["id"] == "tide")
        self.assertEqual(tide_row["kind"], "clock")
        self.assertEqual(tide_row["current"], 1)
        self.assertEqual(tide_row["maximum"], 4)

    def test_python_evaluation_stays_out_of_the_supported_lifecycle(self):
        engine = self.engine
        with core_bridge.python_gameplay_disabled():
            offered = panel(engine, engine.campaign.entities["pc"])
            self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
            self.assertFalse(next(row["blocked"] for row in offered["actions"] if row["id"] == "mark"))
            with self.assertRaises(EngineError) as refused:
                execute_action({"type": "kernel_action", "actor": "pc", "action": "spend"}, engine)
            self.assertIn("Insufficient Light", str(refused.exception))
            self.assertEqual(_turns(engine), None)

            execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
            self.assertEqual(_turns(engine), 2)
            execute_action(
                {"type": "advance_turn", "command_id": "same-turn"}, engine,
            )
            self.assertEqual(_turns(engine), 1)
            again = execute_action(
                {"type": "advance_turn", "command_id": "same-turn"}, engine,
            )
            self.assertEqual(_turns(engine), 1)
            self.assertTrue(again.get("duplicate") or again.get("ok"))
            log = self.store.load_action_log(engine.campaign.id)
            self.assertEqual(
                [row["spec"]["type"] for row in log],
                ["kernel_action", "kernel_action", "advance_turn"],
            )
            with self.assertRaises(EngineError) as conflict:
                execute_action(
                    {"type": "advance_turn", "command_id": "same-turn", "note": "other"},
                    engine,
                )
            self.assertIn("payload conflict", str(conflict.exception))
            self.assertEqual(_turns(engine), 1)
            self.assertEqual(len(self.store.load_action_log(engine.campaign.id)), 3)

            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

        kept = self.store.load_campaign(engine.campaign.id)
        self.assertEqual(int(kept.procedure_state["conditions"][0]["duration"]["turns"]), 1)
        self.assertIn("same-turn", kept.procedure_state.get("command_log") or {})
        receipt_digest = kept.procedure_state["command_log"]["same-turn"]["digest"]
        self.assertTrue(receipt_digest)

    def _open(self, doc, campaign, *, party=None, facts=None, seed=7):
        systems.save_profile({
            "id": "authority", "name": "Authority", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        document = {
            "id": campaign, "title": "Room", "ruleset": "authority",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": party or [{"id": "pc", "name": "Charles", "hp": 10}],
            "facts": facts or [],
        }
        scenario = Scenario.from_dict(document)
        built = scenario.build_campaign(campaign, seed=seed)
        built.seed = seed
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, document, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=Roller(seed=seed))

    def _refused_python_save(self, doc, campaign):
        """What the table host says to a save on disk that is pinned to Python."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        memory = self.store
        self.store = StateStore(str(Path(folder.name) / "old.sqlite"), enable_mirror=False)
        try:
            engine = self._open(doc, campaign)
            engine.campaign.procedure_state = {"executor": core_bridge.PYTHON}
            self.store.save(engine.campaign)
            path = self.store.path
        finally:
            self.store.close()
            self.store = memory
        return refused_unchanged(path, campaign)

    def _desk(self, engine, actor="pc"):
        from dmcore.serve import App

        desk = object.__new__(App)
        desk.engine = engine
        desk.transcript = []
        desk._actor = lambda: actor
        desk.state_payload = lambda: {}
        return desk

    def _reload(self, engine):
        campaign = self.store.load_campaign(engine.campaign.id)
        return Engine(
            campaign, store=self.store, roller=roller_from_campaign(campaign),
        )

    def test_player_and_gm_desks_keep_a_repeated_command_id(self):
        engine = self.engine
        desk = self._desk(engine)
        with core_bridge.python_gameplay_disabled():
            ok, error, _state = desk.run_act({
                "type": "kernel_action", "action": "mark", "command_id": "mark-1",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 2)
            ok, error, _state = desk.run_act({
                "type": "kernel_action", "action": "mark", "command_id": "mark-1",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 2)
            self.assertEqual(len(desk.transcript), 1)
            conflict, why, _state = desk.run_act({
                "type": "kernel_action", "action": "spend", "command_id": "mark-1",
            })
            self.assertFalse(conflict)
            self.assertIn("payload conflict", why)
            self.assertEqual(_turns(engine), 2)
            self.assertEqual(len(desk.transcript), 1)

            ok, error, _state = desk.run_act({
                "type": "kernel_action", "action": "end-turn", "command_id": "same-turn",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 1)
            ok, error, _state = desk.run_act({
                "type": "advance_turn", "command_id": "same-turn",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 1)
            self.assertEqual(len(desk.transcript), 2)
            logged = self.store.load_action_log(engine.campaign.id)
            self.assertEqual(logged[-1]["spec"]["command_id"], "same-turn")
            self.assertEqual(logged[-1]["spec"]["type"], "advance_turn")

            engine = self._reload(engine)
            ended = gm_desk.act(Mock(engine=engine), {
                "op": "end_turn", "command_id": "gm-turn",
            })["result"]
            self.assertEqual(ended["outcome"]["id"], "turn")
            self.assertIsNone(_turns(engine))
            before = len(self.store.load_action_log(engine.campaign.id))
            again = gm_desk.act(Mock(engine=engine), {
                "op": "end_turn", "command_id": "gm-turn",
            })["result"]
            self.assertTrue(again.get("duplicate"))
            self.assertEqual(len(self.store.load_action_log(engine.campaign.id)), before)
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

    def test_a_refused_command_keeps_its_id_when_the_table_changes(self):
        """R2. The same id returns the stored refusal after the campaign changes."""
        engine = self._open(_light_book(), "refused")
        with core_bridge.python_gameplay_disabled():
            with self.assertRaises(EngineError) as refused:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "spend",
                    "command_id": "try",
                }, engine)
            self.assertIn("Insufficient Light", str(refused.exception))
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": "gain",
                "command_id": "gain",
            }, engine)
            self.assertEqual(_resource(engine, "light"), 1)
            with self.assertRaises(EngineError) as again:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "spend",
                    "command_id": "try",
                }, engine)
            self.assertIn("Insufficient Light", str(again.exception))
            self.assertEqual(_resource(engine, "light"), 1)
            with self.assertRaises(EngineError) as conflict:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "mark",
                    "command_id": "try",
                }, engine)
            self.assertIn("payload conflict", str(conflict.exception))
            self.assertEqual(_resource(engine, "light"), 1)
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": "spend",
                "command_id": "again",
            }, engine)
            self.assertEqual(_resource(engine, "light"), 0)
            log = self.store.load_action_log(engine.campaign.id)
            self.assertEqual([row["ok"] for row in log], [False, True, True])
            self.assertEqual(
                [row["spec"].get("command_id") for row in log],
                ["try", "gain", "again"],
            )

    def test_a_rust_pin_does_not_project_through_python_when_rust_is_missing(self):
        """R4. A Rust pin whose core is missing raises EXECUTOR_UNAVAILABLE instead of listing Python actions."""
        engine = self.engine
        panel(engine, engine.campaign.entities["pc"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
        with patch("dmcore.procedure_play._panel_actions", side_effect=AssertionError("python")), \
             patch.object(core_bridge, "rust_available", return_value=False), \
             core_bridge.python_gameplay_disabled():
            with self.assertRaises(EngineError) as refused:
                panel(engine, engine.campaign.entities["pc"])
        self.assertIn("EXECUTOR_UNAVAILABLE", str(refused.exception))
        self.assertNotIn("PYTHON_GAMEPLAY_DISABLED", str(refused.exception))

    def test_dice_follow_the_campaign_stream_through_a_failed_save_and_a_reload(self):
        engine = self._open(_die_book(), "dice", seed=7)
        fresh = Roller(seed=7)
        first = fresh.roll("1d6").total
        second = fresh.roll("1d6").total
        with core_bridge.python_gameplay_disabled():
            before = engine.roller.capture()
            with patch.object(self.store, "save", side_effect=OSError("no space")):
                with self.assertRaises(OSError):
                    execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "cast",
                        "command_id": "cast-1",
                    }, engine)
            self.assertEqual(engine.roller.capture(), before)
            self.assertIsNone(self.store.seated_command(engine.campaign.id, "cast-1"))
            cast = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "cast",
                "command_id": "cast-1",
            }, engine)
            self.assertEqual(cast["roll"], first)
            engine = self._reload(engine)
            nxt = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "cast",
                "command_id": "cast-2",
            }, engine)
            self.assertEqual(nxt["roll"], second)
            log = self.store.load_action_log(engine.campaign.id)
            self.assertEqual([row["spec"].get("command_id") for row in log], ["cast-1", "cast-2"])
            self.assertTrue(all(row["ok"] for row in log))
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_a_helper_result_advances_the_callers_track(self):
        engine = self._open(_nested_book(), "nested")
        with core_bridge.python_gameplay_disabled():
            execute_action({"type": "kernel_action", "actor": "pc", "action": "ask"}, engine)
            clues = next(
                row["current"] for row in panel(engine, engine.campaign.entities["pc"])["tracks"]
                if row["id"] == "clues"
            )
            self.assertEqual(clues, 2)
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

    def test_a_suspended_action_survives_restart_and_a_repeated_answer(self):
        """02. A pinned campaign plays on the installed Rust core, and a paused procedure resumes."""
        engine = self._open(_held("manual"), "manual")
        with core_bridge.python_gameplay_disabled():
            started = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "mark"}, engine,
            )
            self.assertEqual(started["outcome"]["id"], "waiting")
            engine = self._reload(engine)
            self.assertIsNone(_turns(engine))
            answer = next(
                row["id"] for row in panel(engine, engine.campaign.entities["pc"])["actions"]
                if str(row["id"]).startswith("answer-")
            )
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": answer,
                "command_id": "hold",
            }, engine)
            self.assertEqual(_turns(engine), 2)
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": answer,
                "command_id": "hold",
            }, engine)
            self.assertEqual(_turns(engine), 2)
            self.assertEqual(
                [row["spec"].get("command_id") for row in self.store.load_action_log(engine.campaign.id)],
                [None, "hold"],
            )
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

    def test_the_gm_answer_keeps_its_id_across_a_restart(self):
        engine = self._open(_held("adjudicated"), "gm-answer")
        with core_bridge.python_gameplay_disabled():
            started = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "mark"}, engine,
            )
            self.assertEqual(started["outcome"]["id"], "waiting")
            engine = self._reload(engine)
            ask = gm_prompt(engine.campaign)
            with self.assertRaises(EngineError):
                gm_desk.act(Mock(engine=engine), {
                    "op": "procedure_answer", "decision": ask["decision"],
                    "value": "nope", "command_id": "gm-1",
                })
            self.assertIsNone(_turns(engine))
            with self.assertRaises(EngineError) as conflict:
                gm_desk.act(Mock(engine=engine), {
                    "op": "procedure_answer", "decision": ask["decision"],
                    "value": "Approve", "command_id": "gm-1",
                })
            self.assertIn("payload conflict", str(conflict.exception))
            self.assertIsNotNone(engine.campaign.procedure_state.get("pending"))
            done = gm_desk.act(Mock(engine=engine), {
                "op": "procedure_answer", "decision": ask["decision"],
                "value": "Approve", "command_id": "gm-2",
            })["result"]
            self.assertNotEqual(done["outcome"]["id"], "waiting")
            self.assertEqual(_turns(engine), 2)
            engine = self._reload(engine)
            again = gm_desk.act(Mock(engine=engine), {
                "op": "procedure_answer", "decision": ask["decision"],
                "value": "Approve", "command_id": "gm-2",
            })["result"]
            self.assertTrue(again.get("duplicate"))
            self.assertEqual(_turns(engine), 2)
            self.assertEqual(len(engine.campaign.procedure_state.get("conditions") or []), 1)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_one_seat_can_know_a_fact_the_other_cannot_use(self):
        engine = self._open(
            _secret_book(), "secrets",
            party=[{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
            facts=[{"id": "map", "text": "A map", "known_by": []}],
        )
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_action(engine, "ada", "follow"), "Requirement not met")
            self.assertEqual(_action(engine, "bo", "follow"), "Requirement not met")
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "learn"}, engine,
            )
            self.assertTrue(engine._knows_fact(engine.campaign.entities["ada"], "map"))
            self.assertFalse(engine._knows_fact(engine.campaign.entities["bo"], "map"))
            self.assertFalse(_action(engine, "ada", "follow"))
            self.assertEqual(_action(engine, "bo", "follow"), "Requirement not met")
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

    def test_a_drawn_card_grants_the_action_that_follows_it(self):
        engine = self._open(_card_book(), "cards")
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_zone(engine, "deck"), 1)
            self.assertEqual(_zone(engine, "hand"), 0)
            self.assertEqual(_action(engine, "pc", "use"), "Requirement not met")
            execute_action({"type": "kernel_action", "actor": "pc", "action": "draw"}, engine)
            self.assertEqual(_zone(engine, "deck"), 0)
            self.assertEqual(_zone(engine, "hand"), 1)
            self.assertFalse(_action(engine, "pc", "use"))
            execute_action({"type": "kernel_action", "actor": "pc", "action": "use"}, engine)
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

    def test_a_failed_save_is_absent_from_replay_until_the_retry(self):
        engine = self.engine
        with core_bridge.python_gameplay_disabled():
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": "mark",
                "command_id": "mark-1",
            }, engine)
            self.assertEqual(_turns(engine), 2)
            with patch.object(self.store, "save", side_effect=OSError("no space")):
                with self.assertRaises(OSError):
                    execute_action({"type": "advance_turn", "command_id": "turn-1"}, engine)
            self.assertEqual(_turns(engine), 2)
            self.assertIsNone(self.store.seated_command(engine.campaign.id, "turn-1"))
            self.assertEqual(len(self.store.load_action_log(engine.campaign.id)), 1)
            execute_action({"type": "advance_turn", "command_id": "turn-1"}, engine)
            self.assertEqual(_turns(engine), 1)
            log = self.store.load_action_log(engine.campaign.id)
            self.assertEqual([row["ok"] for row in log], [True, True])
            self.assertEqual([row["spec"].get("command_id") for row in log], ["mark-1", "turn-1"])
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_a_stale_gm_decision_is_rejected_again_on_replay(self):
        engine = self._open(_held("adjudicated"), "stale-decision")
        with core_bridge.python_gameplay_disabled():
            started = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "mark"}, engine,
            )
            self.assertEqual(started["outcome"]["id"], "waiting")
            first = gm_prompt(engine.campaign)
            first_answer = next(
                (row["id"] for row in panel(engine, engine.campaign.entities["pc"])["actions"]
                 if str(row["id"]).startswith("answer-")),
                f"answer-{first['decision']}-0",
            )
            gm_desk.act(Mock(engine=engine), {
                "op": "procedure_cancel", "decision": first["decision"],
                "command_id": "cancel-1",
            })
            self.assertIsNone(engine.campaign.procedure_state.get("pending"))
            execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "mark"}, engine,
            )
            second = gm_prompt(engine.campaign)
            self.assertNotEqual(first["decision"], second["decision"])
            with self.assertRaises(EngineError) as stale_player:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": first_answer,
                    "command_id": "stale-player",
                }, engine)
            self.assertNotIn("payload conflict", str(stale_player.exception))
            with self.assertRaises(EngineError):
                gm_desk.act(Mock(engine=engine), {
                    "op": "procedure_cancel", "decision": first["decision"],
                    "command_id": "stale-cancel",
                })
            with self.assertRaises(EngineError) as stale:
                gm_desk.act(Mock(engine=engine), {
                    "op": "procedure_answer", "decision": first["decision"],
                    "value": "Approve", "command_id": "stale-answer",
                })
            self.assertIn("no longer open", str(stale.exception))
            self.assertEqual(gm_prompt(engine.campaign)["decision"], second["decision"])
            self.assertIsNone(_turns(engine))
            gm_desk.act(Mock(engine=engine), {
                "op": "procedure_answer", "decision": second["decision"],
                "value": "Approve", "command_id": "fresh-answer",
            })
            self.assertEqual(_turns(engine), 2)
            log = self.store.load_action_log(engine.campaign.id)
            stale_rows = [row for row in log if row["spec"].get("command_id") in {
                "stale-player", "stale-cancel", "stale-answer",
            }]
            self.assertEqual([row["ok"] for row in stale_rows], [False, False, False])
            self.assertEqual(stale_rows[1]["spec"].get("decision"), first["decision"])
            self.assertEqual(stale_rows[2]["spec"].get("decision"), first["decision"])
            approved = next(row for row in log if row["spec"].get("command_id") == "fresh-answer")
            self.assertTrue(approved["ok"])
            self.assertNotIn("decision", approved["spec"])
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_a_refused_command_and_its_replay_entry_commit_together(self):
        engine = self._open(_light_book(), "atomic-refusal")
        with core_bridge.python_gameplay_disabled():

            def boom(*_args, **_kwargs):
                raise sqlite3.OperationalError("log failed")

            with patch.object(engine.store, "commit_play_step", side_effect=boom):
                with self.assertRaises(sqlite3.OperationalError):
                    execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "spend",
                        "command_id": "try",
                    }, engine)
            self.assertIsNone(self.store.seated_command(engine.campaign.id, "try"))
            self.assertEqual(self.store.load_action_log(engine.campaign.id), [])
            self.assertEqual(_resource(engine, "light"), 0)
            with self.assertRaises(EngineError) as refused:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "spend",
                    "command_id": "try",
                }, engine)
            self.assertIn("Insufficient Light", str(refused.exception))
            stored = self.store.seated_command(engine.campaign.id, "try")
            self.assertIsNotNone(stored)
            self.assertFalse(stored["result"]["ok"])
            log = self.store.load_action_log(engine.campaign.id)
            self.assertEqual(len(log), 1)
            self.assertFalse(log[0]["ok"])
            self.assertEqual(log[0]["spec"].get("command_id"), "try")
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

            desk = self._open(_held("adjudicated"), "atomic-gm")
            execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "mark"}, desk,
            )
            ask = gm_prompt(desk.campaign)
            with patch.object(desk.store, "commit_play_step", side_effect=boom):
                with self.assertRaises(sqlite3.OperationalError):
                    gm_desk.act(Mock(engine=desk), {
                        "op": "procedure_answer", "decision": ask["decision"],
                        "value": "nope", "command_id": "gm-1",
                    })
            self.assertIsNone(self.store.seated_command(desk.campaign.id, "gm-1"))
            self.assertEqual(
                [row["spec"].get("type") for row in self.store.load_action_log(desk.campaign.id)],
                ["kernel_action"],
            )
            self.assertIsNotNone(desk.campaign.procedure_state.get("pending"))

    def test_a_command_without_an_id_replays_as_its_own_submission(self):
        engine = self.engine
        with core_bridge.python_gameplay_disabled():
            execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
            execute_action({"type": "advance_turn"}, engine)
            self.assertEqual(_turns(engine), 1)
            before = len(self.store.load_action_log(engine.campaign.id))
            with patch.object(self.store, "save", side_effect=OSError("no space")):
                with self.assertRaises(OSError):
                    execute_action({"type": "advance_turn"}, engine)
            self.assertEqual(_turns(engine), 1)
            self.assertEqual(len(self.store.load_action_log(engine.campaign.id)), before)
            execute_action({"type": "advance_turn"}, engine)
            log = self.store.load_action_log(engine.campaign.id)
            self.assertEqual(len(log), before + 1)
            self.assertTrue(all(row["spec"].get("command_id") is None for row in log))
            self.assertTrue(all(row["ok"] for row in log))
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_two_seats_keep_their_command_ids_across_a_reconnect(self):
        engine = self._open(
            _light_book(), "two-seats",
            party=[
                {"id": "ada", "name": "Ada", "hp": 10},
                {"id": "bo", "name": "Bo", "hp": 10},
            ],
        )
        errors = []
        lock = threading.Lock()
        ready = threading.Barrier(2)

        def submit(actor, command_id):
            try:
                ready.wait(timeout=5)
                with lock:
                    execute_action({
                        "type": "kernel_action", "actor": actor, "action": "gain",
                        "command_id": command_id,
                    }, engine)
            except Exception as exc:
                errors.append(exc)

        with core_bridge.python_gameplay_disabled():
            panel(engine, engine.campaign.entities["ada"])
            threads = [
                threading.Thread(target=submit, args=("ada", "ada-1")),
                threading.Thread(target=submit, args=("bo", "bo-1")),
            ]
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join()
            self.assertEqual(errors, [])
            self.assertEqual(_seat_resource(engine, "ada", "light"), 1)
            self.assertEqual(_seat_resource(engine, "bo", "light"), 1)
            execute_action({
                "type": "kernel_action", "actor": "ada", "action": "gain",
                "command_id": "ada-2",
            }, engine)
            engine = self._reload(engine)
            again_ada = execute_action({
                "type": "kernel_action", "actor": "ada", "action": "gain",
                "command_id": "ada-1",
            }, engine)
            again_bo = execute_action({
                "type": "kernel_action", "actor": "bo", "action": "gain",
                "command_id": "bo-1",
            }, engine)
            self.assertTrue(again_ada.get("duplicate"))
            self.assertTrue(again_bo.get("duplicate"))
            self.assertEqual(_seat_resource(engine, "ada", "light"), 2)
            self.assertEqual(_seat_resource(engine, "bo", "light"), 1)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_a_rebuilt_offer_view_does_not_change_a_seated_retry(self):
        """M0 retry identity: the command id and the player action, not the offer view.

        A public retry is answered by the host. A direct procedure command
        uses that same seated path, so the same id returns the stored outcome
        and does not ask Rust to apply the action again.
        """
        engine = self._open(_light_book(), "retry-view")
        with core_bridge.python_gameplay_disabled():
            panel(engine, engine.campaign.entities["pc"])
            with self.assertRaises(EngineError) as refused:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "spend",
                    "command_id": "spend-1",
                }, engine)
            self.assertIn("Insufficient Light", str(refused.exception))
            with self.assertRaises(EngineError) as repeated:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "spend",
                    "command_id": "spend-1",
                }, engine)
            self.assertEqual(str(repeated.exception), str(refused.exception))
            with self.assertRaises(EngineError) as stamped:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "spend",
                    "command_id": "spend-1",
                    "view": {"alive": False, "captured_at": "later"},
                    "ts": "2026-12-17T00:42:00Z",
                    "listeners": ["other"],
                    "facts": ["map"],
                }, engine)
            self.assertEqual(str(stamped.exception), str(refused.exception))
            spend_rows = [
                row for row in self.store.load_action_log(engine.campaign.id)
                if row["spec"].get("command_id") == "spend-1"
            ]
            self.assertEqual(len(spend_rows), 1)
            self.assertFalse(spend_rows[0]["ok"])
            self.assertEqual(_seat_resource(engine, "pc", "light"), 0)

            views = []
            real = core_bridge.apply_command

            def record(executor, session, command, **kwargs):
                views.append(command.get("view"))
                return real(executor, session, command, **kwargs)

            with patch.object(core_bridge, "apply_command", side_effect=record):
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "gain",
                    "command_id": "gain-1",
                }, engine)
                retried = engine.kernel_action("pc", "gain", command_id="gain-1")
            self.assertEqual(len(views), 1)
            self.assertTrue(retried.get("duplicate"))
            self.assertEqual(retried.get("action"), "gain")
            self.assertEqual(_seat_resource(engine, "pc", "light"), 1)
            with self.assertRaises(EngineError) as conflict:
                engine.kernel_action("pc", "mark", command_id="gain-1")
            self.assertIn("payload conflict", str(conflict.exception))
            self.assertEqual(_seat_resource(engine, "pc", "light"), 1)
            self.assertIsNone(_turns(engine))
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_a_resource_input_refilled_after_a_spend_is_still_the_same_request(self):
        """M0 retry identity. The direct adapter refills Light from the balance this command just spent.

        The public session path already returns the stored result. This test
        submits the same command id through the Rust adapter again, after that
        adapter has read the new Light balance into the input.
        """
        engine = self._open(_reading_light_book(), "read-light")
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_resource(engine, "light"), 2)
            first = engine.kernel_action("pc", "spend", command_id="spend-1")
            self.assertFalse(first.get("duplicate"))
            self.assertEqual(_resource(engine, "light"), 1)
            again = engine.kernel_action("pc", "spend", command_id="spend-1")
            self.assertTrue(again.get("duplicate"))
            self.assertEqual(again.get("action"), "spend")
            self.assertEqual(_resource(engine, "light"), 1)
            public = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "spend",
                "command_id": "spend-1",
            }, engine)
            self.assertTrue(public.get("duplicate"))
            self.assertEqual(_resource(engine, "light"), 1)
            with self.assertRaises(EngineError) as conflict:
                engine.kernel_action("pc", "mark", command_id="spend-1")
            self.assertIn("payload conflict", str(conflict.exception))
            self.assertEqual(_resource(engine, "light"), 1)
            self.assertIsNone(_turns(engine))

    def test_a_procedure_aimed_at_someone_else_is_refused_by_rust(self):
        engine = self.engine
        with core_bridge.python_gameplay_disabled():
            with patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as sent:
                with self.assertRaises(EngineError) as refused:
                    execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "mark", "target": "other",
                    }, engine)
            self.assertIn("targets yourself", str(refused.exception))
            self.assertGreaterEqual(sent.call_count, 1)
            self.assertIsNone(_turns(engine))
            saved = self.store.load_campaign(engine.campaign.id)
            self.assertIsNone(_turns(Engine(saved, store=self.store)))

    def test_an_unbound_number_is_refused_by_rust_before_it_can_spend(self):
        book = _book()
        mark = next(row for row in book["procedures"] if row["id"] == "mark")
        mark["inputs"] = [{"name": "stake", "type": "number"}]
        mark["cost"] = [{"resource": "light", "amount": 1}]
        for resource in book["resources"]:
            if resource["id"] == "light":
                resource["initial"] = 1
        engine = self._open(book, "unbound-stake")
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(
                _action(engine, "pc", "mark"), "Bind the input stake in Studio",
            )
            self.assertEqual(_resource(engine, "light"), 1)
            with patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as sent:
                with self.assertRaises(EngineError) as refused:
                    execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "mark",
                        "command_id": "stake-1",
                    }, engine)
                self.assertEqual(str(refused.exception), "Bind the input stake in Studio")
                self.assertEqual(sent.call_count, 1)
                self.assertIsNone(_turns(engine))
                self.assertEqual(_resource(engine, "light"), 1)
                sent.reset_mock()
                with self.assertRaises(EngineError) as again:
                    execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "mark",
                        "command_id": "stake-1",
                    }, engine)
                self.assertEqual(str(again.exception), "Bind the input stake in Studio")
                self.assertEqual(sent.call_count, 0)
            engine = self._reload(engine)
            self.assertIsNone(_turns(engine))
            self.assertEqual(_resource(engine, "light"), 1)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
            self.assertIsNone(_turns(self._reload(engine)))

    def test_a_gm_word_and_a_gm_number_are_refused_by_rust(self):
        engine = self._open(_held("adjudicated"), "gm-word")
        with core_bridge.python_gameplay_disabled():
            execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
            ask = gm_prompt(engine.campaign)
            with patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as sent:
                with self.assertRaises(EngineError) as refused:
                    gm_desk.act(Mock(engine=engine), {
                        "op": "procedure_answer", "decision": ask["decision"],
                        "value": "nope", "command_id": "gm-word",
                    })
            self.assertIn("Approve the action", str(refused.exception))
            self.assertGreaterEqual(sent.call_count, 1)
            self.assertEqual(gm_prompt(engine.campaign)["decision"], ask["decision"])
            self.assertIsNone(_turns(engine))

        numbered = self._open(_number_book(), "gm-number")
        with core_bridge.python_gameplay_disabled():
            execute_action({"type": "kernel_action", "actor": "pc", "action": "ask"}, numbered)
            ask = gm_prompt(numbered.campaign)
            before = _track(numbered, "clues")
            with patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as sent:
                with self.assertRaises(EngineError) as high:
                    gm_desk.act(Mock(engine=numbered), {
                        "op": "procedure_answer", "decision": ask["decision"],
                        "value": 9, "command_id": "gm-high",
                    })
                with self.assertRaises(EngineError) as word:
                    gm_desk.act(Mock(engine=numbered), {
                        "op": "procedure_answer", "decision": ask["decision"],
                        "value": True, "command_id": "gm-bool",
                    })
            self.assertIn("requested range", str(high.exception))
            self.assertIn("requested range", str(word.exception))
            self.assertGreaterEqual(sent.call_count, 2)
            self.assertEqual(_track(numbered, "clues"), before)
            self.assertEqual(gm_prompt(numbered.campaign)["decision"], ask["decision"])
            gm_desk.act(Mock(engine=numbered), {
                "op": "procedure_answer", "decision": ask["decision"],
                "value": 4, "command_id": "gm-ok",
            })
            self.assertEqual(_track(numbered, "clues"), 4)
            numbered = self._reload(numbered)
            self.assertEqual(_track(numbered, "clues"), 4)
            replayed = replay_playthrough(self.store, numbered.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_a_blank_book_reaches_play_through_guard_call_clock_and_interrupt(self):
        engine = self._open(
            _blank_book(), "blank-proof",
            facts=[{"id": "map", "text": "A map", "known_by": []}],
        )
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_action(engine, "pc", "follow"), "Requirement not met")
            with self.assertRaises(EngineError) as refused:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "spend",
                    "command_id": "spend-1",
                }, engine)
            self.assertIn("Insufficient Light", str(refused.exception))
            self.assertEqual(_resource(engine, "light"), 0)
            self.assertEqual(_track(engine, "clues"), 0)
            execute_action({"type": "kernel_action", "actor": "pc", "action": "learn"}, engine)
            self.assertFalse(_action(engine, "pc", "follow"))
            started = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "follow",
            }, engine)
            self.assertEqual(started["outcome"]["id"], "waiting")
            self.assertEqual(_track(engine, "clues"), 2)
            offered = [row["id"] for row in panel(engine, engine.campaign.entities["pc"])["actions"]]
            self.assertIn("riposte", offered)
            self.assertIn("pass", offered)
            engine = self._reload(engine)
            self.assertEqual(_track(engine, "clues"), 2)
            finished = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "riposte",
            }, engine)
            self.assertEqual(finished["outcome"]["id"], "resolved")
            self.assertEqual(_track(engine, "clues"), 3)
            self.assertIsNone(engine.campaign.procedure_state.get("pending"))
            started = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "mark",
            }, engine)
            self.assertEqual(started["outcome"]["id"], "waiting")
            current = gm_prompt(engine.campaign)
            with self.assertRaises(EngineError) as stale:
                gm_desk.act(Mock(engine=engine), {
                    "op": "procedure_answer", "decision": "stale-ticket",
                    "value": "Approve", "command_id": "stale-answer",
                })
            self.assertIn("no longer open", str(stale.exception))
            self.assertIsNone(_turns(engine))
            gm_desk.act(Mock(engine=engine), {
                "op": "procedure_answer", "decision": current["decision"],
                "value": "Approve", "command_id": "fresh-answer",
            })
            self.assertEqual(_turns(engine), 2)
            engine = self._reload(engine)
            self.assertEqual(_track(engine, "clues"), 3)
            self.assertEqual(_turns(engine), 2)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_a_saved_search_is_installed_played_and_reloaded(self):
        """M0 page 109. Save the book, install the campaign, play, and reload.

        Face 3 plus Insight 1 is 4. A tie against 4 gains the clue. A target of
        5 does not. Light 0 is refused and leaves the seat unchanged. The die
        stays a sum, Insight stays a later addition, and the target stays a
        separate comparison.
        """
        cases = (
            ("tie", 4, 1, True, 1),
            ("miss", 5, 1, False, 0),
            ("dark", 4, 0, None, 0),
        )
        for name, target, light, hit, clues in cases:
            with self.subTest(case=name):
                self._play_installed_search(name, target, light, hit, clues)

    def _save_search_book(self, ruleset, target, light):
        import importlib.util

        path = Path(__file__).resolve().parents[2] / "studio" / "build_catalog.py"
        spec = importlib.util.spec_from_file_location("studio_search_bridge", path)
        bridge = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(bridge)
        draft = {
            "id": ruleset,
            "family": "blank",
            "name": "Paper Search",
            "revision": "",
            "chapters": [],
            "screens": {"player": [], "gm": []},
            "procedures_intent": "replace",
            "character": {
                "fields": [{"id": "insight", "type": "number", "initial": 1}],
                "tracks": [{"id": "light", "initial": int(light)}],
            },
            "world": {"places": {"room": {"name": "The room"}}},
            "mechanics": {"target": int(target), "procedures": _search_book(target, light)},
        }
        saved = bridge.save_studio_book(draft, {})
        return bridge.save_studio_book({**saved, "procedures_intent": "replace"}, {})

    def _install_search(self, ruleset, campaign_id):
        document = {
            "id": campaign_id, "title": "Room", "ruleset": ruleset,
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Charles", "hp": 10}],
            "facts": [],
        }
        scenario = Scenario.from_dict(document)
        built = scenario.build_campaign(campaign_id, seed=3)
        built.seed = 3
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign_id, document, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=Roller(seed=3))

    def _play_installed_search(self, name, target, light, hit, clues):
        ruleset = "paper-" + name
        reopened = self._save_search_book(ruleset, target, light)
        self.assertEqual(reopened["world"]["places"]["room"]["name"], "The room")
        self.assertEqual(reopened["mechanics"]["target"], target)
        self._assert_search_shape(reopened["mechanics"]["procedures"], target, light)
        stored = systems.profile_for(ruleset, book=True)
        self._assert_search_shape(stored["procedures"], target, light)

        engine = self._install_search(ruleset, "search-" + name)
        self._assert_search_shape(engine.procedure_doc, target, light)
        engine.roller = Mock()
        engine.roller.roll.return_value.total = 3
        command_id = "search-" + name
        with core_bridge.python_gameplay_disabled():
            offered = _action(engine, "pc", "search")
            if light:
                self.assertFalse(offered)
            else:
                self.assertEqual(offered, "Insufficient Light")
            before = (
                _resource(engine, "light"),
                _resource(engine, "insight"),
                _resource(engine, "clue"),
                len(engine.campaign.roll_log),
            )
            with patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as sent:
                if hit is None:
                    with self.assertRaises(EngineError) as refused:
                        execute_action({
                            "type": "kernel_action", "actor": "pc", "action": "search",
                            "command_id": command_id,
                        }, engine)
                    self.assertIn("Insufficient Light", str(refused.exception))
                    engine.roller.roll.assert_not_called()
                    self.assertEqual(
                        (_resource(engine, "light"), _resource(engine, "insight"),
                         _resource(engine, "clue"), len(engine.campaign.roll_log)),
                        before,
                    )
                    played = None
                else:
                    played = execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "search",
                        "command_id": command_id,
                    }, engine)
                    self.assertEqual(played["hit"], hit)
                    self.assertEqual(played["roll"], 3)
                    engine.roller.roll.assert_called_once_with("1d6")
                    self.assertEqual(_resource(engine, "light"), 0)
                    self.assertEqual(_resource(engine, "insight"), 1)
                    self.assertEqual(_resource(engine, "clue"), clues)
                    self.assertEqual(_saved_balance(engine, "light"), 0)
                    self.assertEqual(_saved_balance(engine, "insight"), 1)
                    self.assertEqual(_saved_balance(engine, "clue"), clues)
            self.assertEqual(sent.call_args.args[0], core_bridge.RUST)
            submitted = sent.call_args.args[2]
            self.assertEqual(submitted["type"], "play")
            self.assertEqual(submitted["procedure"], "search")
            self.assertEqual(submitted["schema"], 1)
            self._assert_search_shape(sent.call_args.args[1]["document"], target, light)

            engine = self._reload(engine)
            self._assert_search_shape(engine.procedure_doc, target, light)
            self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
            self.assertEqual(_resource(engine, "light"), 0)
            self.assertEqual(_resource(engine, "insight"), 1)
            self.assertEqual(_resource(engine, "clue"), clues)
            if hit is None:
                self.assertEqual(engine.campaign.roll_log, [])
                self.assertIsNone(_saved_balance(engine, "clue"))
                logged = self.store.load_action_log(engine.campaign.id)
                self.assertFalse(logged[-1]["ok"])
                self.assertIn("Insufficient Light", logged[-1]["error"])
                with self.assertRaises(EngineError) as again:
                    execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "search",
                        "command_id": command_id,
                    }, engine)
                self.assertIn("Insufficient Light", str(again.exception))
                self.assertEqual(engine.campaign.roll_log, [])
                self.assertEqual(_resource(engine, "light"), 0)
                self.assertEqual(_resource(engine, "clue"), 0)
            else:
                self.assertEqual(len(engine.campaign.roll_log), 1)
                self.assertEqual(engine.campaign.roll_log[0].formula, "1d6")
                self.assertEqual(engine.campaign.roll_log[0].dice, [3])
                self.assertEqual(engine.campaign.roll_log[0].outcome, "success" if hit else "failure")
                self.assertEqual(_saved_balance(engine, "clue"), clues)
                self.assertEqual(_saved_balance(engine, "light"), 0)
                self.assertEqual(_saved_balance(engine, "insight"), 1)
                again = execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "search",
                    "command_id": command_id,
                }, engine)
                self.assertTrue(again.get("duplicate"))
                self.assertEqual(again["hit"], played["hit"])
                self.assertEqual(len(engine.campaign.roll_log), 1)
                self.assertEqual(_resource(engine, "clue"), clues)

    def _assert_search_shape(self, document, target, light):
        steps = document["procedures"][0]["steps"]
        roll, total, margin = steps[0], steps[1], steps[2]
        self.assertEqual(roll["op"], "roll")
        self.assertEqual(roll["mode"], "sum")
        self.assertEqual(roll["sides"], 6)
        self.assertNotIn("against", roll)
        self.assertNotIn("modifiers", roll)
        self.assertEqual(total["op"], "set")
        self.assertEqual(total["name"], "total")
        self.assertEqual(total["value"]["calc"], "add")
        self.assertIn({"read": "die", "reading": "sum"}, total["value"]["of"])
        self.assertIn({"ref": "resource.insight"}, total["value"]["of"])
        self.assertEqual(margin["op"], "compare")
        self.assertEqual(margin["as"], "margin")
        self.assertEqual(margin["left"], {"ref": "total"})
        self.assertEqual(margin["right"], {"ref": "value.target"})
        self.assertEqual(
            next(row["initial"] for row in document["values"] if row["id"] == "target"),
            target,
        )
        self.assertEqual(
            next(row["initial"] for row in document["resources"] if row["id"] == "light"),
            light,
        )
        self.assertEqual(
            next(row["initial"] for row in document["resources"] if row["id"] == "insight"),
            1,
        )
    def _screen(self, play, off):
        systems.save_profile({
            "id": "authority", "name": "Authority", "family": "blank",
            "procedures": _book(), "procedures_intent": "replace",
            "layout": {
                "player": {"play": play, "off": off},
                "gm": {"scene": ["actions", "advance"]},
            },
        })

    def test_a_shelved_actions_control_is_not_offered_and_changes_nothing(self):
        """M1. The saved player screen decides whether player procedures are offered."""
        engine = self.engine
        self._screen(["scene"], ["actions", "authored_actions"])
        laid = systems.profile_for("authority")["layout"]["player"]
        self.assertIn("actions", laid["off"])
        self.assertIn("authored_actions", laid["off"])
        self.assertNotIn("actions", laid.get("play") or [])
        with core_bridge.python_gameplay_disabled():
            offered = [
                row["id"] for row in panel(engine, engine.campaign.entities["pc"])["actions"]
            ]
            self.assertNotIn("mark", offered)
            self.assertNotIn("spend", offered)
            self.assertIn("end-turn", offered)
            for _ in range(2):
                with self.assertRaises(EngineError) as refused:
                    execute_action(
                        {"type": "kernel_action", "actor": "pc", "action": "mark"}, engine,
                    )
                self.assertIn("Put Actions on the player screen", str(refused.exception))
            self.assertIsNone(_turns(engine))
            engine = self._reload(engine)
            offered = [
                row["id"] for row in panel(engine, engine.campaign.entities["pc"])["actions"]
            ]
            self.assertNotIn("mark", offered)
            self.assertIsNone(_turns(engine))

            self._screen(["actions", "authored_actions"], [])
            offered = [
                row["id"] for row in panel(engine, engine.campaign.entities["pc"])["actions"]
            ]
            self.assertIn("mark", offered)
            self.assertIn("end-turn", offered)
            execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "mark"}, engine,
            )
            self.assertEqual(_turns(engine), 2)

    def test_the_studio_report_matches_the_host_plan_and_the_seat_offers(self):
        """10. The installed wheel, the host plan, and the seat offers name the same plays."""
        source = {
            "id": "authority",
            "name": "Lamp",
            "family": "blank",
            "sheet": "written",
            "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
            "kit": {"items": {"lamp": {
                "id": "lamp", "name": "Lamp", "light": 2,
                "plays": [{
                    "name": "Shine",
                    "cost": {"resource": "light", "amount": 1},
                    "effect": {
                        "operation": "move", "target": "ally",
                        "amount": 1, "parameters": {},
                    },
                }],
            }}},
            "world": {"climates": {"fog": {"label": "Fog", "severity": 1}}},
            "procedures": {
                "version": 1,
                "revision": "compare",
                "resources": [{
                    "id": "light", "label": "Light", "min": 0, "max": 6,
                    "initial": 1, "owner": "personal",
                }],
                "procedures": [{
                    "id": "search", "label": "Search", "player_action": True,
                    "steps": [{"op": "adjust", "resource": "light", "amount": {"lit": -1}}],
                }],
            },
            "layout": {
                "player": {"play": ["actions"]},
                "gm": {"scene": ["actions"]},
            },
        }
        bundle = core_bridge.compile_bundle(source)
        host = compile_profile(source)
        self.assertTrue(bundle["ok"], bundle.get("diagnostics"))
        self.assertTrue(host["ok"], host.get("diagnostics"))
        fields = {
            (row["owner"], row["id"]): row["initial"]["number"]
            for row in bundle["draft"]["rules"]["fields"]
        }
        resources = {
            row["id"]: row["initial"]
            for row in host["plan"]["document"]["resources"]
        }
        self.assertEqual(fields[("ada", "nerve")], resources["ada.nerve"])
        self.assertEqual(fields[("lamp", "light")], resources["lamp.light"])
        self.assertEqual(fields[("fog", "severity")], resources["fog.severity"])
        self.assertEqual(resources["ada.nerve"], 2)
        self.assertEqual(resources["lamp.light"], 2)
        self.assertEqual(resources["fog.severity"], 1)
        report = sorted(row["id"] for row in bundle["actions"])
        self.assertEqual(report, ["lamp-shine", "search"])
        self.assertEqual(sorted(host["binding"]["player"]["actions"]), report)
        self.assertEqual(host["binding"]["gm"]["actions"], [])
        self.assertNotIn("table.seat.gm", bundle["report"]["actions"])
        imported = core_bridge.import_checks(source)
        imported_seats = [
            row["seat"] for row in imported["draft"]["rules"]["actions"]
        ]
        self.assertIn("actor.seat.player", imported_seats)
        self.assertNotIn("table.seat.player", imported_seats)

        engine = self._open(source["procedures"], "compare")
        systems.save_profile({
            "id": "authority", "name": "Lamp", "family": "blank",
            "procedures": source["procedures"], "procedures_intent": "replace",
            "layout": source["layout"],
        })
        engine.campaign.entities["gm"] = Entity(id="gm", kind="gm", name="Guide", data={})
        with core_bridge.python_gameplay_disabled():
            player = [
                row["id"] for row in panel(engine, engine.campaign.entities["pc"])["actions"]
            ]
            guide = [
                row["id"] for row in panel(engine, engine.campaign.entities["gm"])["actions"]
            ]
            self.assertIn("search", player)
            self.assertIn("end-turn", player)
            self.assertNotIn("search", guide)
            self.assertEqual(guide, ["end-turn"])
            before = _resource(engine, "light")
            with self.assertRaises(EngineError) as refused:
                execute_action(
                    {"type": "kernel_action", "actor": "gm", "action": "search"}, engine,
                )
            self.assertIn("Unknown action", str(refused.exception))
            self.assertEqual(_resource(engine, "light"), before)

    def test_legacy_runner_methods_raise_while_python_gameplay_is_disabled(self):
        """R3. Runner.start, Runner.tick, and Runner._truth raise while Python gameplay evaluation is disabled. A save pinned to Python is refused with a plain message, and its file is left unchanged."""
        mark = procedures.construct(
            "mark", "Mark",
            [{"op": "set", "name": "found", "type": "number", "value": {"lit": 1}}],
            outputs=[{"name": "found", "type": "number"}],
        )
        doc = procedures.normalize(procedures.document([mark], revision="r3"))
        runner = procedures.Runner(doc, seed=1)
        with core_bridge.python_gameplay_disabled():
            with self.assertRaises(procedures.ProcedureError) as started:
                runner.start("mark")
            self.assertIn("PYTHON_GAMEPLAY_DISABLED", str(started.exception))
            with self.assertRaises(procedures.ProcedureError) as ticked:
                runner.tick()
            self.assertIn("PYTHON_GAMEPLAY_DISABLED", str(ticked.exception))
            with self.assertRaises(procedures.ProcedureError) as truth:
                runner._truth({}, {"lit": True})
            self.assertIn("PYTHON_GAMEPLAY_DISABLED", str(truth.exception))
            with self.assertRaises(procedures.ProcedureError) as pinned:
                core_bridge.start_runner(
                    core_bridge.PYTHON, procedures.Runner(doc, seed=1), "mark",
                )
            self.assertIn("PYTHON_GAMEPLAY_DISABLED", str(pinned.exception))
        self.assertIn("older version of Enedi", self._refused_python_save(doc, "r3-python"))

    def test_play_answer_cancel_and_end_turn_each_return_one_receipt(self):
        """R2. play, answer, cancel, and end_turn each return one receipt with schema, digest, and id."""
        seen = []
        real = core_bridge.apply_command

        def spy(*args, **kwargs):
            result = real(*args, **kwargs)
            seen.append(result)
            return result

        manual = self._open(_held("manual"), "receipt-manual")
        judged = self._open(_held("adjudicated"), "receipt-answer")
        with patch.object(core_bridge, "apply_command", spy), core_bridge.python_gameplay_disabled():
            started = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "mark",
                "command_id": "play-1",
            }, manual)
            self.assertEqual(started["outcome"]["id"], "waiting")
            cancelled = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "cancel",
                "command_id": "cancel-1",
            }, manual)
            self.assertEqual(cancelled["outcome"]["id"], "cancelled")
            execute_action({
                "type": "advance_turn", "command_id": "turn-1",
            }, manual)
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": "mark",
                "command_id": "play-2",
            }, judged)
            ask = gm_prompt(judged.campaign)
            gm_desk.act(Mock(engine=judged), {
                "op": "procedure_answer", "decision": ask["decision"],
                "value": "Approve", "command_id": "answer-1",
            })
        receipts = {}
        for result in seen:
            receipt = result.get("receipt")
            self.assertIsInstance(receipt, dict)
            self.assertEqual([key for key in result if key == "receipt"], ["receipt"])
            kind = receipt.get("command")
            receipts.setdefault(kind, receipt)
        self.assertEqual(set(receipts), {"play", "answer", "cancel", "end_turn"})
        expected_ids = {
            "play": "play-1",
            "cancel": "cancel-1",
            "end_turn": "turn-1",
            "answer": "answer-1",
        }
        for kind, receipt in receipts.items():
            self.assertEqual(receipt["schema"], 1, kind)
            self.assertTrue(receipt["digest"], kind)
            self.assertEqual(receipt["id"], expected_ids[kind], kind)

    def test_a_legacy_pin_is_refused_and_the_gm_prompt_stays_on_the_host(self):
        """R4. The GM desk prompt stays on the host. A legacy pin is refused before the first seat projection."""
        book = _held("adjudicated")
        book["tracks"] = [{"id": "tide", "label": "Tide", "initial": 1, "max": 4}]
        engine = self._open(book, "legacy-host")
        with core_bridge.python_gameplay_disabled():
            view = panel(engine, engine.campaign.entities["pc"])
            started = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "mark",
            }, engine)
            ask = gm_prompt(engine.campaign)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
        light = next(row for row in view["resources"] if row["id"] == "light")
        tide = next(row for row in view["tracks"] if row["id"] == "tide")
        self.assertEqual(light["current"], 0)
        self.assertEqual(tide["kind"], "clock")
        self.assertEqual(tide["current"], 1)
        self.assertEqual(started["outcome"]["id"], "waiting")
        self.assertEqual(ask["allowed"], ["Approve"])
        self.assertEqual(ask["actor"], "pc")
        self.assertTrue(ask["decision"])

        with patch.object(core_bridge, "offers", side_effect=AssertionError("projected")):
            self.assertIn("older version of Enedi", self._refused_python_save(book, "legacy-pin"))

    def test_replay_keeps_the_roller_stream_while_python_gameplay_is_disabled(self):
        """R5. Replay while Python gameplay evaluation is disabled. Rust builds the fingerprint and returns the verdict. A rolled-back save is not a replay step, a stale decision ticket is rejected again, and the host walks the action log so the roller stream stays intact."""
        cast = procedures.construct("cast", "Cast", [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
            {"op": "set", "name": "face", "type": "number", "value": {"read": "die", "reading": "sum"}},
        ])
        cast["player_action"] = True
        mark = procedures.construct("mark", "Mark", [
            {"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 2}},
        ])
        mark["player_action"] = True
        mark["automation_level"] = "adjudicated"
        engine = self._open(procedures.document(
            [cast, mark], revision="r5",
            conditions=[{"id": "frightened", "label": "Frightened", "modifiers": []}],
        ), "r5-replay", seed=7)
        fresh = Roller(seed=7)
        first = fresh.roll("1d6").total
        second = fresh.roll("1d6").total
        with core_bridge.python_gameplay_disabled():
            before = engine.roller.capture()
            with patch.object(self.store, "save", side_effect=OSError("no space")):
                with self.assertRaises(OSError):
                    execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "cast",
                        "command_id": "rolled",
                    }, engine)
            self.assertEqual(engine.roller.capture(), before)
            self.assertIsNone(self.store.seated_command(engine.campaign.id, "rolled"))
            self.assertEqual(self.store.load_action_log(engine.campaign.id), [])
            cast_result = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "cast",
                "command_id": "cast-1",
            }, engine)
            self.assertEqual(cast_result["roll"], first)
            started = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "mark",
            }, engine)
            self.assertEqual(started["outcome"]["id"], "waiting")
            with self.assertRaises(EngineError) as stale:
                execute_action({
                    "type": "procedure_answer", "decision": "stale-ticket",
                    "value": "Approve", "command_id": "stale",
                }, engine)
            self.assertIn("no longer open", str(stale.exception))
            self.assertIsNone(_turns(engine))
            ask = gm_prompt(engine.campaign)
            gm_desk.act(Mock(engine=engine), {
                "op": "procedure_answer", "decision": ask["decision"],
                "value": "Approve", "command_id": "fresh-answer",
            })
            self.assertEqual(_turns(engine), 2)
            nxt = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "cast",
                "command_id": "cast-2",
            }, engine)
            self.assertEqual(nxt["roll"], second)
            log = self.store.load_action_log(engine.campaign.id)
            logged_ids = [row["spec"].get("command_id") for row in log]
            self.assertNotIn("rolled", logged_ids)
            self.assertEqual(logged_ids, ["cast-1", None, "stale", "fresh-answer", "cast-2"])
            self.assertIn("cast-1", logged_ids)
            self.assertIn("stale", logged_ids)
            self.assertIn("cast-2", logged_ids)
            stale_row = next(row for row in log if row["spec"].get("command_id") == "stale")
            self.assertFalse(stale_row["ok"])
            self.assertIn("no longer open", stale_row["error"])
            fingerprints = []
            verdicts = []
            walks = []
            real_fingerprint = core_bridge.fingerprint
            real_traverse = core_bridge.replay_traverse

            def spy_fingerprint(snapshot):
                found = real_fingerprint(snapshot)
                fingerprints.append(found)
                return found

            def spy_traverse(steps, close):
                verdict = real_traverse(steps, close)
                walks.append(steps)
                verdicts.append(verdict)
                return verdict

            with patch.object(procedures.Runner, "start", side_effect=AssertionError("python")), \
                 patch.object(core_bridge, "fingerprint", spy_fingerprint), \
                 patch.object(core_bridge, "replay_traverse", spy_traverse):
                replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertIs(replayed, verdicts[-1])
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
            self.assertGreaterEqual(len(fingerprints), 1)
            self.assertIn("rolls", fingerprints[-1])
            self.assertEqual(len(walks[-1]), len(log))
            self.assertEqual(
                [record.dice for record in self.store.load_campaign(engine.campaign.id).roll_log],
                [[first], [second]],
            )

    def test_a_seated_id_is_stored_once_across_desks_seats_and_a_failed_save(self):
        """22. A seated id is stored once, including a refusal. The player desk and GM desk reuse it. A failed save leaves no replay entry, so the retry is the only step. A stale ticket is rejected on replay. Two seats keep their own ids across a reconnect. A command with no id is a separate submission."""
        from dmcore.session_host import SessionHost

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        live_path = str(Path(folder.name) / "seated-ids.sqlite")
        memory = self.store
        self.store = StateStore(live_path, enable_mirror=False)
        self.addCleanup(self.store.close)
        self.addCleanup(lambda: setattr(self, "store", memory))
        self.assertNotEqual(self.store.path, ":memory:")
        self.assertTrue(os.path.isfile(live_path))
        engine = self._open(
            _light_book(), "seated-ids",
            party=[{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
        )
        from dmcore.session_host import campaign_snapshot
        presence = SessionHost(store=self.store, path=live_path, campaign_id=engine.campaign.id)
        presence.save(engine.campaign.id, campaign_snapshot(engine))
        presence.attach("ada", engine.campaign.id)
        presence.attach("bo", engine.campaign.id)
        self.assertTrue(presence.claim("ada", "ada", "claim-ada").get("ok"))
        self.assertTrue(presence.claim("bo", "bo", "claim-bo").get("ok"))
        with core_bridge.python_gameplay_disabled():
            desk = self._desk(engine, "ada")
            ok, error, _state = desk.run_act({
                "type": "kernel_action", "action": "mark", "command_id": "desk-1",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 2)
            ok, error, _state = desk.run_act({
                "type": "kernel_action", "action": "mark", "command_id": "desk-1",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 2)
            with _disk_write_limit(live_path):
                with self.assertRaises(ValueError) as failed:
                    execute_action({
                        "type": "kernel_action", "actor": "ada", "action": "gain",
                        "command_id": "retry",
                    }, engine)
            self.assertIn("disk I/O error", str(failed.exception))
            self.assertIsNone(self.store.seated_command(engine.campaign.id, "retry"))
            self.assertEqual(
                [row["spec"].get("command_id") for row in self.store.load_action_log(engine.campaign.id)],
                ["desk-1"],
            )
            self.assertEqual(_seat_resource(engine, "ada", "light"), 0)
            self.assertEqual(_turns(engine), 2)
            execute_action({
                "type": "kernel_action", "actor": "ada", "action": "gain",
                "command_id": "retry",
            }, engine)
            self.assertEqual(_seat_resource(engine, "ada", "light"), 1)
            execute_action({
                "type": "kernel_action", "actor": "ada", "action": "gain",
                "command_id": "retry",
            }, engine)
            self.assertEqual(_seat_resource(engine, "ada", "light"), 1)
            with self.assertRaises(EngineError) as refused:
                execute_action({
                    "type": "kernel_action", "actor": "bo", "action": "spend",
                    "command_id": "refuse",
                }, engine)
            self.assertIn("Insufficient Light", str(refused.exception))
            self.assertEqual(_seat_resource(engine, "bo", "light"), 0)
            refuse_row = next(
                row for row in self.store.load_action_log(engine.campaign.id)
                if row["spec"].get("command_id") == "refuse"
            )
            self.assertFalse(refuse_row["ok"])
            execute_action({
                "type": "kernel_action", "actor": "bo", "action": "gain",
                "command_id": "bo-gain",
            }, engine)
            self.assertEqual(_seat_resource(engine, "bo", "light"), 1)
            self.assertEqual(_seat_resource(engine, "ada", "light"), 1)
            campaign_id = engine.campaign.id
            scenario = Scenario.from_dict({
                "id": campaign_id, "title": "Room", "ruleset": "authority",
                "starting_location": "hall",
                "locations": [{"id": "hall", "name": "Hall"}],
                "party": [
                    {"id": "ada", "name": "Ada", "hp": 10},
                    {"id": "bo", "name": "Bo", "hp": 10},
                ],
                "facts": [],
            })
            from dmcore.provider import ScriptedProvider
            from dmcore.serve import App, NoSession, TABLE_CONNECTION, _request_ctx

            def clear_request():
                for name in ("connection_id", "seat", "gm", "command"):
                    if hasattr(_request_ctx, name):
                        delattr(_request_ctx, name)

            self.addCleanup(clear_request)

            def live_table(store, live_engine):
                return App(
                    scenario, live_engine, store,
                    ScriptedProvider(["The room stays still."]),
                    "table-token", campaign_id, seed=7, manual=True,
                )

            def as_seat(seat):
                _request_ctx.connection_id = seat
                _request_ctx.seat = seat
                _request_ctx.gm = False

            def as_table():
                _request_ctx.connection_id = TABLE_CONNECTION
                _request_ctx.seat = None
                _request_ctx.gm = True

            app = live_table(self.store, engine)
            ada_ok, ada_err, ada_claim = app.claim_seat("ada")
            self.assertTrue(ada_ok, ada_err)
            bo_ok, bo_err, bo_claim = app.claim_seat("bo")
            self.assertTrue(bo_ok, bo_err)
            app.detach_connection("ada")
            app.detach_connection("bo")
            as_seat("ada")
            with self.assertRaises(NoSession) as refused:
                app.commit_action(App.run_act, {
                    "type": "kernel_action", "action": "gain", "command_id": "retry",
                })
            self.assertEqual(refused.exception.body["code"], "NO_SESSION")
            self.assertEqual(_seat_resource(app.engine, "ada", "light"), 1)
            self.store.close()
            self.store = StateStore(live_path, enable_mirror=False)
            self.addCleanup(self.store.close)
            engine = Engine(
                self.store.load_campaign(campaign_id),
                store=self.store,
                roller=roller_from_campaign(self.store.load_campaign(campaign_id)),
            )
            app = live_table(self.store, engine)
            self.assertFalse(app.presence.gate("ada").get("ok"))
            self.assertFalse(app.presence.gate("bo").get("ok"))
            as_seat("ada")
            with self.assertRaises(NoSession) as refused:
                app.commit_action(App.run_act, {
                    "type": "kernel_action", "action": "gain", "command_id": "retry",
                })
            self.assertEqual(refused.exception.body["code"], "NO_SESSION")
            self.assertEqual(_seat_resource(app.engine, "ada", "light"), 1)
            self.assertEqual(
                [row["spec"].get("command_id") for row in self.store.load_action_log(campaign_id)].count("retry"),
                1,
            )
            ada_ok, ada_err, _claimed = app.claim_seat("ada", reclaim_id=ada_claim["claim_id"])
            self.assertTrue(ada_ok, ada_err)
            bo_ok, bo_err, _claimed = app.claim_seat("bo", reclaim_id=bo_claim["claim_id"])
            self.assertTrue(bo_ok, bo_err)
            self.assertFalse(app.presence.gate("ada").get("ok"))
            self.assertFalse(app.presence.gate("bo").get("ok"))
            self.assertTrue(app.attach_connection("ada").get("ok"))
            self.assertTrue(app.attach_connection("bo").get("ok"))
            self.assertTrue(app.presence.gate("ada").get("ok"))
            self.assertTrue(app.presence.gate("bo").get("ok"))
            as_seat("ada")
            ok, error, _state = app.commit_action(App.run_act, {
                "type": "kernel_action", "action": "gain", "command_id": "retry",
            })
            self.assertTrue(ok, error)
            as_seat("bo")
            ok, error, _state = app.commit_action(App.run_act, {
                "type": "kernel_action", "action": "gain", "command_id": "bo-gain",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_seat_resource(app.engine, "ada", "light"), 1)
            self.assertEqual(_seat_resource(app.engine, "bo", "light"), 1)
            as_seat("ada")
            before = len(self.store.load_action_log(campaign_id))
            ok, error, _state = app.commit_action(App.run_act, {
                "type": "kernel_action", "action": "gain",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_seat_resource(app.engine, "ada", "light"), 2)
            ok, error, _state = app.commit_action(App.run_act, {
                "type": "kernel_action", "action": "gain",
            })
            self.assertTrue(ok, error)
            added = self.store.load_action_log(campaign_id)[before:]
            self.assertEqual([row["spec"].get("command_id") for row in added], [None, None])
            self.assertTrue(all(row["ok"] for row in added))
            self.assertEqual(_seat_resource(app.engine, "ada", "light"), 2)
            as_table()
            ended = app.commit_action(App.gm_act, {
                "op": "end_turn", "command_id": "gm-1",
            })["result"]
            self.assertEqual(ended["outcome"]["id"], "turn")
            again = app.commit_action(App.gm_act, {
                "op": "end_turn", "command_id": "gm-1",
            })["result"]
            self.assertTrue(again.get("duplicate"))
            self.assertEqual(
                [row["spec"].get("command_id") for row in self.store.load_action_log(campaign_id)].count("gm-1"),
                1,
            )
            self.assertEqual(
                [row["spec"].get("command_id") for row in self.store.load_action_log(campaign_id)].count("retry"),
                1,
            )
            replayed = replay_playthrough(self.store, campaign_id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

            import http.cookiejar
            import threading
            import time
            import urllib.error
            import urllib.request

            from dmcore.serve import build_app, make_server

            ada_light = _seat_resource(app.engine, "ada", "light")
            bo_light = _seat_resource(app.engine, "bo", "light")
            self.store.close()
            scenario_path = str(Path(folder.name) / "seated-ids.yaml")
            Path(scenario_path).write_text(
                "\n".join([
                    "id: seated-ids",
                    "title: Room",
                    "ruleset: authority",
                    "starting_location: hall",
                    "locations:",
                    "- id: hall",
                    "  name: Hall",
                    "party:",
                    "- id: ada",
                    "  name: Ada",
                    "  hp: 10",
                    "- id: bo",
                    "  name: Bo",
                    "  hp: 10",
                    "facts: []",
                    "",
                ]),
                encoding="utf-8",
            )
            token = "seated-ids-token"

            def start_table():
                table = build_app(
                    scenario_path, db=live_path, campaign_id=campaign_id,
                    provider=ScriptedProvider(["The room stays still."]),
                    seed=7, token=token, reset=False, manual=True,
                )
                httpd = make_server(table, "127.0.0.1", 0)
                thread = threading.Thread(target=httpd.serve_forever, daemon=True)
                thread.start()
                return table, httpd

            def stop_table(table, httpd):
                httpd.shutdown()
                httpd.server_close()
                table.store.close()

            def opener():
                jar = http.cookiejar.CookieJar()
                return urllib.request.build_opener(
                    urllib.request.HTTPCookieProcessor(jar)
                )

            def post(client, port, path, body):
                req = urllib.request.Request(
                    f"http://127.0.0.1:{port}{path}",
                    data=json.dumps(body).encode("utf-8"),
                    headers={"Content-Type": "application/json"},
                    method="POST",
                )
                try:
                    with client.open(req) as response:
                        return response.status, json.loads(response.read().decode("utf-8"))
                except urllib.error.HTTPError as err:
                    return err.code, json.loads(err.read().decode("utf-8"))

            def get(client, port, path):
                req = urllib.request.Request(f"http://127.0.0.1:{port}{path}")
                try:
                    with client.open(req) as response:
                        return response.status, json.loads(response.read().decode("utf-8"))
                except urllib.error.HTTPError as err:
                    return err.code, json.loads(err.read().decode("utf-8"))

            def hold_stream(client, port):
                response = client.open(
                    urllib.request.Request(f"http://127.0.0.1:{port}/api/stream"),
                    timeout=5,
                )
                while True:
                    line = response.fp.readline()
                    if not line:
                        self.fail("presence stream closed before the first event")
                    if line in (b"\n", b"\r\n"):
                        break
                return response

            def drop_stream(response):
                try:
                    response.close()
                except Exception:
                    pass

            def wait_gate(seat, attached):
                deadline = time.time() + 5
                while time.time() < deadline:
                    if bool(table.presence.gate(seat).get("ok")) == attached:
                        return
                    time.sleep(0.05)
                self.fail(f"{seat} presence stayed {not attached}")

            table, httpd = start_table()
            self.addCleanup(lambda: stop_table(table, httpd) if httpd else None)
            port = httpd.server_address[1]
            ada = opener()
            bo = opener()
            gm = opener()
            ada.open(f"http://127.0.0.1:{port}/join?k={token}").read()
            bo.open(f"http://127.0.0.1:{port}/join?k={token}").read()
            gm.open(f"http://127.0.0.1:{port}/gm?k={token}").read()
            gm_stream = hold_stream(gm, port)
            self.addCleanup(lambda: drop_stream(gm_stream))
            wait_gate(TABLE_CONNECTION, True)
            code, released = post(gm, port, "/api/seats/release", {"seat": "ada"})
            self.assertIn(code, (200, 400), released)
            code, released = post(gm, port, "/api/seats/release", {"seat": "bo"})
            self.assertIn(code, (200, 400), released)
            code, claimed = post(ada, port, "/api/seats/claim", {"seat": "ada"})
            self.assertEqual(code, 200, claimed)
            code, claimed = post(bo, port, "/api/seats/claim", {"seat": "bo"})
            self.assertEqual(code, 200, claimed)
            wait_gate("ada", False)
            wait_gate("bo", False)
            code, refused = post(ada, port, "/api/act", {
                "type": "kernel_action", "action": "gain", "command_id": "retry",
            })
            self.assertEqual(code, 400, refused)
            self.assertEqual(refused.get("code"), "NO_SESSION")
            self.assertEqual(_seat_resource(table.engine, "ada", "light"), ada_light)
            ada_stream = hold_stream(ada, port)
            bo_stream = hold_stream(bo, port)
            self.addCleanup(lambda: drop_stream(ada_stream))
            self.addCleanup(lambda: drop_stream(bo_stream))
            wait_gate("ada", True)
            wait_gate("bo", True)
            code, played = post(ada, port, "/api/act", {
                "type": "kernel_action", "action": "gain", "command_id": "retry",
            })
            self.assertEqual(code, 200, played)
            code, played = post(bo, port, "/api/act", {
                "type": "kernel_action", "action": "gain", "command_id": "bo-gain",
            })
            self.assertEqual(code, 200, played)
            self.assertEqual(_seat_resource(table.engine, "ada", "light"), ada_light)
            self.assertEqual(_seat_resource(table.engine, "bo", "light"), bo_light)
            self.assertTrue(table.presence.gate("ada").get("ok"))
            self.assertTrue(table.presence.gate("bo").get("ok"))
            drop_stream(ada_stream)
            wait_gate("ada", False)
            wait_gate("bo", True)
            code, seats = get(gm, port, "/api/seats")
            self.assertEqual(code, 200, seats)
            roster = {row["id"]: row for row in seats.get("seats") or []}
            self.assertTrue(roster["ada"]["filled"])
            self.assertFalse(roster["ada"]["open"])
            self.assertTrue(roster["bo"]["filled"])
            self.assertFalse(roster["bo"]["open"])
            drop_stream(bo_stream)
            wait_gate("bo", False)
            self.assertFalse(table.presence.gate("ada").get("ok"))
            self.assertFalse(table.presence.gate("bo").get("ok"))
            code, seats = get(gm, port, "/api/seats")
            self.assertEqual(code, 200, seats)
            roster = {row["id"]: row for row in seats.get("seats") or []}
            self.assertTrue(roster["ada"]["filled"])
            self.assertFalse(roster["ada"]["open"])
            self.assertTrue(roster["bo"]["filled"])
            self.assertFalse(roster["bo"]["open"])
            code, refused = post(ada, port, "/api/act", {
                "type": "kernel_action", "action": "gain", "command_id": "retry",
            })
            self.assertEqual(code, 400, refused)
            self.assertEqual(refused.get("code"), "NO_SESSION")
            self.assertEqual(_seat_resource(table.engine, "ada", "light"), ada_light)
            drop_stream(gm_stream)
            wait_gate(TABLE_CONNECTION, False)
            code, refused = post(gm, port, "/api/gm/act", {
                "op": "end_turn", "command_id": "gm-drop",
            })
            self.assertEqual(code, 400, refused)
            self.assertEqual(refused.get("code"), "NO_SESSION")
            stop_table(table, httpd)
            httpd = None
            table, httpd = start_table()
            port = httpd.server_address[1]
            self.assertFalse(table.presence.gate("ada").get("ok"))
            self.assertFalse(table.presence.gate("bo").get("ok"))
            self.assertFalse(table.presence.gate(TABLE_CONNECTION).get("ok"))
            code, refused = post(ada, port, "/api/act", {
                "type": "kernel_action", "action": "gain", "command_id": "retry",
            })
            self.assertEqual(code, 400, refused)
            self.assertEqual(refused.get("code"), "NO_SESSION")
            self.assertEqual(_seat_resource(table.engine, "ada", "light"), ada_light)
            self.assertEqual(
                [row["spec"].get("command_id") for row in table.store.load_action_log(campaign_id)].count("retry"),
                1,
            )
            code, claimed = post(ada, port, "/api/seats/claim", {"seat": "ada"})
            self.assertEqual(code, 200, claimed)
            code, claimed = post(bo, port, "/api/seats/claim", {"seat": "bo"})
            self.assertEqual(code, 200, claimed)
            ada_stream = hold_stream(ada, port)
            bo_stream = hold_stream(bo, port)
            self.addCleanup(lambda: drop_stream(ada_stream))
            self.addCleanup(lambda: drop_stream(bo_stream))
            wait_gate("ada", True)
            wait_gate("bo", True)
            code, played = post(ada, port, "/api/act", {
                "type": "kernel_action", "action": "gain", "command_id": "retry",
            })
            self.assertEqual(code, 200, played)
            code, played = post(bo, port, "/api/act", {
                "type": "kernel_action", "action": "gain", "command_id": "bo-gain",
            })
            self.assertEqual(code, 200, played)
            self.assertEqual(_seat_resource(table.engine, "ada", "light"), ada_light)
            self.assertEqual(_seat_resource(table.engine, "bo", "light"), bo_light)
            self.assertEqual(
                [row["spec"].get("command_id") for row in table.store.load_action_log(campaign_id)].count("retry"),
                1,
            )
            stop_table(table, httpd)
            httpd = None
            self.store = StateStore(live_path, enable_mirror=False)
            self.addCleanup(self.store.close)

            held = self._open(_held("adjudicated"), "stale-replay")
            started = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "mark",
            }, held)
            self.assertEqual(started["outcome"]["id"], "waiting")
            with self.assertRaises(EngineError):
                execute_action({
                    "type": "procedure_answer", "decision": "stale-ticket",
                    "value": "Approve", "command_id": "stale",
                }, held)
            ask = gm_prompt(held.campaign)
            gm_desk.act(Mock(engine=held), {
                "op": "procedure_answer", "decision": ask["decision"],
                "value": "Approve", "command_id": "fresh",
            })
            stale_row = next(
                row for row in self.store.load_action_log(held.campaign.id)
                if row["spec"].get("command_id") == "stale"
            )
            self.assertFalse(stale_row["ok"])
            replayed = replay_playthrough(self.store, held.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
            self.assertEqual(_turns(held), 2)

        self.store.close()
        self.store = memory


def _resource(engine, rid):
    return _seat_resource(engine, "pc", rid)


def _saved_balance(engine, rid):
    values = (engine.campaign.procedure_state or {}).get("values") or {}
    for key, value in values.items():
        try:
            parsed = json.loads(key)
        except (TypeError, json.JSONDecodeError):
            continue
        if parsed == ["pc", rid]:
            return value
    return None


def _seat_resource(engine, actor, rid):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == rid)


def _track(engine, tid):
    rows = panel(engine, engine.campaign.entities["pc"])["tracks"]
    return next(row["current"] for row in rows if row["id"] == tid)


def _action(engine, actor, name):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row["blocked"] for row in rows if row["id"] == name)


def _zone(engine, zone):
    rows = panel(engine, engine.campaign.entities["pc"])["zones"]
    return next(row["count"] for row in rows if row["id"] == zone)


def play_editor_book(book):
    """Save a Studio book, install it, play Search on Rust, and reload.

    The procedure document is the one the editor saved. The die face is 3.
    A Light cost the seat cannot pay is refused before the roll, and the same
    command raises that refusal again after reload.
    """
    folder = tempfile.TemporaryDirectory()
    try:
        with patch.object(systems, "OVERLAY_DIR", Path(folder.name)):
            studio = Path(__file__).resolve().parents[2] / "studio"
            if str(studio) not in sys.path:
                sys.path.insert(0, str(studio))
            from build_catalog import save_studio_book

            saved = save_studio_book(book, {})
            saved = save_studio_book(saved, {})
            ruleset = saved["id"]
            document = systems.profile_for(ruleset, book=True)["procedures"]
            steps = document["procedures"][0]["steps"]
            roll, total, margin = steps[0], steps[1], steps[2]
            if roll.get("mode") != "sum" or roll.get("op") != "roll":
                raise AssertionError("the editor die is not a sum roll")
            if total.get("op") != "set" or margin.get("op") != "compare":
                raise AssertionError("Insight and the target are not separate steps")
            if "against" in roll:
                raise AssertionError("the difficulty was folded onto the roll")

            store = StateStore(enable_mirror=False)
            scene = {
                "id": ruleset + "-scene", "title": "Room", "ruleset": ruleset,
                "starting_location": "hall",
                "locations": [{"id": "hall", "name": "Hall"}],
                "party": [{"id": "pc", "name": "Charles", "hp": 10}],
                "facts": [],
            }
            built = Scenario.from_dict(scene).build_campaign(ruleset + "-table", seed=3)
            built.seed = 3
            built.deterministic = True
            built.play_source = "human"
            built.scenario_revision = store.upsert_scenario_version(
                scene["id"], scene, source="play",
            )
            store.create_campaign(built)
            engine = Engine(built, store=store, roller=Roller(seed=3))
            engine.roller = Mock()
            engine.roller.roll.return_value.total = 3
            command_id = "editor-search"
            outcome = {
                "mode": roll["mode"],
                "steps": [roll["op"], total["op"], margin["op"]],
                "target": next(row["initial"] for row in document["values"] if row["id"] == "target"),
                "light_initial": next(
                    row["initial"] for row in document["resources"] if row["id"] == "light"
                ),
            }
            with core_bridge.python_gameplay_disabled():
                try:
                    played = execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "search",
                        "command_id": command_id,
                    }, engine)
                except EngineError as refused:
                    outcome["refused"] = str(refused)
                    outcome["hit"] = None
                    outcome["rolled"] = engine.roller.roll.called
                else:
                    outcome["refused"] = None
                    outcome["hit"] = played["hit"]
                    outcome["roll"] = played["roll"]
                    outcome["rolled"] = True
                    outcome["duplicate"] = bool(played.get("duplicate"))
            outcome["light"] = _resource(engine, "light")
            outcome["insight"] = _resource(engine, "insight")
            outcome["clue"] = _resource(engine, "clue")
            campaign = store.load_campaign(engine.campaign.id)
            engine = Engine(campaign, store=store, roller=roller_from_campaign(campaign))
            outcome["reloaded"] = {
                "light": _resource(engine, "light"),
                "insight": _resource(engine, "insight"),
                "clue": _resource(engine, "clue"),
            }
            with core_bridge.python_gameplay_disabled():
                try:
                    again = execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "search",
                        "command_id": command_id,
                    }, engine)
                except EngineError as refused:
                    outcome["again"] = {"refused": str(refused)}
                else:
                    outcome["again"] = {
                        "duplicate": bool(again.get("duplicate")),
                        "hit": again.get("hit"),
                    }
            return outcome
    finally:
        folder.cleanup()


def play_blank_table(book):
    """Save the Studio book, install its seats, and play Search plus a mark on Rust.

    The procedure document and the two seats are the ones the editor saved.
    A wrong GM answer leaves that open decision unchanged. Restart keeps it.
    Replay includes the Light 0 refusal.
    """
    folder = tempfile.TemporaryDirectory()
    try:
        with patch.object(systems, "OVERLAY_DIR", Path(folder.name)):
            studio = Path(__file__).resolve().parents[2] / "studio"
            if str(studio) not in sys.path:
                sys.path.insert(0, str(studio))
            from build_catalog import save_studio_book

            saved = save_studio_book(book, {})
            saved = save_studio_book(saved, {})
            ruleset = saved["id"]
            profile = systems.profile_for(ruleset, book=True)
            document = profile["procedures"]
            procedures_ = document["procedures"]
            search = next(row for row in procedures_ if row.get("id") == "search")
            roll = search["steps"][0]
            if roll.get("mode") != "sum" or roll.get("op") != "roll":
                raise AssertionError("the editor die is not a sum roll")
            if search["steps"][1].get("op") != "set" or search["steps"][2].get("op") != "compare":
                raise AssertionError("Insight and the target are not separate steps")
            if "against" in roll:
                raise AssertionError("the difficulty was folded onto the roll")
            neutrals = [
                row for row in procedures_
                if row.get("id") != "search"
                and row.get("player_action") is True
                and row.get("automation_level") == "adjudicated"
                and any(step.get("op") == "condition" for step in row.get("steps") or [])
                and not any(step.get("op") == "roll" for step in row.get("steps") or [])
            ]
            if len(neutrals) != 1:
                raise AssertionError("the editor did not author one neutral adjudicated mark")
            mark = neutrals[0]
            characters = [
                row for row in profile.get("characters") or []
                if isinstance(row, dict) and row.get("id")
            ]
            if len(characters) < 2:
                raise AssertionError("the editor did not author two seats")
            places = (profile.get("world") or {}).get("places") or {}
            if not isinstance(places, dict) or not places:
                raise AssertionError("the editor did not author a place")
            place_id = "room" if "room" in places else next(iter(places))
            place = places[place_id] if isinstance(places[place_id], dict) else {}
            searcher, marker = characters[0]["id"], characters[1]["id"]
            party = [
                {"id": row["id"], "name": row.get("name") or row["id"], "hp": 10}
                for row in characters
            ]
            store = StateStore(enable_mirror=False)
            scene = {
                "id": ruleset + "-scene",
                "title": place.get("name") or "Room",
                "ruleset": ruleset,
                "starting_location": place_id,
                "locations": [{"id": place_id, "name": place.get("name") or "Room"}],
                "party": party,
                "facts": [],
            }
            built = Scenario.from_dict(scene).build_campaign(ruleset + "-table", seed=3)
            built.seed = 3
            built.deterministic = True
            built.play_source = "human"
            built.scenario_revision = store.upsert_scenario_version(
                scene["id"], scene, source="play",
            )
            store.create_campaign(built)
            engine = Engine(built, store=store, roller=Roller(seed=3))
            target = next(row["initial"] for row in document["values"] if row["id"] == "target")

            def turns(current):
                rows = current.campaign.procedure_state.get("conditions") or []
                if not rows:
                    return None
                return int((rows[0].get("duration") or {}).get("turns") or 0)

            def balances(current):
                return {
                    seat: {
                        "light": _seat_resource(current, seat, "light"),
                        "insight": _seat_resource(current, seat, "insight"),
                        "clue": _seat_resource(current, seat, "clue"),
                    }
                    for seat in (searcher, marker)
                }

            def action_ids(current, seat):
                rows = panel(current, current.campaign.entities[seat])["actions"]
                return [row["id"] for row in rows]

            def answers(current, seat):
                return [row for row in action_ids(current, seat) if str(row).startswith("answer-")]

            def blocked(current, seat, action):
                return _action(current, seat, action)

            def reopen(current):
                campaign = store.load_campaign(current.campaign.id)
                return Engine(
                    campaign, store=store, roller=roller_from_campaign(campaign),
                )

            report = {
                "item": "M1-4",
                "mode": roll["mode"],
                "seats": [row["id"] for row in characters],
                "searcher": searcher,
                "marker": marker,
                "neutral_id": mark["id"],
                "neutral_label": mark.get("label"),
                "neutral_ops": [step.get("op") for step in mark.get("steps") or []],
                "target": target,
            }
            with core_bridge.python_gameplay_disabled():
                for seat in (searcher, marker):
                    offered = action_ids(engine, seat)
                    if "search" not in offered or mark["id"] not in offered:
                        raise AssertionError(f"{seat} was not offered both procedures: {offered}")
                    if answers(engine, seat):
                        raise AssertionError(f"{seat} was offered an answer before anyone acted")
                    if blocked(engine, seat, "search"):
                        raise AssertionError(f"{seat} cannot start the search")
                played = execute_action({
                    "type": "kernel_action", "actor": searcher, "action": "search",
                    "command_id": "seat-search",
                }, engine)
                report["hit"] = played.get("hit")
                report["roll"] = played.get("roll")
                after_search = balances(engine)
                report["after_search"] = after_search
                if after_search[searcher]["light"] != 0:
                    raise AssertionError(f"search did not spend the seat's light: {after_search}")
                if after_search[marker]["light"] != 1 or after_search[marker]["clue"] != 0:
                    raise AssertionError(f"the other seat changed with the search: {after_search}")
                held = balances(engine)
                try:
                    execute_action({
                        "type": "kernel_action", "actor": searcher, "action": "search",
                        "command_id": "seat-dark",
                    }, engine)
                except EngineError as refused:
                    report["light_refused"] = str(refused)
                else:
                    raise AssertionError("a second search with no light was accepted")
                if "Insufficient Light" not in report["light_refused"]:
                    raise AssertionError(report["light_refused"])
                if balances(engine) != held:
                    raise AssertionError("the light refusal changed the table")
                if blocked(engine, searcher, "search") != "Insufficient Light":
                    raise AssertionError("the spent search is still offered to that seat")
                if blocked(engine, marker, "search"):
                    raise AssertionError("the other seat's search was closed with the first seat")
                report["searcher_blocked"] = blocked(engine, searcher, "search")
                report["marker_search_blocked"] = blocked(engine, marker, "search")
                started = execute_action({
                    "type": "kernel_action", "actor": marker, "action": mark["id"],
                    "command_id": "seat-mark",
                }, engine)
                if started["outcome"]["id"] != "waiting":
                    raise AssertionError(f"the mark did not wait for the GM: {started}")
                ask = gm_prompt(engine.campaign)
                if not ask or ask.get("actor") != marker:
                    raise AssertionError(f"the open decision is not the marker's: {ask}")
                report["pending_actor"] = ask["actor"]
                report["gm_answers_while_open"] = {
                    searcher: answers(engine, searcher),
                    marker: answers(engine, marker),
                }
                if report["gm_answers_while_open"][searcher] or report["gm_answers_while_open"][marker]:
                    raise AssertionError("a seat was offered the GM's answer")
                open_state = (balances(engine), turns(engine), ask["decision"])
                try:
                    execute_action({
                        "type": "kernel_action", "actor": searcher, "action": mark["id"],
                        "command_id": "seat-take-mark",
                    }, engine)
                except EngineError as refused:
                    report["other_seat_refused"] = str(refused)
                else:
                    raise AssertionError("the other seat resolved the open mark")
                if (balances(engine), turns(engine), gm_prompt(engine.campaign)["decision"]) != open_state:
                    raise AssertionError("taking the other seat's mark changed the open decision")
                try:
                    gm_desk.act(Mock(engine=engine), {
                        "op": "procedure_answer", "decision": ask["decision"],
                        "value": "nope", "command_id": "gm-wrong",
                    })
                except EngineError as refused:
                    report["wrong_refused"] = str(refused)
                else:
                    raise AssertionError("an out-of-domain GM answer was accepted")
                if "Approve" not in report["wrong_refused"]:
                    raise AssertionError(report["wrong_refused"])
                if (balances(engine), turns(engine), gm_prompt(engine.campaign)["decision"]) != open_state:
                    raise AssertionError("the refused GM answer changed the table")
                report["wrong_unchanged"] = True
                engine = reopen(engine)
                reopened = gm_prompt(engine.campaign)
                if not reopened or reopened.get("decision") != ask["decision"] or reopened.get("actor") != marker:
                    raise AssertionError(f"restart dropped the open decision: {reopened}")
                if balances(engine) != open_state[0] or turns(engine) != open_state[1]:
                    raise AssertionError("restart changed the mechanical result")
                report["reopened_pending"] = True
                approved = gm_desk.act(Mock(engine=engine), {
                    "op": "procedure_answer", "decision": ask["decision"],
                    "value": "Approve", "command_id": "gm-yes",
                })["result"]
                if gm_prompt(engine.campaign):
                    raise AssertionError("the GM prompt stayed open after Approve")
                if turns(engine) != 1:
                    raise AssertionError(f"the GM answer did not mark the seat: {turns(engine)}")
                if approved["outcome"]["id"] != "waiting":
                    raise AssertionError(f"the seat choice did not open: {approved}")
                report["gm_changed"] = True
                report["condition_turns"] = turns(engine)
                seat_answers = {
                    searcher: answers(engine, searcher),
                    marker: answers(engine, marker),
                }
                report["choice_answers"] = seat_answers
                if seat_answers[searcher] or not seat_answers[marker]:
                    raise AssertionError(
                        f"the choice was not kept to the acting seat: {seat_answers}"
                    )
                choice_state = (balances(engine), turns(engine))
                try:
                    execute_action({
                        "type": "kernel_action", "actor": searcher,
                        "action": seat_answers[marker][0], "command_id": "seat-steal",
                    }, engine)
                except EngineError as refused:
                    report["stolen_refused"] = str(refused)
                else:
                    raise AssertionError("the other seat took the acting seat's answer")
                if (balances(engine), turns(engine)) != choice_state:
                    raise AssertionError("the stolen answer changed the mark")
                if answers(engine, marker) != seat_answers[marker]:
                    raise AssertionError("the stolen answer closed the acting seat's choice")
                finished = execute_action({
                    "type": "kernel_action", "actor": marker,
                    "action": seat_answers[marker][0], "command_id": "seat-answer",
                }, engine)
                if finished["outcome"]["id"] == "waiting":
                    raise AssertionError(f"the seat answer did not finish the mark: {finished}")
                if turns(engine) != 1 or balances(engine) != choice_state[0]:
                    raise AssertionError("finishing the choice undid the GM's mark or the search")
                engine = reopen(engine)
                if turns(engine) != 1 or balances(engine)[searcher]["light"] != 0:
                    raise AssertionError(f"reload lost the mark or the spent light: {balances(engine)}")
                if balances(engine)[marker]["light"] != 1 or balances(engine)[marker]["clue"] != 0:
                    raise AssertionError(f"reload gave the marker the searcher's result: {balances(engine)}")
                report["reloaded"] = {
                    "turns": turns(engine),
                    "balances": balances(engine),
                }
                log = store.load_action_log(engine.campaign.id)
                dark = next(row for row in log if (row.get("spec") or {}).get("command_id") == "seat-dark")
                report["light_refusal_in_log"] = (
                    dark.get("ok") is False and "Insufficient Light" in json.dumps(dark)
                )
                if not report["light_refusal_in_log"]:
                    raise AssertionError(f"the light refusal is not in the log: {dark}")
                replayed = replay_playthrough(store, engine.campaign.id)
                report["replay_ok"] = bool(replayed.get("ok"))
                report["replay_divergences"] = replayed.get("divergences")
                if not report["replay_ok"]:
                    raise AssertionError(replayed.get("divergences"))
            return report
    finally:
        folder.cleanup()


if __name__ == "__main__":
    unittest.main()
