"""Built-in games that a model runs, played on the Rust host without Python."""

from __future__ import annotations

import json
import threading
import time
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest
import yaml

from dmcore import serve
from dmcore.provider import SCRIPTED_HOLDING, ScriptedProvider
from dmcore.serve import build_app

from . import test_catalogue_live_table as live
from .test_catalogue_live_table import SCENARIOS, Seat, _host, _log, _saved, _scenario
from .test_catalogue_play_parity import _differences

DECIDER, NARRATOR = "small-judge", "teller"


class Model:
    """A model server that gives each question the next reply, when it may."""

    def __init__(self):
        self.replies, self.asked, self.may = [], [], threading.Event()
        self.may.set()

    def answer(self, question: dict) -> dict | None:
        self.asked.append(question)
        self.may.wait(20)
        return self.replies.pop(0) if self.replies else {"narration": "", "actions": []}


@contextmanager
def _model():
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
def _table(tmp_path, provider: str = "ollama", name: str = "ember_hollow"):
    host, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
    database = tmp_path / "table.sqlite"
    with _model() as model:
        settings = {"DM_PROVIDER": provider, "DM_OLLAMA_URL": model.url,
                    "DM_NARRATOR_MODEL": NARRATOR, "DM_DECIDER_MODEL": DECIDER}
        with _host(_scenario(name, tmp_path), database, host, player, gm=settings):
            _, seats = player.ask("/api/seats")
            status, _ = player.ask("/api/seats/claim", {"seat": seats["seats"][0]["id"]})
            assert status == 200
            yield model, host, player, tmp_path / "table.sqlite.catalog.sqlite"


def _said(state: dict) -> str:
    return json.dumps(state["transcript"], ensure_ascii=False)


@pytest.mark.parametrize("provider", ["ollama", "routed"])
def test_a_model_runs_a_live_table_without_python(provider, tmp_path):
    with _table(tmp_path, provider) as (model, host, player, database):
        _, state = player.ask("/api/state")
        assert f"GM: {provider}." in _said(state)
        door = state["location"]["exits"][0]
        there = door["id"] if isinstance(door, dict) else door
        model.replies = [{"narration": "You go.", "actions": [{"type": "move", "location": there}]},
                         {"narration": "The path bends and the lamps thin out.", "actions": []}]
        status, state = player.ask("/api/turn", {"text": "I walk on"})
        assert status == 200, state
        assert state["location"]["id"] == there
        assert "the lamps thin out" in _said(state)
        assert not player.ask("/api/state")[1]["turn_pending"]
        first, second = model.asked
        assert first["model"] == (DECIDER if provider == "routed" else NARRATOR)
        assert (first.get("format") == "json") == (provider == "routed")
        assert second["model"] == NARRATOR and "format" not in second
        assert "I walk on" in first["messages"][-1]["content"]
        # What the GM told is in the next question, and in the save.
        player.ask("/api/turn", {"text": "I wait"})
        assert "the lamps thin out" in json.dumps(model.asked[2])
        assert "the lamps thin out" in json.dumps(_saved(database))


@pytest.mark.parametrize("name, act", [
    ("ember_hollow", {"type": "check", "actor": None, "ability": "WIS", "dc": 12}),
    ("nightmare_dicebound", {"type": "look"}),
    ("fixtures/relay_compact", {"type": "retrieve"}),
])
def test_a_roll_that_names_nobody_can_be_thrown(name, act, tmp_path):
    with _table(tmp_path, name=name) as (model, _host, player, _database):
        model.replies = [{"narration": "", "actions": [act]},
                         *({"narration": "You hear water.", "actions": []} for _ in range(5))]
        status, state = player.ask("/api/turn", {"text": "I listen at the wall"})
        assert status == 200 and state["waiting"] == "Waiting for the roll"
        for _ in range(4):
            status, state = player.ask("/api/act", {"type": "continue_roll"})
            assert status == 200, state
            if not state["waiting"]:
                break
        assert not state["waiting"]


