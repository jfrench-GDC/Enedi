"""Seal this Relay Compact seat to the live Frame digest. No die.

The catalog overlay decision is recorded here before a procedures campaign
plays it. Engine.quorum_move seal writes this seat's seal to
frame_digest(frame). A seated empty Frame is refused. Each seal writes the
live digest and raises the shared matching-seal count. Drift, win, and
retrieve stay on their own seated or catalog paths. Relay Compact stays
declarative quorum_v1.
"""

import copy
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, kernels, procedures, systems
from dmcore.blank_play import NATIVE_STILL, relay_seal_document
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

ADA_ROLE = "composer"
BO_ROLE = "scout"
SEED = "relay.status"
DIGEST = procedures._digest_of(relay_seal_document(), ["carrier"])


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
            "ledger": [{"id": SEED, "text": "Relay online"}],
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
    return result["values"][json.dumps([actor, resource])]


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "seal")


class PythonRelaySeal(unittest.TestCase):
    """The catalog overlay decision, recorded before the procedures route plays it."""

    def test_relay_compact_stays_declarative_quorum_v1(self):
        runtime = systems.resolve_runtime("relay-compact")
        self.assertEqual(runtime["kind"], "declarative")
        self.assertEqual(runtime["spec"]["host"], kernels.PROTOCOL_HOST)
        self.assertEqual(runtime["spec"]["protocol"]["id"], "quorum_v1")
        self.assertIn(
            "catalog relay-compact resolves as a declarative quorum_v1 overlay",
            NATIVE_STILL,
        )
        self.assertIn(
            "new Quorum and Relay Compact campaigns pin Frame play to Rust",
            NATIVE_STILL,
        )

    def test_seal_writes_this_seat_and_consensus_needs_every_seat(self):
        engine = _engine()
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        engine.quorum_move("ada", "propose", text="Relay holds", cites=[SEED])
        closed = engine.quorum_move("bo", "pass")
        self.assertTrue(closed.get("pulse_closed"))
        digest = closed["digest"]
        sealed = engine.quorum_move("ada", "seal")
        self.assertEqual(sealed["digest"], digest)
        self.assertEqual(sealed["seals"]["ada"], digest)
        self.assertNotIn("bo", sealed["seals"])
        self.assertEqual(_sheet(engine, "bo")["role"], bo["role"])
        locked = engine.quorum_move("bo", "seal")
        self.assertTrue(locked.get("locked"))
        self.assertEqual(engine.campaign.status, "won")
        self.assertEqual(ada["hp"], engine._resolve("ada").hp)

    def test_the_procedure_sets_sealed_from_the_live_digest(self):
        doc = relay_seal_document()
        self.assertEqual(doc["revision"], "m2-relay-seal")
        self.assertEqual(procedures.diagnose(doc), [])
        seal = next(row for row in doc["procedures"] if row["id"] == "seal")
        self.assertEqual(seal["steps"][0]["set"], {
            "ref": "zone.frame", "reading": "digest",
        })
        refused = run(relay_seal_document(empty=True), "seal", {}, actor="ada")
        self.assertEqual(refused["status"], "refused")
        runner = Runner(relay_seal_document())
        sealed = runner.start("seal", {}, actor="ada")
        self.assertEqual(sealed["status"], "completed")
        self.assertEqual(_kept(sealed, "sealed"), DIGEST)
        self.assertEqual(sealed["values"]['["shared", "matching_seals"]'], 1)
        other = runner.start("seal", {}, actor="bo")
        self.assertEqual(other["status"], "completed")
        self.assertEqual(_kept(other, "sealed", "bo"), DIGEST)
        self.assertEqual(other["values"]['["shared", "matching_seals"]'], 2)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustRelaySeal(unittest.TestCase):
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

    def _open(self, campaign, *, empty=False):
        doc = relay_seal_document(empty=empty)
        systems.save_profile({
            "id": "relay-seal", "name": "Seal", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Beacon", "ruleset": "relay-seal",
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

    def test_the_compiler_sets_sealed_from_the_digest(self):
        doc = relay_seal_document()
        profile = {
            "id": "relay-seal", "name": "Seal", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "seal"
        )
        self.assertEqual(steps[0]["effect"]["value"], {
            "read": "actor.zone.frame", "reading": "digest",
        })
        self.assertEqual(steps[2]["effect"]["value"], {
            "read": "actor.resource.sealed",
            "reading": "matching",
            "at": {"ref": "zone.frame", "reading": "digest"},
        })
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        both = relay_seal_document()
        both["procedures"][0]["steps"] = [{
            "op": "adjust", "resource": "sealed",
            "set": {"ref": "zone.frame", "reading": "digest"}, "amount": {"lit": 1},
        }]
        profile["procedures"] = both
        with self.assertRaises(ProcedureError) as refused:
            core_bridge.import_checks(profile)
        self.assertIn("set or amount", str(refused.exception).lower())

    def test_a_new_campaign_seals_one_seat_and_leaves_the_other(self):
        engine = self._open("relay-seal-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertFalse(_offer(engine, "ada")["blocked"])
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "seal",
                         "target": "ada", "command_id": "seal-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                sealed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "seal",
                     "command_id": "seal-ada-ok"},
                    engine,
                )
                self.assertEqual(sealed["outcome"]["id"], "resolved")
                self.assertEqual(_current(engine, "ada", "sealed"), DIGEST)
                self.assertEqual(_current(engine, "bo", "sealed"), 0)
                self.assertEqual(_current(engine, "ada", "matching_seals"), 1)
                self.assertFalse(_offer(engine, "bo")["blocked"])
                other = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "seal",
                     "command_id": "seal-bo"},
                    engine,
                )
                self.assertEqual(other["outcome"]["id"], "resolved")
                self.assertEqual(_current(engine, "bo", "sealed"), DIGEST)
                self.assertEqual(_current(engine, "ada", "matching_seals"), 2)
                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(_current(restored, "ada", "sealed"), DIGEST)
        self.assertEqual(_current(restored, "bo", "sealed"), DIGEST)
        runtime = systems.resolve_runtime("relay-compact")
        self.assertEqual(runtime["kind"], "declarative")

    def test_an_empty_digest_campaign_refuses_before_the_write(self):
        engine = self._open("relay-seal-empty", empty=True)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as empty:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "seal",
                         "command_id": "seal-empty"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(empty.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_current(engine, "ada", "sealed"), 0)

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("relay-seal-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        sealed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "seal"},
            engine,
        )
        self.assertEqual(sealed["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "sealed"), DIGEST)
        self.assertEqual(_current(engine, "bo", "sealed"), 0)
