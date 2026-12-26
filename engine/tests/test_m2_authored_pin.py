"""A custom Book with an authored pinned check can open a table and keep that pin."""
import sys
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.engine import Engine, EngineError
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
from studio.build_catalog import project, save_studio_book


STARTER = {
    "version": 1,
    "setup": [["target", 4]],
    "draws": [{"count": 1, "sides": 6}],
    "resolve": [["rolled", ["sum", "$faces"]], ["margin", ["sub", "$rolled", "$target"]]],
    "report": {
        "success": ["gte", "$margin", 0], "natural": "$rolled", "total": "$rolled",
        "modifier": 0, "difficulty": "$target", "margin": "$margin", "dice": "$faces",
        "level": ["if", ["gte", "$margin", 0], "Success", "Miss"], "detail": {},
    },
}

POOL = {
    "version": 1,
    "revision": "studio-1",
    "dice": [{
        "id": "iron",
        "cap": 3,
        "faces": [{"Brawn": 2, "Insight": 1}, {"Brawn": 2, "Insight": 1}],
    }],
    "procedures": [{
        "id": "open_pool",
        "label": "Open the pool",
        "player_action": True,
        "steps": [{"op": "pool"}],
    }],
}


def scene(ruleset, campaign):
    return {
        "id": campaign, "title": "Hall", "ruleset": ruleset,
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10, "skills": {"Test": 3}}],
    }


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class AuthoredPinSeat(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)
        self.addCleanup(self.store.close)

    def _save(self, ruleset, **fields):
        systems.save_profile({"id": ruleset, "name": ruleset, "family": "blank"})
        draft = project(systems.profile_for(ruleset, book=True), {})
        mechanics = dict(draft.get("mechanics") or {})
        if "pinned_check" in fields:
            mechanics["pinned_check"] = fields["pinned_check"]
        if "procedures" in fields:
            mechanics["procedures"] = fields["procedures"]
            draft["procedures_intent"] = fields.get("procedures_intent", "replace")
        draft["mechanics"] = mechanics
        return save_studio_book(draft, {})

    def _open(self, ruleset, campaign, faces):
        source = scene(ruleset, campaign)
        built = Scenario.from_dict(source).build_campaign(campaign, seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, source, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=FakeRoller(faces)), built

    def test_authored_pin_seats_runs_and_survives_reload(self):
        saved = self._save("pin-house", pinned_check=deepcopy(STARTER))
        self.assertEqual(saved["runtime_status"], "authored")
        self.assertTrue(saved["runs"])
        self.assertEqual(systems.resolve_runtime("pin-house")["kind"], "authored")
        pin = systems.check_snapshot("pin-house")
        self.assertEqual(pin["spec"]["program"]["setup"][0][1], 4)
        with core_bridge.python_gameplay_disabled():
            engine, built = self._open("pin-house", "pin-seat", [6])
            self.assertEqual(built.runtime["kind"], "checks")
            self.assertEqual(built.runtime["spec"]["program"]["setup"][0][1], 4)
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "check", "actor": "absent", "ability": "Test", "command_id": "refusal"},
                    engine,
                )
            self.assertFalse(engine.campaign.roll_log)
            played = execute_action(
                {"type": "check", "actor": "ada", "ability": "Test", "command_id": "attempt"},
                engine,
            )
            self.assertTrue(played["result"]["success"])
            held = deepcopy(engine.campaign.runtime)
            with patch.object(systems, "check_snapshot", side_effect=AssertionError):
                restored = Engine(self.store.load_campaign("pin-seat"), store=self.store)
                self.assertEqual(restored.campaign.runtime, held)
                again = execute_action(
                    {"type": "check", "actor": "ada", "ability": "Test", "command_id": "attempt"},
                    restored,
                )
                self.assertEqual(again, dict(played, duplicate=True))
        changed = deepcopy(STARTER)
        changed["setup"][0][1] = 20
        self._save("pin-house", pinned_check=changed)
        with core_bridge.python_gameplay_disabled():
            old = Engine(self.store.load_campaign("pin-seat"), store=self.store, roller=FakeRoller([6]))
            self.assertEqual(old.campaign.runtime["spec"]["program"]["setup"][0][1], 4)
            fresh, built = self._open("pin-house", "pin-later", [6])
            self.assertEqual(built.runtime["spec"]["program"]["setup"][0][1], 20)
            missed = execute_action(
                {"type": "check", "actor": "ada", "ability": "Test", "command_id": "later"},
                fresh,
            )
            self.assertFalse(missed["result"]["success"])
        self.assertEqual(systems.profile_for("dicebound")["check_program"], "addition")

    def test_procedures_and_a_pinned_check_seat_together(self):
        self._save(
            "both-house",
            pinned_check=deepcopy(STARTER),
            procedures=deepcopy(POOL),
            procedures_intent="replace",
        )
        self.assertEqual(systems.resolve_runtime("both-house")["kind"], "procedures")
        with core_bridge.python_gameplay_disabled():
            engine, built = self._open("both-house", "both-seat", [6])
            self.assertEqual(built.runtime["kind"], "checks")
            self.assertEqual(built.runtime["procedures"]["kind"], "procedures")
            self.assertEqual(
                built.runtime["procedures"]["document"]["dice"][0]["faces"][0],
                {"Brawn": 2, "Insight": 1},
            )
            played = execute_action(
                {"type": "check", "actor": "ada", "ability": "Test", "command_id": "both-check"},
                engine,
            )
            self.assertTrue(played["result"]["success"])
            opened = execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "open_pool",
                 "command_id": "both-pool"},
                engine,
            )
            self.assertEqual(opened["outcome"]["id"], "resolved")
            pool = engine.campaign.procedure_state["pool"]["ada"]
            self.assertEqual(pool, {"Brawn": 2, "Insight": 1})
            held = deepcopy(engine.campaign.runtime)
            restored = Engine(self.store.load_campaign("both-seat"), store=self.store)
            self.assertEqual(restored.campaign.runtime, held)
            self.assertEqual(restored.campaign.procedure_state["pool"]["ada"], pool)

    def test_combined_faces_are_refused_when_they_exceed_the_cap(self):
        over = deepcopy(POOL)
        over["dice"][0]["faces"][0] = {"Brawn": 2, "Insight": 2}
        found = procedures.diagnose(over)
        self.assertTrue(any("at most 3" in row["message"] for row in found), found)
        self.assertEqual(procedures.diagnose(POOL), [])
