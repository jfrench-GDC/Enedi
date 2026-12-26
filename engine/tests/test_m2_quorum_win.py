"""Lock the Frame when live seals and drift clear the authored win. No die.

The catalog decision is recorded here before a procedures campaign plays it.
engines.quorum.win_predicate is true when seals meet the protocol for the
current frame_digest and false when drift is at or over max. A seated lock
requires this seat's seal to match the live digest, shared matching seals to
meet the authored party size, shared drift under max_drift, and a grounded
Frame. Catalog pulse close still decides a builtin campaign. Retrieve, seal,
and drift stay on their own ownership rows.
"""

import copy
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, quorum_win_document
from dmcore.contract import compile_profile
from dmcore.dice import roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import ProcedureError, Runner, run
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

MAX_DRIFT = 3
DIGEST = procedures._digest_of(quorum_win_document(), ["carrier"])
ADA_ROLE = "composer"
BO_ROLE = "scout"
SEED = "seed-carrier"


def _party(*, ada_role=ADA_ROLE, bo_role=BO_ROLE):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "role": ada_role, "attention": 5, "abilities": {"STR": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "max_hp": 11,
            "role": bo_role, "attention": 5, "abilities": {"STR": 2},
        },
    ]


def _engine():
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "quorum", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Lock the Frame"}],
        "facts": [{"id": SEED, "text": "Carrier locked"}],
        "party": _party(),
        "quorum": {
            "ticks": 4,
            "ledger": [{"id": SEED, "text": "Carrier locked"}],
        },
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller([])
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "role": data.get("role"),
        "attention": data.get("attention"),
        "modifiers": copy.deepcopy(data.get("modifiers")),
        "conditions": list(data.get("conditions") or []),
        "inventory": list(entity.inventory),
    }


def _kept(result, resource, actor="ada"):
    values = result["values"]
    personal = json.dumps([actor, resource])
    if personal in values:
        return values[personal]
    return values[json.dumps(["shared", resource])]


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "lock")


