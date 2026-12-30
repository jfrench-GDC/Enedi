"""The native host answers the desk's requests the way the Python server does."""
from __future__ import annotations

import http.cookiejar
import json
import os
import re
import shutil
import subprocess
import threading
import urllib.error
import urllib.request
from pathlib import Path
from urllib.parse import quote

import pytest

from dmcore.serve import build_app, make_server, native_host_bin

from ._util import hold_presence_stream, save_on_the_python_rules

ROOT = Path(__file__).resolve().parents[1]
HOST_TOKEN = "host-parity"
GUEST_TOKEN = "guest-parity"
JSON = "application/json"
DOCK = (
    "id: dock\ntitle: Dock\nstarting_location: dock\n"
    "locations:\n- id: dock\n  name: Dock\n  description: Wet boards.\n"
    "party:\n- id: ada\n  name: Ada\n- id: bram\n  name: Bram\n"
    "procedures:\n- id: mark\n  player_action: true\n  steps:\n"
    "  - op: set\n    name: note\n    type: boolean\n    value: {lit: true}\n"
)


class Desk:
    """One browser at the table: it keeps its cookies."""

    def __init__(self, port: int, token: str, *, gm: bool = False) -> None:
        self.base = f"http://127.0.0.1:{port}"
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(self.jar))
        self.page = "/gm" if gm else "/join"
        self.open(token)

    def hold(self) -> None:
        """Keep the live stream open, as the older desk's page does.

        The Python server counts a desk as attached only while it does this.
        """
        self.stream = hold_presence_stream(self.opener, self.base + "/api/stream")

    def open(self, token: str) -> int:
        return self.raw("GET", f"{self.page}?k={token}")[0]

    def raw(self, method: str, path: str, data: bytes | None = None) -> tuple[int, str, bytes]:
        request = urllib.request.Request(self.base + path, data=data, method=method)
        if data is not None:
            request.add_header("Content-Type", JSON)
        try:
            with self.opener.open(request, timeout=60) as reply:
                return reply.status, reply.headers.get("Content-Type", ""), reply.read()
        except urllib.error.HTTPError as refused:
            return refused.code, refused.headers.get("Content-Type", ""), refused.read()

    def get(self, path: str) -> tuple[int, dict]:
        status, _, body = self.raw("GET", path)
        return status, json.loads(body)

    def post(self, path: str, body: dict | None = None) -> tuple[int, dict]:
        status, _, reply = self.raw("POST", path, json.dumps(body or {}).encode())
        return status, json.loads(reply)


class NativeTable:
    def __init__(self, tmp: Path, scenario: Path, content: Path, *extra: str, seed: str = "7") -> None:
        # The desk page only has to exist; these tests read what it would ask for.
        web = tmp / "web"
        web.mkdir()
        (web / "index.html").write_text("<title>desk</title>", encoding="utf-8")
        (web / "app_bg.wasm").write_bytes(b"\0asm")
        binary = native_host_bin()
        assert binary, "build enedi_host before this test"
        self.args = [str(binary), "--db", str(tmp / "native.sqlite"), "--campaign", "parity",
                     "--bind", "127.0.0.1:0", *extra]
        self.env = {**os.environ, "ENEDI_HOST_TOKEN": HOST_TOKEN,
                    "ENEDI_GUEST_TOKEN": GUEST_TOKEN, "DM_CONTENT": str(content),
                    "DM_ENGINE_DIR": str(ROOT), "ENEDI_CATALOG_SEED": seed,
                    "PYTHONPATH": str(ROOT), "DM_STUDIO_WEB": str(web)}
        self.start(scenario, "--reset")

    def start(self, scenario: Path, *extra: str) -> None:
        self.proc = subprocess.Popen(
            [*self.args, "--scenario", str(scenario), *extra], cwd=ROOT, env=self.env,
            stdout=subprocess.PIPE, text=True)
        line = self.proc.stdout.readline()
        assert line.startswith("enedi-host "), line
        self.port = int(line.strip().rsplit(":", 1)[1])

    def stop(self) -> None:
        self.proc.terminate()
        self.proc.wait(timeout=20)
        self.proc.stdout.close()


