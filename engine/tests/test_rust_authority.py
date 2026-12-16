"""Rust runs a supported campaign while Python gameplay evaluation is off.

The host may assemble the seat snapshot and keep the action log. It may not
decide eligibility, affordability, or whether a repeated command ticks again.
"""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from dmcore import core_bridge, gm_desk, procedures, systems
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import gm_prompt, panel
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


def _light_book():
    book = _book()
    gain = procedures.construct("gain", "Gain", [
        {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
    ])
    gain["player_action"] = True
    book["procedures"].append(gain)
    return book


def _die_book():
    cast = procedures.construct("cast", "Cast", [
        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
        {"op": "set", "name": "face", "type": "number", "value": {"read": "die", "reading": "sum"}},
    ])
    cast["player_action"] = True
    return procedures.document([cast], revision="dice")


def _nested_book():
    helper = procedures.construct("helper", "Helper", [
        {"op": "set", "name": "n", "type": "number", "value": {"lit": 2}},
    ], outputs=[{"name": "n", "type": "number"}])
    ask = procedures.construct("ask", "Ask", [
        {"op": "call", "procedure": "helper", "as": "part"},
        {"op": "advance", "track": "clues", "amount": {"ref": "part"}},
    ])
    ask["player_action"] = True
    return procedures.document(
        [ask, helper], revision="nested",
        tracks=[{"id": "clues", "label": "Clues", "initial": 0, "max": 5}],
    )


def _secret_book():
    learn = procedures.construct("learn", "Learn", [
        {"op": "emit", "for": "scenario", "event": "learn", "payload": {"fact": "map"}},
    ])
    learn["player_action"] = True
    follow = procedures.construct("follow", "Follow", [
        {"op": "set", "name": "went", "type": "boolean", "value": {"lit": True}},
    ], available={"fact": "map"})
    follow["player_action"] = True
    return procedures.document([learn, follow], revision="secrets")


def _card_book():
    draw = procedures.construct("draw", "Draw", [
        {"op": "draw", "from": "deck", "to": "hand", "as": "drawn"},
    ])
    draw["player_action"] = True
    use = procedures.construct("use", "Use", [
        {"op": "set", "name": "used", "type": "boolean", "value": {"lit": True}},
    ], available={"after": "draw"})
    use["player_action"] = True
    return procedures.document([draw, use], revision="cards", zones=[
        {"id": "deck", "initial": ["lantern"]},
        {"id": "hand", "initial": []},
    ])


def _held(level):
    book = _book()
    book["procedures"][0]["automation_level"] = level
    book["revision"] = level
    return book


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

    def _open(self, doc, campaign, *, party=None, facts=None, seed=7):
        systems.save_profile({
            "id": "authority", "name": "Authority", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        document = {
            "id": campaign, "title": "Room", "ruleset": "authority",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": party or [{"id": "pc", "name": "Charles", "hp": 10}],
            "facts": facts or [],
        }
        scenario = Scenario.from_dict(document)
        built = scenario.build_campaign(campaign, seed=seed)
        built.seed = seed
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, document, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=Roller(seed=seed))

    def _desk(self, engine, actor="pc"):
        from dmcore.serve import App

        desk = object.__new__(App)
        desk.engine = engine
        desk.transcript = []
        desk._actor = lambda: actor
        desk.state_payload = lambda: {}
        return desk

    def _reload(self, engine):
        campaign = self.store.load_campaign(engine.campaign.id)
        return Engine(
            campaign, store=self.store, roller=roller_from_campaign(campaign),
        )

    def test_player_and_gm_desks_keep_a_repeated_command_id(self):
        engine = self.engine
        desk = self._desk(engine)
        with core_bridge.python_gameplay_disabled():
            ok, error, _state = desk.run_act({
                "type": "kernel_action", "action": "mark", "command_id": "mark-1",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 2)
            ok, error, _state = desk.run_act({
                "type": "kernel_action", "action": "mark", "command_id": "mark-1",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 2)
            self.assertEqual(len(desk.transcript), 1)
            conflict, why, _state = desk.run_act({
                "type": "kernel_action", "action": "spend", "command_id": "mark-1",
            })
            self.assertFalse(conflict)
            self.assertIn("payload conflict", why)
            self.assertEqual(_turns(engine), 2)
            self.assertEqual(len(desk.transcript), 1)

            ok, error, _state = desk.run_act({
                "type": "kernel_action", "action": "end-turn", "command_id": "same-turn",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 1)
            ok, error, _state = desk.run_act({
                "type": "advance_turn", "command_id": "same-turn",
            })
            self.assertTrue(ok, error)
            self.assertEqual(_turns(engine), 1)
            self.assertEqual(len(desk.transcript), 2)
            logged = self.store.load_action_log(engine.campaign.id)
            self.assertEqual(logged[-1]["spec"]["command_id"], "same-turn")
            self.assertEqual(logged[-1]["spec"]["type"], "advance_turn")

            engine = self._reload(engine)
            ended = gm_desk.act(Mock(engine=engine), {
                "op": "end_turn", "command_id": "gm-turn",
            })["result"]
            self.assertEqual(ended["outcome"]["id"], "turn")
            self.assertIsNone(_turns(engine))
            before = len(self.store.load_action_log(engine.campaign.id))
            again = gm_desk.act(Mock(engine=engine), {
                "op": "end_turn", "command_id": "gm-turn",
            })["result"]
            self.assertTrue(again.get("duplicate"))
            self.assertEqual(len(self.store.load_action_log(engine.campaign.id)), before)
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

    def test_a_refused_command_keeps_its_id_when_the_table_changes(self):
        engine = self._open(_light_book(), "refused")
        with core_bridge.python_gameplay_disabled():
            with self.assertRaises(EngineError) as refused:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "spend",
                    "command_id": "try",
                }, engine)
            self.assertIn("Insufficient Light", str(refused.exception))
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": "gain",
                "command_id": "gain",
            }, engine)
            self.assertEqual(_resource(engine, "light"), 1)
            with self.assertRaises(EngineError) as again:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "spend",
                    "command_id": "try",
                }, engine)
            self.assertIn("Insufficient Light", str(again.exception))
            self.assertEqual(_resource(engine, "light"), 1)
            with self.assertRaises(EngineError) as conflict:
                execute_action({
                    "type": "kernel_action", "actor": "pc", "action": "mark",
                    "command_id": "try",
                }, engine)
            self.assertIn("payload conflict", str(conflict.exception))
            self.assertEqual(_resource(engine, "light"), 1)
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": "spend",
                "command_id": "again",
            }, engine)
            self.assertEqual(_resource(engine, "light"), 0)
            log = self.store.load_action_log(engine.campaign.id)
            self.assertEqual([row["ok"] for row in log], [False, True, True])
            self.assertEqual(
                [row["spec"].get("command_id") for row in log],
                ["try", "gain", "again"],
            )

    def test_a_rust_pin_does_not_project_through_python_when_rust_is_missing(self):
        engine = self.engine
        panel(engine, engine.campaign.entities["pc"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
        with patch("dmcore.procedure_play._panel_actions", side_effect=AssertionError("python")), \
             patch.object(core_bridge, "rust_available", return_value=False), \
             core_bridge.python_gameplay_disabled():
            with self.assertRaises(EngineError) as refused:
                panel(engine, engine.campaign.entities["pc"])
        self.assertIn("EXECUTOR_UNAVAILABLE", str(refused.exception))
        self.assertNotIn("PYTHON_GAMEPLAY_DISABLED", str(refused.exception))

    def test_dice_follow_the_campaign_stream_through_a_failed_save_and_a_reload(self):
        engine = self._open(_die_book(), "dice", seed=7)
        fresh = Roller(seed=7)
        first = fresh.roll("1d6").total
        second = fresh.roll("1d6").total
        with core_bridge.python_gameplay_disabled():
            before = engine.roller.capture()
            with patch.object(self.store, "save", side_effect=OSError("no space")):
                with self.assertRaises(OSError):
                    execute_action({
                        "type": "kernel_action", "actor": "pc", "action": "cast",
                        "command_id": "cast-1",
                    }, engine)
            self.assertEqual(engine.roller.capture(), before)
            self.assertIsNone(self.store.seated_command(engine.campaign.id, "cast-1"))
            cast = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "cast",
                "command_id": "cast-1",
            }, engine)
            self.assertEqual(cast["roll"], first)
            engine = self._reload(engine)
            nxt = execute_action({
                "type": "kernel_action", "actor": "pc", "action": "cast",
                "command_id": "cast-2",
            }, engine)
            self.assertEqual(nxt["roll"], second)

    def test_a_helper_result_advances_the_callers_track(self):
        engine = self._open(_nested_book(), "nested")
        with core_bridge.python_gameplay_disabled():
            execute_action({"type": "kernel_action", "actor": "pc", "action": "ask"}, engine)
            clues = next(
                row["current"] for row in panel(engine, engine.campaign.entities["pc"])["tracks"]
                if row["id"] == "clues"
            )
            self.assertEqual(clues, 2)
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

    def test_a_suspended_action_survives_restart_and_a_repeated_answer(self):
        engine = self._open(_held("manual"), "manual")
        with core_bridge.python_gameplay_disabled():
            started = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "mark"}, engine,
            )
            self.assertEqual(started["outcome"]["id"], "waiting")
            engine = self._reload(engine)
            self.assertIsNone(_turns(engine))
            answer = next(
                row["id"] for row in panel(engine, engine.campaign.entities["pc"])["actions"]
                if str(row["id"]).startswith("answer-")
            )
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": answer,
                "command_id": "hold",
            }, engine)
            self.assertEqual(_turns(engine), 2)
            execute_action({
                "type": "kernel_action", "actor": "pc", "action": answer,
                "command_id": "hold",
            }, engine)
            self.assertEqual(_turns(engine), 2)
            self.assertEqual(
                [row["spec"].get("command_id") for row in self.store.load_action_log(engine.campaign.id)],
                [None, "hold"],
            )
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

    def test_the_gm_answer_keeps_its_id_across_a_restart(self):
        engine = self._open(_held("adjudicated"), "gm-answer")
        with core_bridge.python_gameplay_disabled():
            started = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "mark"}, engine,
            )
            self.assertEqual(started["outcome"]["id"], "waiting")
            engine = self._reload(engine)
            ask = gm_prompt(engine.campaign)
            with self.assertRaises(EngineError):
                gm_desk.act(Mock(engine=engine), {
                    "op": "procedure_answer", "decision": ask["decision"],
                    "value": "nope", "command_id": "gm-1",
                })
            self.assertIsNone(_turns(engine))
            with self.assertRaises(EngineError) as conflict:
                gm_desk.act(Mock(engine=engine), {
                    "op": "procedure_answer", "decision": ask["decision"],
                    "value": "Approve", "command_id": "gm-1",
                })
            self.assertIn("payload conflict", str(conflict.exception))
            self.assertIsNotNone(engine.campaign.procedure_state.get("pending"))
            done = gm_desk.act(Mock(engine=engine), {
                "op": "procedure_answer", "decision": ask["decision"],
                "value": "Approve", "command_id": "gm-2",
            })["result"]
            self.assertNotEqual(done["outcome"]["id"], "waiting")
            self.assertEqual(_turns(engine), 2)
            engine = self._reload(engine)
            again = gm_desk.act(Mock(engine=engine), {
                "op": "procedure_answer", "decision": ask["decision"],
                "value": "Approve", "command_id": "gm-2",
            })["result"]
            self.assertTrue(again.get("duplicate"))
            self.assertEqual(_turns(engine), 2)
            self.assertEqual(len(engine.campaign.procedure_state.get("conditions") or []), 1)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_one_seat_can_know_a_fact_the_other_cannot_use(self):
        engine = self._open(
            _secret_book(), "secrets",
            party=[{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
            facts=[{"id": "map", "text": "A map", "known_by": []}],
        )
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_action(engine, "ada", "follow"), "Requirement not met")
            self.assertEqual(_action(engine, "bo", "follow"), "Requirement not met")
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "learn"}, engine,
            )
            self.assertTrue(engine._knows_fact(engine.campaign.entities["ada"], "map"))
            self.assertFalse(engine._knows_fact(engine.campaign.entities["bo"], "map"))
            self.assertFalse(_action(engine, "ada", "follow"))
            self.assertEqual(_action(engine, "bo", "follow"), "Requirement not met")
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

    def test_a_drawn_card_grants_the_action_that_follows_it(self):
        engine = self._open(_card_book(), "cards")
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_zone(engine, "deck"), 1)
            self.assertEqual(_zone(engine, "hand"), 0)
            self.assertEqual(_action(engine, "pc", "use"), "Requirement not met")
            execute_action({"type": "kernel_action", "actor": "pc", "action": "draw"}, engine)
            self.assertEqual(_zone(engine, "deck"), 0)
            self.assertEqual(_zone(engine, "hand"), 1)
            self.assertFalse(_action(engine, "pc", "use"))
            execute_action({"type": "kernel_action", "actor": "pc", "action": "use"}, engine)
            self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])


def _resource(engine, rid):
    rows = panel(engine, engine.campaign.entities["pc"])["resources"]
    return next(row["current"] for row in rows if row["id"] == rid)


def _action(engine, actor, name):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row["blocked"] for row in rows if row["id"] == name)


def _zone(engine, zone):
    rows = panel(engine, engine.campaign.entities["pc"])["zones"]
    return next(row["count"] for row in rows if row["id"] == zone)


if __name__ == "__main__":
    unittest.main()
