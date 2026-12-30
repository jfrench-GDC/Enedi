"""A rulebook written before procedures still plays, with a model or a person as the GM."""

import json
import sqlite3
import threading
import time
from contextlib import ExitStack
from pathlib import Path
from statistics import median

import pytest
import yaml

from tests.older_table import (
    DECIDER, FIGHT, NARRATOR, SCENARIOS, Seat, kept, model_server, model_table, older_host, written,
)


def _said(state: dict) -> str:
    return json.dumps(state["transcript"], ensure_ascii=False)


@pytest.mark.parametrize("provider", ["ollama", "routed"])
def test_a_model_runs_a_live_table_without_python(provider, tmp_path):
    with model_table(tmp_path, provider) as (model, host, player, database):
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
        assert "the lamps thin out" in json.dumps(kept(database))


@pytest.mark.parametrize("name, act", [
    ("ember_hollow", {"type": "check", "actor": None, "ability": "WIS", "dc": 12}),
    ("nightmare_dicebound", {"type": "look"}),
    ("fixtures/relay_compact", {"type": "retrieve"}),
])
def test_a_roll_that_names_nobody_can_be_thrown(name, act, tmp_path):
    with model_table(tmp_path, name=name) as (model, _host, player, _database):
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
    with model_table(tmp_path, "routed") as (model, _host, player, _database):
        model.replies = [None, {"narration": "", "actions": []}, {"narration": "Nothing stirs.", "actions": []}]
        status, state = player.ask("/api/turn", {"text": "I wait"})
        assert status == 200 and "Nothing stirs." in _said(state)
        assert [asked["model"] for asked in model.asked] == [DECIDER, NARRATOR, NARRATOR]


def test_a_model_that_does_not_answer_changes_nothing(tmp_path):
    with model_table(tmp_path) as (model, _host, player, database):
        _, before = player.ask("/api/glance", {})
        saved = kept(database)
        model.replies = [None]
        status, body = player.ask("/api/turn", {"text": "I wait"})
        assert status == 502 and "did not answer, so nothing happened" in body["error"]
        assert "out of memory" not in json.dumps(body)
        assert kept(database) == saved
        assert player.ask("/api/state")[1]["transcript"] == before["transcript"]
        model.replies = [{"narration": "Nothing stirs.", "actions": []}]
        assert "Nothing stirs." in _said(player.ask("/api/turn", {"text": "I wait"})[1])


@pytest.mark.parametrize("who", ["player", "host"])
def test_a_reply_can_be_stopped_while_the_table_stays_open(who, tmp_path):
    with model_table(tmp_path) as (model, host, player, database):
        player.ask("/api/glance", {})
        model.asked.clear()
        saved = kept(database)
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
        assert kept(database) == saved
        model.may.set()
        assert not player.ask("/api/state")[1]["turn_pending"]
        model.replies = [{"narration": "Nothing stirs.", "actions": []}]
        status, state = player.ask("/api/turn", {"text": "I wait"})
        assert status == 200 and "Nothing stirs." in _said(state)


def test_nobody_chose_a_model_so_a_person_runs_themodel_table(tmp_path):
    host = Seat("host-of-this-test")
    settings = {"DM_PROVIDER": "auto", "DM_OLLAMA_URL": "http://127.0.0.1:9"}
    with older_host(written("ember_hollow", tmp_path), tmp_path / "table.sqlite", host, gm=settings):
        status, state = host.ask("/api/state")
        assert status == 200 and state["gm_mode"] == "human"


@pytest.mark.parametrize("provider", ["ollama", "routed"])
@pytest.mark.parametrize("said, kind", [("I look around", "glance"), ("I wait", "")])
def test_a_model_does_not_walk_a_player_who_only_looks(provider, said, kind, tmp_path):
    with model_table(tmp_path, provider, name="nightmare_dicebound") as (model, _host, player, _database):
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
    with model_table(tmp_path, "routed", name="nightmare_dicebound") as (model, _host, player, _database):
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
    with model_table(tmp_path, provider, name=name) as (model, _host, player, _database):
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
    with model_server() as model:
        settings = {"DM_PROVIDER": "ollama", "DM_OLLAMA_URL": model.url, "DM_NARRATOR_MODEL": NARRATOR,
                    "DM_DECIDER_MODEL": DECIDER}
        with older_host(written, tmp_path / "table.sqlite", host, player, gm=settings):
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


