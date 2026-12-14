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
from dmcore.systems import PROFILES


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "scenarios" / "fixtures" / "lantern_struggle.yaml"


class TestComposedKernels(unittest.TestCase):
    def test_fixture_profile_is_declarative_not_native(self) -> None:
        self.assertNotIn("lantern-struggle", PROFILES)
        profile = systems.profile_for("lantern-struggle", book=True)
        self.assertTrue(profile["engine"])
        self.assertEqual(profile["runtime_status"], "declarative")
        self.assertEqual(profile["kernel_host"], kernels.HOST)
        self.assertIn("card_struggle", profile["kernels"])
        runtime = systems.resolve_runtime("lantern-struggle")
        self.assertEqual(runtime["kind"], "declarative")
        self.assertEqual(runtime["spec"]["card_struggle"]["hand"], ["lantern_notes"])

    def test_fixture_desk_legal_spend_and_unaffordable_refuse(self) -> None:
        scenario = load_scenario(str(FIXTURE))
        self.assertEqual(scenario.ruleset, "lantern-struggle")
        issues = [i for i in scenario.validate() if not str(i).startswith("warning:")]
        self.assertEqual(issues, [])

        campaign = scenario.build_campaign("lantern-p3")
        engine = Engine(campaign, roller=Roller(seed=0))
        self.assertIsNotNone(engine.kernel_spec)
        self.assertIsNone(engine._quorum_protocol)
        self.assertEqual(campaign.entities["pc"].data["kernel_hand"], ["lantern_notes"])
        self.assertEqual(campaign.entities["mark"].data["kernel_hand"], ["tangled_mark"])

        ok = execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "interpret", "target": "mark"},
            engine,
        )
        self.assertEqual(ok["outcome"]["id"], "win")
        self.assertEqual(ok["struggle"]["card"], "lantern_notes")
        self.assertEqual(campaign.entities["pc"].data["kernel_hand"], [])
        self.assertEqual(campaign.entities["pc"].data["kernel_resources"]["effort"], 1)
        self.assertEqual(campaign.entities["mark"].data["kernel_tracks"]["resolve"], 1)

        # Fresh campaign: unaffordable refuse leaves typed state untouched.
        broke = scenario.build_campaign("lantern-broke")
        broke.entities["pc"].data["kernel_resources"]["effort"] = 0
        engine = Engine(broke, roller=Roller(seed=0))
        before = broke.to_dict()
        with self.assertRaises(EngineError) as raised:
            execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "interpret", "target": "mark"},
                engine,
            )
        self.assertIn("Not enough resources", str(raised.exception))
        self.assertEqual(broke.to_dict(), before)
        self.assertIsNone(engine.last_result)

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
