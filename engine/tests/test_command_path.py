"""One authored scenario through rehearsal and the shared Rust command path.

P1A-11. Rehearsal and live play agree on a guard, a nested call, an
interruption, a before window, and a progression. The same comparison covers
expiry, a grant, a cancellation, and the next offer. Live mutations are
``apply_command`` on an isolated session. A refusal leaves that session's
balances unchanged.
"""

import copy
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from dmcore.procedures import ProcedureError, construct, document

_SCENARIO = Path(__file__).resolve().parents[2] / "core" / "tests" / "reaction_scenario.json"
_FACES = {"glance": [4], "search": [4]}


def _cell(result, *parts):
    key = json.dumps(list(parts))
    if key not in result["values"]:
        raise AssertionError(f"missing {key} in {sorted(result['values'])}")
    return result["values"][key]


def _rules():
    """The reaction scenario plus a before window, a spark grant, and an unrelated note."""
    rules = json.loads(_SCENARIO.read_text(encoding="utf-8"))
    rules["rules"]["resources"].append({
        "id": "spark", "owner": "ada", "min": 0, "max": 9, "initial": 0,
    })
    rules["rules"]["templates"][0]["abilities"].append({
        "id": "steady",
        "window": "before",
        "costs": [],
        "effects": [],
    })
    steps = rules["rules"]["procedures"][1]["steps"]
    steps.insert(2, {
        "op": "invoke",
        "ability": "lamp.template.brass.ability.steady",
        "window": "before",
    })
    steps.insert(5, {
        "op": "effect",
        "effect": {"op": "adjust", "account": "ada.resource.spark", "delta": {"literal": 1}},
    })
    rules["rules"]["procedures"].append({
        "owner": "ada",
        "id": "note",
        "access": "player",
        "automation_level": "automated",
        "steps": [{
            "op": "check",
            "die": "ada.die.d6",
            "against": {"literal": 1},
            "capture": "note",
            "output": "kept",
        }],
    })
    rules["rules"]["actions"].append({
        "id": "note",
        "owner": "ada",
        "procedure": "ada.procedure.note",
        "seat": "ada.seat.player",
    })
    return rules


