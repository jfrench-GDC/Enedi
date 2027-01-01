"""The table host with a rulebook written before procedures, on a computer with no Python.

A copy that somebody made of a shipped rulebook back then still plays by it.
``python_games`` keeps the shipped games as they were.
"""

import http.cookiejar
import json
import os
import sqlite3
import subprocess
import threading
import urllib.error
import urllib.request
from contextlib import closing, contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from tests.native_table import host_program

SCENARIOS = Path(__file__).resolve().parent / "python_games" / "scenarios"
DECIDER, NARRATOR = "small-judge", "teller"


class Seat:
    """One browser at the table."""

    def __init__(self, token: str):
        self.address, self.token = "", token
        cookies = urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar())
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), cookies)

    def ask(self, path: str, body: dict | None = None) -> tuple[int, dict]:
        request = urllib.request.Request(
            f"http://{self.address}{path}?k={self.token}",
            data=None if body is None else json.dumps(body).encode(),
            headers={"Content-Type": "application/json"})
        try:
            with self.opener.open(request, timeout=30) as reply:
                return reply.status, json.loads(reply.read())
        except urllib.error.HTTPError as refused:
            return refused.code, json.loads(refused.read())


@contextmanager
def older_host(scenario: Path, database: Path, *seats: Seat, gm: dict | None = None,
               content: Path = SCENARIOS.parent):
    """The host as Studio starts it, on a machine that has no Python. `gm` is the model's settings."""
    env = {**os.environ, "DM_PYTHON": "/no/python/here", "DM_CONTENT": str(content),
           "ENEDI_HOST_TOKEN": "host-of-this-test", "ENEDI_GUEST_TOKEN": "guest-of-this-test",
           "ENEDI_CATALOG_SEED": "5", "DM_TABLE_MANUAL": "1"}
    if gm:
        env.pop("DM_TABLE_MANUAL")
        env.update(gm)
    host = subprocess.Popen(
        [host_program(), "--db", str(database), "--campaign", "table", "--scenario", str(scenario)],
        cwd=database.parent,  # away from engine/, whose rulesets are the rebuilt games
        env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        line = host.stdout.readline()
        assert line.startswith("enedi-host "), host.stderr.read()
        for seat in seats:
            seat.address = line.split()[1]
        yield
    finally:
        host.terminate()
        host.wait(10)
        host.stdout.close()
        host.stderr.close()


def kept(database: Path) -> dict:
    """Every row of the save, but for when it was written."""
    with closing(sqlite3.connect(database)) as file:
        names = [name for name, in file.execute("SELECT name FROM sqlite_master WHERE type='table'")]
        return {name: file.execute(f"SELECT * FROM {name} ORDER BY rowid").fetchall() for name in names}


FIGHT = """id: yard
title: The Yard
ruleset: {ruleset}
starting_location: yard
locations:
- {{id: yard, name: The Yard, exits: [gate], description: A walled yard., features: [{{id: well, name: Well, text: Cold water.}}]}}
- {{id: gate, name: The Gate, exits: [yard], description: Iron bars.}}
items:
- {{id: lamp, name: Lamp, kind: light, light: 1, at: yard}}
npcs:
- {{id: warden, name: Warden, location: yard, personality: gruff}}
party:
- {{id: pc, name: Ada, hp: 20, ac: 12, to_hit: 4, damage: 1d8, abilities: {{STR: 2}}, inventory: [lamp]}}
encounters:
- {{id: brawl, name: Brawl, location: yard, enemies: [{{id: brute, name: Brute, hp: 9, ac: 11, to_hit: 3, damage: 1d6}}]}}
objectives:
- {{name: Cross the yard, description: Reach the gate.}}
"""


def written(name: str, tmp_path: Path) -> Path:
    """One of the kept scenarios, or a small yard that the named rulebook plays."""
    if (SCENARIOS / f"{name}.yaml").is_file():
        return SCENARIOS / f"{name}.yaml"
    path = tmp_path / "yard.yaml"
    path.write_text(FIGHT.format(ruleset=name), encoding="utf-8")
    return path


class Model:
    """A model server that gives each question the next reply, when it may."""

    def __init__(self):
        self.replies, self.asked, self.may = [], [], threading.Event()
        self.may.set()

    def answer(self, question: dict) -> dict | None:
        # Taken before the wait, so that a stopped question cannot take the next one's.
        reply = self.replies.pop(0) if self.replies else {"narration": "", "actions": []}
        self.asked.append(question)
        self.may.wait(20)
        return reply


@contextmanager
def model_server():
    model = Model()

    class Door(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def _send(self, status: int, body: dict):
            data = json.dumps(body).encode()
            self.send_response(status)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            self._send(200, {"models": []})

        def do_POST(self):
            asked = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            reply = model.answer(asked)
            if reply is None:
                self._send(500, {"error": "out of memory"})
            else:
                acts = "\n```json\n" + json.dumps(reply["actions"]) + "\n```" if reply["actions"] else ""
                self._send(200, {"message": {"content": reply["narration"] + acts}})

    server = ThreadingHTTPServer(("127.0.0.1", 0), Door)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    model.url = f"http://127.0.0.1:{server.server_address[1]}"
    try:
        yield model
    finally:
        model.may.set()
        server.shutdown()
        server.server_close()


@contextmanager
def model_table(tmp_path, provider: str = "ollama", name: str = "ember_hollow"):
    host, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
    database = tmp_path / "table.sqlite"
    with model_server() as model:
        settings = {"DM_PROVIDER": provider, "DM_OLLAMA_URL": model.url,
                    "DM_NARRATOR_MODEL": NARRATOR, "DM_DECIDER_MODEL": DECIDER}
        with older_host(written(name, tmp_path), database, host, player, gm=settings):
            _, seats = player.ask("/api/seats")
            status, _ = player.ask("/api/seats/claim", {"seat": seats["seats"][0]["id"]})
            assert status == 200
            yield model, host, player, tmp_path / "table.sqlite.catalog.sqlite"
