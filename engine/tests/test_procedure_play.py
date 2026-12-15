"""A blank Studio book, two checks, a campaign and a restart."""
from pathlib import Path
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

