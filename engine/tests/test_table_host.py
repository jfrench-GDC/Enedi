"""Join links, LAN bind, and streaming come from the Rust table host."""

from __future__ import annotations

import json
import os
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from unittest import mock

import enedi_core
from dmcore.serve import build_app, lan_ips, make_server
from dmcore import table_host

HERE = os.path.dirname(__file__)
TOKEN = "table-host-token"

YAML = """
id: table-host
title: Table Host
ruleset: contextbound
starting_location: room
setup: One seat.
locations:
- id: room
  name: Room
  description: A bare room.
  exits: []
party:
- id: pc
  name: Ada
  aspects: [High Concept: Host]
  skills: {Craft: 2}
  fate_points: 3
  refresh: 3
  hp: 2
  max_hp: 2
"""


class TestTableHost(unittest.TestCase):
    def test_rust_owns_join_lan_and_stream_contracts(self) -> None:
        self.assertTrue(callable(getattr(enedi_core, "table_host", None)))
        bind = json.loads(enedi_core.table_host(json.dumps({"op": "bind_host", "lan": True})))
        self.assertEqual(bind["host"], "0.0.0.0")
        local = json.loads(enedi_core.table_host(json.dumps({"op": "bind_host", "lan": False})))
        self.assertEqual(local["host"], "127.0.0.1")
        url = json.loads(enedi_core.table_host(json.dumps({
            "op": "join_url",
            "host_header": "127.0.0.1:8765",
            "port": 8765,
            "token": TOKEN,
            "lan_ips": ["192.168.4.20"],
        })))
        self.assertEqual(url["join_url"], f"http://192.168.4.20:8765/join?k={TOKEN}")
        bases = table_host.join_bases("table.local", ["192.168.4.20"], 8765)
        self.assertIn("http://192.168.4.20:8765", bases)
        self.assertNotIn("http://192.168.4.20:8000", bases)
        event = json.loads(enedi_core.table_host(json.dumps({"op": "stream_event", "revision": 4})))
        self.assertIn('"state_revision":4', event["event"])
        self.assertNotIn("token", event["event"])

    def test_live_server_join_url_and_stream_use_the_rust_host(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "table.yaml")
            with open(path, "w", encoding="utf-8") as handle:
                handle.write(YAML)
            app = build_app(
                path, db=":memory:", campaign_id="table-host",
                token=TOKEN, reset=True,
            )
            httpd = make_server(app, "127.0.0.1", 0)
            port = httpd.server_address[1]
            thread = threading.Thread(target=httpd.serve_forever, daemon=True)
            thread.start()
            try:
                with mock.patch("dmcore.serve.lan_ips", return_value=["192.168.4.20"]):
                    join = app.join_url(f"127.0.0.1:{port}")
                self.assertEqual(join, f"http://192.168.4.20:{port}/join?k={TOKEN}")
                with self.assertRaises(urllib.error.HTTPError) as denied:
                    urllib.request.urlopen(f"http://127.0.0.1:{port}/api/stream")
                self.assertEqual(denied.exception.code, 403)
                req = urllib.request.Request(
                    f"http://127.0.0.1:{port}/api/stream",
                    headers={"Cookie": f"dm_token={TOKEN}"},
                )
                with urllib.request.urlopen(req) as response:
                    self.assertEqual(response.status, 200)
                    self.assertIn("text/event-stream", response.headers.get("Content-Type", ""))
                    body = b""
                    while True:
                        line = response.fp.readline()
                        if not line:
                            break
                        body += line
                        if line in (b"\n", b"\r\n"):
                            break
                    body = body.decode("utf-8")
                self.assertIn("state_revision", body)
                self.assertNotIn(TOKEN, body)
                self.assertIsInstance(lan_ips(), list)
                self.assertEqual(table_host.bind_host(True), "0.0.0.0")
            finally:
                httpd.shutdown()
                httpd.server_close()
                app.store.close()


if __name__ == "__main__":
    unittest.main()
