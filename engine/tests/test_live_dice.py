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

    def _frightened(self, turns, ruleset):
        search = _check("search", "Search")
        mark = construct(
            "mark", "Mark",
            [{"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": turns}}],
        )
        mark["player_action"] = True
        search["player_action"] = True
        body = document(
            [search, mark],
            revision="frightened-" + str(turns),
            conditions=[{
                "id": "frightened",
                "label": "Frightened",
                "modifiers": [{"target": "search", "delta": -2}],
            }],
        )
        engine = _seat(body, ruleset)
        self.addCleanup(engine._overlay.cleanup)
        engine.roller.roll.return_value.total = 4
        return engine

    def _bonus(self, engine):
        from dmcore.procedure_play import TableRunner

        runner = TableRunner(engine)
        return sum(part[1] for part in runner._condition_bonus({"actor": "pc", "id": "search"}))

    def _reload(self, engine):
        restored = Engine(engine.store.load_campaign(engine.campaign.id), store=engine.store)
        restored.roller = Mock()
        restored.roller.roll.return_value.total = 4
        restored._overlay = engine._overlay
        return restored

    def test_custom_faces_a_condition_modifier_and_one_turn_expiry_survive_a_reload(self):
        """04. Custom faces, a condition modifier, and one-turn expiry survive a reload."""
        from dmcore.procedure_play import advance_turn

        omen = _check("omen-check", "Omen")
        omen["steps"][0]["instrument"] = "omen"
        search = _check("search", "Search")
        mark = construct(
            "mark", "Mark",
            [{"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 1}}],
        )
        mark["player_action"] = True
        body = document(
            [omen, search, mark],
            revision="survive",
            conditions=[{
                "id": "frightened",
                "label": "Frightened",
                "modifiers": [{"target": "search", "delta": -2}],
            }],
        )
        body["instruments"] = [{"id": "omen", "label": "Omen", "faces": [
            {"value": {"number": 99}, "weight": 1},
            {"value": {"symbol": "omen"}, "weight": 1},
        ]}]
        self.assertFalse(diagnose(body))
        engine = _seat(body, "survive-reload")
        self.addCleanup(engine._overlay.cleanup)
        engine.roller.roll.return_value.total = 1
        execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "omen-check"}, engine,
        )
        engine = self._reload(engine)
        self.assertEqual(engine.campaign.roll_log[-1].dice, [99])
        self.assertEqual(engine.campaign.roll_log[-1].formula, "1d2")

        execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
        engine = self._reload(engine)
        self.assertEqual(self._bonus(engine), -2)
        self.assertEqual(engine.campaign.procedure_state["conditions"][0]["duration"]["turns"], 1)
        advance_turn(engine)
        engine = self._reload(engine)
        self.assertEqual(engine.campaign.procedure_state.get("conditions") or [], [])
        self.assertEqual(self._bonus(engine), 0)

    def test_a_one_turn_condition_expires_across_save_and_reload(self):
        from dmcore import core_bridge
        from dmcore.procedure_play import TableRunner, advance_turn

        engine = self._frightened(1, "frightened-expire")
        execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
        engine = self._reload(engine)
        self.assertEqual(self._bonus(engine), -2)
        self.assertEqual(engine.campaign.procedure_state["conditions"][0]["duration"]["turns"], 1)
        counted = TableRunner(engine)
        counted.tick()
        counted.tick()
        self.assertEqual(
            sum(part[1] for part in counted._condition_bonus({"actor": "pc", "id": "search"})),
            0,
        )
        if core_bridge.rust_available():
            rusted = core_bridge.tick(core_bridge.RUST, TableRunner(engine).to_dict())
            self.assertEqual(rusted["conditions"], [])
            self.assertTrue(any(event.get("expired") == "frightened" for event in rusted["events"]))
        turned = advance_turn(engine)
        self.assertTrue(any(event.get("expired") == "frightened" for event in turned["events"]))
        engine = self._reload(engine)
        self.assertEqual(engine.campaign.procedure_state.get("conditions") or [], [])
        self.assertEqual(self._bonus(engine), 0)
        searched = execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "search"}, engine,
        )
        self.assertTrue(searched["hit"])

    def test_a_saved_condition_counts_down_one_turn_at_a_time(self):
        from dmcore.procedure_play import advance_turn

        engine = self._frightened(2, "frightened-two")
        execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
        engine = self._reload(engine)
        advance_turn(engine)
        engine = self._reload(engine)
        self.assertEqual(self._bonus(engine), -2)
        self.assertEqual(engine.campaign.procedure_state["conditions"][0]["duration"]["turns"], 1)
        advance_turn(engine)
        engine = self._reload(engine)
        self.assertEqual(self._bonus(engine), 0)
        self.assertEqual(engine.campaign.procedure_state.get("conditions") or [], [])

    def test_a_condition_held_until_removed_survives_ticks_and_reload(self):
        from dmcore import core_bridge
        from dmcore.procedures import Runner, run

        mark = construct(
            "mark", "Mark",
            [{"op": "condition", "id": "frightened", "target": "self",
              "duration": {"until": "removed"}}],
        )
        body = document([mark], revision="until", conditions=[{
            "id": "frightened", "label": "Frightened",
            "modifiers": [{"target": "search", "delta": -2}],
        }])
        saved = json_session(run(body, "mark", {"actor": "pc"}))
        restored = Runner.from_dict(saved)
        restored.tick()
        restored.tick()
        self.assertEqual(restored.conditions[0]["id"], "frightened")
        if core_bridge.rust_available():
            rusted = core_bridge.tick(core_bridge.RUST, saved)
            self.assertEqual(rusted["conditions"][0]["duration"], {"until": "removed"})


def json_session(result):
    import json
    return json.loads(json.dumps(result["session"]))
