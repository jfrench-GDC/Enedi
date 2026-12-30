"""Cancel opposition icons after committing lantern notes.

The catalog decision is recorded here before a procedures campaign plays it.
Strength is the authored play icon count on the committed card. Opposition is
the sum of matching icons on the hidden opposition pile. Win when strength is
greater, loss when under, tie when equal. Opposition icons defend passively
and are not consumed. Each seat keeps a personal hand. The opposition hand is
not offered as a player action from this seat. Catalog hand privacy stays on
the kernels host. Lantern Struggle stays declarative.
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
from dmcore.procedures import run
from dmcore.scenario import Scenario, load_scenario
from dmcore.session import execute_action
from dmcore.state import StateStore, pin_declarative_runtime

from tests._util import FakeRoller

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "tests" / "python_games" / "scenarios" / "fixtures" / "lantern_struggle.yaml"


def _zones(engine, actor="ada"):
    stored = dict(engine.campaign.procedure_state.get("zones") or {})
    for zone in ("hand", "spent"):
        key = f"{actor}/{zone}"
        if key in stored:
            stored[zone] = stored[key]
    return stored


def _pile(engine, actor, zone):
    zones = _zones(engine)
    key = f"{actor}/{zone}"
    if key in zones:
        return zones[key]
    return zones.get(zone)


def _shown(result, actor="ada", doc=None):
    return procedures.project_zones(doc or lantern_icons_document(), result["zones"], actor)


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

    def test_new_lantern_struggle_campaigns_play_generated_procedures(self):
        runtime = systems.resolve_runtime("lantern-struggle")
        self.assertEqual(runtime["kind"], "procedures")
        profile = systems.profile_for("lantern-struggle")
        self.assertEqual(profile["kernels"]["host"], kernels.HOST)
        self.assertIn("card_struggle", profile["kernels"])
        self.assertIn(
            "old lantern-struggle pins still resolve as a declarative kernels host",
            NATIVE_STILL,
        )
        self.assertIn(
            "kernels.resolve still cancels matching opposition icons without consuming them",
            NATIVE_STILL,
        )
        self.assertIn(
            "opposition hand privacy stays on old lantern kernel pins",
            NATIVE_STILL,
        )

    def test_catalog_wins_when_strength_beats_opposition_and_icons_stay(self):
        scenario = load_scenario(str(FIXTURE))
        profile = systems.profile_for("lantern-struggle", book=True)
        legacy = pin_declarative_runtime(profile["kernels"], profile["revision"])
        campaign = scenario.build_campaign("lantern-icons", pinned_runtime=legacy)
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

        empty = scenario.build_campaign("lantern-icons-empty", pinned_runtime=legacy)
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
        self.assertEqual(interpret["steps"][1]["left"], {
            "ref": "card.lantern_notes", "reading": "icons", "at": {"lit": "scroll"},
        })
        self.assertEqual(interpret["steps"][1]["right"], {
            "ref": "zone.opposition", "reading": "icons", "at": {"lit": "scroll"},
        })
        standin = lantern_icons_document()
        standin["values"] = [
            {"id": "strength", "label": "Strength", "type": "number", "initial": 2},
            {"id": "opposition", "label": "Opposition", "type": "number", "initial": 1},
        ]
        standin["procedures"][0]["steps"][1]["left"] = {"ref": "value.strength"}
        standin["procedures"][0]["steps"][1]["right"] = {"ref": "value.opposition"}
        interpret = next(row for row in standin["procedures"] if row["id"] == "interpret")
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
        shown = _shown(won)
        self.assertEqual(shown["hand"], [])
        self.assertEqual(shown["spent"], ["lantern_notes"])
        self.assertEqual(won["zones"]["hand"], [])
        self.assertEqual(won["zones"]["spent"], ["lantern_notes"])
        self.assertEqual(won["zones"]["ada/hand"], [])
        self.assertEqual(won["zones"]["ada/spent"], ["lantern_notes"])
        self.assertEqual(won["zones"]["opposition"], ["tangled_mark"])
        self.assertTrue(won["outputs"]["success"])
        self.assertEqual(won["outputs"]["margin"], 1)
        self.assertEqual(won["outputs"]["mark"], 1)
        self.assertEqual(won["values"]['["ada", "mark"]'], 1)

        tied_doc = lantern_icons_document(strength=1, opposition=1)
        tied = run(tied_doc, "interpret", {}, actor="ada")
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
        held = _shown(refused)
        self.assertEqual(held["hand"], ["lantern_notes"])
        self.assertEqual(held["spent"], [])
        self.assertEqual(refused["zones"]["hand"], ["lantern_notes"])
        self.assertEqual(refused["zones"]["spent"], [])
        self.assertEqual(refused["zones"]["opposition"], ["tangled_mark"])
        self.assertEqual(refused["values"]['["ada", "mark"]'], 1)

        renamed = lantern_icons_document()
        renamed["zones"][0]["id"] = "grip"
        renamed["zones"][1]["id"] = "used"
        renamed["zones"][2]["id"] = "foe"
        interpret = renamed["procedures"][0]
        interpret["steps"][0]["from"] = "grip"
        interpret["steps"][0]["to"] = "used"
        interpret["steps"][1]["right"]["ref"] = "zone.foe"
        renamed_won = run(renamed, "interpret", {}, actor="ada")
        self.assertEqual(renamed_won["status"], "completed")
        self.assertTrue(renamed_won["outputs"]["success"])
        self.assertEqual(renamed_won["outputs"]["margin"], 1)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustLanternIcons(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc=None):
        doc = lantern_icons_document() if doc is None else doc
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

    def test_the_compiler_keeps_move_then_compare_and_the_pin_keeps_a_branch(self):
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
        self.assertEqual(stored["steps"][1]["left"], {
            "ref": "card.lantern_notes", "reading": "icons", "at": {"lit": "scroll"},
        })
        self.assertEqual(stored["steps"][1]["right"], {
            "ref": "zone.opposition", "reading": "icons", "at": {"lit": "scroll"},
        })
        standin = lantern_icons_document()
        standin["values"] = [
            {"id": "strength", "label": "Strength", "type": "number", "initial": 2},
            {"id": "opposition", "label": "Opposition", "type": "number", "initial": 1},
        ]
        standin["procedures"][0]["steps"][1]["left"] = {"ref": "value.strength"}
        standin["procedures"][0]["steps"][1]["right"] = {"ref": "value.opposition"}
        profile["procedures"] = standin
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "interpret"
        )
        self.assertEqual(stored["steps"][1]["left"], {"ref": "value.strength"})
        self.assertEqual(stored["steps"][1]["right"], {"ref": "value.opposition"})
        profile["procedures"] = doc
        self.assertEqual(stored["steps"][2]["value"], {
            "calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}],
        })
        branched = lantern_icons_document()
        moved = branched["procedures"][0]["steps"][0]
        branched["procedures"][0]["steps"][0] = {
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [moved],
        }
        profile["procedures"] = branched
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "move")
        engine = self._open("lantern-icons-branched", branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                held = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "command_id": "lantern-icons-branched"},
                    engine,
                )
                self.assertEqual(held["outcome"]["id"], "success")
                self.assertEqual(_pile(engine, "ada", "spent"), ["lantern_notes"])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "mark"), 0)

    def test_the_pin_keeps_a_branch_that_takes_its_first_arm(self):
        doc = lantern_icons_document()
        profile = {
            "id": "lantern-icons", "name": "Lantern icons", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        branched = lantern_icons_document()
        moved = branched["procedures"][0]["steps"][0]
        branched["procedures"][0]["steps"][0] = {
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [moved],
        }
        profile["procedures"] = branched
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "move")
        engine = self._open("lantern-icons-branched", branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                held = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "command_id": "lantern-icons-branched"},
                    engine,
                )
                self.assertEqual(held["outcome"]["id"], "success")
                self.assertEqual(_pile(engine, "ada", "spent"), ["lantern_notes"])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "mark"), 0)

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
                self.assertNotIn("opposition", counts)
                counts = {
                    zone["id"]: len(zone.get("initial") or [])
                    for zone in lantern_icons_document()["zones"]
                }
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
                self.assertEqual(_pile(engine, "ada", "hand"), [])
                self.assertEqual(_pile(engine, "ada", "spent"), ["lantern_notes"])
                self.assertEqual(_zones(engine).get("hand"), [])
                self.assertEqual(_zones(engine).get("spent"), ["lantern_notes"])
                bo_after = {
                    row["id"]: row["count"]
                    for row in panel(engine, engine.campaign.entities["bo"])["zones"]
                }
                self.assertEqual(bo_after.get("hand"), 1)
                self.assertEqual(_zones(engine).get("opposition"), ["tangled_mark"])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
                self.assertFalse(_offer(engine, "bo")["blocked"])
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
                self.assertEqual(_pile(engine, "ada", "hand"), [])
                self.assertEqual(_pile(engine, "ada", "spent"), ["lantern_notes"])
                self.assertEqual(_zones(engine).get("hand"), [])
                self.assertEqual(_zones(engine).get("spent"), ["lantern_notes"])
                self.assertEqual(_zones(engine).get("opposition"), ["tangled_mark"])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "mark"), 0)

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as other:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "interpret",
                         "target": "ada", "command_id": "interpret-bo-aimed"},
                        engine,
                    )
                self.assertIn("yourself", str(other.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_current(engine, "bo", "mark"), 0)

                other = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "interpret",
                     "command_id": "interpret-bo"},
                    engine,
                )
                self.assertTrue(other["hit"])
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_pile(engine, "bo", "spent"), ["lantern_notes"])
                self.assertEqual(_zones(engine).get("opposition"), ["tangled_mark"])

                shared = lantern_icons_document()
                for zone in shared["zones"]:
                    zone.pop("owner", None)
                    zone.pop("visibility", None)
                older = self._open("lantern-icons-shared", shared)
                held_shared = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "command_id": "interpret-shared-ada"},
                    older,
                )
                self.assertTrue(held_shared["hit"])
                self.assertEqual(_zones(older).get("hand"), [])
                before = older.campaign.state_signature()
                with self.assertRaises(EngineError) as other:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "interpret",
                         "command_id": "interpret-bo"},
                        older,
                    )
                self.assertIn("Check the action bindings", str(other.exception))
                self.assertEqual(older.campaign.state_signature(), before)
                self.assertEqual(_current(older, "bo", "mark"), 0)
                self.assertEqual(_zones(older).get("opposition"), ["tangled_mark"])

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_pile(restored, "ada", "hand"), [])
        self.assertEqual(_pile(restored, "ada", "spent"), ["lantern_notes"])
        self.assertEqual(_pile(restored, "bo", "spent"), ["lantern_notes"])
        self.assertEqual(_zones(restored).get("hand"), [])
        self.assertEqual(_zones(restored).get("spent"), ["lantern_notes"])
        self.assertEqual(_zones(restored).get("opposition"), ["tangled_mark"])
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_offer(restored, "ada")["blocked"], "Requirement not met")
        self.assertNotIn("opposition", _action_ids(restored, "ada"))
        self.assertIn(
            "kernels.resolve still cancels matching opposition icons without consuming them",
            NATIVE_STILL,
        )

    def test_reload_keeps_the_other_seat_mark_until_that_seat_plays(self):
        engine = self._open("lantern-icons-rust-reload")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                held = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "command_id": "interpret-once"},
                    engine,
                )
                self.assertTrue(held["hit"])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "mark"), 0)
        self.assertEqual(_offer(restored, "ada")["blocked"], "Requirement not met")
        self.assertFalse(_offer(restored, "bo")["blocked"])
        self.assertNotIn("opposition", _action_ids(restored, "ada"))
        self.assertIn(
            "opposition hand privacy stays on old lantern kernel pins",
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
        self.assertEqual(_pile(engine, "ada", "hand"), [])
        self.assertEqual(_pile(engine, "ada", "spent"), ["lantern_notes"])
        self.assertEqual(_zones(engine).get("hand"), [])
        self.assertEqual(_zones(engine).get("spent"), ["lantern_notes"])
        bo_after = {
            row["id"]: row["count"]
            for row in panel(engine, engine.campaign.entities["bo"])["zones"]
        }
        self.assertEqual(bo_after.get("hand"), 1)
        self.assertEqual(
            _pile(engine, "bo", "hand"),
            ["lantern_notes"],
        )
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
            "opposition hand privacy stays on old lantern kernel pins",
            NATIVE_STILL,
        )