def test_a_small_model_that_fails_leaves_the_choice_to_the_narrator(tmp_path):
    with _table(tmp_path, "routed") as (model, _host, player, _database):
        model.replies = [None, {"narration": "", "actions": []}, {"narration": "Nothing stirs.", "actions": []}]
        status, state = player.ask("/api/turn", {"text": "I wait"})
        assert status == 200 and "Nothing stirs." in _said(state)
        assert [asked["model"] for asked in model.asked] == [DECIDER, NARRATOR, NARRATOR]


def test_a_model_that_does_not_answer_changes_nothing(tmp_path):
    with _table(tmp_path) as (model, _host, player, database):
        _, before = player.ask("/api/glance", {})
        saved = _saved(database)
        model.replies = [None]
        status, body = player.ask("/api/turn", {"text": "I wait"})
        assert status == 502 and "did not answer, so nothing happened" in body["error"]
        assert "out of memory" not in json.dumps(body)
        assert _saved(database) == saved
        assert player.ask("/api/state")[1]["transcript"] == before["transcript"]
        model.replies = [{"narration": "Nothing stirs.", "actions": []}]
        assert "Nothing stirs." in _said(player.ask("/api/turn", {"text": "I wait"})[1])


@pytest.mark.parametrize("who", ["player", "host"])
def test_a_reply_can_be_stopped_while_the_table_stays_open(who, tmp_path):
    with _table(tmp_path) as (model, host, player, database):
        player.ask("/api/glance", {})
        model.asked.clear()
        saved = _saved(database)
        assert player.ask("/api/state")[1]["can_stop_turn"]
        model.may.clear()
        told = []
        turn = threading.Thread(target=lambda: told.append(player.ask("/api/turn", {"text": "I wait"})))
        turn.start()
        while not model.asked:
            time.sleep(0.02)
        # The others can look, nobody can change anything, and the GM may stop it.
        began = time.monotonic()
        _, state = player.ask("/api/state")
        assert state["turn_pending"] and state["can_stop_turn"]
        status, refused = player.ask("/api/glance", {})
        assert status == 409 and "still answering" in refused["error"]
        status, _ = {"player": player, "host": host}[who].ask("/api/turn/stop", {})
        turn.join(10)
        assert status == 200 and time.monotonic() - began < 5
        status, body = told[0]
        assert status == 409 and "stopped, so nothing happened" in body["error"]
        assert _saved(database) == saved
        model.may.set()
        assert not player.ask("/api/state")[1]["turn_pending"]
        model.replies = [{"narration": "Nothing stirs.", "actions": []}]
        status, state = player.ask("/api/turn", {"text": "I wait"})
        assert status == 200 and "Nothing stirs." in _said(state)


def test_nobody_chose_a_model_so_a_person_runs_the_table(tmp_path):
    host = Seat("host-of-this-test")
    settings = {"DM_PROVIDER": "auto", "DM_OLLAMA_URL": "http://127.0.0.1:9"}
    with _host(_scenario("ember_hollow", tmp_path), tmp_path / "table.sqlite", host, gm=settings):
        status, state = host.ask("/api/state")
        assert status == 200 and state["gm_mode"] == "human"


@pytest.mark.parametrize("provider", ["ollama", "routed"])
@pytest.mark.parametrize("said, kind", [("I look around", "glance"), ("I wait", "")])
def test_a_model_does_not_walk_a_player_who_only_looks(provider, said, kind, tmp_path):
    with _table(tmp_path, provider, name="nightmare_dicebound") as (model, _host, player, _database):
        before = player.ask("/api/state")[1]
        walk = {"type": "move", "location": "the-causeway"}
        model.replies = [{"narration": "You climb to the causeway.", "actions": [walk]},
                         {"narration": "The lamp swings over wet boards.", "actions": []}]
        status, state = player.ask("/api/turn", {"text": said})
        assert status == 200, state
        assert state["location"]["id"] == before["location"]["id"] == "the-dock"
        # The walk would have cost a round, and the fog there a point of Sanity and an omen.
        assert state["pc"]["sanity"] == before["pc"]["sanity"] and not state["last_omen"]
        assert "The lamp swings" in _said(state) and "climb to the causeway" not in _said(state)
        kinds = [(row.get("meta") or {}).get("kind") for row in state["transcript"]]
        assert "move" not in kinds and (not kind or kind in kinds)

        model.replies = [{"narration": "", "actions": [walk]}, {"narration": "Stone stairs.", "actions": []}]
        status, state = player.ask("/api/turn", {"text": "I look around, then walk up to the causeway"})
        assert status == 200 and state["location"]["id"] == "the-causeway", state


