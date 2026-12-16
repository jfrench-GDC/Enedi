"""Rust runs a supported campaign while Python gameplay evaluation is off.

The host may assemble the seat snapshot and keep the action log. It may not
decide eligibility, affordability, or whether a repeated command ticks again.
"""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore


def _book():
    mark = procedures.construct("mark", "Mark", [
        {"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 2}},
    ])
    mark["player_action"] = True
    spend = procedures.construct("spend", "Spend", [
        {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
    ], cost=[{"resource": "light", "amount": 1}])
    spend["player_action"] = True
    return procedures.document(
        [mark, spend],
        revision="authority",
        resources=[{"id": "light", "label": "Light", "initial": 0, "max": 2, "owner": "personal"}],
        conditions=[{
            "id": "frightened", "label": "Frightened",
            "modifiers": [{"target": "mark", "delta": -2}],
        }],
    )


def _turns(engine) -> int | None:
    rows = engine.campaign.procedure_state.get("conditions") or []
    if not rows:
        return None
    return int((rows[0].get("duration") or {}).get("turns") or 0)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustAuthority(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)
        systems.save_profile({
            "id": "authority", "name": "Authority", "family": "blank",
            "procedures": _book(), "procedures_intent": "replace",
        })
        document = {
            "id": "room", "title": "Room", "ruleset": "authority", "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Charles", "hp": 10}],
            "facts": [],
        }
        scenario = Scenario.from_dict(document)
        campaign = scenario.build_campaign("authority", seed=7)
        campaign.seed = 7
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = self.store.upsert_scenario_version(
            "room", document, source="play",
        )
        self.store.create_campaign(campaign)
        self.engine = Engine(campaign, store=self.store, roller=Roller(seed=7))

    def test_a_new_seat_is_pinned_before_its_first_projection(self):
        self.assertEqual(self.engine.campaign.procedure_state, {})
        with patch.object(core_bridge, "offers", wraps=core_bridge.offers) as offers:
            view = panel(self.engine, self.engine.campaign.entities["pc"])
        self.assertGreaterEqual(offers.call_count, 1)
        self.assertEqual(self.engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
        saved = self.store.load_campaign(self.engine.campaign.id)
        self.assertEqual(saved.procedure_state.get("executor"), core_bridge.RUST)
        blocked = {row["id"]: row["blocked"] for row in view["actions"]}
        self.assertEqual(blocked["spend"], "Insufficient Light")
        self.assertFalse(blocked["mark"])
        self.assertFalse(blocked["end-turn"])

    def test_python_evaluation_stays_out_of_the_supported_lifecycle(self):
        engine = self.engine
        with core_bridge.python_gameplay_disabled():
            offered = panel(engine, engine.campaign.entities["pc"])
            self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
            self.assertFalse(next(row["blocked"] for row in offered["actions"] if row["id"] == "mark"))
            with self.assertRaises(EngineError) as refused:
                execute_action({"type": "kernel_action", "actor": "pc", "action": "spend"}, engine)
            self.assertIn("Insufficient Light", str(refused.exception))
            self.assertEqual(_turns(engine), None)

            execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
            self.assertEqual(_turns(engine), 2)
            execute_action(
                {"type": "advance_turn", "command_id": "same-turn"}, engine,
            )
            self.assertEqual(_turns(engine), 1)
            again = execute_action(
                {"type": "advance_turn", "command_id": "same-turn"}, engine,
            )
            self.assertEqual(_turns(engine), 1)
            self.assertTrue(again.get("duplicate") or again.get("ok"))
            log = self.store.load_action_log(engine.campaign.id)
            self.assertEqual(
                [row["spec"]["type"] for row in log],
                ["kernel_action", "kernel_action", "advance_turn"],
            )
            with self.assertRaises(EngineError) as conflict:
                execute_action(
                    {"type": "advance_turn", "command_id": "same-turn", "note": "other"},
                    engine,
                )
            self.assertIn("payload conflict", str(conflict.exception))
            self.assertEqual(_turns(engine), 1)
            self.assertEqual(len(self.store.load_action_log(engine.campaign.id)), 3)

            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

        kept = self.store.load_campaign(engine.campaign.id)
        self.assertEqual(int(kept.procedure_state["conditions"][0]["duration"]["turns"]), 1)
        self.assertIn("same-turn", kept.procedure_state.get("command_log") or {})
        receipt_digest = kept.procedure_state["command_log"]["same-turn"]["digest"]
        self.assertTrue(receipt_digest)


if __name__ == "__main__":
    unittest.main()
