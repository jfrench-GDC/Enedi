"""A seated custom die rolls its authored faces, and a condition modifies only its action."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from dmcore import systems
from dmcore.engine import Engine
from dmcore.procedure_play import panel
from dmcore.procedures import construct, diagnose, document
from dmcore.scenario import Location, Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore


def _check(name, label):
    row = construct(
        name, label,
        [
            {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6, "against": {"lit": 4}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gte", "of": [{"read": "roll", "reading": "margin"}, {"lit": 0}]}},
        ],
        outputs=[{"name": "success", "type": "boolean"}],
    )
    row["player_action"] = True
    return row


def _seat(body, ruleset):
    folder = tempfile.TemporaryDirectory()
    with patch.object(systems, "OVERLAY_DIR", Path(folder.name)):
        systems.save_profile({
            "id": ruleset, "name": ruleset, "family": "blank",
            "procedures": body, "procedures_intent": "replace",
        })
        scenario = Scenario(
            "room", "Room", ruleset, starting_location="hall",
            locations={"hall": Location("hall", "Hall")},
            party=[{"id": "pc", "name": "Charles", "hp": 10}],
        )
        engine = Engine(
            scenario.build_campaign("camp-" + ruleset),
            store=StateStore(enable_mirror=False),
        )
    engine.roller = Mock()
    engine._overlay = folder
    return engine


class TestLiveDice(unittest.TestCase):
    def test_a_custom_die_uses_the_campaign_roller_for_its_faces(self):
        row = _check("omen-check", "Omen")
        row["steps"][0]["instrument"] = "omen"
        body = document([row], revision="omen")
        body["instruments"] = [{"id": "omen", "label": "Omen", "faces": [
            {"value": {"number": 99}, "weight": 1},
            {"value": {"symbol": "omen"}, "weight": 1},
        ]}]
        self.assertFalse(diagnose(body))
        engine = _seat(body, "omen-live")
        self.addCleanup(engine._overlay.cleanup)
        engine.roller.roll.return_value.total = 1
        offered = panel(engine, engine.campaign.entities["pc"])
        action = next(item for item in offered["actions"] if item["id"] == "omen-check")
        self.assertEqual(action["blocked"], "")
        result = execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "omen-check"}, engine,
        )
        engine.roller.roll.assert_called_once_with("1d2")
        self.assertEqual(result["roll"], 99)
        self.assertEqual(engine.campaign.roll_log[-1].dice, [99])
        self.assertEqual(engine.campaign.roll_log[-1].formula, "1d2")

    def test_a_symbol_face_reaches_the_roll_log(self):
        row = _check("omen-check", "Omen")
        row["steps"][0]["instrument"] = "omen"
        body = document([row], revision="omen-symbol")
        body["instruments"] = [{"id": "omen", "label": "Omen", "faces": [
            {"value": {"number": 99}, "weight": 1},
            {"value": {"symbol": "omen"}, "weight": 1},
        ]}]
        engine = _seat(body, "omen-symbol")
        self.addCleanup(engine._overlay.cleanup)
        engine.roller.roll.return_value.total = 2
        result = execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "omen-check"}, engine,
        )
        self.assertEqual(result["roll"], 0)
        self.assertEqual(engine.campaign.roll_log[-1].dice, ["omen"])
        self.assertEqual(engine.campaign.roll_log[-1].total, 0)

    def test_a_condition_modifies_its_action_and_leaves_the_others_open(self):
        search = _check("search", "Search")
        look = _check("look", "Look")
        mark = construct(
            "mark", "Mark",
            [{"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 1}}],
        )
        mark["player_action"] = True
        body = document(
            [search, look, mark],
            revision="frightened",
            conditions=[{
                "id": "frightened",
                "label": "Frightened",
                "modifiers": [{"target": "search", "delta": -2}],
            }],
        )
        self.assertFalse(diagnose(body))
        engine = _seat(body, "frightened-live")
        self.addCleanup(engine._overlay.cleanup)
        engine.roller.roll.return_value.total = 4
        pc = engine.campaign.entities["pc"]

        def blocked():
            offered = {row["id"]: row["blocked"] for row in panel(engine, pc)["actions"]}
            return offered

        before = blocked()
        self.assertEqual(before["search"], "")
        self.assertEqual(before["look"], "")
        self.assertEqual(before["mark"], "")
        execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
        after = blocked()
        self.assertEqual(after["search"], "")
        self.assertEqual(after["look"], "")
        searched = execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "search"}, engine,
        )
        looked = execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "look"}, engine,
        )
        self.assertFalse(searched["hit"])
        self.assertTrue(looked["hit"])
        self.assertEqual(
            [call.args[0] for call in engine.roller.roll.call_args_list],
            ["1d6", "1d6"],
        )