def _live_document():
    """The procedure document for the same guard, call, window, interruption, and grant."""
    glance = construct(
        "glance", "Glance",
        [
            {
                "op": "roll", "as": "glance", "count": {"lit": 1}, "sides": 6, "mode": "sum",
                "against": {"lit": 4},
            },
            {"op": "set", "name": "seen", "type": "boolean", "value": {
                "calc": "gte", "of": [{"read": "glance", "reading": "margin"}, {"lit": 0}],
            }},
        ],
        outputs=[{"name": "seen", "type": "boolean"}],
    )
    steady = construct(
        "steady", "Steady",
        [{"op": "set", "name": "steady", "type": "boolean", "value": {"lit": True}}],
    )
    brace = construct(
        "brace", "Brace",
        [{"op": "adjust", "track": "light", "amount": {"lit": 1}}],
        cost=[{"resource": "oil", "amount": 1}],
    )
    search = construct(
        "search", "Search",
        [
            {"op": "call", "procedure": "glance", "as": "glance"},
            {
                "op": "roll", "as": "search", "count": {"lit": 1}, "sides": 6, "mode": "sum",
                "against": {"lit": 5},
            },
            {"op": "set", "name": "found", "type": "boolean", "value": {
                "calc": "gte", "of": [{"read": "search", "reading": "margin"}, {"lit": 0}],
            }},
            {
                "op": "wait", "kind": "before", "procedure": "steady", "optional": True,
                "prompt": "Play before this step or pass.",
            },
            {
                "op": "wait", "kind": "reaction", "procedure": "brace", "optional": True,
                "prompt": "Play a reaction or pass.",
            },
            {"op": "condition", "id": "wet", "duration": {"turns": 1}},
            {"op": "adjust", "resource": "spark", "amount": {"lit": 1}},
            {"op": "advance", "track": "tide", "amount": {"lit": 1}},
        ],
        outputs=[{"name": "found", "type": "boolean"}],
        available={"calc": "gte", "of": [{"ref": "resource.oil"}, {"lit": 0}]},
    )
    search["player_action"] = True
    search["automation_level"] = "automated"
    sealed = construct(
        "sealed", "Sealed",
        [{"op": "adjust", "resource": "oil", "amount": {"lit": -1}}],
        cost=[{"resource": "oil", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.oil"}, {"lit": 3}]},
    )
    sealed["player_action"] = True
    sealed["automation_level"] = "automated"
    note = construct(
        "note", "Note",
        [{
            "op": "roll", "as": "note", "count": {"lit": 1}, "sides": 6,
            "against": {"lit": 1},
        }],
    )
    note["player_action"] = True
    note["automation_level"] = "automated"
    return document(
        [glance, steady, brace, search, sealed, note],
        revision="command-path",
        resources=[
            {"id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": 2, "owner": "personal"},
            {"id": "spark", "label": "Spark", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9, "initial": 7, "owner": "shared"},
        ],
        tracks=[
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 1},
            {"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0},
        ],
    )


def _session(doc):
    """A live table already holds the shared pools and tracks.

    Personal oil and spark appear when the acting seat opens a procedure.
    """
    return {
        "document": doc,
        "force": copy.deepcopy(_FACES),
        "values": {
            json.dumps(["shared", "mark"]): 7,
            json.dumps(["track", "light"]): 1,
            json.dumps(["track", "tide"]): 0,
        },
    }


def _play(session, procedure, actor="ada"):
    from dmcore.core_bridge import RUST, apply_command

    return apply_command(RUST, session, {
        "schema": 1,
        "type": "play",
        "procedure": procedure,
        "actor": actor,
        "inputs": {},
    })


def _answer(session, choice, actor="ada"):
    from dmcore.core_bridge import RUST, apply_command

    choice = dict(choice)
    choice.setdefault("actor", actor)
    return apply_command(RUST, session, {
        "schema": 1,
        "type": "answer",
        "actor": actor,
        "choice": choice,
    })


def _cancel(session, actor="ada"):
    from dmcore.core_bridge import RUST, apply_command

    return apply_command(RUST, session, {
        "schema": 1,
        "type": "cancel",
        "actor": actor,
    })


def _end_turn(session):
    from dmcore.core_bridge import RUST, apply_command

    return apply_command(RUST, session, {"schema": 1, "type": "end_turn"})


def _rehearse(rules, commands):
    from dmcore.core_bridge import rehearse_authoring

    return rehearse_authoring(rules, {"seed": 1, "commands": commands})


def _balances(receipt):
    return receipt["state"]["balances"]


def _wet(result):
    return [row["id"] for row in result.get("conditions") or []]


def _offer_view(doc, values):
    return {
        "actor": "ada",
        "kind": "pc",
        "present": True,
        "alive": True,
        "ended": False,
        "pending": None,
        "procedures": doc["procedures"],
        "resources": {row["id"]: row for row in doc["resources"]},
        "tracks": {row["id"]: row for row in doc["tracks"]},
        "zones": {},
        "values": values,
        "known_facts": [],
        "scenario_facts": [],
        "done_procs": [],
        "profile": {},
    }


def _blocked_map(doc, values):
    from dmcore.core_bridge import offers

    projected = offers(_offer_view(doc, values))
    return {row["id"]: row["blocked"] for row in projected["actions"]}


def _values_from_rehearsal(balances):
    return {
        json.dumps(["ada", "oil"]): balances["ada.resource.oil"],
        json.dumps(["ada", "spark"]): balances["ada.resource.spark"],
        json.dumps(["shared", "mark"]): balances["table.resource.mark"],
        json.dumps(["track", "light"]): balances["ada.track.light"],
        json.dumps(["track", "tide"]): balances["ada.track.tide"],
    }


class TestCommandPath(unittest.TestCase):
    def test_rehearsal_and_live_play_agree_on_guard_call_interrupt_timing_and_progression(self):
        """P1A-11. One scenario, two runners, the same mechanical result.

        The guard refuses Sealed. Search calls Glance, pauses on a before
        window, then pauses on the Brace interruption. Playing Brace spends
        oil and raises the light. Finishing grants a spark and advances the
        tide. Ending the turn expires Wet. Cancelling the before window keeps
        the opening balances. The next offer is read from each result.
        """
        from dmcore.core_bridge import rust_available

        if not rust_available():
            self.skipTest("the Rust core is not installed")
        rules = _rules()
        doc = _live_document()
        played = _rehearse(rules, [
            {
                "kind": "play", "seat": "ada.seat.player", "action": "ada.action.search",
                "positions": [4, 4],
            },
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "play"},
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 2, "option": "play"},
            {"kind": "end_turn"},
        ])
        opening, reaction, done, expired = played["receipts"]
        self.assertEqual(opening["pending"]["window"], "before")
        self.assertEqual(opening["pending"]["ability"], "lamp.template.brass.ability.steady")
        self.assertEqual(_balances(opening)["ada.resource.oil"], 2)
        self.assertEqual(_balances(opening)["ada.resource.spark"], 0)
        self.assertEqual(_balances(opening)["ada.track.tide"], 0)
        self.assertNotIn("ada.condition.wet", opening["state"]["conditions"])
        self.assertEqual(reaction["pending"]["window"], "reaction")
        self.assertEqual(reaction["pending"]["ability"], "lamp.template.brass.ability.brace")
        self.assertEqual(_balances(reaction)["ada.resource.oil"], 2)
        self.assertEqual(_balances(reaction)["ada.resource.spark"], 0)
        self.assertTrue(done["accepted"], done.get("reason"))
        self.assertEqual(done["outputs"], {"found": False})
        self.assertEqual(done["captures"]["inner"]["readings"]["margin"], 0)
        self.assertEqual(done["captures"]["outer"]["readings"]["margin"], -1)
        self.assertEqual(_balances(done)["ada.resource.oil"], 1)
        self.assertEqual(_balances(done)["ada.resource.spark"], 1)
        self.assertEqual(_balances(done)["ada.track.light"], 2)
        self.assertEqual(_balances(done)["ada.track.tide"], 1)
        self.assertEqual(_balances(done)["table.resource.mark"], 7)
        self.assertEqual(_balances(done)["bo.resource.oil"], 2)
        self.assertEqual(done["state"]["conditions"]["ada.condition.wet"], 1)
        self.assertNotIn("ada.condition.wet", expired["state"]["conditions"])
        self.assertEqual(_balances(expired)["ada.resource.spark"], 1)
        self.assertEqual(_balances(expired)["ada.track.tide"], 1)
        self.assertEqual(_balances(expired)["table.resource.mark"], 7)

        cancelled = _rehearse(rules, [
            {
                "kind": "play", "seat": "ada.seat.player", "action": "ada.action.search",
                "positions": [4, 4],
            },
            {"kind": "cancel", "seat": "ada.seat.player", "ticket": 1},
        ])
        self.assertEqual(cancelled["receipts"][1]["reason"], "Cancelled")
        self.assertIsNone(cancelled["receipts"][1].get("pending"))
        self.assertEqual(_balances(cancelled["receipts"][1])["ada.resource.oil"], 2)
        self.assertEqual(_balances(cancelled["receipts"][1])["ada.resource.spark"], 0)
        self.assertEqual(_balances(cancelled["receipts"][1])["ada.track.tide"], 0)
        self.assertNotIn("ada.condition.wet", cancelled["receipts"][1]["state"]["conditions"])

        from dmcore.core_bridge import python_gameplay_disabled

        with python_gameplay_disabled():
            paused = _play(_session(doc), "search")
            self.assertEqual(paused["status"], "waiting_reaction")
            self.assertEqual(paused["waiting"]["window"], "before")
            self.assertEqual(paused["waiting"]["procedure"], "steady")
            self.assertEqual(_cell(paused, "ada", "oil"), _balances(opening)["ada.resource.oil"])
            self.assertEqual(_cell(paused, "ada", "spark"), 0)
            self.assertEqual(_cell(paused, "track", "light"), 1)
            self.assertEqual(_cell(paused, "track", "tide"), 0)
            self.assertEqual(_cell(paused, "shared", "mark"), 7)
            self.assertEqual(_wet(paused), [])
            held = copy.deepcopy(paused["session"])
            with self.assertRaises(ProcedureError) as wrong:
                _answer(paused["session"], {"option": "play"}, actor="bo")
            self.assertEqual(str(wrong.exception), "Wrong seat")
            self.assertEqual(paused["session"], held)

            interrupted = _answer(paused["session"], {"option": "play"})
            self.assertEqual(interrupted["status"], "waiting_reaction")
            self.assertEqual(interrupted["waiting"]["procedure"], "brace")
            self.assertEqual(interrupted["waiting"].get("window"), None)
            self.assertEqual(_cell(interrupted, "ada", "oil"), 2)
            self.assertEqual(_cell(interrupted, "ada", "spark"), 0)
            self.assertEqual(_cell(interrupted, "track", "tide"), 0)

            finished = _answer(interrupted["session"], {"reaction": "brace"})
            self.assertEqual(finished["status"], "completed")
            self.assertEqual(finished["outputs"], done["outputs"])
            self.assertEqual(finished["captures"]["glance"]["readings"]["margin"], 0)
            self.assertEqual(finished["captures"]["search"]["readings"]["margin"], -1)
            self.assertEqual(
                finished["captures"]["glance"]["readings"]["margin"],
                done["captures"]["inner"]["readings"]["margin"],
            )
            self.assertEqual(
                finished["captures"]["search"]["readings"]["margin"],
                done["captures"]["outer"]["readings"]["margin"],
            )
            self.assertEqual(_cell(finished, "ada", "oil"), _balances(done)["ada.resource.oil"])
            self.assertEqual(_cell(finished, "ada", "spark"), _balances(done)["ada.resource.spark"])
            self.assertEqual(_cell(finished, "track", "light"), _balances(done)["ada.track.light"])
            self.assertEqual(_cell(finished, "track", "tide"), _balances(done)["ada.track.tide"])
            self.assertEqual(_cell(finished, "shared", "mark"), _balances(done)["table.resource.mark"])
            self.assertEqual(_wet(finished), ["wet"])

            later = _end_turn(finished["session"])
            self.assertEqual(_wet(later), [])
            self.assertEqual(_cell(later, "ada", "oil"), _balances(expired)["ada.resource.oil"])
            self.assertEqual(_cell(later, "ada", "spark"), _balances(expired)["ada.resource.spark"])
            self.assertEqual(_cell(later, "track", "light"), _balances(expired)["ada.track.light"])
            self.assertEqual(_cell(later, "track", "tide"), _balances(expired)["ada.track.tide"])
            self.assertEqual(_cell(later, "shared", "mark"), 7)
            live_offers = _blocked_map(doc, later["values"])
            rehearsed_offers = _blocked_map(doc, _values_from_rehearsal(_balances(expired)))
            self.assertEqual(live_offers, rehearsed_offers)
            self.assertEqual(live_offers["note"], "")
            self.assertEqual(live_offers["search"], "")
            self.assertEqual(live_offers["sealed"], "Requirement not met")
            self.assertEqual(live_offers["end-turn"], "")

            abandoned = _cancel(paused["session"])
            self.assertEqual(abandoned["status"], "cancelled")
            self.assertEqual(abandoned["reason"], "Cancelled")
            self.assertIsNone(abandoned["waiting"])
            self.assertEqual(_cell(abandoned, "ada", "oil"), 2)
            self.assertEqual(_cell(abandoned, "ada", "spark"), 0)
            self.assertEqual(_cell(abandoned, "track", "light"), 1)
            self.assertEqual(_cell(abandoned, "track", "tide"), 0)
            self.assertEqual(_wet(abandoned), [])
            self.assertEqual(abandoned["outputs"], {})

    def test_a_refused_guard_leaves_state_and_keeps_an_unrelated_offer(self):
        """P1A-11 negative control. Sealed is refused in rehearsal and live play.

        Note stays available. Oil, spark, the tide, and the shared mark stay
        where they started.
        """
        from dmcore.core_bridge import python_gameplay_disabled, rust_available

        if not rust_available():
            self.skipTest("the Rust core is not installed")
        rules = _rules()
        refused = _rehearse(rules, [{
            "kind": "play", "seat": "ada.seat.player", "action": "ada.action.sealed",
        }])["receipts"][0]
        self.assertFalse(refused["accepted"])
        self.assertEqual(refused["reason"], "Requirement not met")
        self.assertEqual(_balances(refused)["ada.resource.oil"], 2)
        self.assertEqual(_balances(refused)["ada.resource.spark"], 0)
        self.assertEqual(_balances(refused)["ada.track.tide"], 0)
        self.assertEqual(_balances(refused)["ada.track.light"], 1)
        self.assertEqual(_balances(refused)["table.resource.mark"], 7)
        self.assertEqual(_balances(refused)["bo.resource.oil"], 2)
        self.assertEqual(refused["outputs"], {})

        doc = _live_document()
        with python_gameplay_disabled():
            before = _blocked_map(doc, _values_from_rehearsal(_balances(refused)))
            played = _play(_session(doc), "sealed")
            self.assertEqual(played["status"], "refused")
            self.assertEqual(_cell(played, "ada", "oil"), _balances(refused)["ada.resource.oil"])
            self.assertEqual(_cell(played, "ada", "spark"), 0)
            self.assertEqual(_cell(played, "track", "light"), 1)
            self.assertEqual(_cell(played, "track", "tide"), 0)
            self.assertEqual(_cell(played, "shared", "mark"), 7)
            self.assertEqual(_wet(played), [])
            self.assertEqual(played["outputs"], {})
            after = _blocked_map(doc, played["values"])
            self.assertEqual(after["sealed"], "Requirement not met")
            self.assertEqual(after["note"], "")
            self.assertEqual(after["search"], "")
            self.assertEqual(after["note"], before["note"])
            self.assertEqual(after["sealed"], before["sealed"])
            self.assertEqual(after["search"], before["search"])

    def test_compile_evaluate_execute_project_and_replay_stay_separate(self):
        """Requirement 25. Compiler, evaluator, executor, projection, and replay are separate calls.

        Compiling the scenario does not play it. Evaluating the sealed guard
        does not project offers or write a log. Executing writes the command
        log. Offers are read from the resulting state. Replay reads that log
        and does not take a state the test assembled. A Search, its timing
        window, and Brace are replayed in that order from the opening session.
        A changed Brace event is a divergence.
        """
        from dmcore import core_bridge

        if not core_bridge.rust_available():
            self.skipTest("the Rust core is not installed")

        rules = _rules()
        report = core_bridge.compile_authoring(rules)
        self.assertEqual(report["diagnostics"], [])
        self.assertIn("ada.procedure.sealed", report["index"])
        self.assertIn("ada.procedure.glance", report["index"])
        self.assertNotIn("receipts", report)
        self.assertNotIn("status", report)
        self.assertNotIn("command_log", report)
        self.assertIsInstance(report["plan"], dict)

        doc = _live_document()
        session = _session(doc)
        guard = core_bridge.evaluate(session, "sealed", "ada")
        self.assertFalse(guard["ok"])
        self.assertEqual(guard["reason"], "unavailable")
        self.assertNotIn("command_log", guard)
        self.assertNotIn("receipts", guard)
        self.assertNotIn("actions", guard)
        self.assertNotIn("status", guard)

        played = core_bridge.apply_command(core_bridge.RUST, session, {
            "schema": 1,
            "id": "sealed-1",
            "type": "play",
            "procedure": "sealed",
            "actor": "ada",
            "inputs": {},
        })
        self.assertEqual(played["status"], "refused")
        self.assertNotIn("divergences", played)
        self.assertNotIn("actions", played)
        self.assertEqual(_cell(played, "ada", "oil"), 2)
        self.assertIn("sealed-1", played["command_log"])
        self.assertEqual(played["command_log"]["sealed-1"]["status"], "refused")

        projected = _blocked_map(doc, played["values"])
        self.assertEqual(projected["sealed"], "Requirement not met")
        self.assertEqual(projected["note"], "")
        self.assertNotIn("status", projected)

        close = core_bridge.replay_logged(session, played["command_log"])
        self.assertTrue(close["ok"], close)
        self.assertEqual(close["divergences"], [])

        search = core_bridge.apply_command(core_bridge.RUST, session, {
            "schema": 1,
            "id": "search-1",
            "type": "play",
            "procedure": "search",
            "actor": "ada",
            "inputs": {},
        })
        self.assertEqual(search["status"], "waiting_reaction")
        window_session = copy.deepcopy(search["session"])
        window_session["command_log"] = search["command_log"]
        window = core_bridge.apply_command(core_bridge.RUST, window_session, {
            "schema": 1,
            "id": "window-1",
            "type": "answer",
            "actor": "ada",
            "choice": {"option": "play", "actor": "ada"},
        })
        self.assertEqual(window["status"], "waiting_reaction")
        self.assertEqual(window["waiting"]["procedure"], "brace")
        brace_session = copy.deepcopy(window["session"])
        brace_session["command_log"] = window["command_log"]
        brace = core_bridge.apply_command(core_bridge.RUST, brace_session, {
            "schema": 1,
            "id": "brace-1",
            "type": "answer",
            "actor": "ada",
            "choice": {"reaction": "brace", "actor": "ada"},
        })
        self.assertEqual(brace["status"], "completed")
        chain = core_bridge.replay_logged(session, brace["command_log"])
        self.assertTrue(chain["ok"], chain)
        self.assertEqual(chain["divergences"], [])
        tampered = copy.deepcopy(brace["command_log"])
        tampered["brace-1"]["events"].append({"id": "invented"})
        caught = core_bridge.replay_logged(session, tampered)
        self.assertFalse(caught["ok"])
        self.assertIn(
            {"id": "brace-1", "note": "events diverged"},
            caught["divergences"],
        )

        from dmcore.procedure_play import _keep_command_log

        kept_state = {}
        _keep_command_log(kept_state, session, brace)
        kept = kept_state["command_log"]
        self.assertEqual(kept["search-1"]["seq"], 1)
        self.assertEqual(kept["window-1"]["seq"], 2)
        self.assertEqual(kept["brace-1"]["seq"], 3)
        self.assertEqual(kept["search-1"]["request"]["procedure"], "search")
        self.assertIn("request", kept["brace-1"])
        stored = core_bridge.replay_logged(session, kept)
        self.assertTrue(stored["ok"], stored)
        self.assertEqual(stored["divergences"], [])

    def test_this_path_reads_the_rust_index_availability_and_status(self):
        """Requirement 29. This command path reads Rust for the index, the offer, and the status.

        The seated answer is not filtered by the Python reaction check. A
        second Python availability or status calculation is not on this path.
        A rust-pinned host command is ``apply_command``.
        """
        from dmcore import core_bridge

        if not core_bridge.rust_available():
            self.skipTest("the Rust core is not installed")
        rules = _rules()

        def _python_availability(*_args, **_kwargs):
            raise AssertionError("Python recomputed availability for this path")

        with core_bridge.python_gameplay_disabled():
            report = core_bridge.compile_authoring(rules)
            self.assertIn("/rules/procedures", report["index"]["ada.procedure.search"])
            self.assertIn("/rules/procedures", report["index"]["ada.procedure.sealed"])
            doc = _live_document()
            refused = _play(_session(doc), "sealed")
            self.assertEqual(refused["status"], "refused")
            self.assertEqual(_cell(refused, "ada", "oil"), 2)
            projected = _blocked_map(doc, refused["values"])
            self.assertEqual(projected["sealed"], "Requirement not met")
            self.assertEqual(projected["note"], "")

            with patch("dmcore.procedure_play._blocked", _python_availability), patch(
                "dmcore.procedure_play._reaction_choice", _python_availability,
            ):
                self._play_the_window_through_the_seat(doc)
            self._host_command_is_apply_command()

    def _play_the_window_through_the_seat(self, doc):
        from dmcore import systems
        from dmcore.dice import Roller
        from dmcore.engine import Engine
        from dmcore.scenario import Scenario
        from dmcore.session import execute_action
        from dmcore.state import StateStore

        overlay = tempfile.TemporaryDirectory()
        self.addCleanup(overlay.cleanup)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)

        with patch.object(systems, "OVERLAY_DIR", Path(overlay.name)):
            systems.save_profile({
                "id": "command-path", "name": "Command path", "family": "blank",
                "procedures": doc, "procedures_intent": "replace",
            })
            body = {
                "id": "command-path-table", "title": "Room", "ruleset": "command-path",
                "starting_location": "hall",
                "locations": [{"id": "hall", "name": "Hall"}],
                "party": [{"id": "ada", "name": "Ada", "hp": 10}],
                "facts": [],
            }
            store = StateStore(str(Path(folder.name) / "camp.sqlite"), enable_mirror=False)
            try:
                scenario = Scenario.from_dict(body)
                built = scenario.build_campaign("command-path-table", seed=1)
                built.seed = 1
                built.deterministic = True
                built.play_source = "human"
                built.scenario_revision = store.upsert_scenario_version(
                    "command-path-table", body, source="play",
                )
                store.create_campaign(built)
                engine = Engine(built, store=store, roller=Roller(seed=1))
                engine.roller = Mock()
                engine.roller.roll.return_value.total = 4
                started = execute_action({
                    "type": "kernel_action", "actor": "ada", "action": "search",
                }, engine)
                self.assertEqual(started["outcome"]["id"], "waiting")
                answered = execute_action({
                    "type": "kernel_action", "actor": "ada", "action": "play",
                }, engine)
                self.assertEqual(answered["outcome"]["id"], "waiting")
                self.assertEqual(engine.campaign.procedure_state["pending"]["actor"], "ada")
            finally:
                store.close()

    def _host_command_is_apply_command(self):
        from dmcore.contract import publish
        from dmcore.examples import restore_document
        from dmcore.runtime import Archive, Host

        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        host = Host(
            Archive(str(Path(directory.name) / "host.sqlite")),
            publish(restore_document(), ruleset_id="tidal"),
            campaign_id="listening",
        )

        def _runner(*_args, **_kwargs):
            raise AssertionError("the host started through the procedure runner")

        with patch("dmcore.core_bridge.start_runner", _runner), patch(
            "dmcore.core_bridge.run", _runner,
        ):
            opened = host.command({
                "command_id": "open",
                "kind": "start",
                "procedure": "restore",
                "seat": "mara",
                "inputs": {"attention": 2, "noise": 6, "symbols": 1, "tokens": 0},
            })
        self.assertEqual(opened["status"], "waiting_choice")
