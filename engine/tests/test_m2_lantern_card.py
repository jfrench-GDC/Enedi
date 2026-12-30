"""Commit lantern notes from this seat's hand and mark the struggle.

The catalog decision is recorded here before a procedures campaign plays it.
Committing a card spends it from that seat's personal hand. Each seat keeps
its own hand. The opposition pile stays hidden from the other seats. Matching
icons on the opposition hand are passive defence and are not consumed.
Opposition icon cancellation stays on the catalog kernels host. Lantern
Struggle stays declarative.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, kernels, procedures, systems
from dmcore.blank_play import NATIVE_STILL, lantern_card_document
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


def _shown(result, actor="ada"):
    return procedures.project_zones(lantern_card_document(), result["zones"], actor)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "interpret")


class PythonLanternCard(unittest.TestCase):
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
            "kernels.resolve still commits a card and reads opposition icons passively",
            NATIVE_STILL,
        )

    def test_committing_spends_the_card_and_opposition_icons_defend(self):
        scenario = load_scenario(str(FIXTURE))
        profile = systems.profile_for("lantern-struggle", book=True)
        legacy = pin_declarative_runtime(profile["kernels"], profile["revision"])
        campaign = scenario.build_campaign("lantern-card", pinned_runtime=legacy)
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

        empty = scenario.build_campaign("lantern-empty", pinned_runtime=legacy)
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

    def test_the_procedure_moves_the_card_and_marks_the_seat(self):
        doc = lantern_card_document()
        self.assertEqual(procedures.diagnose(doc), [])
        interpret = next(row for row in doc["procedures"] if row["id"] == "interpret")
        self.assertEqual(interpret["steps"][0], {
            "op": "move", "card": "lantern_notes", "from": "hand", "to": "spent",
        })
        self.assertEqual(interpret["steps"][1]["op"], "adjust")
        self.assertEqual(interpret["steps"][1]["resource"], "mark")
        self.assertEqual(interpret["available"], {
            "calc": "eq", "of": [{"ref": "resource.mark"}, {"lit": 0}],
        })
        profile = {
            "id": "lantern-card", "name": "Lantern card", "family": "blank",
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

        played = run(doc, "interpret", {}, actor="ada")
        self.assertEqual(played["status"], "completed")
        shown = _shown(played)
        self.assertEqual(shown["hand"], [])
        self.assertEqual(shown["spent"], ["lantern_notes"])
        self.assertEqual(played["zones"]["hand"], [])
        self.assertEqual(played["zones"]["spent"], ["lantern_notes"])
        self.assertEqual(played["zones"]["ada/hand"], [])
        self.assertEqual(played["zones"]["ada/spent"], ["lantern_notes"])
        self.assertEqual(played["zones"]["opposition"], ["tangled_mark"])
        self.assertEqual(played["values"]['["ada", "mark"]'], 1)

        already = lantern_card_document()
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

    def test_an_older_shared_hand_stays_shared(self):
        doc = lantern_card_document()
        for zone in doc["zones"]:
            zone.pop("owner", None)
            zone.pop("visibility", None)
        played = run(doc, "interpret", {}, actor="ada")
        self.assertEqual(played["status"], "completed")
        self.assertEqual(played["zones"]["hand"], [])
        self.assertEqual(played["zones"]["spent"], ["lantern_notes"])
        self.assertNotIn("ada/hand", played["zones"])
        self.assertEqual(played["values"]['["ada", "mark"]'], 1)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustLanternCard(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc=None):
        doc = lantern_card_document() if doc is None else doc
        systems.save_profile({
            "id": "lantern-card", "name": "Lantern card", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Archive", "ruleset": "lantern-card",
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

    def test_the_compiler_moves_the_card_and_the_pin_keeps_a_branch(self):
        doc = lantern_card_document()
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "lantern-card", "name": "Lantern card", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "interpret"
        )
        self.assertEqual(steps[0]["effect"], {
            "op": "move", "card": "lantern_notes",
            "from": "actor.zone.hand", "to": "actor.zone.spent",
        })
        self.assertEqual(steps[1]["effect"]["account"], "actor.resource.mark")
        self.assertEqual(steps[1]["effect"]["delta"], {"literal": 1})
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["steps"][0]["op"], "move")
        self.assertEqual(stored["steps"][0]["card"], "lantern_notes")
        self.assertEqual(stored["steps"][1]["resource"], "mark")
        branched = lantern_card_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{
                "op": "move", "card": "lantern_notes",
                "from": "hand", "to": "spent",
            }],
        }]
        profile["procedures"] = branched
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "move")
        engine = self._open("lantern-branched", branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                held = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "command_id": "lantern-branched"},
                    engine,
                )
                self.assertEqual(held["outcome"]["id"], "resolved")
                self.assertEqual(_pile(engine, "ada", "spent"), ["lantern_notes"])
                self.assertEqual(len(_pile(engine, "bo", "hand") or []), 1)

    def test_the_pin_keeps_a_branch_that_takes_its_first_arm(self):
        doc = lantern_card_document()
        profile = {
            "id": "lantern-card", "name": "Lantern card", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        branched = lantern_card_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{
                "op": "move", "card": "lantern_notes",
                "from": "hand", "to": "spent",
            }],
        }]
        profile["procedures"] = branched
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "move")
        engine = self._open("lantern-branched", branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                held = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "command_id": "lantern-branched"},
                    engine,
                )
                self.assertEqual(held["outcome"]["id"], "resolved")
                self.assertEqual(_pile(engine, "ada", "spent"), ["lantern_notes"])
                self.assertEqual(len(_pile(engine, "bo", "hand") or []), 1)

    def test_a_new_campaign_commits_the_card_and_refuses_a_missing_one(self):
        engine = self._open("lantern-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                counts = {
                    row["id"]: row["count"]
                    for row in panel(engine, engine.campaign.entities["ada"])["zones"]
                }
                self.assertEqual(counts.get("hand"), 1)
                self.assertEqual(counts.get("spent"), 0)
                self.assertNotIn("opposition", counts)
                bo_counts = {
                    row["id"]: row["count"]
                    for row in panel(engine, engine.campaign.entities["bo"])["zones"]
                }
                self.assertEqual(bo_counts.get("hand"), 1)
                self.assertNotIn("opposition", bo_counts)
                counts = {
                    zone["id"]: len(zone.get("initial") or [])
                    for zone in lantern_card_document()["zones"]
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
                self.assertEqual(held["outcome"]["id"], "resolved")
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
                self.assertEqual(other["outcome"]["id"], "resolved")
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_pile(engine, "bo", "spent"), ["lantern_notes"])
                self.assertEqual(_pile(engine, "ada", "spent"), ["lantern_notes"])
                self.assertEqual(_zones(engine).get("opposition"), ["tangled_mark"])

                shared = lantern_card_document()
                for zone in shared["zones"]:
                    zone.pop("owner", None)
                    zone.pop("visibility", None)
                older = self._open("lantern-rust-shared", shared)
                held_shared = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "command_id": "interpret-shared-ada"},
                    older,
                )
                self.assertEqual(held_shared["outcome"]["id"], "resolved")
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
        self.assertIn(
            "old lantern-struggle pins still resolve as a declarative kernels host",
            NATIVE_STILL,
        )

    def test_reload_keeps_the_other_seat_mark_until_that_seat_plays(self):
        engine = self._open("lantern-rust-reload")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                held = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "command_id": "interpret-once"},
                    engine,
                )
                self.assertEqual(held["outcome"]["id"], "resolved")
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

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("lantern-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        held = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "interpret"},
            engine,
        )
        self.assertEqual(held["outcome"]["id"], "resolved")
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
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "interpret"},
                engine,
            )
        self.assertIn("Requirement not met", str(refused.exception))
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertIn(
            "kernels.resolve still commits a card and reads opposition icons passively",
            NATIVE_STILL,
        )