@pytest.fixture
def content(tmp_path):
    shelf = tmp_path / "content"
    (shelf / "scenarios").mkdir(parents=True)
    # Python's table plays these games by their older rules, so both servers get those.
    shutil.copytree(ROOT / "tests" / "python_games" / "rulesets", shelf / "rulesets")
    for name in ("nightmare_dicebound.yaml", "ember_hollow.yaml", "minster_journal.yaml"):
        shutil.copy(ROOT / "tests" / "python_games" / "scenarios" / name, shelf / "scenarios" / name)
    (shelf / "scenarios" / "dock.yaml").write_text(DOCK, encoding="utf-8")
    return shelf


@pytest.fixture
def tables(tmp_path, content, monkeypatch):
    """The same scenario and dice on both servers, each with a file of its own."""
    monkeypatch.setenv("DM_CONTENT", str(content))
    scenario = content / "scenarios" / "nightmare_dicebound.yaml"
    old_dir = tmp_path / "old"
    old_dir.mkdir()
    old_file = old_dir / scenario.name
    for path in (scenario, content / "scenarios" / "minster_journal.yaml"):
        shutil.copy(path, old_dir / path.name)
    app = build_app(str(old_file), db=str(tmp_path / "old.sqlite"), campaign_id="parity",
                    seed=7, token=HOST_TOKEN, guest_token=GUEST_TOKEN, manual=True, reset=True)
    server = make_server(app, "127.0.0.1", 0)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    native = NativeTable(tmp_path, scenario, content)
    try:
        yield server.server_address[1], native
    finally:
        native.stop()
        server.shutdown()
        server.server_close()
        app.store.close()


# Values that name the server, the minute, or a random token.
_LOOSE = {"campaign_id", "join_url", "public_url", "state_revision", "bases", "at", "ts", "time",
          "guest_token", "claim_id", "scenario_revision", "access", "turn_ms", "last_turn_ms", "provider"}


_NAMES = re.compile(r"parity-[-0-9a-f]+|\bf_[0-9a-f]{12}\b|\b[a-z]+_[0-9a-f]{12}\b")


def _shape(value):
    """What must match: everything but the names each server makes up."""
    if isinstance(value, dict):
        return {k: _shape(v) for k, v in sorted(value.items()) if k not in _LOOSE}
    if isinstance(value, list):
        return [_shape(v) for v in value]
    if isinstance(value, str):
        return _NAMES.sub("*", value)
    return value


# Every play request the Python server answers, in an order a table might send
# them. The same dice are behind both servers, so the outcomes match too.
PLAY = [
    ("/api/take", {}), ("/api/read", {}), ("/api/equip", {}), ("/api/unequip", {}),
    ("/api/improvise", {}), ("/api/strike", {}), ("/api/examine", {}), ("/api/talk", {}),
    ("/api/move", {}), ("/api/react", {}), ("/api/journal/review", {}), ("/api/use", {}),
    ("/api/force-exit", {}), ("/api/upgrade", {}), ("/api/character/check", {}),
    ("/api/character", {}), ("/api/turn", {}), ("/api/turn", {"text": "x" * 4001}),
    ("/api/character", {"skip": True, "hp": 15, "sanity": 10}),
    ("/api/character/choose", {"mode": "nobody"}),
    ("/api/look", {}), ("/api/glance", {}), ("/api/study", {}), ("/api/recall", {}),
    ("/api/examine", {"feature": "barrel"}), ("/api/take", {"item": "nothing-here"}),
    ("/api/talk", {"topic": "knife"}), ("/api/move", {"location": "nowhere"}),
    ("/api/force-exit", {"location": "nowhere"}), ("/api/use", {"item": "x", "ability": "y"}),
    ("/api/improvise", {"item": "barrel"}), ("/api/equip", {"item": "x", "replace": "y"}),
    ("/api/cure", {"id": "nothing"}), ("/api/quilp", {}), ("/api/depart", {}),
    ("/api/upgrade", {"die": 0, "face": 1, "attribute": "Brawn"}),
    ("/api/act", {"type": "continue_roll"}), ("/api/act", {"type": "no-such-act"}),
    ("/api/turn", {"text": "I look around."}), ("/api/resolve", {}), ("/api/round", {}),
    ("/api/reset", {}), ("/api/scenario", {}), ("/api/scenario/assist", {}),
    ("/api/launch", {"file": "ember_hollow.yaml"}), ("/api/invite/rotate", {}),
    ("/api/gm/act", {"op": "no-such-op"}),
]


