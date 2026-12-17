"""Exercise the installed Rust executor through the real seat and shipped catalogue."""

import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from dmcore import core_bridge, systems
from dmcore.engine import Engine
from dmcore.procedure_play import panel
from dmcore.procedures import document
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore
from tests.test_live_dice import _check, _seat


class MechanicalNeutrality(unittest.TestCase):
    def test_every_shipped_profile_has_an_explicit_route(self):
        # A legacy route is migration debt. It must never count as Rust coverage.
        routes = {
            "builtin": "amber brp coc7 contextbound d20 dicebound ember-lite fate fifth fitd "
                       "fourth gumshoe gurps icrpg ore osr quorum storyteller tiny",
            "authored": "vampire-masquerade world-of-darkness year-zero",
            "declarative": "lantern-struggle relay-compact",
            "book_only": "deathtodice ui-smoke-rites",
            "procedures": "ash-ledger",
        }
        expected = {name: route for route, ids in routes.items() for name in ids.split()}
        shipped = Path(__file__).resolve().parents[1] / "rulesets"
        with patch.object(systems, "OVERLAY_DIR", shipped):
            actual = {p["id"]: p["runtime_status"] for p in systems.list_profiles()}
            self.assertEqual(actual, expected)
            self.assertEqual(set(actual), set(systems.PROFILES) | {p.stem for p in shipped.glob("*.json")})
            for name, route in actual.items():
                if route != "procedures":
                    continue
                with self.subTest(profile=name), core_bridge.python_gameplay_disabled():
                    scene = Scenario.from_dict({
                        "id": "probe", "title": "Probe", "ruleset": name,
                        "starting_location": "hall", "locations": [{"id": "hall", "name": "Hall"}],
                        "party": [{"id": "ada", "name": "Ada", "hp": 10}],
                    })
                    campaign = scene.build_campaign("probe-" + name, seed=7)
                    store = StateStore(enable_mirror=False)
                    store.create_campaign(campaign)
                    panel(Engine(campaign, store=store), campaign.entities["ada"])
                    self.assertEqual(campaign.procedure_state.get("executor"), core_bridge.RUST)
                    restored = store.load_campaign(campaign.id)
                    self.assertEqual(restored.procedure_state.get("executor"), core_bridge.RUST)

    def test_recursive_extra_faces_are_requested_once_per_command(self):
        row = _check("tide", "Tide")
        row["steps"][0].update(again=5, against={"lit": 13})
        with core_bridge.python_gameplay_disabled():
            engine = _seat(document([row], revision="tide"), "tide-roll")
            self.addCleanup(engine._overlay.cleanup)
            engine.roller.roll.side_effect = [Mock(total=n) for n in (5, 6, 2)]
            offer = panel(engine, engine.campaign.entities["pc"])
            self.assertFalse(next(a for a in offer["actions"] if a["id"] == "tide")["blocked"])
            command = {"type": "kernel_action", "actor": "pc", "action": "tide", "command_id": "wave"}
            result = execute_action(command, engine)
            self.assertEqual(result["roll"], 13)
            self.assertTrue(result["hit"])
            execute_action(command, engine)
            self.assertEqual([r.dice for r in engine.campaign.roll_log], [[5], [6], [2]])
            self.assertEqual(engine.roller.roll.call_count, 3)

    def test_repeat_rolls_keep_separate_draws_and_retries(self):
        row = _check("pulse", "Pulse")
        row["outputs"] = []
        row["steps"] = [{"op": "repeat", "max": 2, "steps": [row["steps"][0]]}]
        with core_bridge.python_gameplay_disabled():
            engine = _seat(document([row], revision="pulse"), "pulse-roll")
            self.addCleanup(engine._overlay.cleanup)
            engine.roller.roll.side_effect = [Mock(total=2), Mock(total=4)]
            command = {"type": "kernel_action", "actor": "pc", "action": "pulse", "command_id": "twice"}
            execute_action(command, engine)
            execute_action(command, engine)
            self.assertEqual([r.dice for r in engine.campaign.roll_log], [[2], [4]])
            self.assertEqual(engine.roller.roll.call_count, 2)

    def test_invalid_explosion_and_private_nested_roll_do_not_draw(self):
        from dmcore.engine import EngineError

        for key, changes in [("loop", {"again": 1}), ("secret", {"visibility": "gm"})]:
            with self.subTest(key=key), core_bridge.python_gameplay_disabled():
                row = _check(key, "Pulse")
                row["steps"][0].update(changes)
                row["outputs"] = []
                row["steps"] = [{"op": "repeat", "max": 2, "steps": [row["steps"][0]]}]
                engine = _seat(document([row], revision=key), key + "-roll")
                self.addCleanup(engine._overlay.cleanup)
                offer = panel(engine, engine.campaign.entities["pc"])
                self.assertTrue(next(a for a in offer["actions"] if a["id"] == key)["blocked"])
                with self.assertRaises(EngineError):
                    execute_action({"type": "kernel_action", "actor": "pc", "action": key}, engine)
                engine.roller.roll.assert_not_called()

    def test_cp01_renamed_dice_game_changes_reward_and_next_offer(self):
        from dmcore.procedures import construct

        def play(key, difficulty):
            cast = _check("sound", "Sound the water")
            cast["steps"][0]["against"] = {"lit": difficulty}
            cast["steps"].append({
                "op": "branch", "when": {"ref": "success"},
                "then": [{"op": "adjust", "resource": key, "amount": {"lit": 1}}],
                "else": [],
            })
            sail = construct(
                "cross", "Cross the bar",
                [{"op": "adjust", "resource": key, "amount": {"lit": -1}}],
                available={"calc": "gte", "of": [{"ref": "resource." + key}, {"lit": 1}]},
            )
            sail["player_action"] = True
            doc = document([cast, sail], revision="shoals", resources=[
                {"id": key, "label": "Depth", "min": 0, "max": 3, "initial": 0, "owner": "personal"},
            ])
            engine = _seat(doc, f"shoals-{key}-{difficulty}")
            self.addCleanup(engine._overlay.cleanup)
            engine.roller.roll.return_value.total = 4

            def state():
                view = panel(engine, engine.campaign.entities["pc"])
                depth = next(r["current"] for r in view["resources"] if r["id"] == key)
                cross = next(a for a in view["actions"] if a["id"] == "cross")
                return depth, not cross["blocked"]

            self.assertEqual(state(), (0, False))
            request = {"type": "kernel_action", "actor": "pc", "action": "sound", "command_id": "cast"}
            result = execute_action(request, engine)
            execute_action(request, engine)
            self.assertEqual(engine.roller.roll.call_count, 1)
            return result["hit"], state()

        with core_bridge.python_gameplay_disabled():
            for key in ("tide", "reaction", "spot"):
                with self.subTest(key=key):
                    self.assertEqual(play(key, 4), (True, (1, True)))
                    self.assertEqual(play(key, 5), (False, (0, False)))

    def test_cp09_a_missing_face_consumer_blocks_import(self):
        from dmcore.blank_play import change_face_document
        from dmcore.procedures import ProcedureError

        doc = change_face_document()
        step = doc["procedures"][0]["steps"][0]
        del step["resource"]
        with self.assertRaisesRegex(ProcedureError, "/resource"):
            core_bridge.import_checks({
                "id": "shoals", "name": "Shoals", "family": "blank", "sheet": "written",
                "runtime_status": "procedures", "built_in": False, "procedures": doc,
            })
