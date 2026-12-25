"""Live Rust offers for family instruments, repeat rolls, explosions and targets.

A rust-pinned seat offers a known family call, a Storyteller roll, a repeat
threshold and an exploding numeric die. Unknown calls, ignored family keys,
private steps, a condition aimed at another seat, and a hidden or unpermitted
target stay refused. A Python pin still refuses family and Storyteller rolls.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from dmcore import core_bridge, procedures, systems
from dmcore.engine import Engine, EngineError
from dmcore.procedure_play import panel
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests.test_m2_strike import _offer


def _player(proc_id, label, steps, **kwargs):
    row = procedures.construct(proc_id, label, steps, **kwargs)
    row["player_action"] = True
    return row


def _family_check(proc_id="check", *, dc=12, call="check"):
    return _player(proc_id, "Check", [
        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20,
         "instrument": "family", "family": "d20", "call": call,
         "with": {"modifier": {"lit": 1}, "dc": {"lit": dc}}},
        {"op": "set", "name": "success", "type": "boolean",
         "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}},
    ], outputs=[{"name": "success", "type": "boolean"}])


def _storyteller_roll():
    return _player("pool", "Pool", [
        {"op": "roll", "as": "check", "count": {"lit": 3}, "sides": 10,
         "instrument": "storyteller", "mode": "successes",
         "difficulty": {"lit": 6}, "again": 10, "cancel_ones": False, "botch": False},
        {"op": "set", "name": "success", "type": "boolean",
         "value": {"calc": "gte", "of": [{"read": "check", "reading": "successes"}, {"lit": 1}]}},
    ], outputs=[{"name": "success", "type": "boolean"}])


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class LiveOfferRestrictions(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)
        self.addCleanup(self.store.close)

    def _open(self, campaign, doc, *, party=None, executor=None):
        systems.save_profile({
            "id": "offers", "name": "Offers", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Hall", "ruleset": "offers",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": party or [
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
        if executor:
            built.procedure_state = dict(built.procedure_state or {})
            built.procedure_state["executor"] = executor
        self.store.create_campaign(built)
        return Engine(built, store=self.store)

    def _reload(self, engine):
        restored = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
        restored.roller = engine.roller
        return restored

    def test_a_family_check_is_offered_played_retried_and_reloaded(self):
        doc = procedures.document([_family_check()], revision="family-check")
        with core_bridge.python_gameplay_disabled():
            engine = self._open("family-hit", doc, party=[{"id": "ada", "name": "Ada", "hp": 10}])
            engine.roller = Mock()
            engine.roller.roll.return_value.total = 12
            offer = _offer(engine, "ada", "check")
            self.assertEqual(offer["blocked"], "")
            self.assertEqual(offer["target"], "self")
            request = {"type": "kernel_action", "actor": "ada", "action": "check",
                       "command_id": "family-1"}
            result = execute_action(request, engine)
            self.assertTrue(result["hit"])
            self.assertEqual(result["roll"], 12)
            engine = self._reload(engine)
            execute_action(request, engine)
            self.assertEqual(engine.roller.roll.call_count, 1)
            self.assertEqual([list(row.dice) for row in engine.campaign.roll_log], [[12]])

            miss = self._open("family-miss", procedures.document(
                [_family_check(dc=20)], revision="family-miss",
            ), party=[{"id": "ada", "name": "Ada", "hp": 10}])
            miss.roller = Mock()
            miss.roller.roll.return_value.total = 5
            missed = execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "check",
                 "command_id": "family-miss"},
                miss,
            )
            self.assertFalse(missed["hit"])
            self.assertEqual(missed["roll"], 5)

    def test_an_unknown_family_call_does_not_draw(self):
        doc = procedures.document([_family_check(call="not-a-call")], revision="unknown-call")
        with core_bridge.python_gameplay_disabled():
            engine = self._open("unknown-call", doc, party=[{"id": "ada", "name": "Ada", "hp": 10}])
            engine.roller = Mock()
            self.assertTrue(_offer(engine, "ada", "check")["blocked"])
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "check",
                     "command_id": "unknown-1"},
                    engine,
                )
            engine.roller.roll.assert_not_called()
            self.assertFalse(engine.campaign.roll_log)

    def test_a_storyteller_roll_is_offered_and_keeps_its_faces(self):
        doc = procedures.document([_storyteller_roll()], revision="story-pool")
        with core_bridge.python_gameplay_disabled():
            engine = self._open("story-pool", doc, party=[{"id": "ada", "name": "Ada", "hp": 10}])
            engine.roller = Mock()
            engine.roller.roll.side_effect = [Mock(total=n) for n in (10, 8, 3)]
            self.assertEqual(_offer(engine, "ada", "pool")["blocked"], "")
            request = {"type": "kernel_action", "actor": "ada", "action": "pool",
                       "command_id": "story-1"}
            result = execute_action(request, engine)
            self.assertTrue(result["hit"])
            engine = self._reload(engine)
            execute_action(request, engine)
            self.assertEqual(engine.roller.roll.call_count, 3)
            self.assertEqual([list(row.dice) for row in engine.campaign.roll_log], [[10, 8, 3]])

    def test_repeat_and_exploding_numeric_rolls_stay_offered(self):
        from tests.test_live_dice import _check

        again = _check("tide", "Tide")
        again["steps"][0].update(again=5, against={"lit": 13})
        explode = _check("burst", "Burst")
        explode["steps"][0].update(explode=True, against={"lit": 10})
        with core_bridge.python_gameplay_disabled():
            tide = self._open("tide-offer", procedures.document([again], revision="tide"),
                              party=[{"id": "ada", "name": "Ada", "hp": 10}])
            tide.roller = Mock()
            tide.roller.roll.side_effect = [Mock(total=n) for n in (5, 6, 2)]
            self.assertEqual(_offer(tide, "ada", "tide")["blocked"], "")
            request = {"type": "kernel_action", "actor": "ada", "action": "tide",
                       "command_id": "tide-1"}
            result = execute_action(request, tide)
            self.assertEqual(result["roll"], 13)
            self.assertTrue(result["hit"])
            tide = self._reload(tide)
            execute_action(request, tide)
            self.assertEqual(tide.roller.roll.call_count, 3)

            burst = self._open("burst-offer", procedures.document([explode], revision="burst"),
                               party=[{"id": "ada", "name": "Ada", "hp": 10}])
            burst.roller = Mock()
            burst.roller.roll.side_effect = [Mock(total=n) for n in (6, 4)]
            self.assertEqual(_offer(burst, "ada", "burst")["blocked"], "")
            blown = execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "burst",
                 "command_id": "burst-1"},
                burst,
            )
            self.assertEqual(blown["roll"], 10)
            self.assertTrue(blown["hit"])

    def test_a_hidden_other_write_and_a_foreign_condition_stay_refused(self):
        share = _player("share", "Share", [
            {"op": "adjust", "resource": "depth", "target": "other", "amount": {"lit": 1}},
        ])
        hexed = _player("hex", "Hex", [
            {"op": "condition", "id": "sprain", "target": "bo"},
        ])
        cure = _player("brace", "Brace", [
            {"op": "condition", "id": "sprain", "target": "self"},
        ])
        doc = procedures.document(
            [share, hexed, cure],
            revision="targets",
            resources=[{
                "id": "depth", "label": "Depth", "min": 0, "max": 5,
                "owner": "personal", "initial": 1, "other_write": True,
                "sheet": {"field": "depth"},
            }],
            conditions=[{"id": "sprain", "label": "Sprain"}],
        )
        with core_bridge.python_gameplay_disabled():
            engine = self._open("targets", doc)
            engine.campaign.entities["ada"].data["fields"] = {"depth": 1}
            engine.campaign.entities["bo"].data["fields"] = {"depth": 1}
            self.assertEqual([row["id"] for row in _offer(engine, "ada", "share")["targets"]], ["bo"])
            self.assertTrue(_offer(engine, "ada", "hex")["blocked"])
            self.assertEqual(_offer(engine, "ada", "brace")["blocked"], "")
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "hex",
                     "command_id": "hex-1"},
                    engine,
                )
            self.assertFalse(engine.campaign.procedure_state.get("conditions"))
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "brace",
                 "command_id": "brace-1"},
                engine,
            )
            owners = [row.get("owner") for row in engine.campaign.procedure_state.get("conditions") or []]
            self.assertEqual(owners, ["ada"])

            engine.campaign.entities["bo"].data["hidden"] = True
            engine.campaign.entities["bo"].data["fields"] = {"depth": "private malformed value"}
            hidden = _offer(engine, "ada", "share")
            self.assertEqual(hidden["targets"], [])
            self.assertTrue(hidden["blocked"])
            with self.assertRaisesRegex(EngineError, "No available target"):
                execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "share",
                     "target": "bo", "command_id": "hidden-1"},
                    engine,
                )
            self.assertEqual(engine.campaign.entities["ada"].data["fields"]["depth"], 1)

    def test_a_python_pin_still_refuses_family_and_storyteller_rolls(self):
        family = procedures.document([_family_check()], revision="python-family")
        story = procedures.document([_storyteller_roll()], revision="python-story")
        engine = self._open(
            "python-family", family, party=[{"id": "ada", "name": "Ada", "hp": 10}],
            executor=core_bridge.PYTHON,
        )
        self.assertEqual(engine.campaign.procedure_state["executor"], core_bridge.PYTHON)
        self.assertTrue(_offer(engine, "ada", "check")["blocked"])
        story_engine = self._open(
            "python-story", story, party=[{"id": "ada", "name": "Ada", "hp": 10}],
            executor=core_bridge.PYTHON,
        )
        self.assertTrue(_offer(story_engine, "ada", "pool")["blocked"])