def _agree(old: list, native: list, *, but: tuple[str, ...] = ()) -> None:
    for before, after in zip(old, native, strict=True):
        assert after[:2] == before[:2], (before, after)
        shapes = [_shape(before[2]), _shape(after[2])]
        for shape in shapes:
            for state in (shape, shape.get("state") or {}):
                for key in but:
                    state.pop(key, None)
        assert shapes[1] == shapes[0], before[0]


def test_every_play_request_gets_the_same_answer(tables):
    old, native = tables
    replies = []
    for port in (old, native.port):
        player = Desk(port, GUEST_TOKEN)
        lobby = player.get("/api/state")[1]
        assert player.post("/api/look")[0] == 403
        assert player.post("/api/seats/claim", {"seat": lobby["seats"][0]["id"]})[0] == 200
        player.hold()
        asked = [(path, *player.post(path, body)) for path, body in PLAY]
        asked += [(path, *player.get(path)) for path in
                  ("/api/state", "/api/gm/world", "/api/scenario", "/api/library")]
        replies.append(asked)
    # Each server words these two refusals for its own desk.
    for asked in replies:
        for reply in asked:
            if reply[1] == 403:
                reply[2].clear()
    _agree(*replies)


NAMED = {"op": "patch", "collection": "locations", "id": "nowhere", "fields": {}}
EDITS = [
    {"ops": []}, {"ops": [{"op": "set", "path": "title", "value": "The Bell Once More"}]}, {"ops": [], "revision": "stale"},
    {"ops": [{"op": "set", "path": "party", "value": []}, {"op": "set", "path": "title"}, NAMED, {"op": "sing"}, "word",
             {"op": "upsert", "collection": "items", "id": "rope"}, {"op": "remove", "collection": "party", "id": "x"}]},
    {"ops": [NAMED], "commit": True},
    {"ops": [{"op": "upsert", "collection": "facts", "id": "bell", "value": {"text": "It is cracked."}},
             {"op": "patch", "collection": "facts", "id": "bell", "fields": {"text": "It is whole."}},
             {"op": "set", "path": "title", "value": "The Bell, Mended"}], "commit": True},
    {"ops": [{"op": "remove", "collection": "facts", "id": "bell"}], "commit": True},
]


def test_the_gm_gets_the_same_answer(tables):
    old, native = tables
    replies = []
    for port in (old, native.port):
        gm = Desk(port, HOST_TOKEN, gm=True)
        gm.hold()
        document = gm.get("/api/scenario")[1]
        edited = {**document["document"], "title": "The Bell, Again"}
        revision = document["revision"]
        asked = [
            (path, *gm.post(path, body)) for path, body in [
                ("/api/scenario", {"document": edited, "revision": "stale"}),
                ("/api/scenario", {"document": edited, "revision": revision, "dry": True}),
                ("/api/scenario", {"document": edited, "revision": revision}),
                *(("/api/scenario/assist", body) for body in EDITS),
                ("/api/gm/act", {"op": "no-such-op"}),
                ("/api/turn", {"text": "The bell rings once.", "as": "gm"}),
                ("/api/reset", {}),
                ("/api/launch", {"file": "../dock.yaml"}),
                ("/api/launch", {"file": "missing.yaml"}),
                ("/api/launch", {"file": "ember_hollow.yaml"}),
            ]
        ]
        # What a launch answers is the library; what matters next is the table.
        launched = asked.pop()
        shelf = {row["file"]: row for row in launched[2]["scenarios"]}
        assert launched[1] == 200 and launched[2]["running_file"] == "ember_hollow.yaml"
        for reply in asked:
            for key in ("revision", "conflicts"):
                reply[2].pop(key, None)
            if reply[0] == "/api/reset":
                # The native host answers with the whole GM screen, as a read of it does.
                for key in ("party_sheets", "turn_pending"):
                    reply[2].pop(key, None)
        asked += [
            ("shelf", 200, shelf["ember_hollow.yaml"]),
            ("/api/state", *gm.get("/api/state")),
        ]
        replies.append(asked)
    # The Python server gives the GM the only seat of a one-character party. The
    # native host leaves it for the player.
    _agree(*replies, but=("seated", "party"))