@pytest.mark.parametrize("name", ["ember_hollow", "nightmare_dicebound", "signal_accord"])
def test_a_new_game_and_an_unknown_address_need_no_python(name, tmp_path):
    path = written(name, tmp_path)
    gm, player, stranger = Seat("host-of-this-test"), Seat("guest-of-this-test"), Seat("guest-of-this-test")
    with older_host(path, tmp_path / "table.sqlite", gm, player, stranger):
        seat = gm.ask("/api/state")[1]["party"][0]["id"]
        assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
        first = gm.ask("/api/state")[1]["campaign_id"]
        for who, body in ((gm, None), (player, None), (stranger, None), (gm, {}), (player, {})):
            status, reply = who.ask("/api/nothing", body)
            assert (status, reply["error"]) == (404, "not found")
        gm.ask("/api/act", {"type": "check", "ability": "WIS", "dc": 10})
        for op in ("procedure_answer", "procedure_cancel"):
            status, reply = gm.ask("/api/gm/act", {"op": op})
            assert (status, reply["error"]) == (400, "That decision is no longer open")
        status, fresh = gm.ask("/api/reset", {})
        assert status == 200 and fresh["campaign_id"] != first and not fresh["waiting"]
        assert gm.ask("/api/state")[1]["campaign_id"] == fresh["campaign_id"]
        assert player.ask("/api/state")[0] == 200


ACTIONS = 1000
TIMED = 50


def side_by_side(path, folder, seat, play, *ages):
    """How long an action takes at tables that have played this many, the oldest last.

    They play in turn, press for press, so that a busy machine slows each alike.
    ``play`` puts one numbered action to a player, and says how long it took.
    The player of the oldest table comes back too, whose browser holds its seat."""
    tables = []
    with ExitStack() as open_tables:
        for age in ages:
            (folder / str(age)).mkdir()
            gm, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
            open_tables.enter_context(older_host(path, folder / str(age) / "table.sqlite", gm, player))
            assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
            for turn in range(age):
                play(turn, player)
            tables.append((age, player))
        took = {age: [] for age in ages}
        for turn in range(TIMED):
            for age, player in tables:
                took[age].append(play(age + turn, player))
    return [median(took[age]) for age in ages], tables[-1][1]


def test_action_1000_takes_about_as_long_as_action_50(tmp_path):
    path = written("d20", tmp_path)
    replies = []

    def play(turn, player):
        # A check, then its dice, so that every second action adds to the roll log.
        body = {"type": "continue_roll"} if turn % 2 else {"type": "check", "ability": "STR", "dc": 12}
        began = time.perf_counter()
        status, reply = player.ask("/api/act", {**body, "command_id": f"c-{turn}"})
        took = time.perf_counter() - began
        assert status == 200, reply
        replies.append(reply)
        return took

    (early, middle, late), _ = side_by_side(path, tmp_path, "pc", play, 50, 450, ACTIONS)
    lines = replies[-1]["transcript_before"] + len(replies[-1]["transcript"])
    assert lines > ACTIONS / 2 > len(replies[-1]["transcript"])
    # The screen fills up over the first few hundred actions. After that nothing grows.
    assert late < middle * 1.5, (early, middle, late)
    assert late < early * 2.5, (early, middle, late)
    database, thrown = tmp_path / str(ACTIONS) / "table.sqlite", (ACTIONS + TIMED) // 2
    # The save still has all of it.
    with sqlite3.connect(f"{database}.catalog.sqlite") as saved:
        (rolls,), = saved.execute("SELECT COUNT(*) FROM roll_log")
        (rows, longest), = saved.execute("SELECT COUNT(*), MAX(LENGTH(state)) FROM action_log")
        (last,), = saved.execute("SELECT state ->> 'rolls_before' FROM action_log ORDER BY seq DESC LIMIT 1")
    assert (rolls, rows, last) == (thrown, thrown, thrown - 1)
    assert longest < 20_000


