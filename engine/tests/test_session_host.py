"""A second connection reads one saved campaign. A command with no session does not.

The Rust host is the presence gate. The live table still applies an attached command.
The live table, the CLI, and the GM desk ask that gate before they write a command.
Presence survives a restart. Prompt delivery stays on an attached connection.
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
from unittest.mock import Mock

from dmcore import gm_desk
from dmcore.cli import _build
from dmcore.dice import Roller
from dmcore.engine import Engine
from dmcore.procedures import ProcedureError
from dmcore.provider import ScriptedProvider
from dmcore.scenario import load_scenario
from dmcore.serve import TABLE_CONNECTION, App, NoSession, build_app, make_server
from dmcore.session import Session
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
            os.path.join(os.path.dirname(__file__), "..", "scenarios", "nightmare_dicebound.yaml"),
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

        app.attach_connection(live)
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
            os.path.join(os.path.dirname(__file__), "..", "scenarios", "ember_hollow.yaml")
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

    def test_cli_build_attaches_the_cli_connection(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        held = {}

        def capture(self, *, max_turns=None):
            held["presence"] = self.presence
            held["connection_id"] = self.connection_id

        original = Session.interactive
        Session.interactive = capture
        self.addCleanup(setattr, Session, "interactive", original)
        _build(SimpleNamespace(
            scenario=os.path.join(
                os.path.dirname(__file__), "..", "scenarios", "nightmare_dicebound.yaml"
            ),
            validate=False,
            force=True,
            db=os.path.join(folder.name, "cli-build.sqlite"),
            seed=1,
            resume=None,
            campaign="cli-build",
            print_state=False,
            demo=False,
            manual=True,
            provider="scripted",
            model=None,
        ))
        self.assertEqual(held["connection_id"], CLI_CONNECTION)
        self.assertEqual(
            held["presence"].state["connections"].get(CLI_CONNECTION),
            "cli-build",
        )

    def test_a_gm_desk_mock_without_a_host_still_runs_the_power(self):
        """A Mock invents the gate. That invented refusal must not stop a GM power."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        scenario = load_scenario(
            os.path.join(os.path.dirname(__file__), "..", "scenarios", "ember_hollow.yaml")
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
            os.path.join(os.path.dirname(__file__), "..", "scenarios", "nightmare_dicebound.yaml"),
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
            os.path.dirname(__file__), "..", "scenarios", "nightmare_dicebound.yaml"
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

    def test_prompt_delivery_requires_a_session_and_hides_a_gm_pause_from_a_player(self):
        from dmcore.session_host import deliver_prompt

        waiting = {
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
        prompt = deliver_prompt(host, "table", waiting, role="gm")
        self.assertEqual(prompt["prompt"], "Approve this action before it runs.")
        self.assertIsNone(deliver_prompt(host, "ada", waiting, seat="ada", role="player"))
        projected = host.project("ada", seat="ada", role="player")
        self.assertNotIn("secret", projected["view"])
        self.assertEqual(len(projected["view"]["facts"]), 1)
        self.assertEqual(projected["view"]["facts"][0]["id"], "open-fact")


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
