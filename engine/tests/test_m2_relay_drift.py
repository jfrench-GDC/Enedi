"""Recount shared Relay Compact drift from the live Frame. No die.

The catalog overlay decision is recorded here before a procedures campaign
plays it. engines.quorum.recount_drift counts ungrounded warrants and adds 2
when peeked. The seated route writes that live total onto shared drift.
Relay Compact stays declarative quorum_v1.
"""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, kernels, procedures, systems
from dmcore.blank_play import NATIVE_STILL, relay_drift_document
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

UNGROUNDED = 1
PEEKED = 0
PEEKED_ON = 1
MAX_DRIFT = 3
ZERO_MAX = 0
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
        "objectives": [{"name": "Hold the Frame"}],
        "facts": [{"id": SEED, "text": "Relay online"}],
        "party": _party(),
        "quorum": {
            "ticks": 4,
            "max_drift": MAX_DRIFT,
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


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "drift")


class PythonRelayDrift(unittest.TestCase):
    def test_relay_compact_stays_declarative_quorum_v1(self):
        runtime = systems.resolve_runtime("relay-compact")
        self.assertEqual(runtime["kind"], "declarative")
        self.assertEqual(runtime["spec"]["host"], kernels.PROTOCOL_HOST)
        self.assertIn(
            "new Quorum and Relay Compact campaigns recount Frame drift in Rust",
            NATIVE_STILL,
        )

    def test_catalog_recount_counts_ungrounded_warrants(self):
        engine = _engine()
        engine.quorum_move("ada", "propose", text="Loose rumour", cites=[], gap=True)
        closed = engine.quorum_move("bo", "pass")
        self.assertTrue(closed.get("pulse_closed"))
        self.assertEqual(
            engines.quorum.recount_drift([{"cites": [], "gap": False}]),
            1,
        )
        self.assertEqual(
            engines.quorum.recount_drift(
                [{"cites": [], "gap": False}], peeked=True,
            ),
            3,
        )

    def test_the_procedure_writes_live_ungrounded_onto_shared_drift(self):
        doc = relay_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT,
        )
        self.assertEqual(doc["revision"], "m2-relay-drift")
        self.assertEqual(procedures.diagnose(doc), [])
        refused = run(
            relay_drift_document(
                ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=ZERO_MAX,
            ),
            "drift", {}, actor="ada",
        )
        self.assertEqual(refused["status"], "refused")
        runner = Runner(relay_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT,
        ))
        marked = runner.start("drift", {}, actor="ada")
        self.assertEqual(marked["status"], "completed")
        self.assertEqual(marked["values"]['["shared", "drift"]'], UNGROUNDED)
        self.assertEqual(_kept(marked, "drift_mark"), 1)
        lost = run(
            relay_drift_document(
                ungrounded=UNGROUNDED, peeked=PEEKED_ON, max_drift=MAX_DRIFT,
            ),
            "drift", {}, actor="ada",
        )
        self.assertEqual(lost["values"]['["shared", "drift"]'], UNGROUNDED + 2)
        self.assertEqual(_kept(lost, "failed"), 1)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustRelayDrift(unittest.TestCase):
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

    def _open(self, campaign, *, ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT):
        doc = relay_drift_document(
            ungrounded=ungrounded, peeked=peeked, max_drift=max_drift,
        )
        systems.save_profile({
            "id": "relay-drift", "name": "Drift", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Beacon", "ruleset": "relay-drift",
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

    def test_the_compiler_sets_drift_from_the_live_frame(self):
        doc = relay_drift_document()
        profile = {
            "id": "relay-drift", "name": "Drift", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["steps"][0]["set"], {
            "ref": "zone.frame", "reading": "ungrounded",
        })
        both = relay_drift_document()
        both["procedures"][0]["steps"] = [{
            "op": "adjust", "resource": "drift",
            "set": {"ref": "zone.frame", "reading": "ungrounded"},
            "amount": {"lit": 1},
        }]
        profile["procedures"] = both
        with self.assertRaises(ProcedureError) as refused:
            core_bridge.import_checks(profile)
        self.assertIn("set or amount", str(refused.exception).lower())

    def test_a_new_campaign_marks_shared_drift(self):
        engine = self._open("relay-drift-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertFalse(_offer(engine, "ada")["blocked"])
                marked = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "drift",
                     "command_id": "drift-ada-ok"},
                    engine,
                )
                self.assertEqual(marked["outcome"]["id"], "resolved")
                self.assertEqual(_current(engine, "ada", "drift"), UNGROUNDED)
                self.assertEqual(_current(engine, "bo", "drift"), UNGROUNDED)
                self.assertEqual(_current(engine, "ada", "drift_mark"), 1)
                self.assertEqual(_current(engine, "bo", "drift_mark"), 0)
                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(_current(restored, "ada", "drift"), UNGROUNDED)
        self.assertEqual(_current(restored, "bo", "drift"), UNGROUNDED)

    def test_a_zero_max_campaign_refuses_before_the_write(self):
        engine = self._open("relay-drift-empty", max_drift=ZERO_MAX)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as empty:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "drift",
                         "command_id": "drift-empty"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(empty.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_current(engine, "ada", "drift"), 0)

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("relay-drift-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([])
        marked = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "drift"},
            engine,
        )
        self.assertEqual(marked["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "drift"), UNGROUNDED)
        self.assertEqual(_current(engine, "bo", "drift"), UNGROUNDED)
