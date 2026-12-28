"""Spend a face point to change one die face.

The catalog decision is recorded here before a procedures campaign plays it.
One point writes a pip on a blank face and that face counts toward proficiency.
A face that is already full spends nothing. Dicebound stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import change_face_document
from dmcore.contract import compile_profile
from dmcore.dice import normalise_face
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import TableRunner, panel
from dmcore.procedures import ProcedureError
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller
from tests.test_dicebound import dock


class PythonChangeFace(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_dicebound_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})

    def test_a_blank_face_takes_one_pip_and_a_full_face_spends_nothing(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        pc.data["face_points"] = 1
        rolled = list(engine.roller.history)
        ash = next(i for i, die in enumerate(pc.data["dice"]) if die.get("id") == "ash")
        blank = next(
            i for i, face in enumerate(pc.data["dice"][ash]["faces"])
            if not normalise_face(face)
        )
        before = int(pc.data["proficiency"].get("Insight") or 0)
        dice_count = len(pc.data["dice"])
        spent = engine.spend_face_point("pc", ash, blank, "Insight")
        self.assertEqual(spent["face_points"], 0)
        self.assertEqual(
            normalise_face(pc.data["dice"][ash]["faces"][blank]),
            {"Insight": 1},
        )
        self.assertEqual(pc.data["proficiency"].get("Insight"), before + 1)
        self.assertEqual(len(pc.data["dice"]), dice_count)
        self.assertEqual(engine.roller.history, rolled)
        with self.assertRaises(EngineError) as again:
            engine.spend_face_point("pc", ash, blank, "Insight")
        self.assertIn("no face-points", str(again.exception).lower())
        self.assertEqual(pc.data["face_points"], 0)
        self.assertEqual(
            normalise_face(pc.data["dice"][ash]["faces"][blank]),
            {"Insight": 1},
        )

        pc.data["face_points"] = 1
        iron = next(i for i, die in enumerate(pc.data["dice"]) if die.get("id") == "iron")
        full = 0
        held = [dict(face) if isinstance(face, dict) else face
                for face in pc.data["dice"][iron]["faces"]]
        with self.assertRaises(EngineError) as refused:
            engine.spend_face_point("pc", iron, full, "Brawn")
        self.assertIn("at most", str(refused.exception).lower())
        self.assertEqual(pc.data["face_points"], 1)
        self.assertEqual(pc.data["dice"][iron]["faces"], held)
        self.assertEqual(engine.roller.history, rolled)
        self.assertIsNone(engine._scene(pc).get("examined"))


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor, action):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


def _faces(engine, actor):
    runner = TableRunner(engine)
    runner.ensure_actor(actor)
    die = next(row for row in runner.dice[actor] if row["id"] == "iron")
    return die["faces"]


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustChangeFace(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc=None):
        if doc is None:
            doc = change_face_document()
        systems.save_profile({
            "id": "change-face", "name": "Change a face", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Slipway", "ruleset": "change-face",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10},
                {"id": "bo", "name": "Bo", "hp": 10},
            ],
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

    def test_symbol_and_resource_have_independent_keys(self):
        doc = change_face_document()
        doc["resources"].append(dict(doc["resources"][1], id="tide", label="Tide"))
        doc["procedures"][0]["steps"][0]["resource"] = "tide"
        with core_bridge.python_gameplay_disabled():
            engine = self._open("face-key", doc)
            execute_action({"type": "kernel_action", "actor": "ada", "action": "change_face"}, engine)
            self.assertEqual(_current(engine, "ada", "tide"), 2)
            self.assertEqual(_current(engine, "ada", "brawn"), 1)
            self.assertEqual(_current(engine, "bo", "tide"), 1)

    def test_edit_then_open_combined_face_agrees_in_rehearsal_and_live_after_reload(self):
        doc = change_face_document()
        doc["dice"][0].update(cap=4, faces=[{"Brawn": 2, "Insight": 1}, {}, {}, {}])
        doc["resources"][0]["initial"] = 2
        doc["procedures"][1]["steps"][0]["index"] = 0
        pool = procedures.construct("open_pool", "Open the pool", [{"op": "pool"}])
        pool["player_action"] = True
        doc["procedures"].append(pool)
        profile = dict(id="change-face", name="Change a face", family="blank",
                       sheet="written", procedures=doc)

        with core_bridge.python_gameplay_disabled():
            draft = core_bridge.import_checks(profile)["draft"]
            original = {"Brawn": 2, "Insight": 1}
            raised = {"Brawn": 3, "Insight": 1}
            self.assertEqual(draft["rules"]["dice"][0]["faces"][0]["value"], {"pips": original})
            compiled = core_bridge.compile_authoring(draft)
            self.assertEqual(compiled["diagnostics"], [])
            self.assertTrue(compiled.get("digest"))
            case = {"seed": 7, "commands": [
                dict(kind="play", seat="actor.seat.player", action=f"actor.action.{action}",
                     positions=positions)
                for action, positions in (
                    ("open_pool", [1]), ("change_face", []),
                    ("raise_full", []), ("open_pool", [1]),
                )
            ]}
            first, edit, refused, last = core_bridge.rehearse_authoring(draft, case)["receipts"]
            self.assertTrue(first["accepted"], first)
            self.assertTrue(edit["accepted"], edit)
            self.assertFalse(refused["accepted"], refused)
            self.assertTrue(last["accepted"], last)
            self.assertEqual(first["state"]["pools"]["actor"], original)
            self.assertEqual(last["state"]["pools"]["actor"], raised)
            self.assertEqual(last["state"]["balances"]["actor.resource.brawn"], 1)
            self.assertEqual(last["state"]["balances"]["actor.resource.face_points"], 1)

            engine = self._open("combined-face", doc)
            engine.roller = FakeRoller(faces=[1])

            def submit(action, ident):
                return execute_action(dict(type="kernel_action", actor="ada", action=action,
                                           command_id=ident), engine)

            submit("open_pool", "before")
            self.assertEqual(TableRunner(engine).pool["ada"], original)
            submit("change_face", "edit")
            self.assertTrue(submit("change_face", "edit")["duplicate"])
            self.assertIn("at most 4", _offer(engine, "ada", "raise_full")["blocked"])
            with self.assertRaisesRegex(EngineError, "at most 4"):
                submit("raise_full", "refused")
            engine = Engine(self.store.load_campaign("combined-face"), store=self.store,
                            roller=FakeRoller(faces=[1]))
            submit("open_pool", "after")
            live = TableRunner(engine)
            self.assertEqual(live.pool["ada"], last["state"]["pools"]["actor"])
            self.assertEqual(_current(engine, "ada", "brawn"), 1)
            self.assertEqual(_current(engine, "ada", "face_points"), 1)
            self.assertEqual(_current(engine, "bo", "face_points"), 2)
            self.assertEqual(_faces(engine, "bo")[0], original)
            self.assertNotIn("bo", live.pool)

    def test_compiler_rejects_multi_pip_faces_past_the_cap(self):
        doc = change_face_document()
        doc["dice"][0].update(cap=2, faces=[{"Brawn": 2, "Insight": 1}, {}, {}, {}])
        profile = dict(id="change-face", name="Change a face", family="blank",
                       sheet="written", procedures=doc)
        with self.assertRaisesRegex(ProcedureError, "/dice/0/faces/0: .*2 points"):
            core_bridge.import_checks(profile)

    def test_the_compiler_writes_the_blank_face_and_the_pin_keeps_a_branch(self):
        doc = change_face_document()
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "change-face", "name": "Change a face", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "change_face"
        )
        self.assertEqual(steps[0]["effect"], {
            "op": "face", "die": "actor.die.iron", "index": 0,
            "attribute": "Brawn", "cap": 1, "account": "actor.resource.brawn",
        })
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "change_face"
        )
        self.assertEqual(stored["steps"][0]["op"], "face")
        self.assertEqual(stored["steps"][0]["die"], "iron")
        branched = change_face_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{"op": "face", "resource": "brawn", "die": "iron", "index": 0, "attribute": "Brawn"}],
        }]
        profile["procedures"] = branched
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "face")
        engine = self._open("face-branched", branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                changed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "change_face",
                     "command_id": "face-branched"},
                    engine,
                )
                self.assertEqual(changed["outcome"]["id"], "resolved")
                self.assertEqual(_faces(engine, "ada")[0], {"Brawn": 1})
                self.assertEqual(_faces(engine, "bo")[0], {})

    def test_the_pin_keeps_a_branch_that_takes_its_first_arm(self):
        doc = change_face_document()
        profile = {
            "id": "change-face", "name": "Change a face", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        branched = change_face_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{"op": "face", "resource": "brawn", "die": "iron", "index": 0, "attribute": "Brawn"}],
        }]
        profile["procedures"] = branched
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "face")
        engine = self._open("face-branched", branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                changed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "change_face",
                     "command_id": "face-branched"},
                    engine,
                )
                self.assertEqual(changed["outcome"]["id"], "resolved")
                self.assertEqual(_faces(engine, "ada")[0], {"Brawn": 1})
                self.assertEqual(_faces(engine, "bo")[0], {})

    def test_a_new_campaign_changes_one_face_and_leaves_the_other_seat(self):
        engine = self._open("face-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada", "change_face")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "face_points"), 1)
                self.assertEqual(_current(engine, "bo", "face_points"), 1)
                self.assertEqual(_current(engine, "ada", "brawn"), 1)
                self.assertEqual(_current(engine, "bo", "brawn"), 1)
                self.assertEqual(_faces(engine, "ada")[0], {})
                self.assertEqual(_faces(engine, "bo")[0], {})
                self.assertIn("at most 1", _offer(engine, "ada", "raise_full")["blocked"])

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "change_face",
                         "target": "ada", "command_id": "face-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                with self.assertRaises(EngineError) as full:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "raise_full",
                         "command_id": "face-full"},
                        engine,
                    )
                self.assertIn("at most 1", str(full.exception))
                self.assertEqual(_current(engine, "ada", "face_points"), 1)
                self.assertEqual(_current(engine, "ada", "brawn"), 1)
                self.assertEqual(_faces(engine, "ada")[1], {"Brawn": 1})
                self.assertEqual(_faces(engine, "bo")[0], {})

                changed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "change_face",
                     "command_id": "face-once"},
                    engine,
                )
                self.assertEqual(changed["outcome"]["id"], "resolved")
                self.assertEqual(_faces(engine, "ada")[0], {"Brawn": 1})
                self.assertEqual(_faces(engine, "ada")[1], {"Brawn": 1})
                self.assertEqual(_current(engine, "ada", "face_points"), 0)
                self.assertEqual(_current(engine, "ada", "brawn"), 2)
                self.assertEqual(_faces(engine, "bo")[0], {})
                self.assertEqual(_faces(engine, "bo")[1], {"Brawn": 1})
                self.assertEqual(_current(engine, "bo", "face_points"), 1)
                self.assertEqual(_current(engine, "bo", "brawn"), 1)
                self.assertEqual(_offer(engine, "ada", "change_face")["blocked"], "Requirement not met")

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as refused:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "change_face",
                         "command_id": "face-again"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(refused.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_current(engine, "ada", "brawn"), 2)
                self.assertEqual(_faces(engine, "bo")[0], {})

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_faces(restored, "ada")[0], {"Brawn": 1})
        self.assertEqual(_current(restored, "ada", "face_points"), 0)
        self.assertEqual(_current(restored, "ada", "brawn"), 2)
        self.assertEqual(_faces(restored, "bo")[0], {})
        self.assertEqual(_current(restored, "bo", "brawn"), 1)
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("face-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        self.assertFalse(_offer(engine, "ada", "change_face")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        changed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "change_face"},
            engine,
        )
        self.assertEqual(changed["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_faces(engine, "ada")[0], {"Brawn": 1})
        self.assertEqual(_current(engine, "ada", "brawn"), 2)
        self.assertEqual(_faces(engine, "bo")[0], {})
        self.assertEqual(_current(engine, "bo", "brawn"), 1)
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "change_face"},
                engine,
            )
        self.assertIn("Requirement not met", str(refused.exception))
        self.assertEqual(_current(engine, "ada", "face_points"), 0)
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})
