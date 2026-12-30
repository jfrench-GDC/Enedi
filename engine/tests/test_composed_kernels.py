"""Platform P3: author-composed card/icon struggle profile playable end-to-end."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest import mock

from dmcore import kernels, systems
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.scenario import load_scenario
from dmcore.session import execute_action
from dmcore.procedure_play import panel
from dmcore.state import pin_declarative_runtime
from dmcore.systems import PROFILES


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "tests" / "python_games" / "scenarios" / "fixtures" / "lantern_struggle.yaml"


class TestComposedKernels(unittest.TestCase):
    def test_fixture_profile_is_declarative_not_native(self) -> None:
        self.assertNotIn("lantern-struggle", PROFILES)
        profile = systems.profile_for("lantern-struggle", book=True)
        self.assertTrue(profile["engine"])
        self.assertEqual(profile["runtime_status"], "procedures")
        self.assertEqual(profile["kernel_host"], kernels.HOST)
        self.assertIn("card_struggle", profile["kernels"])
        runtime = systems.resolve_runtime("lantern-struggle")
        self.assertEqual(runtime["kind"], "procedures")
        self.assertEqual(profile["kernels"]["card_struggle"]["hand"], ["lantern_notes"])

    def test_fixture_desk_legal_spend_and_unaffordable_refuse(self) -> None:
        scenario = load_scenario(str(FIXTURE))
        self.assertEqual(scenario.ruleset, "lantern-struggle")
        issues = [i for i in scenario.validate() if not str(i).startswith("warning:")]
        self.assertEqual(issues, [])

        campaign = scenario.build_campaign("lantern-p3")
        engine = Engine(campaign, roller=Roller(seed=0))
        self.assertEqual(campaign.runtime["kind"], "procedures")
        self.assertIsNone(engine._quorum_protocol)
        shown = {row["id"]: row["count"] for row in panel(engine, campaign.entities["pc"])["zones"]}
        self.assertEqual(shown.get("hand"), 1)
        self.assertNotIn("mark/hand", shown)

        ok = execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "interpret", "target": "mark"},
            engine,
        )
        self.assertEqual(ok["kind"], "kernel_action")
        self.assertEqual(campaign.procedure_state["zones"]["pc/hand"], [])
        self.assertEqual(campaign.procedure_state["zones"]["mark/hand"], ["tangled_mark"])
        self.assertEqual(campaign.procedure_state["values"]['["pc", "effort"]'], 1)
        self.assertEqual(campaign.procedure_state["values"]['["track", "mark", "resolve"]'], 1)

        # Fresh campaign: unaffordable refuse leaves typed state untouched.
        broke = scenario.build_campaign("lantern-broke")
        engine = Engine(broke, roller=Roller(seed=0))
        panel(engine, broke.entities["pc"])
        from dmcore.procedure_play import ensure_executor
        ensure_executor(engine)
        broke.procedure_state.setdefault("values", {})['["pc", "effort"]'] = 0
        with self.assertRaises(EngineError) as raised:
            execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "interpret", "target": "mark"},
                engine,
            )
        self.assertTrue(str(raised.exception))
        shown = {row["id"]: row["count"] for row in panel(engine, broke.entities["pc"])["zones"]}
        self.assertEqual(shown.get("hand"), 1)

    def test_unknown_icon_rejected_on_save(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            with mock.patch.object(systems, "OVERLAY_DIR", Path(tmp)):
                bad = kernels.card_starter()
                bad["card_struggle"]["icons"] = ["scroll", "made_up"]
                with self.assertRaises(ValueError) as raised:
                    systems.save_profile({
                        "name": "Bad Icons", "family": "blank", "kernels": bad,
                    })
                self.assertRegex(str(raised.exception), r"icons\[1\]")

                book = systems.save_profile({"name": "Book Only", "family": "blank"})
                self.assertFalse(book["engine"])
                self.assertEqual(book["runtime_status"], "book_only")
                self.assertNotIn("kernels", systems._read_overlay(book["id"]) or {})


if __name__ == "__main__":
    unittest.main()