class PythonQuorumWin(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_quorum_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("quorum"), {"kind": "builtin"})
        self.assertIn("catalog quorum resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still retrieves against opacity from the catalog",
            NATIVE_STILL,
        )
        self.assertIn(
            "new Quorum and Relay Compact campaigns pin Frame play to Rust",
            NATIVE_STILL,
        )
        self.assertIn(
            "new Quorum and Relay Compact campaigns lock a Frame through pulse close in Rust",
            NATIVE_STILL,
        )

    def test_win_predicate_true_when_seals_ok_false_when_drift_high(self):
        party = ["ada", "bo"]
        state = engines.quorum.empty_state(ticks=3, max_drift=MAX_DRIFT)
        state["frame"] = [{"id": "w", "text": "ok", "cites": [SEED], "gap": False}]
        digest = engines.quorum.frame_digest(state["frame"])
        state["seals"] = {"ada": digest, "bo": digest}
        self.assertTrue(engines.quorum.win_predicate(state, party))

        state["drift"] = MAX_DRIFT
        self.assertFalse(engines.quorum.win_predicate(state, party))
        state["drift"] = 0
        self.assertTrue(engines.quorum.win_predicate(state, party))
        self.assertFalse(engines.quorum.win_predicate({}, party))

    def test_pulse_close_locks_when_every_seat_seals(self):
        engine = _engine()
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        engine.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
        closed = engine.quorum_move("bo", "pass")
        self.assertTrue(closed.get("pulse_closed"))
        digest = closed["digest"]
        self.assertTrue(isinstance(digest, str) and digest)

        engine.quorum_move("ada", "seal")
        locked = engine.quorum_move("bo", "seal")
        self.assertTrue(locked.get("locked"))
        self.assertTrue(
            engines.quorum.win_predicate(
                {
                    "ticks": 3,
                    "max_drift": MAX_DRIFT,
                    "drift": 0,
                    "frame": engine._quorum_state()["frame"],
                    "seals": locked["seals"],
                },
                ["ada", "bo"],
            ),
        )
        self.assertEqual(engine.campaign.status, "won")
        self.assertGreaterEqual(len(engine.campaign.event_log), events + 4)
        self.assertEqual(_sheet(engine, "ada")["role"], ADA_ROLE)
        self.assertEqual(_sheet(engine, "bo")["role"], BO_ROLE)
        self.assertEqual(ada["hp"], engine._resolve("ada").hp)
        self.assertEqual(bo["hp"], engine._resolve("bo").hp)
        self.assertEqual(
            engines.quorum.recount_drift([{"cites": [], "gap": False}]),
            1,
        )

    def test_the_procedure_locks_without_a_die(self):
        doc = quorum_win_document()
        self.assertEqual(procedures.diagnose(doc), [])
        lock = next(row for row in doc["procedures"] if row["id"] == "lock")
        self.assertNotIn("roll", [step["op"] for step in lock["steps"]])
        self.assertEqual(lock["steps"][0], {
            "op": "adjust", "resource": "locked", "amount": {"lit": 1},
        })
        self.assertEqual(lock["steps"][1], {
            "op": "adjust", "resource": "won", "amount": {"lit": 1},
        })
        self.assertEqual(lock["steps"][2], {
            "op": "adjust", "resource": "drift",
            "set": {"ref": "zone.frame", "reading": "ungrounded"},
        })
        self.assertEqual(lock["available"]["all"][1], {
            "calc": "eq",
            "of": [
                {"ref": "resource.sealed"},
                {"ref": "zone.frame", "reading": "digest"},
            ],
        })
        self.assertEqual(lock["available"]["all"][2], {
            "calc": "gte",
            "of": [
                {"ref": "resource.matching_seals"},
                {"ref": "value.min_seals"},
            ],
        })
        self.assertEqual(lock["available"], {"all": [
            {"calc": "gte", "of": [{"ref": "resource.sealed"}, {"lit": 1}]},
            {"calc": "eq", "of": [
                {"ref": "resource.sealed"},
                {"ref": "zone.frame", "reading": "digest"},
            ]},
            {"calc": "gte", "of": [
                {"ref": "resource.matching_seals"},
                {"ref": "value.min_seals"},
            ]},
            {"calc": "gte", "of": [
                {"ref": "resource.sealed", "reading": "matching",
                 "at": {"ref": "zone.frame", "reading": "digest"}},
                {"ref": "value.min_seals"},
            ]},
            {"calc": "lt", "of": [
                {"ref": "value.peek_drift"},
                {"ref": "value.max_drift"},
            ]},
            {"calc": "eq", "of": [
                {"ref": "zone.frame", "reading": "ungrounded"}, {"lit": 0},
            ]},
            {"calc": "eq", "of": [{"ref": "resource.locked"}, {"lit": 0}]},
        ]})
        profile = {
            "id": "quorum-win", "name": "Lock", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "lock"
        )
        self.assertEqual(stored["steps"][0]["amount"], {"lit": 1})
        self.assertEqual(stored["steps"][1]["amount"], {"lit": 1})
        self.assertEqual(stored["steps"][2]["set"], {
            "ref": "zone.frame", "reading": "ungrounded",
        })

    def test_empty_seal_high_drift_and_already_locked_are_refused(self):
        empty = run(
            quorum_win_document(), "lock", {},
            actor="ada",
        )
        self.assertEqual(empty["status"], "refused")
        self.assertEqual(empty.get("reason"), "unavailable")

        high = run(
            quorum_win_document(
                sealed=DIGEST, matching_seals=2, peeked=1, max_drift=2,
            ),
            "lock", {},
            actor="ada",
        )
        self.assertEqual(high["status"], "refused")
        self.assertEqual(high.get("reason"), "unavailable")

        peer_runner = Runner(quorum_win_document())
        self.assertEqual(peer_runner.start("seal", {}, actor="ada")["status"], "completed")
        peer = peer_runner.start("lock", {}, actor="ada")
        self.assertEqual(peer["status"], "refused")
        self.assertEqual(peer.get("reason"), "unavailable")

        runner = Runner(quorum_win_document())
        self.assertEqual(runner.start("seal", {}, actor="ada")["status"], "completed")
        self.assertEqual(runner.start("lock", {}, actor="ada")["status"], "refused")
        self.assertEqual(runner.start("seal", {}, actor="bo")["status"], "completed")
        locked = runner.start("lock", {}, actor="ada")
        self.assertEqual(locked["status"], "completed")
        self.assertEqual(_kept(locked, "locked"), 1)
        self.assertEqual(_kept(locked, "won"), 1)
        self.assertEqual(_kept(locked, "sealed"), DIGEST)
        self.assertEqual(locked["values"]['["shared", "drift"]'], 0)
        self.assertEqual(_kept(locked, "drift"), 0)
        self.assertEqual(_kept(locked, "hp"), 10)

        again = runner.start("lock", {}, actor="ada")
        self.assertEqual(again["status"], "refused")
        self.assertEqual(again.get("reason"), "unavailable")
        self.assertEqual(runner.values[("ada", "locked")], 1)
        self.assertEqual(runner.values[("ada", "won")], 1)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustQuorumWin(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, **doc_kwargs):
        doc = quorum_win_document(**doc_kwargs)
        systems.save_profile({
            "id": "quorum-win", "name": "Lock", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Beacon", "ruleset": "quorum-win",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(),
        }
        built = Scenario.from_dict(scene).build_campaign(campaign, seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, scene, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=FakeRoller())

    def test_the_compiler_locks_from_sealed_and_drift_guards(self):
        doc = quorum_win_document()
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "quorum-win", "name": "Lock", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        lock = next(
            row for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "lock"
        )
        steps = lock["steps"]
        self.assertEqual(steps[0], {
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.locked",
                "delta": {"literal": 1},
            },
        })
        self.assertEqual(steps[1], {
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.won",
                "delta": {"literal": 1},
            },
        })
        self.assertEqual(steps[2], {
            "op": "effect",
            "effect": {
                "op": "assign",
                "account": "table.resource.drift",
                "value": {"read": "actor.zone.frame", "reading": "ungrounded"},
            },
        })
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["available"], {
            "kind": "all",
            "of": [
                {
                    "kind": "compare", "op": "gte",
                    "left": {"read": "actor.zone.frame", "reading": "digest"},
                    "right": {"literal": 1},
                },
                {
                    "kind": "compare", "op": "eq",
                    "left": {"read": "actor.resource.sealed"},
                    "right": {"literal": 0},
                },
            ],
        })
        self.assertEqual(lock["available"]["of"][1], {
            "kind": "compare", "op": "eq",
            "left": {"read": "actor.resource.sealed"},
            "right": {
                "read": "actor.zone.frame",
                "reading": "digest",
            },
        })
        self.assertEqual(lock["available"]["of"][2], {
            "kind": "compare", "op": "gte",
            "left": {"read": "table.resource.matching_seals"},
            "right": {"read": "settings.value.min_seals"},
        })
        self.assertEqual(lock["available"]["of"][3]["left"], {
            "read": "actor.resource.sealed",
            "reading": "matching",
            "at": {
                "ref": "zone.frame",
                "reading": "digest",
            },
        })
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "lock"
        )
        self.assertEqual(stored["steps"][0]["amount"], {"lit": 1})
        self.assertEqual(stored["steps"][2]["set"], {
            "ref": "zone.frame", "reading": "ungrounded",
        })
        both = quorum_win_document()
        next(row for row in both["procedures"] if row["id"] == "lock")["steps"] = [{
            "op": "adjust", "resource": "locked",
            "set": {"lit": 1}, "amount": {"lit": 1},
        }]
        profile["procedures"] = both
        with self.assertRaises(ProcedureError) as refused:
            core_bridge.import_checks(profile)
        self.assertIn("set or amount", str(refused.exception).lower())

    def test_a_new_campaign_locks_one_seat_and_leaves_the_other(self):
        engine = self._open("quorum-win-rust-sealed", sealed=DIGEST, matching_seals=2)
        offer = _offer(engine, "ada")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "sealed"), DIGEST)
        self.assertEqual(_current(engine, "bo", "sealed"), DIGEST)
        engine = self._open("quorum-win-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertEqual(offer["blocked"], "Requirement not met")
                self.assertEqual(_current(engine, "ada", "sealed"), 0)
                self.assertEqual(_current(engine, "bo", "sealed"), 0)
                self.assertEqual(_current(engine, "ada", "locked"), 0)
                self.assertEqual(_current(engine, "bo", "locked"), 0)
                self.assertEqual(_current(engine, "ada", "won"), 0)
                self.assertEqual(_current(engine, "bo", "won"), 0)
                self.assertEqual(_current(engine, "ada", "drift"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "seal",
                         "target": "ada", "command_id": "seal-ada-aimed"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "locked"), 0)
                self.assertEqual(_current(engine, "bo", "locked"), 0)

                self.assertEqual(
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "seal",
                         "command_id": "seal-ada"},
                        engine,
                    )["outcome"]["id"],
                    "resolved",
                )
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                self.assertEqual(
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "seal",
                         "command_id": "seal-bo"},
                        engine,
                    )["outcome"]["id"],
                    "resolved",
                )
                self.assertFalse(_offer(engine, "ada")["blocked"])

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed_lock:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "lock",
                         "target": "ada", "command_id": "lock-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed_lock.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                locked = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "lock",
                     "command_id": "lock-ada-ok"},
                    engine,
                )
                self.assertEqual(locked["outcome"]["id"], "resolved")
                self.assertIsNone(locked.get("roll"))
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "locked"), 1)
                self.assertEqual(_current(engine, "ada", "won"), 1)
                self.assertEqual(_current(engine, "ada", "sealed"), DIGEST)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "locked"), 0)
                self.assertEqual(_current(engine, "bo", "won"), 0)
                self.assertEqual(_current(engine, "bo", "sealed"), DIGEST)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                self.assertFalse(_offer(engine, "bo")["blocked"])

                other = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "lock",
                     "command_id": "lock-bo"},
                    engine,
                )
                self.assertEqual(other["outcome"]["id"], "resolved")
                self.assertEqual(_current(engine, "bo", "locked"), 1)
                self.assertEqual(_current(engine, "bo", "won"), 1)
                self.assertEqual(_current(engine, "ada", "locked"), 1)
                self.assertEqual(_current(engine, "ada", "won"), 1)
                self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
                self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "locked"), 1)
        self.assertEqual(_current(restored, "bo", "locked"), 1)
        self.assertEqual(_current(restored, "ada", "won"), 1)
        self.assertEqual(_current(restored, "bo", "won"), 1)
        self.assertEqual(systems.resolve_runtime("quorum"), {"kind": "builtin"})

    def test_an_empty_seal_campaign_refuses_before_the_write(self):
        engine = self._open("quorum-win-empty")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as empty:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "lock",
                         "command_id": "lock-empty"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(empty.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_current(engine, "ada", "locked"), 0)
                self.assertEqual(_current(engine, "ada", "won"), 0)
                self.assertEqual(_current(engine, "bo", "locked"), 0)

    def test_high_drift_refuses_before_the_write(self):
        engine = self._open(
            "quorum-win-drift",
            sealed=DIGEST, matching_seals=2, peeked=1, max_drift=2,
            drift=MAX_DRIFT,
        )
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as high:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "lock",
                         "command_id": "lock-drift"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(high.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_current(engine, "ada", "locked"), 0)
                self.assertEqual(_current(engine, "ada", "won"), 0)
                self.assertEqual(_current(engine, "ada", "drift"), MAX_DRIFT)

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open(
            "quorum-win-python", sealed=DIGEST, matching_seals=2,
        )
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "locked"), 0)
        locked = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "lock"},
            engine,
        )
        self.assertEqual(locked["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "locked"), 1)
        self.assertEqual(_current(engine, "ada", "won"), 1)
        self.assertEqual(_current(engine, "bo", "locked"), 0)
        self.assertEqual(_current(engine, "bo", "won"), 0)
        self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
        self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)
        self.assertEqual(systems.resolve_runtime("quorum"), {"kind": "builtin"})
