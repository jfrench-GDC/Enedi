"""A second connection reads one saved campaign. A command with no session does not.

The Rust host is the presence gate. It does not apply the command.
The live table asks that gate before it writes a command.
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

from dmcore.procedures import ProcedureError
from dmcore.provider import ScriptedProvider
from dmcore.serve import TABLE_CONNECTION, build_app, make_server
from dmcore.session_host import SessionHost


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
