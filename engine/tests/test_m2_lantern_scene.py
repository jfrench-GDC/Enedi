"""Installed scene targeting for a Lantern-shaped procedure campaign.

New lantern-struggle campaigns play the generated procedure document. An old
declarative pin still uses the kernels host. This campaign uses authored scene
targeting, an opposed icon read, and a personal track write. Python does not
judge a rust-pinned play.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, kernels, procedures, systems
from dmcore.contract import compile_profile
from dmcore.engine import Engine, EngineError
from dmcore.procedure_play import panel
from dmcore.procedures import construct, document
from dmcore.scenario import Scenario, load_scenario
from dmcore.session import execute_action
from dmcore.state import StateStore
from dmcore.systems import resolve_runtime

from tests._util import FakeRoller

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "tests" / "python_games" / "scenarios" / "fixtures" / "lantern_struggle.yaml"


def scene_document(*, hand="hand", spent="spent", track="resolve", icon="scroll"):
    interpret = construct(
        "interpret", "Interpret the mark",
        [
            {"op": "move", "card": "lantern_notes", "from": hand, "to": spent},
            {"op": "compare", "as": "margin",
             "left": {"ref": "card.lantern_notes", "reading": "icons", "at": {"lit": icon}},
             "right": {"ref": f"aim.zone.{hand}", "reading": "icons", "at": {"lit": icon}}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "advance", "track": track, "amount": -1, "target": "other"},
            ]},
            {"op": "commit"},
        ],
        cost=[{"resource": "effort", "amount": 1}],
        outputs=[
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
        ],
    )
    interpret["player_action"] = True
    interpret["target"] = "other_actor"
    rest = construct(
        "rest", "Rest",
        [{"op": "adjust", "resource": "effort", "amount": {"lit": 1}}],
    )
    rest["player_action"] = True
    return document(
        [interpret, rest],
        revision="m2-lantern-scene",
        resources=[{
            "id": "effort", "label": "Effort", "min": 0, "max": 3,
            "initial": 2, "owner": "personal",
        }],
        tracks=[
            {"id": track, "label": "Resolve", "min": 0, "max": 3,
             "initial": 2, "owner": "personal", "other_write": True},
            {"id": "alarm", "label": "Alarm", "min": 0, "max": 4, "initial": 0},
        ],
        zones=[
            {"id": hand, "initial": ["lantern_notes"],
             "owner": "personal", "visibility": "owner",
             "opposed_icons": [icon],
             "starts": {"ada": ["lantern_notes"], "mark": ["tangled_mark"]}},
            {"id": spent, "initial": [],
             "owner": "personal", "visibility": "owner"},
        ],
        cards=[
            {"id": "lantern_notes", "label": "Lantern Notes",
             "icons": {icon: 2, "tentacle": 1}},
            {"id": "tangled_mark", "label": "Tangled Mark",
             "icons": {icon: 1, "tentacle": 2}},
        ],
    )


def _offer(engine, actor, action="interpret"):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


def _track(engine, actor, track="resolve"):
    values = engine.campaign.procedure_state.get("values") or {}
    key = f'["track", "{actor}", "{track}"]'
    if key in values:
        return values[key]
    return 2


def _pile(engine, actor, zone):
    stored = engine.campaign.procedure_state.get("zones") or {}
    return stored.get(f"{actor}/{zone}")


class CatalogLanternProcedureRoute(unittest.TestCase):
    def test_the_shipped_lantern_route_plays_generated_procedures(self):
        runtime = resolve_runtime("lantern-struggle")
        self.assertEqual(runtime["kind"], "procedures")
        profile = systems.profile_for("lantern-struggle", book=True)
        self.assertEqual(profile["kernels"]["host"], kernels.HOST)
        scenario = load_scenario(str(FIXTURE))
        campaign = scenario.build_campaign("lantern-scene-catalog")
        self.assertEqual(campaign.runtime["kind"], "procedures")
        starts = next(
            zone["starts"] for zone in campaign.runtime["document"]["zones"]
            if zone["id"] == "hand"
        )
        self.assertEqual(starts["pc"], ["lantern_notes"])
        self.assertEqual(starts["mark"], ["tangled_mark"])
        from dmcore.state import pin_declarative_runtime
        legacy = pin_declarative_runtime(profile["kernels"], profile["revision"])
        old = scenario.build_campaign("lantern-scene-old", pinned_runtime=legacy)
        self.assertEqual(old.runtime["kind"], "declarative")
        self.assertEqual(old.entities["pc"].data["kernel_hand"], ["lantern_notes"])
        self.assertEqual(old.entities["mark"].data["kernel_hand"], ["tangled_mark"])


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class InstalledLanternScene(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc=None, hand="hand"):
        doc = scene_document() if doc is None else doc
        systems.save_profile({
            "id": "lantern-scene", "name": "Lantern scene", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Archive", "ruleset": "lantern-scene",
            "starting_location": "archive",
            "locations": [{"id": "archive", "name": "Archive"}],
            "party": [{"id": "ada", "name": "Ada", "hp": 10}],
            "npcs": [{"id": "mark", "name": "Tangled Mark", "location": "archive"}],
        }
        built = Scenario.from_dict(scene).build_campaign(campaign, seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, scene, source="play",
        )
        self.store.create_campaign(built)
        engine = Engine(built, store=self.store, roller=FakeRoller())
        panel(engine, engine.campaign.entities["ada"])
        return engine

    def test_publish_install_play_and_reload_keep_the_scene_result(self):
        doc = scene_document()
        self.assertEqual(procedures.diagnose(doc), [])
        host = compile_profile({
            "id": "lantern-scene", "name": "Lantern scene", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))

        engine = self._open("lantern-scene-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "other")
                self.assertEqual([row["id"] for row in offer["targets"]], ["mark"])
                self.assertEqual(_offer(engine, "ada", "rest")["target"], "self")
                shown = {
                    row["id"]: row["count"]
                    for row in panel(engine, engine.campaign.entities["ada"])["zones"]
                }
                self.assertEqual(shown.get("hand"), 1)
                self.assertNotIn("mark/hand", shown)

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError):
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "interpret",
                         "target": "ada", "command_id": "interpret-self"},
                        engine,
                    )
                self.assertEqual(engine.campaign.state_signature(), before)

                won = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "target": "mark", "command_id": "interpret-mark"},
                    engine,
                )
                self.assertTrue(won["hit"])
                self.assertEqual(_pile(engine, "ada", "hand"), [])
                self.assertEqual(_pile(engine, "ada", "spent"), ["lantern_notes"])
                self.assertEqual(_pile(engine, "mark", "hand"), ["tangled_mark"])
                self.assertEqual(_track(engine, "mark"), 1)
                self.assertEqual(_track(engine, "ada"), 2)
                effort = next(
                    row["current"]
                    for row in panel(engine, engine.campaign.entities["ada"])["resources"]
                    if row["id"] == "effort"
                )
                self.assertEqual(effort, 1)

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_pile(restored, "ada", "spent"), ["lantern_notes"])
        self.assertEqual(_pile(restored, "mark", "hand"), ["tangled_mark"])
        self.assertEqual(_track(restored, "mark"), 1)
        self.assertEqual(_track(restored, "ada"), 2)

    def test_renamed_keys_and_a_hidden_target_keep_the_same_permissions(self):
        doc = scene_document(hand="grip", spent="used", track="nerve")
        self.assertEqual(procedures.diagnose(doc), [])
        engine = self._open("lantern-scene-renamed", doc, hand="grip")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                engine.campaign.entities["mark"].data["hidden"] = True
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as hidden:
                    execute_action(
                        {"type": "kernel_action", "actor": "ada", "action": "interpret",
                         "target": "mark", "command_id": "interpret-hidden"},
                        engine,
                    )
                self.assertIn("target", str(hidden.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                engine.campaign.entities["mark"].data["hidden"] = False
                won = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "interpret",
                     "target": "mark", "command_id": "interpret-renamed"},
                    engine,
                )
                self.assertTrue(won["hit"])
                self.assertEqual(_pile(engine, "mark", "grip"), ["tangled_mark"])
                self.assertEqual(_track(engine, "mark", "nerve"), 1)
                self.assertEqual(_track(engine, "ada", "nerve"), 2)