def test_the_question_to_a_small_model_names_no_real_place(tmp_path):
    with _table(tmp_path, "routed", name="nightmare_dicebound") as (model, _host, player, _database):
        player.ask("/api/turn", {"text": "I wait"})
        shapes = model.asked[0]["messages"][0]["content"].split("GAME STATE\n")[0]
        assert '{"type":"glance"' in shapes
        for real in ("the-causeway", "lantern", "barrel", "ashward", "jamersons-letter", "the-captain"):
            assert real not in shapes


ROLLED = ["ember_hollow", "nightmare_dicebound", "the_haunting", "lattice_handshake", "vampire_smoke",
          "year_zero_smoke", "army-of-the-damned",
          *(f"fixtures/{game}_minimal" for game in ("brp", "d20", "fate", "fifth", "fitd", "fourth", "gurps", "icrpg", "ore", "osr",
                                                    "storyteller"))]


@pytest.mark.parametrize("provider", ["ollama", "routed"])
@pytest.mark.parametrize("name", ROLLED)
def test_the_sample_check_is_one_the_game_rolls(name, provider, tmp_path):
    with _table(tmp_path, provider, name=name) as (model, _host, player, _database):
        player.ask("/api/turn", {"text": "I wait"})
        told = model.asked[0]["messages"][0]["content"]
        assert "[check]" not in told
        shapes = [line.strip().rstrip(",") for line in told.splitlines() if '"check"' in line]
        shape = json.loads(shapes[-1])
        if name != "the_haunting" or provider == "routed":
            names = shape["ability"].removeprefix("<one of: ").removesuffix(">").split(", ")
            assert ("Spot Hidden" in names) == (name in ("the_haunting", "fixtures/brp_minimal"))
            # A model that copies the brackets has asked for nothing.
            before = _said(player.ask("/api/state")[1])
            model.replies = [{"narration": "", "actions": [shape]}]
            status, state = player.ask("/api/turn", {"text": "I try"})
            assert status == 200 and "one of" not in _said(state) and not state["waiting"], before
            shape["ability"] = names[0]
        model.replies = [{"narration": "", "actions": [shape]}, *[{"narration": "So.", "actions": []}] * 4]
        status, state = player.ask("/api/turn", {"text": "I try it"})
        assert status == 200 and state["waiting"] == "Waiting for the roll", state["transcript"][-3:]
        for _ in range(4):
            status, state = player.ask("/api/act", {"type": "continue_roll"})
            assert status == 200, state
            if not state["waiting"]:
                break
        kinds = [(row.get("meta") or {}).get("kind") for row in state["transcript"]]
        assert "rejection" not in kinds, state["transcript"][-3:]


@pytest.mark.parametrize("name", ["ember_hollow", "nightmare_dicebound", "the_haunting", "army-of-the-damned",
                                  "lattice_handshake", "vampire_smoke", "year_zero_smoke"])
