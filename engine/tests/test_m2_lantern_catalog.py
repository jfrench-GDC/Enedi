"""New lantern-struggle campaigns play the generated procedure document."""

import unittest
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, kernels, procedures, systems
from dmcore.engine import Engine, EngineError
from dmcore.procedure_play import panel
from dmcore.scenario import load_scenario
from dmcore.session import execute_action
from dmcore.state import StateStore, pin_declarative_runtime

from tests._util import FakeRoller

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "tests" / "python_games" / "scenarios" / "fixtures" / "lantern_struggle.yaml"


def _value(engine, key):
    return (engine.campaign.procedure_state.get("values") or {}).get(key)


def _pile(engine, actor, zone="hand"):
    return (engine.campaign.procedure_state.get("zones") or {}).get(f"{actor}/{zone}")


class CatalogLanternProcedurePlay(unittest.TestCase):
    def setUp(self):
        overlay = patch.object(systems, "OVERLAY_DIR", ROOT / "tests" / "python_games" / "rulesets")
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)
        self.scenario = load_scenario(str(FIXTURE))

    def _open(self, name, face=1):
        campaign = self.scenario.build_campaign(name, seed=7)
        campaign.seed = 7
        campaign.deterministic = True
        campaign.play_source = "human"
        self.store.create_campaign(campaign)
        engine = Engine(campaign, store=self.store, roller=FakeRoller([face]))
        panel(engine, engine.campaign.entities["pc"])
        return engine

    def test_new_campaigns_play_the_procedure_route_and_old_pins_stay_declarative(self):
        runtime = systems.resolve_runtime("lantern-struggle")
        self.assertEqual(runtime["kind"], "procedures")
        profile = systems.profile_for("lantern-struggle", book=True)
        self.assertEqual(profile["kernels"]["host"], kernels.HOST)
        ids = [row["id"] for row in runtime["document"]["procedures"]]
        for name in ("refresh", "strike", "survey", "interpret", "unravel"):
            self.assertIn(name, ids)
        engine = self._open("lantern-catalog-route")
        self.assertEqual(engine.campaign.runtime["kind"], "procedures")
        shown = {
            row["id"]: row["count"]
            for row in panel(engine, engine.campaign.entities["pc"])["zones"]
        }
        self.assertEqual(shown.get("hand"), 1)
        self.assertNotIn("mark/hand", shown)

        legacy = pin_declarative_runtime(profile["kernels"], profile["revision"])
        old = self.scenario.build_campaign("lantern-catalog-old", pinned_runtime=legacy)
        self.assertEqual(old.runtime["kind"], "declarative")
        self.assertEqual(old.entities["mark"].data["kernel_hand"], ["tangled_mark"])

    def test_catalogue_actions_keep_kernel_outcomes_without_python(self):
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                engine = self._open("lantern-catalog-interpret")
                won = execute_action(
                    {"type": "kernel_action", "actor": "pc", "action": "interpret",
                     "target": "mark", "command_id": "interpret"},
                    engine,
                )
                self.assertEqual(won["kind"], "kernel_action")
                self.assertEqual(_pile(engine, "pc"), [])
                self.assertEqual(_pile(engine, "pc", "spent"), ["lantern_notes"])
                self.assertEqual(_pile(engine, "mark"), ["tangled_mark"])
                self.assertEqual(_value(engine, '["pc", "effort"]'), 1)
                self.assertEqual(_value(engine, '["track", "mark", "resolve"]'), 1)
                self.assertEqual(_value(engine, '["track", "pc", "resolve"]'), 2)

                engine = self._open("lantern-catalog-unravel")
                execute_action(
                    {"type": "kernel_action", "actor": "pc", "action": "unravel",
                     "target": "mark", "command_id": "unravel"},
                    engine,
                )
                self.assertEqual(_value(engine, '["track", "mark", "alarm"]'), 1)
                self.assertEqual(_pile(engine, "mark"), ["tangled_mark"])

                engine = self._open("lantern-catalog-refresh")
                execute_action(
                    {"type": "kernel_action", "actor": "pc", "action": "refresh",
                     "command_id": "refresh"},
                    engine,
                )
                self.assertEqual(_value(engine, '["pc", "effort"]'), 3)

                engine = self._open("lantern-catalog-strike", face=15)
                hit = execute_action(
                    {"type": "kernel_action", "actor": "pc", "action": "strike",
                     "target": "mark", "command_id": "strike-hit"},
                    engine,
                )
                self.assertTrue(hit["hit"])
                self.assertEqual(_value(engine, '["mark", "guard"]'), 3)

                engine = self._open("lantern-catalog-survey", face=1)
                execute_action(
                    {"type": "kernel_action", "actor": "pc", "action": "survey",
                     "command_id": "survey"},
                    engine,
                )
                self.assertEqual(_value(engine, '["track", "pc", "alarm"]'), 2)

    def test_a_refused_play_reload_and_renamed_hands_keep_the_result(self):
        engine = self._open("lantern-catalog-refuse")
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "interpret",
                 "target": "pc", "command_id": "self"},
                engine,
            )
        shown = {
            row["id"]: row["count"]
            for row in panel(engine, engine.campaign.entities["pc"])["zones"]
        }
        self.assertEqual(shown.get("hand"), 1)

        engine = self._open("lantern-catalog-reload")
        execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "interpret",
             "target": "mark", "command_id": "keep"},
            engine,
        )
        restored = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
        self.assertEqual(_pile(restored, "pc", "spent"), ["lantern_notes"])
        self.assertEqual(_pile(restored, "mark"), ["tangled_mark"])
        self.assertEqual(_value(restored, '["track", "mark", "resolve"]'), 1)

        engine = self._open("lantern-catalog-import")
        doc = deepcopy(engine.campaign.runtime["document"])
        self.assertEqual(procedures.diagnose(doc), [])
        imported = core_bridge.import_checks({
            "id": "lantern-struggle", "name": "Lantern Struggle", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        })
        interpret = next(
            row for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "interpret"
        )
        ops = [step.get("op") for step in interpret["steps"]]
        self.assertIn("diff", ops)
        self.assertIn("hold", ops)
        survey = next(
            row for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "survey"
        )
        self.assertEqual(survey["steps"][0]["op"], "sum")
        self.assertTrue(any(step.get("op") == "when_calc" for step in survey["steps"]))
        starts = next(
            zone["starts"] for zone in imported["draft"]["rules"]["zones"]
            if zone["id"] == "hand"
        )
        self.assertEqual(starts["pc"], ["lantern_notes"])
        self.assertEqual(starts["mark"], ["tangled_mark"])
        cards = imported["draft"]["rules"].get("cards") or []
        self.assertTrue(any(row["id"] == "lantern_notes" and row.get("icons") for row in cards))
        host = core_bridge.host_plan(imported["draft"])
        self.assertTrue(host["ok"], host.get("diagnostics"))
        hand = next(zone for zone in host["plan"]["zones"] if zone["id"] == "hand")
        self.assertEqual(hand["owner"], "personal")
        self.assertEqual(hand["starts"]["mark"], ["tangled_mark"])
        self.assertTrue(any(card["id"] == "lantern_notes" for card in host["plan"]["cards"]))
        sampled = procedures.dispatch({
            "command": "sample",
            "document": doc,
            "procedure": "interpret",
            "actor": "pc",
            "seat": "pc",
            "target": "mark",
            "seed": 1,
        })
        self.assertFalse(sampled.get("diagnostics"), sampled)
        self.assertEqual((sampled.get("result") or {}).get("status"), "completed", sampled)
        result = sampled.get("result") or {}
        zones = result.get("zones") or {}
        self.assertEqual(zones.get("pc.zone.hand") or zones.get("pc/hand"), [])
        self.assertEqual(
            zones.get("pc.zone.spent") or zones.get("pc/spent"),
            ["lantern_notes"],
        )
        self.assertEqual(
            zones.get("mark.zone.hand") or zones.get("mark/hand"),
            ["tangled_mark"],
        )
