"""A second connection reads one saved campaign. A command with no session does not.

The Rust host is the presence gate and the procedure command path.
The live table, the CLI, and the GM desk ask that host to apply an attached
procedure command. Presence survives a restart. Prompt delivery stays on an
attached connection. A refused command leaves the save unchanged.
"""

import json
import http.cookiejar
import os
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from copy import deepcopy
from types import SimpleNamespace
from unittest.mock import Mock, patch

from dmcore import gm_desk, session_host
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.procedures import ProcedureError
from dmcore.provider import ScriptedProvider
from dmcore.scenario import load_scenario
from dmcore.serve import TABLE_CONNECTION, App, NoSession, build_app, make_server
from dmcore.session import Session, execute_action
from dmcore.session_host import CLI_CONNECTION, SessionHost, open_cli_presence
from dmcore.state import StateStore


def _installed() -> bool:
    try:
        import enedi_core
    except ImportError:
        return False
    return callable(getattr(enedi_core, "session_host", None))


def _campaign() -> dict:
    return {"place": "dock", "hp": 4, "note": "the lantern is lit"}


@unittest.skipUnless(_installed(), "the Rust session host is not installed")
class SessionHostTests(unittest.TestCase):
    def test_live_table_keeps_an_earlier_seated_command_after_a_later_one(self):
        """A later seated command on the live host must not drop an earlier command id.

        ``commit_action`` detaches the store while the draft mutates. The first
        command id still has to survive the second write, and a retry of that
        first id must return the stored success.
        """
        from pathlib import Path
        from unittest.mock import patch
        from dmcore import procedures, systems

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        content = os.path.join(folder.name, "content")
        os.makedirs(os.path.join(content, "rulesets"))
        overlay = patch.object(systems, "OVERLAY_DIR", Path(content) / "rulesets")
        overlay.start()
        self.addCleanup(overlay.stop)
        gain = procedures.construct("gain", "Gain", [
            {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
        ])
        gain["player_action"] = True
        saved = systems.save_profile({
            "id": "live-command-keep",
            "name": "Live command keep",
            "family": "blank",
            "procedures": procedures.document(
                [gain],
                resources=[{"id": "light", "initial": 1, "max": 4, "owner": "personal"}],
            ),
            "procedures_intent": "replace",
        })
        self.assertEqual(saved.get("runtime_status"), "procedures", saved)
        scenario = os.path.join(folder.name, "keep.yaml")
        with open(scenario, "w", encoding="utf-8") as handle:
            handle.write("""
id: live-command-keep
title: Live Command Keep
ruleset: live-command-keep
starting_location: room
locations:
- id: room
  name: Room
  description: A bare room.
  exits: []
party:
- id: pc
  name: Player
  hp: 2
  max_hp: 2
""")
        app = build_app(
            scenario,
            db=os.path.join(folder.name, "keep.sqlite"),
            campaign_id="keep-table",
            provider=ScriptedProvider(["The room waits."]),
            seed=1,
            token="keep-token",
            manual=True,
        )
        self.addCleanup(app.store.close)
        first = {"type": "kernel_action", "action": "gain", "command_id": "alpha-gain-1"}
        second = {"type": "kernel_action", "action": "gain", "command_id": "beta-gain-1"}
        ok, err, state = app.commit_action(App.run_act, first)
        self.assertTrue(ok, err)
        light = next(row["current"] for row in state["authored"]["resources"] if row["id"] == "light")
        self.assertEqual(light, 2)
        campaign_id = app.engine.campaign.id
        before = app.store.load_campaign(campaign_id).state_signature()
        with patch.object(app.store, "crash_after", "receipt", create=True):
            with self.assertRaises(OSError):
                app.commit_action(App.run_act, second)
        self.assertEqual(app.store.load_campaign(campaign_id).state_signature(), before)
        self.assertIsNone(app.store.seated_command(campaign_id, "beta-gain-1"))
        ok, err, state = app.commit_action(App.run_act, second)
        self.assertTrue(ok, err)
        light = next(row["current"] for row in state["authored"]["resources"] if row["id"] == "light")
        self.assertEqual(light, 3)
        log = (app.store.load_campaign(app.engine.campaign.id).procedure_state or {}).get("command_log") or {}
        self.assertIn("alpha-gain-1", log)
        self.assertIn("beta-gain-1", log)
        stored = app.store.seated_command(app.engine.campaign.id, "alpha-gain-1")
        self.assertIsNotNone(stored)
        retry_ok, retry_err, retry_state = app.commit_action(App.run_act, first)
        self.assertTrue(retry_ok, retry_err)
        retry_light = next(
            row["current"] for row in retry_state["authored"]["resources"] if row["id"] == "light"
        )
        self.assertEqual(retry_light, 3)

    def test_a_second_connection_sees_the_same_saved_campaign(self):
        host = SessionHost()
        host.save("dock-campaign", _campaign())
        host.save("square-campaign", {"place": "square", "hp": 9})
        ada = host.attach("ada", "dock-campaign")
        bram = host.attach("bram", "dock-campaign")
        self.assertEqual(ada["view"], _campaign())
        self.assertEqual(bram["view"], ada["view"])
        self.assertEqual(len(host.state["campaigns"]), 2)

        reloaded = SessionHost.from_json(host.to_json())
        self.assertEqual(reloaded.view("ada")["view"], reloaded.view("bram")["view"])
        self.assertEqual(reloaded.view("ada")["view"]["hp"], 4)
        self.assertEqual(reloaded.state["campaigns"]["square-campaign"]["hp"], 9)

        revised = {"place": "dock", "hp": 3, "note": "the lantern is lit"}
        reloaded.save("dock-campaign", revised)
        self.assertEqual(reloaded.view("ada")["view"], revised)
        self.assertEqual(reloaded.view("bram")["view"], revised)
        self.assertEqual(reloaded.state["campaigns"]["square-campaign"]["place"], "square")

    def test_a_command_with_no_session_leaves_the_save_unchanged(self):
        host = SessionHost()
        host.save("dock-campaign", _campaign())
        host.save("square-campaign", {"place": "square", "hp": 9})
        host.attach("ada", "dock-campaign")
        before = deepcopy(host.state)
        secret = "the-bell-is-under-the-dock"
        refused = host.submit(
            "watcher",
            {"type": "play", "id": "cmd-1", "secret": secret, "inputs": {"hp": 0}},
        )
        self.assertFalse(refused["ok"])
        self.assertFalse(refused["applied"])
        self.assertEqual(refused["code"], "NO_SESSION")
        self.assertNotIn("view", refused)
        self.assertNotIn("command", refused)
        self.assertNotIn(secret, json.dumps(refused))
        self.assertEqual(host.state, before)
        self.assertEqual(host.view("ada")["view"]["hp"], 4)
        self.assertNotIn("command_log", host.state["campaigns"]["dock-campaign"])

        held = host.submit("ada", {"type": "play", "schema": 1, "id": "cmd-9", "inputs": {"hp": 0}})
        self.assertTrue(held["ok"])
        self.assertFalse(held["applied"])
        self.assertEqual(held["code"], "NOT_APPLIED")
        self.assertEqual(held["campaign_id"], "dock-campaign")
        self.assertEqual(host.state["campaigns"]["dock-campaign"]["hp"], 4)
        self.assertEqual(host.state["campaigns"]["square-campaign"]["hp"], 9)
        self.assertNotIn("command_log", host.state["campaigns"]["dock-campaign"])

    def test_detaching_one_connection_leaves_the_other_on_the_saved_campaign(self):
        host = SessionHost()
        host.save("dock-campaign", _campaign())
        host.attach("ada", "dock-campaign")
        host.attach("bram", "dock-campaign")
        left = host.detach("bram")
        self.assertEqual(left["code"], "DETACHED")
        self.assertNotIn("bram", host.state["connections"])
        self.assertEqual(host.view("ada")["view"], _campaign())
        refused = host.submit("bram", {"type": "end_turn"})
        self.assertEqual(refused["code"], "NO_SESSION")
        self.assertEqual(host.state["campaigns"]["dock-campaign"]["hp"], 4)

    def test_a_question_in_flight_does_not_undo_a_detach(self):
        """A dropped stream detaches a seat while another request asks the gate."""
        questions = {
            "gate": lambda host: host.gate("ada"),
            "view": lambda host: host.view("ada"),
            "prompt": lambda host: host.prompt("ada"),
            "project": lambda host: host.project("ada"),
        }
        for op, ask in questions.items():
            with self.subTest(op=op):
                host = SessionHost()
                host.save("dock-campaign", _campaign())
                host.attach("ada", "dock-campaign")
                host.attach("bram", "dock-campaign")
                real = session_host._call

                def detach_first(request):
                    body = real(request)
                    if request["op"] == op:
                        host.detach("bram")
                    return body

                with patch.object(session_host, "_call", detach_first):
                    ask(host)
                self.assertFalse(host.gate("bram")["ok"])
                self.assertTrue(host.gate("ada")["ok"])

    def test_an_unknown_campaign_and_a_bad_op_leave_the_host_unchanged(self):
        host = SessionHost()
        host.save("dock-campaign", _campaign())
        host.attach("ada", "dock-campaign")
        before = deepcopy(host.state)
        missing = host.attach("cara", "missing")
        self.assertEqual(missing["code"], "UNKNOWN_CAMPAIGN")
        self.assertNotIn("cara", host.state["connections"])
        self.assertEqual(host.state, before)
        with self.assertRaises(ProcedureError):
            host._op("invent")
        self.assertEqual(host.state, before)

    def test_the_live_table_refuses_a_command_with_no_session_without_writing(self):
        """A session-less command on the live table is the gate's refusal, and the save stays."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        database = os.path.join(folder.name, "table.sqlite")
        token = "table-token"
        secret = "the-bell-is-under-the-dock"
        app = build_app(
            os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml"),
            db=database,
            campaign_id="live-table",
            provider=ScriptedProvider(["The fog stays where it is."]),
            seed=1,
            token=token,
        )
        self.addCleanup(app.store.close)
        httpd = make_server(app, "127.0.0.1", 0)
        port = httpd.server_address[1]
        thread = threading.Thread(target=httpd.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(httpd.server_close)
        self.addCleanup(httpd.shutdown)

        jar = http.cookiejar.CookieJar()
        opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
        opener.open(f"http://127.0.0.1:{port}/?k={token}").read()

        live = next(iter(app.seats.claims))
        self.assertFalse(app.presence.gate(live).get("ok"))
        self.assertFalse(app.presence.gate(TABLE_CONNECTION).get("ok"))
        stream = _hold_stream(opener, port)
        self.addCleanup(stream.close)
        attached_table = app.attach_connection(TABLE_CONNECTION)
        self.assertTrue(attached_table.get("ok"))
        first = app.presence.view(TABLE_CONNECTION)
        phone = app.presence.view(live)
        self.assertEqual(phone["code"], "VISIBLE")
        self.assertEqual(phone["view"], first["view"])
        second = app.attach_connection("bram")
        self.assertTrue(second["ok"])
        self.assertEqual(second["code"], "ATTACHED")
        self.assertEqual(second["view"], first["view"])
        self.assertEqual(list(app.presence.state["campaigns"]), [app.engine.campaign.id])
        self.assertEqual(second["view"]["id"], app.engine.campaign.id)
        self.assertEqual(second["view"]["current_location"], app.engine.campaign.current_location)
        saved_view = json.dumps(second["view"], sort_keys=True)

        before_signature = app.engine.campaign.state_signature()
        before_saved = app.store.load_campaign(app.engine.campaign.id).state_signature()
        before_updated = app.store.conn.execute(
            "SELECT updated_at FROM campaigns WHERE id = ?",
            (app.engine.campaign.id,),
        ).fetchone()["updated_at"]
        before_log = app.store.load_action_log(app.engine.campaign.id)
        left = app.detach_connection(live)
        self.assertEqual(left["code"], "DETACHED")
        self.assertNotIn(live, app.presence.state["connections"])
        self.assertEqual(app.presence.state["connections"].get("bram"), app.engine.campaign.id)
        self.assertEqual(app.presence.state["connections"].get(TABLE_CONNECTION), app.engine.campaign.id)

        code, body = _post(opener, port, "/api/take", {"item": "lantern", "secret": secret})
        self.assertEqual(code, 400)
        self.assertFalse(body["ok"])
        self.assertFalse(body["applied"])
        self.assertEqual(body["code"], "NO_SESSION")
        self.assertNotIn("state", body)
        self.assertNotIn("view", body)
        self.assertNotIn("command", body)
        self.assertNotIn(secret, json.dumps(body))
        self.assertNotIn(secret, json.dumps(app.presence.state))
        self.assertEqual(app.engine.campaign.state_signature(), before_signature)
        self.assertEqual(
            app.store.load_campaign(app.engine.campaign.id).state_signature(),
            before_saved,
        )
        self.assertEqual(
            app.store.conn.execute(
                "SELECT updated_at FROM campaigns WHERE id = ?",
                (app.engine.campaign.id,),
            ).fetchone()["updated_at"],
            before_updated,
        )
        self.assertEqual(app.store.load_action_log(app.engine.campaign.id), before_log)
        self.assertEqual(json.dumps(app.presence.view("bram")["view"], sort_keys=True), saved_view)
        again = app.attach_connection("bram")
        self.assertEqual(again["view"], second["view"])

        stream.close()
        stream = _hold_stream(opener, port)
        self.addCleanup(stream.close)
        allowed, played = _post(opener, port, "/api/take", {"item": "lantern"})
        self.assertNotEqual(played.get("code"), "NO_SESSION")
        self.assertNotEqual(
            app.store.load_campaign(app.engine.campaign.id).state_signature(),
            before_saved,
        )
        self.assertIn(allowed, (200, 400))

    def test_the_cli_refuses_a_command_with_no_session_without_writing(self):
        """A CLI turn with no attached session is the gate's refusal, and the save stays."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        database = os.path.join(folder.name, "cli.sqlite")
        scenario = load_scenario(
            os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "ember_hollow.yaml")
        )
        store = StateStore(database)
        self.addCleanup(store.close)
        campaign = scenario.build_campaign("cli-table", seed=1)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=Roller(seed=1))
        presence = open_cli_presence(engine)
        session = Session(
            scenario, engine, manual=True,
            presence=presence, connection_id=CLI_CONNECTION,
        )
        self.assertEqual(presence.state["connections"].get(CLI_CONNECTION), campaign.id)
        before = engine.campaign.state_signature()
        before_saved = store.load_campaign(campaign.id).state_signature()
        before_log = store.load_action_log(campaign.id)
        left = presence.detach(CLI_CONNECTION)
        self.assertEqual(left["code"], "DETACHED")
        refused = session.turn("@transfer pc halven ring")
        self.assertEqual(refused.results, [])
        self.assertEqual(len(refused.rejections), 1)
        self.assertEqual(refused.rejections[0]["code"], "NO_SESSION")
        self.assertFalse(engine.has_item("halven", "ring"))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(store.load_campaign(campaign.id).state_signature(), before_saved)
        self.assertEqual(store.load_action_log(campaign.id), before_log)
        presence.attach(CLI_CONNECTION, campaign.id)
        played = session.turn("@transfer pc halven ring")
        self.assertFalse(played.rejections)
        self.assertTrue(engine.has_item("halven", "ring"))
        self.assertNotEqual(store.load_campaign(campaign.id).state_signature(), before_saved)

    def test_a_gm_desk_mock_without_a_host_still_runs_the_power(self):
        """A Mock invents the gate. That invented refusal must not stop a GM power."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        scenario = load_scenario(
            os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "ember_hollow.yaml")
        )
        store = StateStore(os.path.join(folder.name, "mock-gm.sqlite"))
        self.addCleanup(store.close)
        campaign = scenario.build_campaign("mock-gm", seed=1)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=Roller(seed=1))
        desk = Mock(engine=engine)
        held = SimpleNamespace(data={"calendar": {
            "day": 1, "minute": 0, "travel_minutes": 0, "months": ["Frost"],
        }})
        held.save = lambda: None
        desk.gm_desk.return_value = held
        played = gm_desk.act(desk, {"op": "calendar", "share": True})
        self.assertTrue(played.get("message"))
        self.assertTrue(held.data["calendar"].get("share"))

    def test_the_gm_desk_refuses_a_command_with_no_session_without_writing(self):
        """A GM power with no attached session is the gate's refusal, and the save stays."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        app = build_app(
            os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml"),
            db=os.path.join(folder.name, "gm.sqlite"),
            campaign_id="gm-table",
            provider=ScriptedProvider(["The fog stays where it is."]),
            seed=1,
            token="table-token",
            manual=True,
        )
        self.addCleanup(app.store.close)
        before = app.engine.campaign.state_signature()
        before_saved = app.store.load_campaign(app.engine.campaign.id).state_signature()
        before_log = app.store.load_action_log(app.engine.campaign.id)
        left = app.detach_connection(TABLE_CONNECTION)
        self.assertEqual(left["code"], "DETACHED")
        with self.assertRaises(NoSession) as raised:
            gm_desk.act(app, {"op": "calendar", "share": True})
        self.assertEqual(raised.exception.body["code"], "NO_SESSION")
        self.assertEqual(app.engine.campaign.state_signature(), before)
        self.assertEqual(
            app.store.load_campaign(app.engine.campaign.id).state_signature(),
            before_saved,
        )
        self.assertEqual(app.store.load_action_log(app.engine.campaign.id), before_log)
        app.attach_connection(TABLE_CONNECTION)
        played = app.commit_action(App.gm_act, {"op": "calendar", "share": True})
        self.assertTrue(played.get("message") or played.get("result"))
        self.assertTrue(app.gm_desk().data["calendar"].get("share"))

    def test_presence_survives_a_restart_on_the_same_campaign_file(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        database = os.path.join(folder.name, "presence.sqlite")
        store = StateStore(database)
        self.addCleanup(store.close)
        host = SessionHost(store=store, path=database, campaign_id="dock-campaign")
        host.save("dock-campaign", _campaign())
        host.attach("ada", "dock-campaign")
        host.attach("bram", "dock-campaign")
        store.close()

        reopened = StateStore(database)
        self.addCleanup(reopened.close)
        restored = SessionHost(store=reopened, path=database, campaign_id="dock-campaign")
        restored.restore("dock-campaign")
        self.assertEqual(restored.state["connections"].get("ada"), "dock-campaign")
        self.assertEqual(restored.state["connections"].get("bram"), "dock-campaign")
        self.assertEqual(restored.view("ada")["view"]["hp"], 4)
        self.assertEqual(restored.view("bram")["view"], restored.view("ada")["view"])

    def test_the_live_table_restores_an_attached_connection_after_restart(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        database = os.path.join(folder.name, "live-restart.sqlite")
        scenario = os.path.join(
            os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml"
        )
        app = build_app(
            scenario,
            db=database,
            campaign_id="live-restart",
            provider=ScriptedProvider(["The fog stays where it is."]),
            seed=1,
            token="table-token",
        )
        attached = app.attach_connection("bram")
        self.assertTrue(attached["ok"])
        app.store.close()

        restarted = build_app(
            scenario,
            db=database,
            campaign_id="live-restart",
            provider=ScriptedProvider(["The fog stays where it is."]),
            seed=1,
            token="table-token",
        )
        self.addCleanup(restarted.store.close)
        self.assertEqual(
            restarted.presence.state["connections"].get("bram"),
            restarted.engine.campaign.id,
        )
        self.assertEqual(
            restarted.presence.view("bram")["view"]["id"],
            restarted.engine.campaign.id,
        )

    def test_an_attached_procedure_snapshot_is_still_only_gated_on_the_python_host(self):
        host = SessionHost()
        host.save("dock-campaign", {
            "document": {"procedures": [{"id": "mark", "steps": []}]},
            "hp": 4,
        })
        host.attach("ada", "dock-campaign")
        held = host.submit(
            "ada",
            {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark"},
        )
        self.assertTrue(held["ok"])
        self.assertFalse(held["applied"])
        self.assertEqual(held["code"], "NOT_APPLIED")
        self.assertEqual(host.state["campaigns"]["dock-campaign"]["hp"], 4)

    def test_an_attached_procedure_command_is_applied_on_the_python_host(self):
        host = SessionHost()
        host.save("dock-campaign", {
            "document": {
                "procedures": [{
                    "id": "mark",
                    "steps": [{
                        "op": "set",
                        "name": "note",
                        "type": "boolean",
                        "value": {"lit": True},
                    }],
                }],
            },
            "secret": "the-bell-is-under-the-dock",
            "facts": [
                {"id": "open-fact", "text": "the lantern is lit", "known_by": ["ada"]},
                {"id": "hidden-fact", "text": "the bell is under the dock", "kind": "gm_secret"},
            ],
            "entities": {
                "ada": {"id": "ada", "kind": "pc", "name": "Ada"},
            },
            "hp": 4,
        })
        host.attach("ada", "dock-campaign")
        host.claim("ada", "ada", "claim-ada")
        host.mark_role("ada", "player")
        held = host.apply(
            "ada",
            {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark",
             "actor": "ada", "inputs": {}},
        )
        self.assertTrue(held["ok"], held)
        self.assertTrue(held["applied"])
        self.assertEqual(held["code"], "APPLIED")
        self.assertEqual(held["result"]["status"], "completed")
        self.assertNotIn("secret", held.get("result") or {})
        self.assertNotIn("the-bell-is-under-the-dock", json.dumps(held.get("result") or {}))
        self.assertNotIn("hidden-fact", json.dumps(held.get("view") or {}))
        refused = host.apply(
            "ada",
            {"type": "play", "schema": 1, "id": "cmd-missing", "procedure": "no-such",
             "actor": "ada", "inputs": {}},
        )
        self.assertFalse(refused["ok"])
        self.assertFalse(refused["applied"])
        # The rule is finished. The game is not.
        self.assertEqual(host.state["campaigns"]["dock-campaign"]["status"], "active")

    def test_prompt_delivery_requires_a_session_and_hides_a_gm_pause_from_a_player(self):
        from dmcore.session_host import deliver_prompt

        waiting = {
            "entities": {
                "ada": {"id": "ada", "kind": "pc", "name": "Ada"},
                "bram": {"id": "bram", "kind": "pc", "name": "Bram"},
            },
            "procedure_state": {
                "pending": {
                    "decision": "decision-1",
                    "actor": "bram",
                    "session": {
                        "pause": {
                            "kind": "choice",
                            "participant": "gm",
                            "prompt": "Approve this action before it runs.",
                            "external": {"allowed": ["Approve"]},
                        }
                    },
                }
            },
            "secret": "the-bell-is-under-the-dock",
            "facts": [
                {"id": "open-fact", "text": "the lantern is lit", "known_by": ["ada"]},
                {"id": "hidden-fact", "text": "the bell is under the dock", "kind": "gm_secret"},
            ],
        }
        host = SessionHost()
        host.save("dock-campaign", waiting)
        self.assertIsNone(deliver_prompt(host, "table", waiting, role="gm"))
        host.attach("table", "dock-campaign")
        host.attach("ada", "dock-campaign")
        host.claim("ada", "ada", "claim-ada")
        prompt = deliver_prompt(host, "table", waiting, role="gm")
        self.assertEqual(prompt["prompt"], "Approve this action before it runs.")
        self.assertIsNone(deliver_prompt(host, "ada", waiting, seat="ada", role="player"))
        projected = host.project("ada", seat="ada", role="player")
        self.assertNotIn("secret", projected["view"])
        self.assertEqual(len(projected["view"]["facts"]), 1)
        self.assertEqual(projected["view"]["facts"][0]["id"], "open-fact")

    def test_the_live_table_cli_and_gm_desk_apply_a_procedure_command_on_the_native_host(self):
        """A live procedure command is applied by the native host. A refusal writes nothing."""
        from pathlib import Path
        from unittest.mock import patch

        from dmcore import core_bridge, procedures, systems
        from dmcore.scenario import Scenario

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        spend = procedures.construct("spend", "Spend", [
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
        ], cost=[{"resource": "light", "amount": 1}])
        spend["player_action"] = True
        ask = procedures.construct("ask", "Ask", [{
            "op": "choice", "as": "n", "type": "number",
            "participant": "gm", "prompt": "Approve this action before it runs.",
            "external": {
                "domain": {"type": "integer", "min": 1, "max": 6},
                "audience": "gm", "timeout": "hold", "continuation": "resume",
            },
        }])
        ask["player_action"] = True
        book = procedures.document(
            [spend, ask],
            resources=[{"id": "light", "label": "Light", "initial": 1, "max": 2, "owner": "personal"}],
        )
        systems.save_profile({
            "id": "host-apply", "name": "Host apply", "family": "blank",
            "procedures": book, "procedures_intent": "replace",
        })
        secret = "the-bell-is-under-the-dock"
        document = {
            "id": "host-room", "title": "Host room", "ruleset": "host-apply",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Charles", "hp": 10}],
            "facts": [
                {"id": "open-fact", "text": "the lantern is lit", "known_by": ["pc"]},
                {"id": "hidden-fact", "text": secret, "kind": "gm_secret", "known_by": []},
            ],
        }
        scenario_path = os.path.join(folder.name, "host-room.yaml")
        with open(scenario_path, "w", encoding="utf-8") as handle:
            json.dump(document, handle)
        app = build_app(
            scenario_path,
            db=os.path.join(folder.name, "live-apply.sqlite"),
            campaign_id="live-apply",
            provider=ScriptedProvider(["The hall stays quiet."]),
            seed=1,
            token="table-token",
            manual=True,
        )
        self.addCleanup(app.store.close)
        app.attach_connection("pc")
        before = app.engine.campaign.state_signature()

        def blocked_apply(*_args, **_kwargs):
            raise AssertionError("the live table applied a procedure command in Python")

        blocked = patch.object(core_bridge, "apply_command", side_effect=blocked_apply)
        blocked.start()
        self.addCleanup(blocked.stop)
        refused = app.commit_action(
            App.run_act, {"type": "kernel_action", "action": "spend", "command_id": "no-light"},
        )
        # Light starts at 1, so the first spend succeeds. Drain it, then refuse.
        self.assertTrue(refused[0], refused)
        after_spend = app.store.load_campaign(app.engine.campaign.id).state_signature()
        self.assertNotEqual(after_spend, before)
        refused = app.commit_action(
            App.run_act, {"type": "kernel_action", "action": "spend", "command_id": "spent"},
        )
        self.assertFalse(refused[0])
        self.assertEqual(
            app.store.load_campaign(app.engine.campaign.id).state_signature(),
            after_spend,
        )
        payload = json.dumps(app.state_payload())
        self.assertNotIn(secret, payload)
        self.assertNotIn("hidden-fact", payload)

        waiting = app.commit_action(
            App.run_act, {"type": "kernel_action", "action": "ask", "command_id": "ask-1"},
        )
        self.assertTrue(waiting[0], waiting)
        prompt = gm_desk._desk_prompt(app, app.engine.campaign)
        self.assertEqual(prompt["prompt"], "Approve this action before it runs.")
        answered = app.commit_action(
            App.gm_act,
            {"op": "procedure_answer", "decision": prompt["decision"], "value": 2,
             "command_id": "answer-1"},
        )
        self.assertTrue(answered.get("message") or answered.get("result"))

        cli_store = StateStore(os.path.join(folder.name, "cli-apply.sqlite"))
        self.addCleanup(cli_store.close)
        scenario = Scenario.from_dict(document)
        campaign = scenario.build_campaign("cli-apply", seed=1)
        cli_store.create_campaign(campaign)
        engine = Engine(campaign, store=cli_store, roller=Roller(seed=1))
        presence = open_cli_presence(engine)
        session = Session(
            scenario, engine, manual=True,
            presence=presence, connection_id=CLI_CONNECTION,
        )
        played = session.turn("@kernel_action spend")
        self.assertFalse(played.rejections, played.rejections)
        self.assertTrue(engine.campaign.procedure_state.get("done_procs"))
        refused_cli = session.turn("@kernel_action spend")
        self.assertTrue(refused_cli.rejections)
        self.assertEqual(
            cli_store.load_campaign(campaign.id).procedure_state.get("done_procs"),
            engine.campaign.procedure_state.get("done_procs"),
        )

    def test_an_interrupted_command_stays_retryable_until_the_campaign_commit(self):
        """A host receipt before the campaign commit is not a finished command."""
        from pathlib import Path
        from unittest.mock import patch

        from dmcore import procedures, systems

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        spend = procedures.construct("spend", "Spend", [
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
        ], cost=[{"resource": "light", "amount": 1}])
        spend["player_action"] = True
        ask = procedures.construct("ask", "Ask", [{
            "op": "choice", "as": "n", "type": "number",
            "participant": "gm", "prompt": "Approve this action before it runs.",
            "external": {
                "domain": {"type": "integer", "min": 1, "max": 6},
                "audience": "gm", "timeout": "hold", "continuation": "resume",
            },
        }])
        ask["player_action"] = True
        hold = procedures.construct("hold", "Hold", [
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
        ])
        hold["player_action"] = True
        hold["automation_level"] = "adjudicated"
        book = procedures.document(
            [spend, ask, hold],
            resources=[{"id": "light", "label": "Light", "initial": 2, "max": 2, "owner": "personal"}],
        )
        systems.save_profile({
            "id": "host-retry", "name": "Host retry", "family": "blank",
            "procedures": book, "procedures_intent": "replace",
        })
        document = {
            "id": "retry-room", "title": "Retry room", "ruleset": "host-retry",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Charles", "hp": 10}],
        }
        scenario_path = os.path.join(folder.name, "retry-room.yaml")
        with open(scenario_path, "w", encoding="utf-8") as handle:
            json.dump(document, handle)
        database = os.path.join(folder.name, "retry.sqlite")
        app = build_app(
            scenario_path,
            db=database,
            campaign_id="retry-table",
            provider=ScriptedProvider(["The hall stays quiet."]),
            seed=1,
            token="table-token",
            manual=True,
        )
        self.addCleanup(app.store.close)
        before = app.store.load_campaign(app.engine.campaign.id).state_signature()
        with patch.object(app.store, "create_campaign", side_effect=OSError("no space")):
            with self.assertRaises(OSError):
                app.commit_action(
                    App.run_act,
                    {"type": "kernel_action", "action": "spend", "command_id": "spend-1"},
                )
        self.assertEqual(
            app.store.load_campaign(app.engine.campaign.id).state_signature(),
            before,
        )
        self.assertNotIn("spend-1", app.presence.state.get("receipts") or {})

        restarted = SessionHost(
            store=app.store, path=database, campaign_id=app.engine.campaign.id,
        )
        restarted.restore(app.engine.campaign.id)
        self.assertNotIn("spend-1", restarted.state.get("receipts") or {})

        played = app.commit_action(
            App.run_act,
            {"type": "kernel_action", "action": "spend", "command_id": "spend-1"},
        )
        self.assertTrue(played[0], played)
        after = app.store.load_campaign(app.engine.campaign.id).state_signature()
        self.assertNotEqual(after, before)
        self.assertIn("spend-1", app.presence.state.get("receipts") or {})
        again = app.commit_action(
            App.run_act,
            {"type": "kernel_action", "action": "spend", "command_id": "spend-1"},
        )
        self.assertTrue(again[0], again)
        self.assertEqual(
            app.store.load_campaign(app.engine.campaign.id).state_signature(),
            after,
        )

        waiting = app.commit_action(
            App.run_act, {"type": "kernel_action", "action": "ask", "command_id": "ask-1"},
        )
        self.assertTrue(waiting[0], waiting)
        prompt = gm_desk._desk_prompt(app, app.engine.campaign)
        pending_before = deepcopy(app.engine.campaign.procedure_state)
        with patch.object(app.store, "create_campaign", side_effect=OSError("no space")):
            with self.assertRaises(OSError):
                app.commit_action(
                    App.gm_act,
                    {"op": "procedure_answer", "decision": prompt["decision"], "value": 2,
                     "command_id": "answer-1"},
                )
        self.assertEqual(app.engine.campaign.procedure_state, pending_before)
        self.assertNotIn("answer-1", app.presence.state.get("receipts") or {})
        answered = app.commit_action(
            App.gm_act,
            {"op": "procedure_answer", "decision": prompt["decision"], "value": 2,
             "command_id": "answer-1"},
        )
        self.assertTrue(answered.get("message") or answered.get("result"))
        self.assertIsNone(app.engine.campaign.procedure_state.get("pending"))
        settled = deepcopy(app.engine.campaign.procedure_state)
        again_answer = app.commit_action(
            App.gm_act,
            {"op": "procedure_answer", "decision": prompt["decision"], "value": 2,
             "command_id": "answer-1"},
        )
        self.assertTrue(again_answer.get("message") or again_answer.get("result"))
        self.assertEqual(app.engine.campaign.procedure_state, settled)

        held = app.commit_action(
            App.run_act, {"type": "kernel_action", "action": "hold", "command_id": "hold-1"},
        )
        self.assertTrue(held[0], held)
        cancel_prompt = gm_desk._desk_prompt(app, app.engine.campaign)
        cancel_before = deepcopy(app.engine.campaign.procedure_state)
        with patch.object(app.store, "create_campaign", side_effect=OSError("no space")):
            with self.assertRaises(OSError):
                app.commit_action(
                    App.gm_act,
                    {"op": "procedure_cancel", "decision": cancel_prompt["decision"],
                     "command_id": "cancel-1"},
                )
        self.assertEqual(app.engine.campaign.procedure_state, cancel_before)
        self.assertNotIn("cancel-1", app.presence.state.get("receipts") or {})
        cancelled = app.commit_action(
            App.gm_act,
            {"op": "procedure_cancel", "decision": cancel_prompt["decision"],
             "command_id": "cancel-1"},
        )
        self.assertTrue(cancelled.get("message") or cancelled.get("result"))
        self.assertIsNone(app.engine.campaign.procedure_state.get("pending"))
        cancelled_state = deepcopy(app.engine.campaign.procedure_state)
        again_cancel = app.commit_action(
            App.gm_act,
            {"op": "procedure_cancel", "decision": cancel_prompt["decision"],
             "command_id": "cancel-1"},
        )
        self.assertTrue(again_cancel.get("message") or again_cancel.get("result"))
        self.assertEqual(app.engine.campaign.procedure_state, cancelled_state)

    def test_a_committed_answer_or_cancel_replays_the_wrapped_action_result(self):
        """A live retry keeps the execute_action result, including a filled-in decision."""
        from pathlib import Path
        from unittest.mock import patch

        from dmcore import procedures, systems

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        ask = procedures.construct("ask", "Ask", [{
            "op": "choice", "as": "n", "type": "number",
            "participant": "gm", "prompt": "Approve this action before it runs.",
            "external": {
                "domain": {"type": "integer", "min": 1, "max": 6},
                "audience": "gm", "timeout": "hold", "continuation": "resume",
            },
        }])
        ask["player_action"] = True
        hold = procedures.construct("hold", "Hold", [
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
        ])
        hold["player_action"] = True
        hold["automation_level"] = "adjudicated"
        book = procedures.document(
            [ask, hold],
            resources=[{"id": "light", "label": "Light", "initial": 2, "max": 2, "owner": "personal"}],
        )
        systems.save_profile({
            "id": "host-replay", "name": "Host replay", "family": "blank",
            "procedures": book, "procedures_intent": "replace",
        })
        document = {
            "id": "replay-room", "title": "Replay room", "ruleset": "host-replay",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Charles", "hp": 10}],
        }
        scenario_path = os.path.join(folder.name, "replay-room.yaml")
        with open(scenario_path, "w", encoding="utf-8") as handle:
            json.dump(document, handle)
        app = build_app(
            scenario_path,
            db=os.path.join(folder.name, "replay.sqlite"),
            campaign_id="replay-table",
            provider=ScriptedProvider(["The hall stays quiet."]),
            seed=1,
            token="table-token",
            manual=True,
        )
        self.addCleanup(app.store.close)

        waiting = app.commit_action(
            App.run_act, {"type": "kernel_action", "action": "ask", "command_id": "ask-fill"},
        )
        self.assertTrue(waiting[0], waiting)
        answer_spec = {"type": "procedure_answer", "value": 2, "command_id": "answer-fill"}
        answered = app.commit_action(
            lambda draft: execute_action(answer_spec, draft.engine),
        )
        self.assertTrue(answered.get("ok"), answered)
        self.assertEqual(answered.get("kind"), "kernel_action")
        self.assertIsNone(app.engine.campaign.procedure_state.get("pending"))
        settled = deepcopy(app.engine.campaign.procedure_state)
        again = app.commit_action(
            lambda draft: execute_action(answer_spec, draft.engine),
        )
        self.assertTrue(again.get("ok"), again)
        self.assertTrue(again.get("duplicate"), again)
        self.assertEqual(again.get("kind"), "kernel_action")
        self.assertEqual(again.get("outcome"), answered.get("outcome"))
        self.assertEqual(app.engine.campaign.procedure_state, settled)
        with self.assertRaises(EngineError) as conflict:
            app.commit_action(
                lambda draft: execute_action(
                    {"type": "procedure_answer", "value": 3, "command_id": "answer-fill"},
                    draft.engine,
                ),
            )
        self.assertIn("command payload conflict", str(conflict.exception))
        self.assertEqual(app.engine.campaign.procedure_state, settled)

        held = app.commit_action(
            App.run_act, {"type": "kernel_action", "action": "hold", "command_id": "hold-fill"},
        )
        self.assertTrue(held[0], held)
        cancel_spec = {"type": "procedure_cancel", "command_id": "cancel-fill"}
        cancelled = app.commit_action(
            lambda draft: execute_action(cancel_spec, draft.engine),
        )
        self.assertTrue(cancelled.get("ok"), cancelled)
        self.assertEqual(cancelled.get("outcome", {}).get("id"), "cancelled")
        self.assertIsNone(app.engine.campaign.procedure_state.get("pending"))
        cancelled_state = deepcopy(app.engine.campaign.procedure_state)
        again_cancel = app.commit_action(
            lambda draft: execute_action(cancel_spec, draft.engine),
        )
        self.assertTrue(again_cancel.get("ok"), again_cancel)
        self.assertTrue(again_cancel.get("duplicate"), again_cancel)
        self.assertEqual(again_cancel.get("outcome"), cancelled.get("outcome"))
        self.assertEqual(app.engine.campaign.procedure_state, cancelled_state)
        with self.assertRaises(EngineError) as cancel_conflict:
            app.commit_action(
                lambda draft: execute_action(
                    {"type": "procedure_cancel", "decision": "other-ticket",
                     "command_id": "cancel-fill"},
                    draft.engine,
                ),
            )
        self.assertIn("command payload conflict", str(cancel_conflict.exception))
        self.assertEqual(app.engine.campaign.procedure_state, cancelled_state)

    def test_a_desk_answer_replays_when_execute_action_omits_the_decision(self):
        """The same committed answer is one command on the desk and on execute_action."""
        from pathlib import Path
        from unittest.mock import patch

        from dmcore import gm_desk, procedures, systems

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        ask = procedures.construct("ask", "Ask", [{
            "op": "choice", "as": "n", "type": "number",
            "participant": "gm", "prompt": "Approve this action before it runs.",
            "external": {
                "domain": {"type": "integer", "min": 1, "max": 6},
                "audience": "gm", "timeout": "hold", "continuation": "resume",
            },
        }])
        ask["player_action"] = True
        book = procedures.document(
            [ask],
            resources=[{"id": "light", "label": "Light", "initial": 2, "max": 2, "owner": "personal"}],
        )
        systems.save_profile({
            "id": "host-cross", "name": "Host cross", "family": "blank",
            "procedures": book, "procedures_intent": "replace",
        })
        document = {
            "id": "cross-room", "title": "Cross room", "ruleset": "host-cross",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Charles", "hp": 10}],
        }
        scenario_path = os.path.join(folder.name, "cross-room.yaml")
        with open(scenario_path, "w", encoding="utf-8") as handle:
            json.dump(document, handle)
        app = build_app(
            scenario_path,
            db=os.path.join(folder.name, "cross.sqlite"),
            campaign_id="cross-table",
            provider=ScriptedProvider(["The hall stays quiet."]),
            seed=1,
            token="table-token",
            manual=True,
        )
        self.addCleanup(app.store.close)
        waiting = app.commit_action(
            App.run_act, {"type": "kernel_action", "action": "ask", "command_id": "ask-cross"},
        )
        self.assertTrue(waiting[0], waiting)
        prompt = gm_desk._desk_prompt(app, app.engine.campaign)
        answered = app.commit_action(
            App.gm_act,
            {"op": "procedure_answer", "decision": prompt["decision"], "value": 2,
             "command_id": "answer-cross"},
        )
        self.assertTrue(answered.get("message") or answered.get("result"))
        settled = deepcopy(app.engine.campaign.procedure_state)
        replayed = app.commit_action(
            lambda draft: execute_action(
                {"type": "procedure_answer", "value": 2, "command_id": "answer-cross"},
                draft.engine,
            ),
        )
        self.assertTrue(replayed.get("ok"), replayed)
        self.assertTrue(replayed.get("duplicate"), replayed)
        self.assertEqual(app.engine.campaign.procedure_state, settled)
        with self.assertRaises(EngineError) as conflict:
            app.commit_action(
                lambda draft: execute_action(
                    {"type": "procedure_answer", "value": 4, "command_id": "answer-cross"},
                    draft.engine,
                ),
            )
        self.assertIn("command payload conflict", str(conflict.exception))
        self.assertEqual(app.engine.campaign.procedure_state, settled)
        with self.assertRaises(EngineError) as decision_conflict:
            app.commit_action(
                lambda draft: execute_action(
                    {"type": "procedure_answer", "decision": "other-ticket",
                     "value": 2, "command_id": "answer-cross"},
                    draft.engine,
                ),
            )
        self.assertIn("command payload conflict", str(decision_conflict.exception))
        self.assertEqual(app.engine.campaign.procedure_state, settled)

    def test_a_reused_command_id_from_a_different_actor_conflicts(self):
        """Host replay keeps actor in the command identity on a live draft."""
        from pathlib import Path
        from unittest.mock import patch

        from dmcore import procedures, systems

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        spend = procedures.construct("spend", "Spend", [
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
        ], cost=[{"resource": "light", "amount": 1}])
        spend["player_action"] = True
        book = procedures.document(
            [spend],
            resources=[{"id": "light", "label": "Light", "initial": 2, "max": 2, "owner": "personal"}],
        )
        systems.save_profile({
            "id": "host-actor", "name": "Host actor", "family": "blank",
            "procedures": book, "procedures_intent": "replace",
        })
        document = {
            "id": "actor-room", "title": "Actor room", "ruleset": "host-actor",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "pc", "name": "Charles", "hp": 10},
                {"id": "ally", "name": "Ally", "hp": 10},
            ],
        }
        scenario_path = os.path.join(folder.name, "actor-room.yaml")
        with open(scenario_path, "w", encoding="utf-8") as handle:
            json.dump(document, handle)
        app = build_app(
            scenario_path,
            db=os.path.join(folder.name, "actor.sqlite"),
            campaign_id="actor-table",
            provider=ScriptedProvider(["The hall stays quiet."]),
            seed=1,
            token="table-token",
            manual=True,
        )
        self.addCleanup(app.store.close)
        played = app.commit_action(
            lambda draft: execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "spend",
                 "command_id": "spend-actor"},
                draft.engine,
            ),
        )
        self.assertTrue(played.get("ok"), played)
        settled = deepcopy(app.engine.campaign.procedure_state)
        replayed = app.commit_action(
            lambda draft: execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "spend",
                 "command_id": "spend-actor"},
                draft.engine,
            ),
        )
        self.assertTrue(replayed.get("ok"), replayed)
        self.assertTrue(replayed.get("duplicate"), replayed)
        self.assertEqual(app.engine.campaign.procedure_state, settled)
        with self.assertRaises(EngineError) as conflict:
            app.commit_action(
                lambda draft: execute_action(
                    {"type": "kernel_action", "actor": "ally", "action": "spend",
                     "command_id": "spend-actor"},
                    draft.engine,
                ),
            )
        self.assertIn("command payload conflict", str(conflict.exception))
        self.assertEqual(app.engine.campaign.procedure_state, settled)

    def test_a_desk_answer_retry_keeps_the_stored_outcome_after_another_actor_pauses(self):
        """A committed desk answer still replays after a later choice belongs to someone else."""
        from pathlib import Path
        from unittest.mock import patch

        from dmcore import gm_desk, procedures, systems

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        ask = procedures.construct("ask", "Ask", [{
            "op": "choice", "as": "n", "type": "number",
            "participant": "gm", "prompt": "Approve this action before it runs.",
            "external": {
                "domain": {"type": "integer", "min": 1, "max": 6},
                "audience": "gm", "timeout": "hold", "continuation": "resume",
            },
        }])
        ask["player_action"] = True
        hold = procedures.construct("hold", "Hold", [
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
        ])
        hold["player_action"] = True
        hold["automation_level"] = "adjudicated"
        book = procedures.document(
            [ask, hold],
            resources=[{"id": "light", "label": "Light", "initial": 2, "max": 2, "owner": "personal"}],
        )
        systems.save_profile({
            "id": "host-desk-actor", "name": "Host desk actor", "family": "blank",
            "procedures": book, "procedures_intent": "replace",
        })
        document = {
            "id": "desk-actor-room", "title": "Desk actor room", "ruleset": "host-desk-actor",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "pc", "name": "Charles", "hp": 10},
                {"id": "ally", "name": "Ally", "hp": 10},
            ],
        }
        scenario_path = os.path.join(folder.name, "desk-actor-room.yaml")
        with open(scenario_path, "w", encoding="utf-8") as handle:
            json.dump(document, handle)
        app = build_app(
            scenario_path,
            db=os.path.join(folder.name, "desk-actor.sqlite"),
            campaign_id="desk-actor-table",
            provider=ScriptedProvider(["The hall stays quiet."]),
            seed=1,
            token="table-token",
            manual=True,
        )
        self.addCleanup(app.store.close)
        waiting = app.commit_action(
            lambda draft: execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "ask",
                 "command_id": "ask-pc"},
                draft.engine,
            ),
        )
        self.assertTrue(waiting.get("ok"), waiting)
        prompt = gm_desk._desk_prompt(app, app.engine.campaign)
        answered = app.commit_action(
            App.gm_act,
            {"op": "procedure_answer", "decision": prompt["decision"], "value": 2,
             "command_id": "answer-pc"},
        )
        self.assertTrue(answered.get("message") or answered.get("result"))
        later = app.commit_action(
            lambda draft: execute_action(
                {"type": "kernel_action", "actor": "ally", "action": "ask",
                 "command_id": "ask-ally"},
                draft.engine,
            ),
        )
        self.assertTrue(later.get("ok"), later)
        pending = deepcopy(app.engine.campaign.procedure_state.get("pending"))
        self.assertEqual(pending.get("actor"), "ally")
        replayed = app.commit_action(
            App.gm_act,
            {"op": "procedure_answer", "decision": prompt["decision"], "value": 2,
             "command_id": "answer-pc"},
        )
        self.assertTrue(replayed.get("message") or replayed.get("result"))
        self.assertEqual(app.engine.campaign.procedure_state.get("pending"), pending)
        ally_prompt = gm_desk._desk_prompt(app, app.engine.campaign)
        answered_ally = app.commit_action(
            App.gm_act,
            {"op": "procedure_answer", "decision": ally_prompt["decision"], "value": 3,
             "command_id": "answer-ally"},
        )
        self.assertTrue(answered_ally.get("message") or answered_ally.get("result"))
        held = app.commit_action(
            lambda draft: execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "hold",
                 "command_id": "hold-pc"},
                draft.engine,
            ),
        )
        self.assertTrue(held.get("ok"), held)
        cancel_prompt = gm_desk._desk_prompt(app, app.engine.campaign)
        cancelled = app.commit_action(
            App.gm_act,
            {"op": "procedure_cancel", "decision": cancel_prompt["decision"],
             "command_id": "cancel-pc"},
        )
        self.assertTrue(cancelled.get("message") or cancelled.get("result"))
        later_hold = app.commit_action(
            lambda draft: execute_action(
                {"type": "kernel_action", "actor": "ally", "action": "hold",
                 "command_id": "hold-ally"},
                draft.engine,
            ),
        )
        self.assertTrue(later_hold.get("ok"), later_hold)
        later_pending = deepcopy(app.engine.campaign.procedure_state.get("pending"))
        self.assertEqual(later_pending.get("actor"), "ally")
        replayed_cancel = app.commit_action(
            App.gm_act,
            {"op": "procedure_cancel", "decision": cancel_prompt["decision"],
             "command_id": "cancel-pc"},
        )
        self.assertTrue(replayed_cancel.get("message") or replayed_cancel.get("result"))
        self.assertEqual(app.engine.campaign.procedure_state.get("pending"), later_pending)

    def test_a_failed_cli_settlement_leaves_the_command_retryable(self):
        """The CLI restores presence when the campaign commit fails after apply."""
        from pathlib import Path
        from unittest.mock import patch

        from dmcore import procedures, systems
        from dmcore.scenario import Scenario
        from dmcore.session_host import publish_cli_campaign

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        spend = procedures.construct("spend", "Spend", [
            {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
        ], cost=[{"resource": "light", "amount": 1}])
        spend["player_action"] = True
        book = procedures.document(
            [spend],
            resources=[{"id": "light", "label": "Light", "initial": 2, "max": 2, "owner": "personal"}],
        )
        systems.save_profile({
            "id": "host-cli-retry", "name": "Host CLI retry", "family": "blank",
            "procedures": book, "procedures_intent": "replace",
        })
        document = {
            "id": "cli-retry-room", "title": "CLI retry room", "ruleset": "host-cli-retry",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "pc", "name": "Charles", "hp": 10}],
        }
        cli_store = StateStore(os.path.join(folder.name, "cli-retry.sqlite"))
        self.addCleanup(cli_store.close)
        scenario = Scenario.from_dict(document)
        campaign = scenario.build_campaign("cli-retry", seed=1)
        cli_store.create_campaign(campaign)
        engine = Engine(campaign, store=cli_store, roller=Roller(seed=1))
        presence = open_cli_presence(engine)
        session = Session(
            scenario, engine, manual=True,
            presence=presence, connection_id=CLI_CONNECTION,
        )
        before = cli_store.load_campaign(campaign.id).state_signature()
        spec = {
            "type": "kernel_action", "actor": "pc", "action": "spend",
            "command_id": "cli-spend-1",
        }
        with patch.object(cli_store, "commit_play_step", side_effect=OSError("no space")):
            with self.assertRaises(OSError):
                execute_action(spec, engine)
        self.assertEqual(cli_store.load_campaign(campaign.id).state_signature(), before)
        self.assertNotIn("cli-spend-1", presence.state.get("receipts") or {})
        publish_cli_campaign(presence, engine)
        restarted = SessionHost(
            store=cli_store, path=cli_store.path, campaign_id=campaign.id,
        )
        restarted.restore(campaign.id)
        self.assertNotIn("cli-spend-1", restarted.state.get("receipts") or {})
        played = execute_action(spec, session.engine)
        self.assertTrue(played.get("ok"), played)
        self.assertNotEqual(cli_store.load_campaign(campaign.id).state_signature(), before)
        publish_cli_campaign(presence, engine)
        self.assertIn("cli-spend-1", presence.state.get("receipts") or {})


def _hold_stream(opener, port: int):
    response = opener.open(f"http://127.0.0.1:{port}/api/stream", timeout=5)
    while True:
        line = response.fp.readline()
        if not line:
            raise AssertionError("presence stream closed before the first event")
        if line in (b"\n", b"\r\n"):
            break
    return response


def _post(opener, port: int, path: str, obj: dict) -> tuple[int, dict]:
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}",
        data=json.dumps(obj).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with opener.open(req) as response:
            return response.status, json.loads(response.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        return exc.code, json.loads(exc.read().decode("utf-8"))
