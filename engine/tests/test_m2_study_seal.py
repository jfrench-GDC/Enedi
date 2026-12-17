"""Spend Vision to study the seal, on the seated route.

Wave 1's first two beats are not this decision. Spending a face point rewrites
one face of a character die and recomputes proficiency. Opening a round rolls
each bound die and sums that face's icons into a fresh pool. The compiler
accepts neither: a die face is not a token face, and an icon pool is not a
numeric sum. Study the seal is the next player decision, and it is the page-109
shape the compiler already runs. Pay one Vision, sum a d20, add proficiency,
compare that total with the authored difficulty, and on a tie mark the sigil
for the acting seat.

The numbers below were recorded from ``Engine.study_mark`` on the Slipway
barrel. A miss and a one-point partial spend Vision and leave the mark unread.
A tie (face 10 plus Vision proficiency 2 against difficulty 12) marks it, grants
one face point, and leaves the lid sealed. Dicebound itself stays a Python
builtin. A played save with no executor stays on the Python runner.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import NATIVE_STILL, study_seal_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError, UnaffordableError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller
from tests.test_dicebound import dock

# Engine.study_mark on the dock, with no omen and no fog shift.
DOCK_PROFICIENCY = 2
DOCK_DC = 12
MISS = 1
PARTIAL = 9
TIE = 10


def _study(face, *, vision=1, insight=1, brawn=1):
    _, engine, _ = dock()
    pc = engine._resolve("pc")
    pc.data["pool"] = {"Vision": vision, "Insight": insight, "Brawn": brawn}
    engine.roller = FakeRoller(faces=[face])
    return engine, engine.study_mark("pc", "barrel")


class PythonStudySeal(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_dicebound_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})
        self.assertIn("catalog dicebound resolves as a built-in engine", NATIVE_STILL)
        self.assertIn("Engine.examine still opens a catalog Slipway barrel", NATIVE_STILL)

    def test_no_vision_is_refused_before_the_roll(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Insight": 1, "Brawn": 1}
        pc.data["face_points"] = 0
        engine.roller = FakeRoller(faces=[20])
        before = {
            "pool": dict(pc.data["pool"]),
            "marks": list((engine._scene(pc) or {}).get("marks_seen") or []),
            "face_points": 0,
        }
        with self.assertRaises(UnaffordableError):
            engine.study_mark("pc", "barrel")
        self.assertEqual(pc.data.get("pool"), before["pool"])
        self.assertEqual(list((engine._scene(pc) or {}).get("marks_seen") or []), before["marks"])
        self.assertEqual(int(pc.data.get("face_points") or 0), 0)
        self.assertEqual(engine.roller.history, [])
        self.assertNotIn("dock-barrel", {entry["id"] for entry in engine.journal_for("pc")})

    def test_a_miss_spends_vision_and_leaves_the_seal_unread(self):
        engine, missed = _study(MISS)
        gate = missed["gate"]
        self.assertEqual(gate["proficiency"], DOCK_PROFICIENCY)
        self.assertEqual(gate["effective_dc"], DOCK_DC)
        self.assertEqual(gate["env_mod"], 0)
        self.assertEqual(gate["omen"], 0)
        self.assertEqual(gate["total"], MISS + DOCK_PROFICIENCY)
        self.assertEqual(missed["result"], "fail")
        self.assertFalse(missed["revealed"])
        self.assertIn("lid stays", missed["note"].lower())
        self.assertNotIn("sigil", missed["note"].lower())
        pc = engine._resolve("pc")
        self.assertEqual(pc.data.get("pool"), {"Insight": 1, "Brawn": 1})
        self.assertNotIn("barrel", engine._scene(pc).get("marks_seen") or [])
        self.assertIsNone(engine._scene(pc).get("examined"))
        self.assertEqual(int(pc.data.get("face_points") or 0), 0)
        self.assertNotIn("dock-barrel", {entry["id"] for entry in engine.journal_for("pc")})

    def test_a_one_point_partial_spends_vision_and_does_not_mark_the_seal(self):
        engine, missed = _study(PARTIAL)
        gate = missed["gate"]
        self.assertEqual(gate["total"], PARTIAL + DOCK_PROFICIENCY)
        self.assertEqual(gate["outcome"], "partial")
        self.assertFalse(missed["revealed"])
        pc = engine._resolve("pc")
        self.assertEqual(pc.data.get("pool"), {"Insight": 1, "Brawn": 1})
        self.assertNotIn("barrel", engine._scene(pc).get("marks_seen") or [])
        self.assertEqual(int(pc.data.get("face_points") or 0), 0)
        self.assertIsNone(engine._scene(pc).get("examined"))

    def test_a_tie_marks_the_sigil_and_leaves_the_barrel_sealed(self):
        engine, seen = _study(TIE, vision=2)
        gate = seen["gate"]
        self.assertEqual(gate["total"], DOCK_DC)
        self.assertEqual(gate["outcome"], "success")
        self.assertTrue(seen["revealed"])
        self.assertIn("sigil", seen["note"].lower())
        self.assertIn("lid stays sealed", seen["note"].lower())
        self.assertNotIn("seen before", seen["note"].lower())
        pc = engine._resolve("pc")
        self.assertEqual(pc.data.get("pool"), {"Vision": 1, "Insight": 1, "Brawn": 1})
        self.assertEqual(engine._scene(pc).get("marks_seen"), ["barrel"])
        self.assertIsNone(engine._scene(pc).get("examined"))
        self.assertEqual(pc.data.get("face_points"), 1)
        self.assertNotIn("dock-barrel", {entry["id"] for entry in engine.journal_for("pc")})
        again = engine.study_mark("pc", "barrel")
        self.assertTrue(again.get("already"))
        self.assertEqual(pc.data.get("pool"), {"Vision": 1, "Insight": 1, "Brawn": 1})
        self.assertEqual(pc.data.get("face_points"), 1)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "study_seal")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustStudySeal(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, *, vision, campaign, proficiency=DOCK_PROFICIENCY, target=DOCK_DC):
        doc = study_seal_document(vision=vision, proficiency=proficiency, target=target)
        systems.save_profile({
            "id": "seal-study", "name": "Study the seal", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Slipway", "ruleset": "seal-study",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10},
                {"id": "bo", "name": "Bo", "hp": 10},
            ],
            "facts": [],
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

    def test_the_compiler_accepts_the_sum_the_spend_and_the_branch(self):
        doc = study_seal_document(vision=1, proficiency=DOCK_PROFICIENCY, target=DOCK_DC)
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "seal-study", "name": "Study the seal", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        action = next(
            row for row in imported["draft"]["rules"]["actions"] if row["id"] == "study_seal"
        )
        self.assertEqual(action["seat"], "actor.seat.player")
        costs = imported["draft"]["rules"]["procedures"][0]["costs"]
        self.assertEqual(costs, [{
            "account": "actor.resource.vision", "amount": {"literal": 1},
        }])
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["id"], "study_seal")
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["cost"], [{"resource": "vision", "amount": 1}])
        self.assertNotIn("move", {step["op"] for step in stored["steps"]})

    def test_a_new_campaign_pins_rust_and_python_does_not_judge_the_study(self):
        engine = self._open(vision=2, campaign="study-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertEqual(offer["cost"], {"vision": 1})
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "bo", "vision"), 2)
                self.assertEqual(_current(engine, "bo", "sigil"), 0)

                # Seed 7's first two d20s are 11 then 5. Replay starts that stream
                # over, so the live study has to draw from it too.
                engine.roller = Roller(seed=7)
                seen = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "study_seal",
                     "command_id": "study-tie"},
                    engine,
                )
                self.assertTrue(seen["hit"])
                self.assertEqual(seen["roll"], 11)
                self.assertEqual(_current(engine, "ada", "vision"), 1)
                self.assertEqual(_current(engine, "ada", "sigil"), 1)
                self.assertEqual(_current(engine, "ada", "face_points"), 1)
                self.assertEqual(_current(engine, "ada", "insight"), 1)
                self.assertEqual(_current(engine, "bo", "sigil"), 0)
                self.assertEqual(_current(engine, "bo", "vision"), 2)
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                self.assertFalse(_offer(engine, "bo")["blocked"])

                with self.assertRaises(EngineError) as refused:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "study_seal",
                         "command_id": "study-again"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(refused.exception))
                self.assertEqual(_current(engine, "ada", "vision"), 1)
                self.assertEqual(_current(engine, "ada", "sigil"), 1)
                self.assertEqual(_current(engine, "ada", "face_points"), 1)

                again = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "study_seal",
                     "command_id": "study-tie"},
                    engine,
                )
                self.assertTrue(again.get("duplicate"))
                self.assertEqual(_current(engine, "ada", "vision"), 1)

                rolled = list(engine.roller.history)
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "study_seal",
                         "target": "ada", "command_id": "study-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(_current(engine, "ada", "vision"), 1)
                self.assertEqual(_current(engine, "ada", "sigil"), 1)
                self.assertEqual(_current(engine, "bo", "vision"), 2)
                self.assertEqual(_current(engine, "bo", "sigil"), 0)
                self.assertEqual(engine.roller.history, rolled)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "study_seal",
                     "command_id": "study-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(missed["roll"], 5)
                self.assertEqual(_current(engine, "bo", "vision"), 1)
                self.assertEqual(_current(engine, "bo", "sigil"), 0)
                self.assertEqual(_current(engine, "bo", "face_points"), 0)
                self.assertEqual(_current(engine, "bo", "insight"), 1)
                self.assertEqual(_current(engine, "ada", "sigil"), 1)
                self.assertEqual(_current(engine, "ada", "vision"), 1)
                self.assertFalse(_offer(engine, "bo")["blocked"])

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "sigil"), 1)
        self.assertEqual(_current(restored, "ada", "vision"), 1)
        self.assertEqual(_current(restored, "bo", "sigil"), 0)
        self.assertEqual(_current(restored, "bo", "vision"), 1)
        self.assertEqual(_offer(restored, "ada")["blocked"], "Requirement not met")

    def test_no_vision_is_refused_by_rust_and_leaves_the_seat_unchanged(self):
        engine = self._open(vision=0, campaign="study-empty")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                self.assertEqual(_offer(engine, "ada")["blocked"], "Insufficient Vision")
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as refused:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "study_seal",
                         "command_id": "study-empty"},
                        engine,
                    )
                self.assertIn("Insufficient Vision", str(refused.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "sigil"), 0)
                self.assertEqual(_current(engine, "ada", "face_points"), 0)
                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open(vision=1, campaign="study-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller(faces=[TIE])
        offer = _offer(engine, "ada")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertFalse(offer["blocked"])
        seen = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "study_seal"},
            engine,
        )
        self.assertTrue(seen["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "vision"), 0)
        self.assertEqual(_current(engine, "ada", "sigil"), 1)
        self.assertEqual(_current(engine, "bo", "sigil"), 0)
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})