def test_an_edit_that_breaks_the_scenario_is_not_saved(tables):
    broken = {"ops": [{"op": "set", "path": "starting_location", "value": "nowhere"}], "commit": True}
    for port in (tables[0], tables[1].port):
        gm = Desk(port, HOST_TOKEN, gm=True)
        gm.hold()
        before = gm.get("/api/scenario")[1]
        status, reply = gm.post("/api/scenario/assist", broken)
        assert status == 400 and not reply["ok"]
        assert "starting_location" in reply["issues"][0] and "nowhere" in reply["issues"][0]
        assert gm.get("/api/scenario")[1]["revision"] == before["revision"]


def test_sounds_and_portraits_travel_like_before(tables):
    old, native = tables
    replies = []
    for port in (old, native.port):
        gm, player = Desk(port, HOST_TOKEN, gm=True), Desk(port, GUEST_TOKEN)
        stranger = Desk(port, "wrong")
        asked = []
        for kind, folder, good, bad in (("audio", "audio", "fog.ogg", "fog.exe"),
                                        ("portraits", "portrait", "quay side.png", "../x.png")):
            for desk, name, data in (
                (player, good, b"sound"), (gm, bad, b"sound"), (gm, good, b""),
                (gm, good, b"sound"),
            ):
                asked.append(desk.raw("POST", f"/api/{kind}?name={quote(name)}", data))
            for desk in (gm, player, stranger):
                asked.append(desk.raw("GET", f"/api/{kind}"))
                asked.append(desk.raw("GET", f"/{folder}/{quote(good)}"))
            asked.append(player.raw("GET", f"/{folder}/none{Path(good).suffix}"))
            asked.append(player.raw("GET", f"/{folder}/..%2Fsecret{Path(good).suffix}"))
        asked.append(stranger.raw("GET", "/healthz"))
        replies.append([(status, kind.split(";")[0], json.loads(body) if "json" in kind and status == 200
                         else body if status == 200 else b"") for status, kind, body in asked])
    assert replies[0] == replies[1]


def test_a_freed_seat_and_a_new_invite(tables):
    _, native = tables
    gm, player = Desk(native.port, HOST_TOKEN, gm=True), Desk(native.port, GUEST_TOKEN)
    seat = player.get("/api/state")[1]["seats"][0]["id"]
    other = Desk(native.port, GUEST_TOKEN)
    assert other.post("/api/seats/release", {"seat": seat})[0] == 403
    assert player.post("/api/seats/claim", {"seat": seat})[0] == 200
    assert other.post("/api/seats/release", {"seat": seat})[0] == 403
    status, freed = gm.post("/api/seats/release", {"seat": seat})
    assert status == 200 and freed["seats"][0]["open"], freed
    assert other.post("/api/seats/claim", {"seat": seat})[0] == 200

    assert other.post("/api/invite/rotate")[0] == 403
    status, rotated = gm.post("/api/invite/rotate")
    assert status == 200 and rotated["guest_token"] in rotated["join_url"]
    # The old link and the desks it opened stop working, and so does the seat claim.
    assert other.get("/api/state")[0] == 403
    held = {cookie.name: cookie.value for cookie in other.jar}
    refused = other.post("/", {"op": "reconnect", "connection_id": held["enedi_conn"],
                               "seat": seat, "claim_id": held["dm_claim"]})[1]
    assert not refused["ok"], refused
    assert Desk(native.port, GUEST_TOKEN).get("/api/state")[0] == 403
    # The player who opens the new link still holds the seat.
    assert other.open(rotated["guest_token"]) == 200
    status, back = other.get("/api/state")
    assert status == 200 and back.get("seated") is not False, back