def test_what_an_author_tells_the_gm_stays_with_the_gm(name, tmp_path):
    book = yaml.safe_load((SCENARIOS / f"{name}.yaml").read_text(encoding="utf-8"))
    book.pop("journal_file", None)
    for at, meeting in enumerate(book.get("encounters") or []):
        meeting["note"] = f"PRIVATE meeting {at}"
        meeting["reward"] = [f"PRIVATE reward {at}"]
    for at, person in enumerate(book.get("npcs") or []):
        person.update(motivations=f"PRIVATE wish {at}", personality=f"PRIVATE manner {at}")
    for fact in book.get("facts") or []:
        if fact.get("kind") == "gm_secret":
            fact["text"] = "PRIVATE secret"
    written = tmp_path / "book.yaml"
    written.write_text(yaml.safe_dump(book, sort_keys=False), encoding="utf-8")
    host, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
    with _model() as model:
        settings = {"DM_PROVIDER": "ollama", "DM_OLLAMA_URL": model.url, "DM_NARRATOR_MODEL": NARRATOR,
                    "DM_DECIDER_MODEL": DECIDER}
        with _host(written, tmp_path / "table.sqlite", host, player, gm=settings):
            _, seats = player.ask("/api/seats")
            assert player.ask("/api/seats/claim", {"seat": seats["seats"][0]["id"]})[0] == 200
            for place in [row["id"] for row in book["locations"]]:
                status, body = host.ask("/api/gm/act", {"type": "teleport", "op": "teleport", "location": place})
                assert status == 200, body
                model.replies = [{"narration": "", "actions": []}]
                player.ask("/api/turn", {"text": "I look around"})
                state = player.ask("/api/state")[1]
                assert state["location"]["id"] == place
                assert "PRIVATE" not in json.dumps(state), (place, _private(state))


def _private(value, path="") -> list:
    """Where in a player's screen the private words are."""
    if isinstance(value, dict):
        return [found for key, row in value.items() for found in _private(row, f"{path}.{key}")]
    if isinstance(value, list):
        return [found for at, row in enumerate(value) for found in _private(row, f"{path}[{at}]")]
    return [(path, value)] if "PRIVATE" in str(value) else []


@pytest.mark.parametrize("name", ["ember_hollow", "nightmare_dicebound", "signal_accord", "the_haunting"])
def test_with_no_model_a_scripted_gm_answers_every_line(name, tmp_path):
    """What Studio calls Offline. The table still does what a line plainly asks for."""
    path = _scenario(name, tmp_path)
    app = build_app(str(path), db=str(tmp_path / "python.sqlite"), campaign_id="table", seed=5, manual=False,
                    provider=ScriptedProvider(), validate=True)
    app._hold_live_rolls()
    seat = app._party_pcs()[0].id
    lines = ["I look around", *(f"I go to {place.name}" for place in app.scenario.locations.values()),
             "What is this place?", "Propose a warrant: It holds", "I wait"]
    host, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
    held = 0

    def both(route, body):
        asked = {"method": "POST", "path": route, "body": body, "gm": False, "seat": seat}
        expected, theirs = serve.catalog_dispatch(app, asked)
        status, ours = player.ask(route, body)
        assert (status, ours.get("error")) == (expected, theirs.get("error")), (route, body)
        return ours

    def told(state):
        return [(row["role"], row.get("text"), row.get("bubbles")) for row in state["transcript"]]

    with live._host(path, tmp_path / "table.sqlite", host, player, gm={"DM_PROVIDER": "scripted"}):
        assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
        assert player.ask("/api/state")[1]["gm_mode"] == "ai"
        for line in lines:
            both("/api/turn", {"text": line})
            for _ in range(6):
                state = player.ask("/api/state")[1]
                if not state["waiting"]:
                    break
                both("/api/act", {"type": "continue_roll"})
            asked = {"method": "GET", "path": "/api/state", "seat": seat, "gm": False}
            expected = json.loads(json.dumps(serve.catalog_dispatch(app, asked)[1]))
            # The first line names the game, which each table numbers its own way.
            assert told(state)[1:] == told(expected)[1:], line
            held += SCRIPTED_HOLDING in _said(state)
    app.store.close()
    assert held
    saves = [tmp_path / "table.sqlite.catalog.sqlite", tmp_path / "python.sqlite"]
    assert not _differences(*map(_saved, saves))
    assert not _differences(*map(_log, saves))
