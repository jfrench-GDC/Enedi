"""Cancel opposition icons after committing lantern notes.

The catalog decision is recorded here before a procedures campaign plays it.
Strength is the play icon count on the committed card. Opposition is the sum of
matching icons on the target hand. Win when strength is greater, loss when
under, tie when equal. Opposition icons defend passively and are not consumed.
The opposition hand is not offered as a player action from this seat. Catalog
hand privacy stays on the kernels host. Lantern Struggle stays declarative.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, kernels, procedures, systems
from dmcore.blank_play import NATIVE_STILL, lantern_card_document, lantern_icons_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import ProcedureError, run
from dmcore.scenario import Scenario, load_scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "scenarios" / "fixtures" / "lantern_struggle.yaml"


def _zones(engine):
    return engine.campaign.procedure_state.get("zones") or {}


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "interpret")


def _action_ids(engine, actor):
    return [row["id"] for row in panel(engine, engine.campaign.entities[actor])["actions"]]


class PythonLanternIcons(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_lantern_struggle_stays_a_declarative_kernels_host(self):
        runtime = systems.resolve_runtime("lantern-struggle")
        self.assertEqual(runtime["kind"], "declarative")
        self.assertEqual(runtime["spec"]["host"], kernels.HOST)
        self.assertIn("card_struggle", runtime["spec"])
        self.assertIn(
            "catalog lantern-struggle resolves as a declarative kernels host",
            NATIVE_STILL,
        )
        self.assertIn(
            "kernels.resolve still cancels matching opposition icons without consuming them",
            NATIVE_STILL,
        )
        self.assertIn(
            "opposition hand privacy stays on the catalog kernels host",
            NATIVE_STILL,
        )

    def test_catalog_wins_when_strength_beats_opposition_and_icons_stay(self):
        scenario = load_scenario(str(FIXTURE))
        campaign = scenario.build_campaign("lantern-icons")
        engine = Engine(campaign, roller=Roller(seed=0))
        pc = campaign.entities["pc"]
        mark = campaign.entities["mark"]
        self.assertEqual(pc.data["kernel_hand"], ["lantern_notes"])
        self.assertEqual(mark.data["kernel_hand"], ["tangled_mark"])
        effort = pc.data["kernel_resources"]["effort"]
        resolve = mark.data["kernel_tracks"]["resolve"]

        won = execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "interpret",
             "target": "mark"},
            engine,
        )
        self.assertEqual(won["outcome"]["id"], "win")
        self.assertEqual(won["struggle"]["card"], "lantern_notes")
        self.assertEqual(won["struggle"]["icon"], "scroll")
        self.assertEqual(won["struggle"]["strength"], 2)
        self.assertEqual(won["struggle"]["opposition"], 1)
        self.assertEqual(pc.data["kernel_hand"], [])
        self.assertEqual(mark.data["kernel_hand"], ["tangled_mark"])
        self.assertEqual(pc.data["kernel_resources"]["effort"], effort - 1)
        self.assertEqual(mark.data["kernel_tracks"]["resolve"], resolve - 1)
        self.assertIsNone(won.get("roll"))

        empty = scenario.build_campaign("lantern-icons-empty")
        empty.entities["pc"].data["kernel_hand"] = []
        broke = Engine(empty, roller=Roller(seed=0))
        before = empty.to_dict()
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "interpret",
                 "target": "mark"},
                broke,
            )
        self.assertIn("not in hand", str(refused.exception).lower())
        self.assertEqual(empty.to_dict(), before)
        self.assertEqual(
            empty.entities["mark"].data["kernel_hand"], ["tangled_mark"],
        )

    def test_the_card_commit_seat_stays_put(self):
        card = lantern_card_document()
        self.assertEqual(card["revision"], "m2-lantern-card")
        steps = card["procedures"][0]["steps"]
        self.assertEqual(steps[0]["op"], "move")
        self.assertEqual(steps[1]["op"], "adjust")
        self.assertNotIn("compare", {step["op"] for step in steps})
        icons = lantern_icons_document()
        self.assertEqual(icons["revision"], "m2-lantern-icons")
        self.assertNotEqual(icons["revision"], card["revision"])

    def test_the_procedure_compares_and_marks_only_a_win(self):
        doc = lantern_icons_document()
        self.assertEqual(procedures.diagnose(doc), [])
        interpret = next(row for row in doc["procedures"] if row["id"] == "interpret")
        self.assertEqual(interpret["steps"][0], {
            "op": "move", "card": "lantern_notes", "from": "hand", "to": "spent",
        })
        self.assertEqual(interpret["steps"][1]["op"], "compare")
        self.assertEqual(interpret["steps"][1]["left"], {"ref": "value.strength"})
        self.assertEqual(interpret["steps"][1]["right"], {"ref": "value.opposition"})
        self.assertEqual(interpret["steps"][2]["value"], {
            "calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}],
        })
        grant = next(
            step for step in interpret["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
        ])
        self.assertTrue(interpret.get("player_action"))
        self.assertEqual(
            [row["id"] for row in doc["procedures"] if row.get("player_action")],
            ["interpret"],
        )
        self.assertEqual(
            [zone["id"] for zone in doc["zones"]],
            ["hand", "spent", "opposition"],
        )
        profile = {
            "id": "lantern-icons", "name": "Lantern icons", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "interpret"
        )
        self.assertEqual(stored["steps"][0]["op"], "move")
        self.assertEqual(stored["steps"][1]["op"], "compare")

        won = run(doc, "interpret", {}, actor="ada")
        self.assertEqual(won["status"], "completed")
        self.assertEqual(won["zones"]["hand"], [])
        self.assertEqual(won["zones"]["spent"], ["lantern_notes"])
        self.assertEqual(won["zones"]["opposition"], ["tangled_mark"])
        self.assertTrue(won["outputs"]["success"])
        self.assertEqual(won["outputs"]["margin"], 1)
        self.assertEqual(won["outputs"]["mark"], 1)
        self.assertEqual(won["values"]['["ada", "mark"]'], 1)

        tied = run(
            lantern_icons_document(strength=1, opposition=1),
            "interpret", {}, actor="ada",
        )
        self.assertEqual(tied["status"], "completed")
        self.assertEqual(tied["zones"]["opposition"], ["tangled_mark"])
        self.assertFalse(tied["outputs"]["success"])
        self.assertEqual(tied["outputs"]["margin"], 0)
        self.assertEqual(tied["outputs"]["mark"], 0)
        self.assertEqual(tied["values"]['["ada", "mark"]'], 0)

        lost = run(
            lantern_icons_document(strength=1, opposition=2),
            "interpret", {}, actor="ada",
        )
        self.assertEqual(lost["status"], "completed")
        self.assertEqual(lost["zones"]["opposition"], ["tangled_mark"])
        self.assertFalse(lost["outputs"]["success"])
        self.assertEqual(lost["outputs"]["margin"], -1)
        self.assertEqual(lost["outputs"]["mark"], 0)
        self.assertEqual(lost["values"]['["ada", "mark"]'], 0)

        already = lantern_icons_document()
        already["resources"][0]["initial"] = 1
        refused = run(already, "interpret", {}, actor="ada")
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(refused.get("reason"), "unavailable")
        self.assertEqual(refused["zones"]["hand"], ["lantern_notes"])
        self.assertEqual(refused["zones"]["spent"], [])
        self.assertEqual(refused["zones"]["opposition"], ["tangled_mark"])
        self.assertEqual(refused["values"]['["ada", "mark"]'], 1)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustLanternIcons(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = lantern_icons_document()
        systems.save_profile({
            "id": "lantern-icons", "name": "Lantern icons", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Archive", "ruleset": "lantern-icons",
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

    def test_the_compiler_keeps_move_then_compare_and_a_branch_cannot_move(self):
        doc = lantern_icons_document()
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "lantern-icons", "name": "Lantern icons", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "interpret"
        )
        self.assertEqual(stored["steps"][0]["op"], "move")
        self.assertEqual(stored["steps"][0]["card"], "lantern_notes")
        self.assertEqual(stored["steps"][1]["op"], "compare")
        self.assertEqual(stored["steps"][1]["left"], {"ref": "value.strength"})
        self.assertEqual(stored["steps"][1]["right"], {"ref": "value.opposition"})
        self.assertEqual(stored["steps"][2]["value"], {
            "calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}],
        })
        branched = lantern_icons_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{
                "op": "move", "card": "lantern_notes",
                "from": "hand", "to": "spent",
            }],
        }]
        profile["procedures"] = branched
        with self.assertRaises(ProcedureError) as refused:
            core_bridge.import_checks(profile)
        self.assertIn("unsupported effect", str(refused.exception).lower())

    def test_a_new_campaign_cancels_icons_and_refuses_a_missing_card(self):
        engine = self._open("lantern-icons-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_action_ids(engine, "ada").count("interpret"), 1)
                self.assertNotIn("opposition", _action_ids(engine, "ada"))
                counts = {
                    row["id"]: row["count"]
                    for row in panel(engine, engine.campaign.entities["ada"])["zones"]
                }
                self.assertEqual(counts.get("hand"), 1)
                self.assertEqual(counts.get("spent"), 0)
                self.assertEqual(counts.get("opposition"), 1)

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "interpret",
                         "target": "ada", "command_id": "interpret-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_current(engine, "bo", "mark"), 0)

                held = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "command_id": "interpret-once"},
                    engine,
                )
                self.assertTrue(held["hit"])
                self.assertEqual(held["outcome"]["id"], "success")
                self.assertEqual(_zones(engine).get("hand"), [])
                self.assertEqual(_zones(engine).get("spent"), ["lantern_notes"])
                self.assertEqual(_zones(engine).get("opposition"), ["tangled_mark"])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                self.assertEqual(
                    _offer(engine, "bo")["blocked"],
                    "Check the action bindings in Studio",
                )
                self.assertNotIn("opposition", _action_ids(engine, "ada"))

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as refused:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "interpret",
                         "command_id": "interpret-again"},
                        engine,
                    )
                self.assertIn("Requirement not met", str(refused.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_zones(engine).get("hand"), [])
                self.assertEqual(_zones(engine).get("spent"), ["lantern_notes"])
                self.assertEqual(_zones(engine).get("opposition"), ["tangled_mark"])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "mark"), 0)

                with self.assertRaises(EngineError) as other:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "interpret",
                         "command_id": "interpret-bo"},
                        engine,
                    )
                self.assertIn("Check the action bindings", str(other.exception))
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_zones(engine).get("opposition"), ["tangled_mark"])

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_zones(restored).get("hand"), [])
        self.assertEqual(_zones(restored).get("spent"), ["lantern_notes"])
        self.assertEqual(_zones(restored).get("opposition"), ["tangled_mark"])
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "mark"), 0)
        self.assertEqual(_offer(restored, "ada")["blocked"], "Requirement not met")
        self.assertNotIn("opposition", _action_ids(restored, "ada"))
        self.assertIn(
            "kernels.resolve still cancels matching opposition icons without consuming them",
            NATIVE_STILL,
        )
        self.assertIn(
            "opposition hand privacy stays on the catalog kernels host",
            NATIVE_STILL,
        )

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("lantern-icons-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        held = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "interpret"},
            engine,
        )
        self.assertTrue(held["hit"])
        self.assertEqual(held["outcome"]["id"], "success")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_zones(engine).get("hand"), [])
        self.assertEqual(_zones(engine).get("spent"), ["lantern_notes"])
        self.assertEqual(_zones(engine).get("opposition"), ["tangled_mark"])
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertNotIn("opposition", _action_ids(engine, "ada"))
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "interpret"},
                engine,
            )
        self.assertIn("Requirement not met", str(refused.exception))
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_zones(engine).get("opposition"), ["tangled_mark"])
        self.assertIn(
            "opposition hand privacy stays on the catalog kernels host",
            NATIVE_STILL,
        )
