"""A second connection reads one saved campaign. A command with no session does not.

The Rust host is the presence gate. It does not apply the command.
"""

import json
import unittest
from copy import deepcopy

from dmcore.procedures import ProcedureError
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
