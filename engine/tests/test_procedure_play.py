"""A blank Studio book, two checks, a campaign and a restart."""
from pathlib import Path
import json
import sqlite3
import tempfile
import unittest
from unittest.mock import patch, Mock

from dmcore import systems, procedures
from dmcore.engine import Engine, EngineError
from dmcore.procedure_play import panel
from dmcore.scenario import Scenario, Location
from dmcore.state import StateStore
from dmcore.session import execute_action


def search_book(dc=4):
    search = procedures.construct("search", "Search", [
        {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6,
         "against": {"lit": dc}, "modifiers": [{"label": "Insight", "value": {"ref": "resource.insight"}}]},
        {"op": "set", "name": "success", "type": "boolean",
         "value": {"calc": "gte", "of": [{"read": "roll", "reading": "margin"}, {"lit": 0}]}},
        {"op": "branch", "when": {"ref": "success"},
         "then": [{"op": "call", "procedure": "discover"}], "else": []},
    ], cost=[{"resource": "light", "amount": 1}], outputs=[{"name": "success", "type": "boolean"}])
    search["player_action"] = True
    discover = procedures.construct("discover", "Discover", [
        {"op": "advance", "track": "clues", "amount": {"lit": 1}},
        {"op": "emit", "for": "scenario", "event": "learn", "payload": {"fact": "map"}},
    ])
    follow = procedures.construct("follow", "Follow", [
        {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
    ], available={"calc": "gte", "of": [{"ref": "track.clues"}, {"lit": 1}]})
    follow["player_action"] = True
    return procedures.document([search, discover, follow],
        resources=[{"id": key, "initial": 1, "max": 2, "owner": "personal"}
                   for key in ("light", "insight")],
        tracks=[{"id": "clues", "initial": 0, "max": 2}])


class ProcedurePlay(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)
        self.scenario = Scenario("room", "Room", "my-test", starting_location="hall",
            locations={"hall": Location("hall", "Hall")},
            party=[{"id": "pc", "name": "Charles", "hp": 10}],
            facts=[{"id": "map", "text": "A map", "known_by": []}])

    def build(self, dc):
        saved = systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                                      "procedures": search_book(dc), "procedures_intent": "replace"})
        self.assertEqual(saved["runtime_status"], "procedures")
        self.assertIn("authored_actions", str(saved["layout"]))
        campaign = self.scenario.build_campaign("test" + str(dc))
        engine = Engine(campaign, store=self.store)
        engine.roller = Mock()
        engine.roller.roll.return_value.total = 3
        return engine

    def play(self, engine, name):
        return execute_action({"type": "kernel_action", "actor": "pc", "action": name}, engine)

    def test_automation_waits_for_a_person_then_resolves(self):
        from dmcore import gm_desk, procedure_play
        prompts = {
            "assisted": "Confirm this action before it runs.",
            "manual": "This action waits for you before it runs.",
            "adjudicated": "Waiting for the GM",
        }
        for level, prompt in prompts.items():
            doc = search_book(4)
            doc["procedures"][0]["automation_level"] = level
            systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                                  "procedures": doc, "procedures_intent": "replace"})
            campaign = self.scenario.build_campaign("auto-" + level)
            engine = Engine(campaign, store=self.store)
            engine.roller = Mock()
            engine.roller.roll.return_value.total = 3
            pc = engine.campaign.entities["pc"]
            offered = next(row for row in panel(engine, pc)["actions"] if row["id"] == "search")
            self.assertFalse(offered["blocked"], level)
            started = self.play(engine, "search")
            self.assertEqual(started["outcome"]["id"], "waiting", level)
            self.assertEqual(started["outcome"]["label"], prompt, level)
            engine.roller.roll.assert_not_called()
            self.assertEqual(self._resource(engine, "light"), 1, level)
            held = panel(engine, pc)
            self.assertTrue(next(row["blocked"] for row in held["actions"] if row["id"] == "search"), level)
            if level == "assisted":
                engine = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
                engine.roller = Mock()
                engine.roller.roll.return_value.total = 3
                held = panel(engine, engine.campaign.entities["pc"])
            if level == "adjudicated":
                ask = procedure_play.gm_prompt(engine.campaign)
                self.assertEqual(ask["allowed"], ["Approve"])
                done = gm_desk.act(Mock(engine=engine), {"op": "procedure_answer",
                    "decision": ask["decision"], "value": "Approve"})["result"]
            else:
                key = next(row["id"] for row in held["actions"] if str(row["id"]).startswith("answer-"))
                done = self.play(engine, key)
            self.assertTrue(done["hit"], level)
            self.assertEqual(self._resource(engine, "light"), 0, level)
            engine.roller.roll.assert_called_once_with("1d6")

    def _resource(self, engine, rid):
        rows = panel(engine, engine.campaign.entities["pc"])["resources"]
        return next(row["current"] for row in rows if row["id"] == rid)

    def test_cost_outcome_and_next_offer_survive_reload(self):
        for dc in (4, 5):
            engine = self.build(dc)
            c = engine.campaign
            pc = c.entities["pc"]
            self.assertTrue(panel(engine, pc)["actions"][1]["blocked"])
            for action in ("discover", "follow"):
                with self.assertRaises(EngineError):
                    self.play(engine, action)
            self.assertEqual(self.play(engine, "search")["hit"], dc == 4)
            with self.assertRaises(EngineError):
                self.play(engine, "search")
            engine.roller.roll.assert_called_once_with("1d6")
            restored = Engine(self.store.load_campaign(c.id), store=self.store)
            pc = restored.campaign.entities["pc"]
            view = panel(restored, pc)
            self.assertEqual(view["resources"][0]["current"], 0)
            self.assertEqual(view["tracks"][0]["current"], int(dc == 4))
            self.assertEqual(restored._knows_fact(pc, "map"), dc == 4)
            self.assertEqual(bool(view["actions"][1]["blocked"]), dc == 5)
            self.assertTrue(view["actions"][0]["blocked"])
            if dc == 4:
                self.play(restored, "follow")
                self.assertFalse(panel(restored, pc)["actions"][0]["blocked"])
        old = Engine(self.store.load_campaign("test4"))
        self.assertEqual(old.procedure_doc["procedures"][0]["steps"][0]["against"], {"lit": 4})


    def test_desk_binds_actor_and_ignores_client_result(self):
        from dmcore.serve import App
        desk = object.__new__(App)
        desk.engine = self.build(5)
        desk.transcript = []
        desk._actor = lambda: "pc"
        desk.state_payload = lambda: desk._kernel_panel(desk.engine.campaign.entities["pc"])
        ok, _, state = desk.run_act({"type": "kernel_action", "action": "search",
                                     "actor": "someone-else", "hit": True, "roll": 6})
        self.assertTrue(ok)
        self.assertEqual(state["resources"][0]["current"], 0)
        self.assertEqual(state["tracks"][0]["current"], 0)
        self.assertTrue(state["actions"][1]["blocked"])
        self.assertFalse(desk.run_act({"type": "kernel_action", "action": "discover"})[0])

    def test_no_partial_writes_on_store_failure(self):
        engine = self.build(4)
        before = engine.campaign.state_signature()
        with patch.object(self.store, "save", side_effect=OSError("no space")):
            with self.assertRaises(OSError):
                self.play(engine, "search")
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertTrue(engine.persist)

    def test_host_replay_cost_and_private_calls(self):
        from dmcore.runtime import Archive, Host
        from dmcore.contract import publish
        pub = publish(search_book(), ruleset_id="sample")
        archive = Archive(":memory:")
        host = Host(archive, pub, campaign_id="one")
        cmd = dict(kind="start", procedure="search", inputs={"actor": "pc"},
                   command_id="1", force={"roll": [3]})
        saved = host.command(cmd)
        host = Host(archive, pub, campaign_id="one")
        self.assertEqual(saved, host.command(cmd))
        with self.assertRaises(procedures.ProcedureError):
            host.command(dict(cmd, procedure="discover", command_id="2"))
        self.assertEqual(host.command(dict(cmd, command_id="3"))["status"], "refused")
        self.assertEqual(host.command(dict(cmd, procedure="follow", command_id="4"))["status"], "completed")

    def test_studio_save_reopen_and_try(self):
        import importlib.util
        path = Path(__file__).resolve().parents[2] / "studio" / "build_catalog.py"
        spec = importlib.util.spec_from_file_location("studio_bridge", path)
        bridge = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(bridge)
        doc = search_book()
        doc["presents"] = {"studio_book": {"search": {"chapter": "resolution", "entry": "entry-1"}}}
        draft = dict(id="blank-search", family="blank", name="Blank search", revision="",
                     chapters=[], screens={"player": [], "gm": []}, mechanics={"procedures": doc})
        for _ in range(2):
            draft = bridge.save_studio_book(draft, {})
            self.assertEqual(draft["mechanics"]["procedures"], doc)
        trial = procedures.dispatch(dict(command="sample", document=doc, procedure="search", force={"roll": [3]}))
        self.assertTrue(trial["result"]["outputs"]["success"])

        self.assertIn("light · 1 → 0", trial["result"]["changes"])
        self.assertIn("clues · 0 → 1", trial["result"]["changes"])

    def test_definitions_can_be_saved_before_the_first_action(self):
        doc = search_book()
        doc["procedures"] = []
        saved = systems.save_profile({"id": "values-only", "name": "Values", "family": "blank",
                                      "procedures": doc})
        self.assertEqual(saved["runtime_status"], "book_only")
        self.assertEqual(saved["procedures"], doc)
        with self.assertRaises(ValueError):
            systems.resolve_runtime("values-only")

    def test_unknown_track_is_a_diagnostic(self):
        doc = search_book()
        doc["tracks"] = []
        errors = procedures.diagnose(doc)
        self.assertTrue(any("available" in row["path"] for row in errors))
        self.assertTrue(any("steps.0.track" in row["path"] for row in errors))

    def test_fact_gate_uses_only_the_actors_knowledge(self):
        doc = search_book()
        doc["procedures"][-1]["available"] = {"fact": "map"}
        systems.save_profile({"id": "my-test", "name": "Fact test", "family": "blank",
                              "procedures": doc})
        self.scenario.party.append({"id": "bob", "name": "Bob", "hp": 10})
        engine = Engine(self.scenario.build_campaign("facts"))
        engine.roller = Mock()
        engine.roller.roll.return_value.total = 3
        self.play(engine, "search")
        people = engine.campaign.entities
        self.assertTrue(panel(engine, people["bob"])["actions"][1]["blocked"])
        self.assertFalse(panel(engine, people["pc"])["actions"][1]["blocked"])
        self.assertEqual(panel(engine, people["bob"])["resources"][0]["current"], 1)

    def compile_book(self, entries, cid):
        saved = systems.save_profile({"id": "my-test", "name": "My test", "family": "blank"})
        before = saved.get("procedures")
        saved["book"].update(entries)
        saved.pop("procedures", None)
        profile = systems.save_profile(saved)
        if before:
            self.assertEqual(profile.get("procedures"), before)
        else:
            self.assertNotEqual(profile["runtime_status"], "procedures")
            self.assertFalse(profile.get("procedures"))
        document = profile["book_plan"]["document"]
        if profile.get("procedures") != document:
            profile = systems.save_profile({
                "id": "my-test",
                "name": "My test",
                "procedures_intent": "replace",
                "procedures": document,
            })
        self.assertEqual(profile["runtime_status"], "procedures")
        engine = Engine(self.scenario.build_campaign(cid), store=self.store)
        engine.roller = Mock()
        engine.roller.roll.return_value.total = 3
        return engine

    def test_book_decision_survives_restart(self):
        from dmcore import blank_play, gm_desk, procedure_play
        for dc in (4, 5):
            engine = self.compile_book(blank_play.search_book(), "decision" + str(dc))
            self.play(engine, "search")
            engine.roller.roll.assert_called_once_with("1d6")
            restored = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
            prompt = procedure_play.gm_prompt(restored.campaign)
            pc = restored.campaign.entities["pc"]
            self.assertNotIn(prompt["decision"], str(panel(restored, pc)))
            self.assertEqual(panel(restored, pc)["resources"][0]["current"], 0)
            with self.assertRaises(EngineError):
                self.play(restored, "search")
            with self.assertRaises(EngineError):
                procedure_play.answer(restored, prompt["decision"], True)
            result = gm_desk.act(Mock(engine=restored), {"op": "procedure_answer",
                "decision": prompt["decision"], "value": dc})["result"]
            self.assertEqual(result["hit"], dc == 4)
            self.assertEqual(len(restored.campaign.roll_log), 1)
            self.assertEqual(panel(restored, pc)["resources"][2]["current"], int(dc == 4))
            with self.assertRaises(EngineError):
                procedure_play.answer(restored, prompt["decision"], dc)

    def test_book_card_purchase(self):
        from dmcore import blank_play
        engine = self.compile_book(blank_play.deck_book(cost=1), "cards")
        self.play(engine, "buy")
        restored = Engine(self.store.load_campaign("cards"), store=self.store)
        self.assertEqual(len(restored.campaign.procedure_state["zones"]["hand"]), 2)
        with self.assertRaises(EngineError):
            self.play(restored, "buy")
        self.assertEqual(panel(restored, restored.campaign.entities["pc"])["resources"][0]["current"], 1)
    def test_shared_setting_pins_and_choice_is_per_seat(self):
        from dmcore import procedure_play
        doc = search_book()
        doc["values"] = [{"id": "target", "type": "number", "initial": 14}]
        check = doc["procedures"][0]
        check["steps"][0]["against"] = {"ref": "value.target"}
        check["steps"].insert(0, {"op": "choice", "type": "boolean", "as": "take",
            "options": [{"id": "yes", "value": True}, {"id": "no", "value": False}]})
        check["steps"][-1]["when"] = {"all": [{"ref": "success"}, {"ref": "take"}]}
        doc["procedures"][2]["available"] = {"after": "search"}
        saved = systems.save_profile({"id": "my-test", "family": "blank", "name": "My test",
            "procedures_intent": "replace", "procedures": doc, "rules": {"target": 4}})
        engine = Engine(self.scenario.build_campaign("choice"), store=self.store)
        saved["rules"]["target"] = 8
        systems.save_profile(saved)
        self.assertEqual(systems.resolve_runtime("my-test")["document"]["values"][0]["initial"], 8)
        self.play(engine, "search")
        restored = Engine(self.store.load_campaign("choice"), store=self.store)
        restored.roller = Mock()
        restored.roller.roll.return_value.total = 3
        self.assertIsNone(procedure_play.gm_prompt(restored.campaign))
        pc = restored.campaign.entities["pc"]
        key = panel(restored, pc)["actions"][0]["id"]
        with self.assertRaises(EngineError):
            procedure_play.perform(restored, "another", key)
        self.assertTrue(self.play(restored, key)["hit"])
        self.assertTrue(restored._knows_fact(pc, "map"))
        self.assertFalse(panel(restored, pc)["actions"][1]["blocked"])
        with self.assertRaises(EngineError):
            self.play(restored, key)

    def test_try_matches_live_book_search(self):
        from dmcore import blank_play, book_plan
        doc = book_plan.compile(blank_play.search_book())["document"]
        for dc in (4, 5):
            reply = procedures.dispatch({"command": "sample", "document": doc,
                "procedure": "search", "force": {"die": [3]}, "gm_value": dc})
            self.assertEqual(reply["result"]["outputs"],
                {"total": 4, "success": dc == 4, "clues": int(dc == 4)})
            self.assertIn("Light · 1 → 0", reply["result"]["changes"])

    def test_save_definitions_before_authoring_actions(self):
        saved = systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
            "procedures_intent": "replace", "procedures": {"version": 1, "revision": "draft",
                "procedures": [], "resources": [{"id": "coin", "max": 6, "initial": 2}]}})
        self.assertEqual(saved["procedures"]["resources"][0]["initial"], 2)
        self.assertEqual(saved["runtime_status"], "book_only")

    def test_the_seated_table_records_the_campaign_roller(self):
        """TableRunner stays on Python and draws with engine.roller."""
        engine = self.build(4)
        self.play(engine, "search")
        draw = engine.campaign.roll_log[0]
        self.assertEqual(list(draw.dice), [3])
        engine.roller.roll.assert_called_with("1d6")

    def test_a_new_procedure_campaign_rolls_on_the_pinned_executor_with_the_campaign_roller(self):
        """The seated roll uses the campaign roller, and a new campaign pins an executor.

        The pinned executor asks for each draw. The table answers with the
        campaign roller's exact faces, and the save keeps that executor.
        """
        from dmcore import core_bridge
        engine = self.build(4)
        self.play(engine, "search")
        draw = engine.campaign.roll_log[0]
        self.assertEqual(list(draw.dice), [3])
        engine.roller.roll.assert_called_with("1d6")
        pinned = engine.campaign.procedure_state.get("executor")
        self.assertEqual(pinned, core_bridge.for_new_campaign())

    def test_studio_margin_routes_knowledge_points_and_follow_up(self):
        import importlib.util
        path = Path(__file__).resolve().parents[2] / "studio" / "build_catalog.py"
        spec = importlib.util.spec_from_file_location("studio_bridge", path)
        bridge = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(bridge)
        self.scenario.facts.append({"id": "door", "text": "A hidden door", "known_by": []})
        margin = {"read": "roll", "reading": "margin"}
        def test(op, n):
            return {"calc": op, "of": [margin, {"lit": n}]}
        def learn(fact):
            return {"op": "emit", "for": "scenario", "event": "learn", "payload": {"fact": fact}}
        def branch(label, when, *effects):
            return {"op": "branch", "label": label, "when": when, "then": list(effects), "else": []}
        look = procedures.construct("look", "Look harder", [
            {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 20,
             "modifiers": [{"label": "Proficiency", "value": {"ref": "resource.proficiency"}}],
             "against": {"ref": "value.difficulty"}},
            {"op": "set", "name": "success", "type": "boolean", "value": test("gte", 0)},
            branch("Full", test("gte", 0), learn("map"), learn("door"),
                   {"op": "adjust", "resource": "points", "amount": {"lit": 1}}),
            branch("Partial", {"all": [test("lt", 0), test("gte", -3)]}, learn("map")),
            branch("Miss", test("lt", -3), {"op": "commit"}),
        ], cost=[{"resource": "vision", "amount": 1}], outputs=[{"name": "success", "type": "boolean"}])
        inspect = procedures.construct("inspect", "Inspect door", [
            {"op": "adjust", "resource": "vision", "amount": {"lit": 1}}
        ], available={"fact": "door"})
        look["player_action"] = inspect["player_action"] = True
        doc = procedures.document([look, inspect], resources=[
            {"id": key, "owner": "personal", "max": 9, "initial": amount}
            for key, amount in (("vision", 1), ("proficiency", 2), ("points", 0))],
            values=[{"id": "difficulty", "type": "number", "initial": 12}])
        draft = dict(id="my-test", family="blank", name="My test", revision="", chapters=[],
                     screens={"player": [], "gm": []}, mechanics={"procedures": doc},
                     procedures_intent="replace")
        for dc in (12, 15, 16):
            draft["mechanics"]["difficulty"] = dc
            draft = bridge.save_studio_book(draft, {})
            engine = Engine(self.scenario.build_campaign("look" + str(dc)), store=self.store)
            engine.roller = Mock()
            engine.roller.roll.return_value.total = 10
            self.play(engine, "look")
            pc = engine.campaign.entities["pc"]
            view = panel(engine, pc)
            self.assertEqual(view["resources"][0]["current"], 0)
            self.assertEqual(view["resources"][2]["current"], int(dc == 12))
            self.assertEqual(engine._knows_fact(pc, "map"), dc <= 15)
            self.assertEqual(engine._knows_fact(pc, "door"), dc == 12)
            self.assertEqual(bool(view["actions"][1]["blocked"]), dc != 12)

    def test_seated_replay_keeps_both_players_the_gm_and_a_reload(self):
        """08. Seated replay keeps both players, the GM, and a reload, and a changed hit-point total is rejected."""
        from dmcore import gm_desk, procedure_play
        from dmcore.dice import Roller
        from dmcore.playtest_stats import (
            open_replay, replay_playthrough, seated_fingerprint, seated_spec,
        )

        doc = search_book(1)
        doc["procedures"][0]["automation_level"] = "assisted"
        follow = doc["procedures"][2]
        follow["automation_level"] = "adjudicated"
        follow["steps"] = [
            {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6, "against": {"lit": 1}},
            {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
        ]
        systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                              "procedures": doc, "procedures_intent": "replace"})
        document = {
            "id": "room", "title": "Room", "ruleset": "my-test", "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
            "facts": [{"id": "map", "text": "A map", "known_by": []}],
        }
        scenario = Scenario.from_dict(document)
        campaign = scenario.build_campaign("seated-replay", seed=42)
        campaign.seed = 42
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = self.store.upsert_scenario_version("room", document, source="play")
        self.store.create_campaign(campaign)
        engine = Engine(campaign, store=self.store, roller=Roller(seed=42))

        def reopen(current):
            return Engine(self.store.load_campaign(current.campaign.id), store=self.store)

        def play(current, actor, action):
            return execute_action(
                {"type": "kernel_action", "actor": actor, "action": action},
                current, chooser=actor,
            )

        started = play(engine, "ada", "search")
        self.assertEqual(started["outcome"]["id"], "waiting")
        engine = reopen(engine)
        resume = next(row["id"] for row in panel(engine, engine.campaign.entities["ada"])["actions"]
                      if str(row["id"]).startswith("answer-"))
        done = play(engine, "ada", resume)
        self.assertTrue(done["hit"])
        engine = reopen(engine)
        self.assertEqual(len(engine.campaign.roll_log), 1)
        waiting = play(engine, "bo", "follow")
        self.assertEqual(waiting["outcome"]["label"], "Waiting for the GM")
        engine = reopen(engine)
        ask = procedure_play.gm_prompt(engine.campaign)
        self.assertEqual(ask["actor"], "bo")
        gm_desk.act(Mock(engine=engine), {
            "op": "procedure_answer", "decision": ask["decision"], "value": "Approve",
        })
        engine = reopen(engine)
        self.assertEqual(len(engine.campaign.roll_log), 2)
        self.assertEqual(
            [row["chooser"] for row in self.store.load_action_log(campaign.id)],
            ["ada", "ada", "bo", "gm"],
        )
        systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                              "procedures": search_book(99), "procedures_intent": "replace"})
        played = seated_fingerprint(engine.campaign)
        result = replay_playthrough(self.store, campaign.id)
        self.assertTrue(result["ok"], result["divergences"])
        self.assertEqual(played["rolls"], seated_fingerprint(
            self.store.load_campaign(campaign.id))["rolls"])

        log = self.store.load_action_log(campaign.id)
        replay = open_replay(self.store, self.store.load_campaign(campaign.id), persist=True)
        for entry in log[:2]:
            execute_action(seated_spec(replay, entry["spec"]), replay)
        replay = Engine(self.store.load_campaign(replay.campaign.id), store=self.store)
        for entry in log[2:]:
            execute_action(seated_spec(replay, entry["spec"]), replay)
        self.assertEqual(seated_fingerprint(replay.campaign), played)
        from dmcore import core_bridge
        other = core_bridge.PYTHON if played["executor"] == core_bridge.RUST else core_bridge.RUST
        with patch.object(core_bridge, "for_new_campaign", return_value=other):
            pinned = replay_playthrough(self.store, campaign.id)
        self.assertTrue(pinned["ok"], pinned["divergences"])
        self.assertEqual(
            self.store.load_campaign(campaign.id).procedure_state["executor"],
            played["executor"],
        )
        saved = self.store.load_campaign(campaign.id)
        self.assertEqual(saved.entities["ada"].hp, 10)
        saved.entities["ada"].data["hp"] = 0
        self.store.save(saved)
        hurt = replay_playthrough(self.store, campaign.id)
        self.assertFalse(hurt["ok"], hurt)
        self.assertTrue(any("diverged" in row.get("note", "") for row in hurt["divergences"]))
        saved.entities["ada"].data["hp"] = 10
        self.store.save(saved)
        healed = replay_playthrough(self.store, campaign.id)
        self.assertTrue(healed["ok"], healed.get("divergences"))

        log = self.store.load_action_log(campaign.id)
        self.assertTrue(all(row["state"] for row in log))
        self.store.conn.execute(
            "UPDATE action_log SET state=? WHERE campaign_id=? AND seq=?",
            (json.dumps({"zones": {"hand": ["unearned"]}}), campaign.id, log[0]["seq"]),
        )
        self.store.conn.commit()
        stepped = replay_playthrough(self.store, campaign.id)
        self.assertFalse(stepped["ok"])
        self.assertTrue(any(row.get("seq") == log[0]["seq"] for row in stepped["divergences"]))

        honest = json.dumps(log[0]["state"], sort_keys=True)
        self.store.conn.execute(
            "UPDATE action_log SET state=? WHERE campaign_id=? AND seq=?",
            (honest, campaign.id, log[0]["seq"]),
        )
        saved = self.store.load_campaign(campaign.id)
        saved.procedure_state.setdefault("zones", {})
        saved.procedure_state["zones"]["hand"] = ["unearned"]
        self.store.save(saved)
        tampered = replay_playthrough(self.store, campaign.id)
        self.assertFalse(tampered["ok"], tampered)
        self.assertTrue(any("diverged" in row.get("note", "") for row in tampered["divergences"]))

    def test_replay_rejects_a_changed_hit_point_total(self):
        from dmcore.dice import Roller
        from dmcore.playtest_stats import replay_playthrough

        systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                              "procedures": search_book(1), "procedures_intent": "replace"})
        document = {
            "id": "room", "title": "Room", "ruleset": "my-test", "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "ada", "name": "Ada", "hp": 10}],
            "facts": [{"id": "map", "text": "A map", "known_by": []}],
        }
        scenario = Scenario.from_dict(document)
        campaign = scenario.build_campaign("hp-replay", seed=7)
        campaign.seed = 7
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = self.store.upsert_scenario_version("room", document, source="play")
        self.store.create_campaign(campaign)
        engine = Engine(campaign, store=self.store, roller=Roller(seed=7))
        execute_action({"type": "kernel_action", "actor": "ada", "action": "search"}, engine)
        honest = replay_playthrough(self.store, campaign.id)
        self.assertTrue(honest["ok"], honest.get("divergences"))
        saved = self.store.load_campaign(campaign.id)
        self.assertEqual(saved.entities["ada"].hp, 10)
        saved.entities["ada"].data["hp"] = 0
        self.store.save(saved)
        self.assertEqual(self.store.load_campaign(campaign.id).entities["ada"].hp, 0)
        hurt = replay_playthrough(self.store, campaign.id)
        self.assertFalse(hurt["ok"], hurt)
        self.assertTrue(any("diverged" in row.get("note", "") for row in hurt["divergences"]))

    def _frightened_book(self, turns=1):
        search = procedures.construct("search", "Search", [
            {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6, "against": {"lit": 4}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gte", "of": [{"read": "roll", "reading": "margin"}, {"lit": 0}]}},
        ], outputs=[{"name": "success", "type": "boolean"}])
        search["player_action"] = True
        mark = procedures.construct("mark", "Mark", [
            {"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": turns}},
        ])
        mark["player_action"] = True
        return procedures.document(
            [search, mark], revision="frightened",
            conditions=[{
                "id": "frightened", "label": "Frightened",
                "modifiers": [{"target": "search", "delta": -2}],
            }],
        )

    def _seat_book(self, book, campaign_id):
        from dmcore.dice import Roller

        systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                              "procedures": book, "procedures_intent": "replace"})
        document = {
            "id": "room", "title": "Room", "ruleset": "my-test", "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Charles", "hp": 10}],
            "facts": [{"id": "map", "text": "A map", "known_by": []}],
        }
        scenario = Scenario.from_dict(document)
        campaign = scenario.build_campaign(campaign_id, seed=7)
        campaign.seed = 7
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = self.store.upsert_scenario_version("room", document, source="play")
        self.store.create_campaign(campaign)
        return Engine(campaign, store=self.store, roller=Roller(seed=7))

    def _search_bonus(self, engine):
        from dmcore.procedure_play import TableRunner

        runner = TableRunner(engine)
        return sum(part[1] for part in runner._condition_bonus({"actor": "pc", "id": "search"}))

    def test_a_logged_turn_replays_after_a_condition_expires(self):
        """P0-A. A failed turn log leaves the condition in place, and the logged turn replays."""
        from dmcore.playtest_stats import replay_playthrough
        from dmcore.procedure_play import advance_turn

        engine = self._seat_book(self._frightened_book(), "turn-replay")
        execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
        self.assertEqual(self._search_bonus(engine), -2)
        self.assertEqual(len(self.store.load_action_log(engine.campaign.id)), 1)
        marked = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(marked["ok"], marked.get("divergences"))

        saved = self.store.load_campaign(engine.campaign.id)
        saved.entities["pc"].data["hp"] = 0
        self.store.save(saved)
        hurt = replay_playthrough(self.store, engine.campaign.id)
        self.assertFalse(hurt["ok"], hurt)
        saved.entities["pc"].data["hp"] = 10
        self.store.save(saved)
        restored = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(restored["ok"], restored.get("divergences"))

        def boom(*_args, **_kwargs):
            raise sqlite3.OperationalError("log failed")

        with patch.object(engine.store, "append_action", side_effect=boom):
            with self.assertRaises(sqlite3.OperationalError):
                advance_turn(engine)
        self.assertEqual(self._search_bonus(engine), -2)
        self.assertEqual(len(self.store.load_action_log(engine.campaign.id)), 1)
        kept = self.store.load_campaign(engine.campaign.id)
        self.assertEqual(kept.procedure_state["conditions"][0]["id"], "frightened")

        turned = advance_turn(engine)
        self.assertTrue(any(event.get("expired") == "frightened" for event in turned["events"]))
        self.assertEqual(self._search_bonus(engine), 0)
        log = self.store.load_action_log(engine.campaign.id)
        self.assertEqual(len(log), 2)
        self.assertEqual(log[1]["spec"]["type"], "advance_turn")
        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))
        self.assertEqual(self._search_bonus(
            Engine(self.store.load_campaign(engine.campaign.id), store=self.store)), 0)

    def test_the_table_ends_a_turn_through_the_logged_command(self):
        from dmcore import gm_desk
        from dmcore.playtest_stats import replay_playthrough
        from dmcore.procedure_play import advance_turn
        from dmcore.serve import App

        engine = self._seat_book(self._frightened_book(), "turn-live")
        execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
        offered = panel(engine, engine.campaign.entities["pc"])
        end = next(row for row in offered["actions"] if row["id"] == "end-turn")
        self.assertEqual(end["label"], "End turn")
        self.assertFalse(end["blocked"])
        self.assertEqual(offered["actions"][0]["id"], "search")
        desk = object.__new__(App)
        desk.engine = engine
        desk.transcript = []
        desk._actor = lambda: "pc"
        desk.state_payload = lambda: desk._kernel_panel(desk.engine.campaign.entities["pc"])
        ok, error, _state = desk.run_act({"type": "kernel_action", "action": "end-turn"})
        self.assertTrue(ok, error)
        self.assertEqual(desk.transcript[-1]["text"], "Turn ended.")
        log = self.store.load_action_log(engine.campaign.id)
        self.assertEqual(log[-1]["spec"]["type"], "advance_turn")
        self.assertEqual(self._search_bonus(engine), 0)
        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        doc = search_book(4)
        doc["procedures"][0]["automation_level"] = "assisted"
        held = self._seat_book(doc, "turn-held")
        held.roller = Mock()
        held.roller.roll.return_value.total = 3
        execute_action({"type": "kernel_action", "actor": "pc", "action": "search"}, held)
        blocked = next(row for row in panel(held, held.campaign.entities["pc"])["actions"]
                       if row["id"] == "end-turn")
        self.assertEqual(blocked["blocked"], "Resolve the open choice before the turn ends")
        desk.engine = held
        self.assertFalse(desk.run_act({"type": "advance_turn"})[0])
        self.assertIn("pending", held.campaign.procedure_state)
        with self.assertRaises(EngineError):
            gm_desk.act(Mock(engine=held), {"op": "end_turn"})

        quiet = self._seat_book(self._frightened_book(2), "turn-gm")
        execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, quiet)
        ended = gm_desk.act(Mock(engine=quiet), {"op": "end_turn"})["result"]
        self.assertEqual(ended["outcome"]["id"], "turn")
        self.assertEqual(self._search_bonus(quiet), -2)
        self.assertEqual(
            self.store.load_action_log(quiet.campaign.id)[-1]["spec"]["type"], "advance_turn",
        )
        advance_turn(quiet)
        self.assertEqual(self._search_bonus(quiet), 0)
        again = replay_playthrough(self.store, quiet.campaign.id)
        self.assertTrue(again["ok"], again.get("divergences"))

    def test_replay_uses_the_pinned_runtime_when_the_profile_is_gone(self):
        """P0-B and 03. Replay keeps the saved campaign after the authoring profile is gone."""
        from dmcore.playtest_stats import replay_playthrough

        engine = self._seat_book(self._frightened_book(), "pin-replay")
        execute_action({"type": "kernel_action", "actor": "pc", "action": "mark"}, engine)
        self.assertTrue(replay_playthrough(self.store, engine.campaign.id)["ok"])

        rewritten = procedures.construct("mark", "Mark", [
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
        ])
        rewritten["player_action"] = True
        systems.save_profile({
            "id": "my-test", "name": "My test", "family": "blank",
            "procedures": procedures.document([rewritten], revision="rewritten"),
            "procedures_intent": "replace",
        })
        fresh = self.scenario.build_campaign("rewritten-profile")
        self.assertNotIn("frightened", json.dumps(fresh.runtime))
        saved = self.store.load_campaign(engine.campaign.id)
        self.assertIn("frightened", json.dumps(saved.runtime))
        modified = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(modified["ok"], modified.get("divergences"))

        profile = json.loads((systems.OVERLAY_DIR / "my-test.json").read_text())
        profile["id"] = "my-test-renamed"
        (systems.OVERLAY_DIR / "my-test-renamed.json").write_text(json.dumps(profile))
        systems.delete_profile("my-test")
        self.assertFalse((systems.OVERLAY_DIR / "my-test.json").is_file())
        with self.assertRaises(ValueError):
            self.scenario.build_campaign("missing-profile")
        renamed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(renamed["ok"], renamed.get("divergences"))

        systems.delete_profile("my-test-renamed")
        self.assertFalse((systems.OVERLAY_DIR / "my-test-renamed.json").is_file())
        deleted = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(deleted["ok"], deleted.get("divergences"))
        self.assertEqual(self._search_bonus(
            Engine(self.store.load_campaign(engine.campaign.id), store=self.store)), -2)

    def test_cancelling_a_seated_hold_spends_nothing(self):
        self.scenario.party.append({"id": "bob", "name": "Bob", "hp": 10})
        for level in ("assisted", "manual"):
            doc = search_book(4)
            doc["procedures"][0]["automation_level"] = level
            systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                                  "procedures": doc, "procedures_intent": "replace"})
            engine = Engine(self.scenario.build_campaign("cancel-" + level), store=self.store)
            engine.roller = Mock()
            engine.roller.roll.return_value.total = 3
            started = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "search"}, engine,
            )
            self.assertEqual(started["outcome"]["id"], "waiting", level)
            engine = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
            people = engine.campaign.entities
            self.assertIn("cancel", [row["id"] for row in panel(engine, people["pc"])["actions"]])
            self.assertNotIn("cancel", [row["id"] for row in panel(engine, people["bob"])["actions"]])
            with self.assertRaises(EngineError):
                execute_action({"type": "kernel_action", "actor": "bob", "action": "cancel"}, engine)
            self.assertEqual(self._resource(engine, "light"), 1, level)
            cancelled = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "cancel"}, engine,
            )
            self.assertEqual(cancelled["outcome"]["id"], "cancelled", level)
            self.assertEqual(self._resource(engine, "light"), 1, level)
            self.assertEqual(engine.campaign.roll_log, [], level)
            self.assertNotIn("pending", engine.campaign.procedure_state, level)
            engine.roller = Mock()
            engine.roller.roll.return_value.total = 3
            again = execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "search"}, engine,
            )
            self.assertEqual(again["outcome"]["id"], "waiting", level)

    def test_the_gm_cancels_an_adjudicated_hold_and_the_player_cannot(self):
        from dmcore import gm_desk, procedure_play

        doc = search_book(4)
        doc["procedures"][0]["automation_level"] = "adjudicated"
        systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                              "procedures": doc, "procedures_intent": "replace"})
        engine = Engine(self.scenario.build_campaign("cancel-gm"), store=self.store)
        engine.roller = Mock()
        self.play(engine, "search")
        engine = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
        with self.assertRaises(EngineError):
            self.play(engine, "cancel")
        self.assertEqual(self._resource(engine, "light"), 1)
        self.assertIn("pending", engine.campaign.procedure_state)
        ask = procedure_play.gm_prompt(engine.campaign)
        cancelled = gm_desk.act(Mock(engine=engine), {
            "op": "procedure_cancel", "decision": ask["decision"],
        })["result"]
        self.assertEqual(cancelled["outcome"]["id"], "cancelled")
        self.assertEqual(self._resource(engine, "light"), 1)
        self.assertEqual(engine.campaign.roll_log, [])
        self.assertNotIn("pending", engine.campaign.procedure_state)

    def test_a_held_timeout_stays_open_across_reload(self):
        from dmcore import blank_play, procedure_play

        engine = self.compile_book(blank_play.search_book(), "timeout-hold")
        self.play(engine, "search")
        engine = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
        pending = engine.campaign.procedure_state["pending"]
        external = pending["session"]["pause"]["external"]
        self.assertEqual(external["timeout"], "hold")
        self.assertEqual(external["continuation"], "resume")
        self.assertEqual(engine.campaign.roll_log, [])
        self.assertEqual(len(pending.get("draws") or []), 1)
        prompt = procedure_play.gm_prompt(engine.campaign)
        self.assertIsNotNone(prompt)
        self.assertNotIn("value", prompt)
        engine = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
        again = procedure_play.gm_prompt(engine.campaign)
        self.assertEqual(again["decision"], prompt["decision"])
        self.assertEqual(engine.campaign.roll_log, [])
        from dmcore import gm_desk
        resolved = gm_desk.act(Mock(engine=engine), {
            "op": "procedure_answer", "decision": again["decision"], "value": 4,
        })["result"]
        self.assertTrue(resolved["hit"])
        self.assertEqual(len(engine.campaign.roll_log), 1)

    def test_a_timeout_other_than_hold_is_not_a_player_action(self):
        doc = search_book(4)
        doc["procedures"][0]["steps"].insert(0, {
            "op": "choice", "as": "difficulty", "type": "number", "participant": "gm",
            "prompt": "Set the difficulty.",
            "external": {
                "domain": "integer", "audience": "gm", "timeout": "pass", "continuation": "resume",
            },
        })
        systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                              "procedures": doc, "procedures_intent": "replace"})
        engine = Engine(self.scenario.build_campaign("timeout-pass"), store=self.store)
        blocked = next(row["blocked"] for row in panel(engine, engine.campaign.entities["pc"])["actions"]
                       if row["id"] == "search")
        self.assertTrue(blocked)
        with self.assertRaises(EngineError):
            self.play(engine, "search")

    def test_a_failed_action_log_does_not_keep_the_roll_or_report_success(self):
        engine = self.build(4)
        calls = {"n": 0}

        def boom(*_args, **_kwargs):
            calls["n"] += 1
            raise sqlite3.OperationalError("log failed")

        with patch.object(engine.store, "append_action", side_effect=boom):
            with self.assertRaises(sqlite3.OperationalError):
                self.play(engine, "search")
        self.assertGreaterEqual(calls["n"], 1)
        self.assertEqual(engine.campaign.roll_log, [])
        self.assertEqual(self.store.load_action_log(engine.campaign.id), [])
        try:
            saved = self.store.load_campaign(engine.campaign.id)
        except KeyError:
            saved = None
        if saved is not None:
            self.assertEqual(saved.roll_log, [])
            self.assertFalse((saved.procedure_state or {}).get("done_procs"))

    def test_an_outstanding_choice_commits_with_its_receipt_and_replay(self):
        from dmcore.dice import Roller
        from dmcore.state import Campaign, Entity
        from ._util import signature

        doc = search_book(4)
        doc["procedures"][0]["automation_level"] = "assisted"
        systems.save_profile({
            "id": "my-test", "name": "My test", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        bystander = Campaign(
            id="bystander", scenario_id="square", ruleset="ember-lite",
            current_location="square",
        )
        bystander.entities["pc"] = Entity(
            id="pc", kind="pc", name="Vessa", data={"hp": 8, "max_hp": 12},
        )
        self.store.save(bystander)
        other_before = signature(self.store.load_campaign("bystander"))

        def open_table(campaign_id):
            campaign = self.scenario.build_campaign(campaign_id)
            engine = Engine(campaign, store=self.store, roller=Roller(seed=7))
            self.store.save(engine.campaign)
            return engine

        def boom(*_args, **_kwargs):
            raise sqlite3.OperationalError("log failed")

        failed = open_table("choice-fail")
        before = signature(failed.campaign)
        with patch.object(self.store, "append_action", side_effect=boom):
            with self.assertRaises(sqlite3.OperationalError):
                self.play(failed, "search")
        self.assertEqual(signature(failed.campaign), before)
        self.assertNotIn("pending", failed.campaign.procedure_state or {})
        self.assertEqual(self.store.load_action_log(failed.campaign.id), [])
        self.assertEqual(signature(self.store.load_campaign(failed.campaign.id)), before)
        self.assertIsNone(self.store.load_campaign(failed.campaign.id).roller_state)
        self.assertEqual(signature(self.store.load_campaign("bystander")), other_before)
        self.assertNotIn("executor", self.store.load_campaign("bystander").procedure_state)

        kept = open_table("choice-keep")
        started = self.play(kept, "search")
        self.assertEqual(started["outcome"]["id"], "waiting")
        decision = kept.campaign.procedure_state["pending"]["decision"]
        self.assertEqual(self._resource(kept, "light"), 1)
        opened = self.store.load_action_log(kept.campaign.id)
        self.assertEqual(len(opened), 1)
        self.assertTrue(opened[0]["ok"])
        self.assertEqual(opened[0]["receipt"]["outcome"]["id"], "waiting")
        self.assertEqual(opened[0]["receipt"]["decision"], decision)
        saved = self.store.load_campaign(kept.campaign.id)
        self.assertEqual(saved.procedure_state["pending"]["decision"], decision)
        self.assertEqual(saved.roller_state["seed"], 7)
        held = signature(kept.campaign)

        with self.assertRaises(EngineError):
            self.play(kept, "search")
        self.assertEqual(signature(kept.campaign), held)
        self.assertEqual(kept.campaign.procedure_state["pending"]["decision"], decision)
        self.assertEqual(
            self.store.load_campaign(kept.campaign.id).procedure_state["pending"]["decision"],
            decision,
        )
        self.assertEqual(self._resource(kept, "light"), 1)
        self.assertEqual(
            [row["receipt"]["decision"] for row in self.store.load_action_log(kept.campaign.id) if row["ok"]],
            [decision],
        )

        answer = next(
            row["id"] for row in panel(kept, kept.campaign.entities["pc"])["actions"]
            if str(row["id"]).startswith("answer-")
        )
        with patch.object(self.store, "append_action", side_effect=boom):
            with self.assertRaises(sqlite3.OperationalError):
                self.play(kept, answer)
        self.assertEqual(signature(kept.campaign), held)
        self.assertEqual(kept.campaign.procedure_state["pending"]["decision"], decision)
        self.assertEqual(
            [row["receipt"]["decision"] for row in self.store.load_action_log(kept.campaign.id) if row["ok"]],
            [decision],
        )
        self.assertEqual(self._resource(kept, "light"), 1)

        done = self.play(kept, answer)
        self.assertNotEqual(done["outcome"]["id"], "waiting")
        self.assertNotIn("pending", kept.campaign.procedure_state)
        self.assertEqual(len(kept.campaign.roll_log), 1)
        saved = self.store.load_campaign(kept.campaign.id)
        self.assertNotIn("pending", saved.procedure_state)
        self.assertEqual(len(saved.roll_log), 1)
        self.assertEqual(saved.roller_state["seed"], 7)
        successes = [row for row in self.store.load_action_log(kept.campaign.id) if row["ok"]]
        self.assertEqual(len(successes), 2)
        self.assertEqual(successes[0]["receipt"]["decision"], decision)
        self.assertNotEqual(successes[1]["receipt"]["outcome"]["id"], "waiting")
        self.assertEqual(signature(kept.campaign), signature(saved))
        self.assertEqual(signature(self.store.load_campaign("bystander")), other_before)
        self.assertNotIn("executor", self.store.load_campaign("bystander").procedure_state)
