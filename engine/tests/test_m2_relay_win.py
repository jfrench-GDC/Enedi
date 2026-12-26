"""Lock the Relay Compact Frame when live seals and drift clear the win. No die.

The catalog overlay decision is recorded here before a procedures campaign
plays it. A seated lock requires this seat's seal to match the live digest,
shared matching seals to meet the authored party size, shared drift under
max, and a grounded Frame. Relay Compact stays declarative quorum_v1.
"""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, kernels, procedures, systems
from dmcore.blank_play import NATIVE_STILL, relay_win_document
from dmcore.contract import compile_profile
from dmcore.dice import roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import Runner, run
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

MAX_DRIFT = 3
DIGEST = procedures._digest_of(relay_win_document(), ["carrier"])
ADA_ROLE = "composer"
BO_ROLE = "scout"
SEED = "relay.status"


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
        "id": "t", "ruleset": "relay-compact", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Lock the Frame"}],
        "facts": [{"id": SEED, "text": "Relay online"}],
        "party": _party(),
        "quorum": {
            "ticks": 4,
            "ledger": [{"id": SEED, "text": "Relay online"}],
        },
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller([])
    return engine


def _kept(result, resource, actor="ada"):
    return result["values"][json.dumps([actor, resource])]


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor, action="lock"):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


class PythonRelayWin(unittest.TestCase):
    def test_relay_compact_stays_declarative_quorum_v1(self):
        runtime = systems.resolve_runtime("relay-compact")
        self.assertEqual(runtime["kind"], "declarative")
        self.assertEqual(runtime["spec"]["host"], kernels.PROTOCOL_HOST)
        self.assertIn(
            "new Quorum and Relay Compact campaigns lock a Frame through pulse close in Rust",
            NATIVE_STILL,
        )

    def test_catalog_pulse_close_locks_when_every_seat_seals(self):
        engine = _engine()
        engine.quorum_move("ada", "propose", text="Relay holds", cites=[SEED])
        engine.quorum_move("bo", "pass")
        engine.quorum_move("ada", "seal")
        locked = engine.quorum_move("bo", "seal")
        self.assertTrue(locked.get("locked"))
        self.assertEqual(engine.campaign.status, "won")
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

    def test_the_procedure_locks_after_both_seats_seal(self):
        doc = relay_win_document()
        self.assertEqual(doc["revision"], "m2-relay-win")
        self.assertEqual(procedures.diagnose(doc), [])
        empty = run(relay_win_document(), "lock", {}, actor="ada")
        self.assertEqual(empty["status"], "refused")
        runner = Runner(relay_win_document())
        self.assertEqual(runner.start("seal", {}, actor="ada")["status"], "completed")
        self.assertEqual(runner.start("lock", {}, actor="ada")["status"], "refused")
        self.assertEqual(runner.start("seal", {}, actor="bo")["status"], "completed")
        locked = runner.start("lock", {}, actor="ada")
        self.assertEqual(locked["status"], "completed")
        self.assertEqual(_kept(locked, "locked"), 1)
        self.assertEqual(_kept(locked, "won"), 1)
        self.assertEqual(_kept(locked, "sealed"), DIGEST)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustRelayWin(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        catalog = Path(__file__).resolve().parents[1] / "rulesets" / "relay-compact.json"
        root.joinpath("relay-compact.json").write_text(
            catalog.read_text(encoding="utf-8"), encoding="utf-8",
        )
        overlay = patch.object(systems, "OVERLAY_DIR", root)
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, **doc_kwargs):
        doc = relay_win_document(**doc_kwargs)
        systems.save_profile({
            "id": "relay-win", "name": "Lock", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Beacon", "ruleset": "relay-win",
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

    def test_the_compiler_locks_from_live_seal_guards(self):
        doc = relay_win_document()
        profile = {
            "id": "relay-win", "name": "Lock", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "lock"
        )
        self.assertEqual(stored["available"]["all"][1]["of"][1], {
            "ref": "zone.frame", "reading": "digest",
        })

    def test_a_new_campaign_locks_after_both_seats_seal(self):
        engine = self._open("relay-win-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as early:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "lock",
                         "command_id": "lock-early"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(early.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "seal",
                     "command_id": "seal-ada"},
                    engine,
                )
                execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "seal",
                     "command_id": "seal-bo"},
                    engine,
                )
                locked = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "lock",
                     "command_id": "lock-ada-ok"},
                    engine,
                )
                self.assertEqual(locked["outcome"]["id"], "resolved")
                self.assertEqual(_current(engine, "ada", "locked"), 1)
                self.assertEqual(_current(engine, "ada", "won"), 1)
                self.assertEqual(_current(engine, "bo", "locked"), 0)
                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(_current(restored, "ada", "locked"), 1)
        self.assertEqual(_current(restored, "bo", "locked"), 0)

    def test_high_drift_refuses_before_the_write(self):
        engine = self._open(
            "relay-win-drift",
            sealed=DIGEST, matching_seals=2, peeked=1, max_drift=2,
        )
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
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

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("relay-win-python", sealed=DIGEST, matching_seals=2)
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([])
        locked = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "lock"},
            engine,
        )
        self.assertEqual(locked["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "locked"), 1)
        self.assertEqual(_current(engine, "bo", "locked"), 0)