DOCK = """id: dock
title: Dock
starting_location: dock
party:
- {id: ada, name: Ada}
procedures:
- id: mark
  player_action: true
  steps:
  - {op: set, name: note, type: boolean, value: {lit: true}}
"""


def test_a_written_game_answers_as_fast_after_a_thousand_actions(tmp_path):
    path, database = tmp_path / "dock.yaml", tmp_path / str(ACTIONS) / "table.sqlite"
    path.write_text(DOCK, encoding="utf-8")

    def play(turn, player):
        body = {"type": "kernel_action", "action": "mark", "actor": "ada", "command_id": f"c-{turn}"}
        began = time.perf_counter()
        status, reply = player.ask("/api/act", body)
        took = time.perf_counter() - began
        assert status == 200, reply
        return took

    (early, late), player = side_by_side(path, tmp_path, "ada", play, 50, ACTIONS)
    assert late < early * 1.5, (early, late)
    played = ACTIONS + TIMED

    def counted() -> tuple:
        with sqlite3.connect(database) as saved:
            (state,), = saved.execute("SELECT LENGTH(state) FROM session_host WHERE campaign_id='table'")
            return state, dict(saved.execute(
                "SELECT kind, COUNT(*) FROM session_command WHERE campaign_id='table' GROUP BY kind"))

    state, commands = counted()
    assert state < 50_000
    assert commands == {"receipts": played, "log:table": played}
    # A command from the start of the game is still known after a restart, and not played twice.
    with older_host(path, database, Seat("host-of-this-test"), player):
        assert player.ask("/api/seats/claim", {"seat": "ada"})[0] == 200
        play(0, player)
        assert counted()[1] == commands
        play(played, player)
    with sqlite3.connect(database) as saved:
        (last,), = saved.execute("SELECT MAX(body ->> 'seq') FROM session_command WHERE kind='log:table'")
    assert last == played + 1


@pytest.mark.parametrize("ruleset, book, why", [
    ("my-game", None, "not on this computer"),
    ("my-game", '{"family": ', "could not be read"),
    ("my-game", '{"name": "Mine"}', "no engine for its family"),
    ("my-game", '{"family": "nobody-has-this"}', "no engine for its family"),
    ("my-game", '{"family": "blank", "sheet": "written"}', "no engine for its family"),
    ("my-game", '{"family": "dicebound", "sheet": "dice", "forked_from": "dicebound"}', "no engine for its family"),
    ("my-game", '{"family": "dicebound", "sheet": "dice", "forked_from": "dicebound", "creation": {"sections": []}}',
     "It has no actions left"),
    ("dicebound", '{"rules": {"die_sides": 1000000000000}}', "It has over 1,000"),
], ids=["deleted", "cut-off", "no-family", "unknown-family", "written", "plain-copy", "emptied-copy", "endless-die"])
def test_a_rulebook_that_cannot_be_played_is_refused(ruleset, book, why, tmp_path):
    books = tmp_path / "rulesets"
    books.mkdir()
    if book is not None:
        (books / f"{ruleset}.json").write_text(book, encoding="utf-8")
    path = tmp_path / "yard.yaml"
    path.write_text(FIGHT.format(ruleset=ruleset), encoding="utf-8")
    with pytest.raises(AssertionError, match=f"{ruleset}. cannot be played.*{why}"):
        with older_host(path, tmp_path / "table.sqlite", content=tmp_path):
            pass


def test_a_file_with_rules_and_no_places_is_refused(tmp_path):
    path = tmp_path / "rules.yaml"
    path.write_text("ruleset: d20\nsecret: hush\n", encoding="utf-8")
    with pytest.raises(AssertionError, match="This file has rules and no places"):
        with older_host(path, tmp_path / "table.sqlite"):
            pass