def test_a_table_changes_scenario_and_goes_back(tables, content):
    """Each scenario keeps its own game, also across a restart, and whichever
    server decides the play."""
    _, native = tables
    gm = Desk(native.port, HOST_TOKEN, gm=True)
    gm.post("/api/turn", {"text": "The bell rings once.", "as": "gm"})

    def said(desk: Desk) -> str:
        return json.dumps(desk.get("/api/state")[1]["transcript"])

    assert "rings once" in said(gm)
    status, library = gm.post("/api/launch", {"file": "dock.yaml"})
    assert status == 200 and library["running_file"] == "dock.yaml", library
    player = Desk(native.port, GUEST_TOKEN)
    seats = [row["id"] for row in player.get("/api/state")[1]["seats"]]
    assert seats == ["ada", "bram"]
    assert "rings once" not in said(gm)
    assert player.post("/api/seats/claim", {"seat": "ada"})[0] == 200
    gm.post("/api/turn", {"text": "Wet boards creak.", "as": "gm"})
    assert "Wet boards" in said(gm)

    assert gm.post("/api/launch", {"file": "nightmare_dicebound.yaml", "fresh": False})[0] == 200
    assert "rings once" in said(gm)
    # Nobody in this party is Ada, so that player is back in the lobby.
    assert player.get("/api/state")[1]["seated"] is False

    native.stop()
    native.start(content / "scenarios" / "dock.yaml")
    gm = Desk(native.port, HOST_TOKEN, gm=True)
    assert "Wet boards" in said(gm)
    assert gm.post("/api/reset")[0] == 200
    assert "Wet boards" not in said(gm)
    assert gm.get("/api/library")[1]["running_file"] == "dock.yaml"


def test_requirement_26_an_attached_rules_table_plays_saves_and_restarts_without_python(tmp_path, content, monkeypatch):
    """The host decides the play, the GM desk and the save. Nothing calls Python."""
    called = tmp_path / "python-was-called"
    trap = tmp_path / "trap" / "python3"
    trap.parent.mkdir()
    trap.write_text(f"#!/bin/sh\necho \"$@\" >> '{called}'\nexit 1\n", encoding="utf-8")
    trap.chmod(0o755)
    shutil.copy(trap, trap.with_name("python"))
    shelf = content / "scenarios"
    monkeypatch.setenv("DM_PYTHON", str(trap))
    monkeypatch.setenv("PATH", f"{trap.parent}{os.pathsep}{os.environ['PATH']}")
    table = NativeTable(tmp_path, shelf / "dock.yaml", content)
    try:
        gm = Desk(table.port, HOST_TOKEN, gm=True)
        players = {name: Desk(table.port, GUEST_TOKEN) for name in ("ada", "bram")}
        for name, desk in players.items():
            assert desk.post("/api/seats/claim", {"seat": name})[0] == 200
        status, played = players["ada"].post(
            "/api/act", {"type": "play", "procedure": "mark", "command_id": "mark-1"})
        assert status == 200, played
        assert gm.post("/api/gm/act", {"op": "note_save", "title": "Tide", "body": "It turns."})[0] == 200
        assert gm.post("/api/gm/act", {"op": "show", "kind": "title", "title": "Low tide"})[0] == 200
        before = [desk.get("/api/state")[1] for desk in players.values()]
        assert before[1]["shown"]["show"]["title"] == "Low tide"

        table.stop()
        table.start(shelf / "dock.yaml")
        again = {name: Desk(table.port, GUEST_TOKEN) for name in players}
        for name, desk in again.items():
            desk.jar = players[name].jar
            desk.opener = players[name].opener
        after = [desk.get("/api/state")[1] for desk in again.values()]
        for old, new in zip(before, after):
            assert new["seat"] == old["seat"]
            assert new["shown"] == old["shown"]
            assert new["authored"] == old["authored"]
        notes = Desk(table.port, HOST_TOKEN, gm=True).get("/api/gm/world")[1]["desk"]["notes"]
        assert [note["body"] for note in notes] == ["It turns."]
        table.stop()
        assert not called.exists(), called.read_text(encoding="utf-8")

        # A built-in game's save that was started on the Python rules is refused,
        # and still nothing calls Python.
        save_on_the_python_rules(tmp_path / "ember.sqlite", shelf / "nightmare_dicebound.yaml", table.args[4])
        host = subprocess.run(
            [*table.args[:2], str(tmp_path / "ember.sqlite"), *table.args[3:],
             "--scenario", str(shelf / "nightmare_dicebound.yaml")],
            cwd=ROOT, env=table.env, capture_output=True, text=True, timeout=60)
        assert host.returncode != 0
        assert "older version of Enedi" in host.stderr
        assert not called.exists(), called.read_text(encoding="utf-8")
    finally:
        if table.proc.poll() is None:
            table.stop()
