"""A built-in game's live table on the Rust host, without Python, beside the Python table."""

from __future__ import annotations

import http.cookiejar
import json
import os
import re
import shutil
import sqlite3
import subprocess
import urllib.error
import urllib.request
from contextlib import contextmanager
from pathlib import Path

import enedi_core
import pytest

from dmcore import gm_desk, serve
from dmcore.creation import premades
from dmcore.engine import Engine, EngineError
from dmcore.graph import sync_perception
from dmcore.procedure_play import panel
from dmcore.provider import ScriptedProvider
from dmcore.scenario import load_scenario
from dmcore.serve import build_app
from dmcore.session import execute_action
from dmcore.state import StateStore
from dmcore.systems import profile_for

from .test_catalogue_play_parity import (
    SCENARIOS, _differences, _event_less, _held, _in_order, _plain, _save,
)

HOST = Path(__file__).resolve().parents[2] / "core" / "target" / "debug" / "enedi_host"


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
def _host(scenario: Path, database: Path, *seats: Seat, gm: dict | None = None):
    """The host as Studio starts it, on a machine that has no Python. `gm` is the model's settings."""
    if not HOST.is_file():
        raise AssertionError("build enedi_host before this test")
    env = {**os.environ, "DM_PYTHON": "/no/python/here", "DM_CONTENT": str(SCENARIOS.parent),
           "ENEDI_HOST_TOKEN": "host-of-this-test", "ENEDI_GUEST_TOKEN": "guest-of-this-test",
           "ENEDI_CATALOG_SEED": "5", "DM_TABLE_MANUAL": "1"}
    if gm:
        env.pop("DM_TABLE_MANUAL")
        env.update(gm)
    host = subprocess.Popen(
        [str(HOST), "--db", str(database), "--campaign", "table", "--scenario", str(scenario)],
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


def _log(database: Path) -> dict:
    """The play log and the commands that will not be played twice."""
    with sqlite3.connect(database) as saved:
        saved.row_factory = sqlite3.Row
        rows = [dict(row) for row in saved.execute(
            "SELECT spec, ok, error, chooser, state, receipt FROM action_log ORDER BY seq")]
        commands = [dict(row) for row in saved.execute(
            "SELECT command_id, kind, request_digest, result FROM procedure_commands ORDER BY command_id")]
        version = [dict(row) for row in saved.execute(
            "SELECT revision, scenario_id, source FROM scenario_versions")]
    for row in [*rows, *commands]:
        for key in ("spec", "state", "receipt", "result"):
            if row.get(key):
                row[key] = json.loads(row[key])
    for row in rows:
        # Each table names a waiting roll its own way. Its command and route are compared.
        if (row["state"] or {}).get("pending"):
            row["state"]["pending"].pop("name", None)
    log = {"rows": rows, "commands": commands, "version": version}
    return _event_less(_plain(_in_order(log, _campaign(database).to_dict())))


def _replayed(database: Path) -> dict:
    """What Stats says when it plays the table's game again, on a machine that has no Python."""
    campaign = _campaign(Path(f"{database}.catalog.sqlite"))
    with pytest.MonkeyPatch.context() as without:
        without.setenv("DM_PYTHON", "/no/python/here")
        without.setenv("DM_CONTENT", str(SCENARIOS.parent))
        return json.loads(enedi_core.stats_query(str(database), str(SCENARIOS), [
            "--cmd", "replay", "--scenario-id", campaign.scenario_id, "--campaign", campaign.id]))


def _campaign(database: Path):
    with sqlite3.connect(database) as saved:
        (current,), = saved.execute("SELECT campaign_id FROM campaign_heads WHERE slot='table'")
    store = StateStore(str(database))
    try:
        campaign = store.load_campaign(current)
    finally:
        store.close()
    for pc in [ent.id for ent in campaign.entities.values() if ent.kind == "pc"]:
        # Python forgets who knows the ledger when someone speaks, until it next saves a play.
        sync_perception(campaign, pc)
    return campaign


def _saved(database: Path) -> dict:
    campaign = _campaign(database)
    store = StateStore(str(database))
    try:
        words = json.loads(store.read_transcript(campaign.id))
    finally:
        store.close()
    # They are read back by id, and a note taken in play gets a new one.
    campaign.facts.sort(key=lambda fact: (fact.kind, fact.text))
    saved = _held(_save(json.loads(json.dumps(campaign.to_dict()))))
    # A table that opens a game writes down its dice. Python waits for the first throw.
    if not saved["roll_log"]:
        saved["roller_state"] = None
    return {"campaign": saved, "transcript": _event_less(_plain(words))}


def _presses(scenario) -> list[tuple[str, str, dict]]:
    """Who pressed what: a player, and the GM, who throws for the foes."""
    throw = ("/api/act", {"type": "continue_roll"})
    check = {"type": "check", "ability": "Listen", "dc": 12}
    foes = [str(foe.get("id") or f"enemy-{foe['name']}")
            for meeting in scenario.encounters.values() for foe in meeting.enemies]
    cast = premades(scenario.ruleset)
    player = [
        ("/api/character/check", {"sheet": {**cast[-1]["draft"], "name": ""}, "rev": 2}),
        ("/api/character/choose", {"mode": "build", "sheet": {"name": "Nobody Yet"}}),
        ("/api/character/choose", {"mode": "premade", "id": cast[0]["id"]}),
        ("/api/character/choose", {"mode": "written"}),
        ("/api/glance", {}), ("/api/examine", {"feature": "nothing at all"}),
        *(("/api/take", {"item": item}) for item in list(scenario.items)[:3]),
        *(("/api/read", {"item": item}) for item in list(scenario.items)[:3]),
        *(("/api/equip", {"item": item}) for item in list(scenario.items)[:2]),
        ("/api/talk", {"topic": "ask"}), ("/api/act", check), ("/api/glance", {}), throw, throw,
    ]
    for place in list(scenario.locations)[:4]:
        player += [("/api/move", {"location": place}), ("/api/glance", {})]
        for foe in foes[:2]:
            player += [("/api/act", {"type": "attack", "target": foe}), throw]
        player += [("/api/resolve", {}), throw]
    if scenario.ruleset == "quorum":
        player += [("/api/act", {"type": "retrieve", "command_id": "r-1"}), throw,
                   ("/api/act", {"type": "retrieve", "command_id": "r-1"}),
                   ("/api/act", {"type": "seal"}), ("/api/turn", {"text": "Propose a warrant: It holds"}),
                   ("/api/turn", {"text": "Good evening, all."}), ("/api/act", {"type": "pass"})]
    told = {"type": "check", "ability": "Listen", "dc": 9, "command_id": "gm-1"}
    gm = [("/api/act", told), ("/api/act", told), throw, ("/api/act", told),
          ("/api/act", {**told, "dc": 4}), ("/api/act", {"type": "advance_turn", "command_id": "t-1"}),
          ("/api/act", {"type": "advance_turn", "command_id": "t-1"}), throw]
    return [("player", *row) for row in player] + [("gm", *row) for row in gm]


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
GAMES = ["d20", "fifth", "fourth", "gurps", "icrpg", "ore", "osr", "tiny", "fitd", "gumshoe", "amber",
         "dicebound"]
# The rest of the shipped games that no scenario above is written for.
WITHOUT_A_SCENE = ["brp", "fate", "storyteller", "world-of-darkness"]


def _scenario(name: str, tmp_path: Path) -> Path:
    if name not in [*GAMES, *WITHOUT_A_SCENE]:
        return SCENARIOS / f"{name}.yaml"
    path = tmp_path / "yard.yaml"
    path.write_text(FIGHT.format(ruleset=name), encoding="utf-8")
    return path


def _numbered(value, seen: dict):
    """The same answer with every random id replaced by the order it was first told in."""
    return json.loads(re.sub(r"(?<=[-_])[0-9a-f]{12}(?![0-9a-f])",
                             lambda found: seen.setdefault(found[0], f"n{len(seen)}"), json.dumps(value)))


@pytest.mark.parametrize("name", ["ember_hollow", "the_haunting", "nightmare_dicebound", "vampire_smoke", "year_zero_smoke",
                                  "lattice_handshake", "army-of-the-damned", "signal_accord",
                                  "fixtures/relay_compact", *GAMES, *WITHOUT_A_SCENE])
def test_a_live_table_plays_without_python_and_saves_what_python_saves(name, tmp_path):
    path = _scenario(name, tmp_path)
    theirs = tmp_path / "python.sqlite"
    def python():
        app = build_app(str(path), db=str(theirs), campaign_id="table", seed=5, manual=True,
                        provider=ScriptedProvider(), validate=True)
        app._hold_live_rolls()
        if app.engine.campaign.roller_state:
            # Its worker starts the seed over at every restart. Rust goes on with the saved dice.
            app.engine.roller.restore(app.engine.campaign.roller_state)
        return app

    app = python()
    seat = app._party_pcs()[0].id
    presses = _presses(app.scenario)
    half = len(presses) // 2
    played = 0
    gm, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
    for part in (presses[:half], presses[half:]):
        # The second half plays on from the save, after a restart.
        with _host(path, tmp_path / "table.sqlite", gm, player):
            if not played:
                claimed = player.ask("/api/seats/claim", {"seat": seat})
                assert claimed[0] == 200, claimed
            assert player.ask("/api/state")[0] == 200
            looked = {"method": "GET", "path": "/api/state", "seat": seat, "gm": False}
            assert serve.catalog_dispatch(app, looked)[0] == 200
            for who, route, body in part:
                status, reply = {"gm": gm, "player": player}[who].ask(route, body)
                asked = {"method": "POST", "path": route, "body": body,
                         "gm": who == "gm", "seat": "" if who == "gm" else seat}
                expected, answer = serve.catalog_dispatch(app, asked)
                assert (status, reply.get("error")) == (expected, answer.get("error")), (who, route, body)
                played += status == 200
        app.store.close()
        app = python()
    app.store.close()
    if name != "fixtures/relay_compact":  # It has little to press.
        assert played > 6
    assert played > 3
    ours = tmp_path / "table.sqlite.catalog.sqlite"
    unlike = _differences(_saved(ours), _saved(theirs))
    unlike += _differences(_log(ours), _log(theirs))
    assert not unlike
    again = _replayed(tmp_path / "table.sqlite")
    assert again["ok"], again


BLOW, THROW = {"type": "attack", "target": "brute", "command_id": "c1"}, {"type": "continue_roll"}
BETWEEN = {
    "glance": ("player", "/api/glance", {}),
    "gm_words": ("gm", "/api/turn", {"text": "@glance", "as": "gm"}),
    "refused_press": ("gm", "/api/act", {"type": "glance", "command_id": "c2"}),
    "another_check": ("gm", "/api/act", {"type": "check", "ability": "STR", "dc": 5}),
    "sent_twice": ("gm", "/api/act", BLOW),
}


@pytest.mark.parametrize("name", ["d20", "fourth"])
@pytest.mark.parametrize("between", sorted(BETWEEN))
def test_a_waiting_roll_is_thrown_after_something_else_is_pressed(between, name, tmp_path):
    """A press while a roll waits is logged after it. The throw still finishes the row that waited."""
    path, theirs = _scenario(name, tmp_path), tmp_path / "python.sqlite"
    app = build_app(str(path), db=str(theirs), campaign_id="table", seed=5, manual=True,
                    provider=ScriptedProvider(), validate=True)
    app._hold_live_rolls()
    seat = app._party_pcs()[0].id
    gm, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
    presses = [("gm", "/api/act", BLOW), BETWEEN[between], ("gm", "/api/act", THROW), ("gm", "/api/act", THROW)]
    with _host(path, tmp_path / "table.sqlite", gm, player):
        assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
        for who, route, body in presses:
            status, reply = {"gm": gm, "player": player}[who].ask(route, body)
            expected, answer = serve.catalog_dispatch(app, {
                "method": "POST", "path": route, "body": body, "gm": who == "gm", "seat": "" if who == "gm" else seat})
            assert (status, reply.get("error")) == (expected, answer.get("error")), (who, route, body)
        assert not gm.ask("/api/state")[1]["waiting"]
    app.store.close()
    ours = tmp_path / "table.sqlite.catalog.sqlite"
    logs = [_log(ours), _log(theirs)]
    for row in [row for log in logs for row in log["rows"]]:
        # Python notes the executor when it next saves a screen, and Rust when it shows one.
        row["state"]["executor"] = row["state"].get("executor") or "rust"
    assert not _differences(_saved(ours), _saved(theirs)) + _differences(*logs)
    assert _replayed(tmp_path / "table.sqlite")["ok"]


@pytest.mark.parametrize("name", ["ember_hollow", "nightmare_dicebound", "signal_accord"])
def test_a_new_game_and_an_unknown_address_need_no_python(name, tmp_path):
    path = _scenario(name, tmp_path)
    gm, player, stranger = Seat("host-of-this-test"), Seat("guest-of-this-test"), Seat("guest-of-this-test")
    with _host(path, tmp_path / "table.sqlite", gm, player, stranger):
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


def _powers(scenario, clocks) -> list[dict]:
    """What a GM does in an evening. ``$name`` stands for something an earlier power made."""
    places, items = list(scenario.locations), list(scenario.items)
    foes = [str(foe.get("id") or f"enemy-{foe['name']}")
            for meeting in scenario.encounters.values() for foe in meeting.enemies]
    people, facts = list(scenario.npcs), [str(row.get("id")) for row in scenario.facts]
    kit = profile_for(scenario.ruleset).get("kit") or {}
    here, last = places[0], places[-1]
    seat = str((scenario.party or [{}])[0].get("id") or "pc")
    powers = [
        {"op": "teleport", "location": last}, {"op": "travel", "location": here},
        {"op": "teleport", "location": "nowhere"}, {"op": "teleport"},
        {"op": "reveal_place", "location": last},
        {"op": "environment", "location": here, "environment": "fog"},
        {"op": "environment", "location": here, "environment": "soup"},
        {"op": "damage", "target": seat, "amount": 1}, {"op": "heal", "target": seat, "amount": 1},
        {"op": "damage", "target": seat, "amount": 0}, {"op": "damage", "target": "nobody", "amount": 1},
        {"op": "set_hp", "target": seat, "hp": 3}, {"op": "set_hp", "target": seat, "hp": 500},
        {"op": "condition", "target": seat, "add": "shaken"},
        {"op": "condition", "target": seat, "remove": "shaken"}, {"op": "condition", "target": seat},
        {"op": "add_npc", "name": "Old Tom", "personality": "dry", "notes": "Knows the road."},
        {"op": "place", "target": "$npc", "location": last}, {"op": "remove", "target": "$npc"},
        {"op": "add_fact", "text": "The bell is cracked.", "reveal": True},
        {"op": "add_fact", "text": "The warden lies.", "secret": True}, {"op": "add_fact"},
        {"op": "objective", "name": "Leave by dawn"},
        {"op": "objective", "name": "Leave by dawn", "status": "complete"},
        {"op": "objective", "name": "Leave by dawn", "status": "perhaps"},
        {"op": "time", "minutes": 95}, {"op": "roll", "formula": "2d6+1"}, {"op": "roll", "formula": "six"},
        {"op": "weather_roll"}, {"op": "generate_npc"}, {"op": "generate_shop"},
        {"op": "init_roll"}, {"op": "init_next"},
        {"op": "note_save", "title": "Later", "body": "Ask about the well."},
        {"op": "show", "kind": "title", "title": "The Yard"},
        {"op": "narrate", "text": "Rain begins."}, {"op": "end_turn"}, {"op": "procedure_answer"},
        {"op": "export_log"}, {"op": "no such power"},
    ]
    for item in items[:2]:
        powers += [{"op": "give", "item": item, "to": seat}, {"op": "take_away", "from": seat, "item": item},
                   {"op": "take_away", "from": seat, "item": item},
                   {"op": "place", "target": item, "location": here}, {"op": "remove", "target": item}]
    powers += [{"op": "give", "item": item, "to": seat} for item in [*list(kit.get("items") or {})[:2], "no such thing"]]
    for foe in foes[:2]:
        powers += [
            {"op": "place", "target": foe, "location": here}, {"op": "start_fight"},
            {"op": "show", "kind": "card", "ref": foe}, {"op": "damage", "target": foe, "amount": 2},
            {"op": "spawn", "copy": foe, "count": 1}, {"op": "defeat", "target": "$spawned"},
            {"op": "remove", "target": "$spawned"}, {"op": "end_fight"},
            {"op": "defeat", "target": foe}, {"op": "revive", "target": foe}, {"op": "start_fight"},
            {"op": "defeat", "target": foe},
        ]
    powers += [{"op": "spawn", "template": row} for row in [*list(kit.get("enemies") or {})[:2], "no such foe"]]
    powers += [{"op": "place", "target": who, "location": here} for who in people[:2]]
    powers += [{"op": "reveal_fact", "fact": fact} for fact in [*facts[:3], *facts[:1], "no such fact"]]
    for owner, clock in clocks[:3]:
        powers += [{"op": "clock", "owner": owner, "clock": clock, "amount": step} for step in (1, 2, -1)]
        powers += [{"op": "clock_reset", "owner": owner, "clock": clock}]
    return powers


def _talk(scenario) -> list[tuple[str, dict]]:
    foe = next((str(foe.get("id") or f"enemy-{foe['name']}")
                for meeting in scenario.encounters.values() for foe in meeting.enemies), "nobody")
    thing = next(iter(scenario.items.values()), None)
    way = list(scenario.locations.values())[-1]
    def gm(text):
        return "gm", {"text": text, "as": "gm"}
    argued = [
        ("player", {"text": "Retrieve from the cache"}), gm("@propose gap Nobody knows"),
        ("gm", {"text": "Pass this turn", "as": "gm"}), gm("@seal"),
    ] if scenario.ruleset == "quorum" else []
    return [
        *argued, ("player", {"text": "I look at the " + (thing.name if thing else "wall") + ". Is it safe?"}),
        ("player", {"text": "@damage pc 3"}), ("player", {"text": " "}),
        gm(f"Rain on the stones. You can see {way.name} from here.\nYou slip the key into your coat."),
        gm("@glance"), gm("The room is quiet.\n@objective Get out"), gm("@objective done Get out"),
        gm(f"It hurts.\n@damage {foe} 2"), gm("@heal pc 1"), gm("@nonsense one two"),
        gm(f"@move {way.id}"), gm("@move nowhere"), gm("@roll 1d20+3"),
        gm("Listen.\n@check pc Listen 12\n@glance"), ("gm", {"text": "The wind drops.", "as": "gm"}),
    ]


def _numbered(value, seen: dict):
    """The same answer with every random id replaced by the order it was first told in."""
    return json.loads(re.sub(r"(?<=[-_])[0-9a-f]{12}(?![0-9a-f])",
                             lambda found: seen.setdefault(found[0], f"n{len(seen)}"), json.dumps(value)))


@pytest.mark.parametrize("name", ["ember_hollow", "the_haunting", "nightmare_dicebound", "vampire_smoke", "year_zero_smoke",
                                  "lattice_handshake", "army-of-the-damned", "signal_accord",
                                  "fixtures/relay_compact", *GAMES, *WITHOUT_A_SCENE])
def test_a_gm_runs_a_live_table_without_python(name, tmp_path):
    path = _scenario(name, tmp_path)
    theirs = tmp_path / "python.sqlite"
    app = build_app(str(path), db=str(theirs), campaign_id="table", seed=5, manual=True,
                    provider=ScriptedProvider(), validate=True)
    app._hold_live_rolls()
    seat = app._party_pcs()[0].id
    gm, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
    made, seen = ({}, {}), ({}, {})
    unlike, played = [], 0

    def both(who: str, route: str, body: dict | None):
        nonlocal played
        named = [{key: side.get(value[1:], value) if isinstance(value, str) and value[:1] == "$" else value
                  for key, value in (body or {}).items()} for side in made]
        ours = {"gm": gm, "player": player}[who].ask(route, None if body is None else named[0])
        asked = {"method": "GET" if body is None else "POST", "path": route, "body": named[1],
                 "gm": who == "gm", "seat": "" if who == "gm" else seat}
        status, answer = serve.catalog_dispatch(app, asked)
        # Python breaks on a turn with nothing to end. The host says there is nothing.
        if status == 500 and (body or {}).get("op") == "end_turn":
            status, answer = ours
        answer = json.loads(json.dumps(answer))
        for side, reply in zip(made, (ours[1], answer)):
            result = reply.get("result") or {}
            side.update({key: (value if isinstance(value, str) else value[0])
                         for key, value in result.items() if key in ("npc", "spawned") and value})
        played += status == 200
        return ours, (status, answer)

    def compare(told, ours, expected):
        # Who sits where is the host's own answer, added after the table's. The file's
        # revision and how long a turn took differ between any two hosts.
        for reply in (ours[1], expected[1]):
            for shown in (reply, reply.get("state") or {}):
                for key in ("access", "join_url", "seated", "scenario_revision", "last_turn_ms",
                            "turn_pending"):
                    shown.pop(key, None)
                for row in shown.get("party") or []:
                    row.pop("filled", None), row.pop("open", None)
        for reply in (ours[1], expected[1]):
            (reply.get("result") or {}).pop("path", None)
            if str(reply.get("message") or "").startswith("Session log saved to"):
                reply["message"] = reply["result"]["message"] = "Session log saved."
        found = _differences(*(_numbered(_event_less(_plain(list(reply))), names)
                               for reply, names in zip((ours, expected), seen)))
        unlike.extend(f"{told}: {row}" for row in found[:4])

    def world(told):
        ours, expected = both("gm", "/api/gm/world", None)
        compare(f"world after {told}", ours, expected)

    with _host(path, tmp_path / "table.sqlite", gm, player):
        assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
        # Python opens a game's own actions when a screen is first shown, and Rust with the table.
        compare("the first screen", *both("player", "/api/state", None))
        world("the start")
        clocks = [(row["owner"], row["id"]) for row in gm_desk.world(app)["clocks"]]
        for power in _powers(app.scenario, clocks):
            compare(power, *both("gm", "/api/gm/act", power))
            world(power)
        for who, line in _talk(app.scenario):
            ours, expected = both(who, "/api/turn", line)
            compare(line, ours, expected)
            compare(f"the throw after {line}", *both("gm", "/api/act", {"type": "continue_roll"}))
    app.store.close()
    ours = tmp_path / "table.sqlite.catalog.sqlite"
    for kept in (_saved, _log):
        sides = [_numbered(kept(path), names) for path, names in zip((ours, theirs), seen)]
        for side in sides:
            side.get("campaign", {}).get("edges", []).sort()
        unlike += _differences(*sides)
    assert played > 40
    assert not unlike, "\n".join(unlike[:60])


@pytest.mark.parametrize("name", ["ember_hollow", "osr"])
def test_a_live_table_goes_on_with_the_edited_scenario(name, tmp_path):
    source = _scenario(name, tmp_path).read_text(encoding="utf-8")
    files = [tmp_path / side / "edited.yaml" for side in ("rust", "python")]
    for file in files:
        file.parent.mkdir()
        file.write_text(source, encoding="utf-8")
    theirs = tmp_path / "python.sqlite"
    app = build_app(str(files[1]), db=str(theirs), campaign_id="table", seed=5, manual=True,
                    provider=ScriptedProvider(), validate=True)
    app._hold_live_rolls()
    seat = app._party_pcs()[0].id
    gm, player = Seat("host-of-this-test"), Seat("guest-of-this-test")

    def both(who: str, route: str, body: dict | None):
        """``body`` is what each side is sent, where the two files' revisions differ."""
        ours, sent = body if isinstance(body, tuple) else (body, body)
        native = {"gm": gm, "player": player}[who].ask(route, ours)
        status, reply = serve.catalog_dispatch(app, {
            "method": "GET" if sent is None else "POST", "path": route, "body": sent,
            "gm": who == "gm", "seat": "" if who == "gm" else seat})
        return list(native), [status, json.loads(json.dumps(reply))]

    with _host(files[0], tmp_path / "table.sqlite", gm, player):
        assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
        opened = both("gm", "/api/scenario", None)
        sheets = [reply[1]["document"] for reply in opened]
        revisions = [reply[1]["revision"] for reply in opened]
        assert not _differences(*sheets)

        def save(change: dict, revisions=tuple(revisions), **more):
            asked = tuple({"document": {**sheet, **change}, "revision": revision, **more}
                          for sheet, revision in zip(sheets, revisions))
            return both("gm", "/api/scenario", asked)

        places = [{**place, "description": "Smoke hangs over the stones."}
                  for place in sheets[0]["locations"]]
        change = {"title": "After the edit", "locations": places}
        ours, expected = save(change, revisions=("stale", "stale"))
        assert ours[0] == expected[0] == 409
        ours, expected = save({"locations": [{**places[0], "exits": ["nowhere"]}, *places[1:]]})
        assert ours[0] == expected[0] == 400 and ours[1]["issues"] and expected[1]["issues"]
        tried = _differences(*save(change, dry=True))
        assert not tried, tried
        assert [file.read_text(encoding="utf-8") for file in files] == [source, source]
        ours, expected = save(change)
        for reply in (ours, expected):
            assert reply[0] == 200 and reply[1].pop("revision") not in revisions
        unlike = _differences(ours, expected)
        assert not unlike, unlike
        title = both("gm", "/api/scenario", None)
        assert [reply[1]["document"]["title"] for reply in title] == ["After the edit"] * 2
        # The game goes on: the same people and places, under the new file's words.
        for who, route, body in (("player", "/api/glance", {}), ("gm", "/api/state", None)):
            ours, expected = both(who, route, body)
            assert ours[0] == expected[0] == 200
            told = [reply[1].get("state") or reply[1] for reply in (ours, expected)]
            assert [row["scenario"] for row in told] == ["After the edit"] * 2
            assert told[0]["transcript"][-1] == told[1]["transcript"][-1]
    app.store.close()
    for database, file in zip((tmp_path / "table.sqlite.catalog.sqlite", theirs), files):
        with sqlite3.connect(database) as saved:
            kept = [source for source, in saved.execute("SELECT source FROM scenario_versions ORDER BY rowid")]
        assert kept == ["play", "save"]
        assert "After the edit" in file.read_text(encoding="utf-8")


@pytest.mark.parametrize("name,ability", [("ember_hollow", "WIS"), ("d20", "STR")])
def test_python_goes_on_from_a_table_that_rust_saved(name, ability, tmp_path):
    path, gm = _scenario(name, tmp_path), Seat("host-of-this-test")
    with _host(path, tmp_path / "table.sqlite", gm):
        for body in ({"type": "check", "ability": ability, "dc": 12}, {"type": "continue_roll"}):
            status, ours = gm.ask("/api/act", body)
            assert status == 200, ours
    app = build_app(str(path), db=str(tmp_path / "table.sqlite.catalog.sqlite"), campaign_id="table",
                    seed=5, manual=True, provider=ScriptedProvider(), validate=True)
    app._hold_live_rolls()
    try:
        asked = {"method": "POST", "path": "/api/act", "body": {"type": "glance"}, "gm": True, "seat": ""}
        status, theirs = serve.catalog_dispatch(app, asked)
        assert status == 200, theirs
        assert theirs["campaign_id"] == ours["campaign_id"]
        assert theirs["transcript"][:len(ours["transcript"])] == ours["transcript"]
    finally:
        app.store.close()


@pytest.mark.parametrize("name,press", [
    ("ember_hollow", {"type": "check", "ability": "STR", "dc": 9}),
    ("the_haunting", {"type": "check", "ability": "Spot Hidden"}),
    ("signal_accord", {"type": "retrieve"}),
    ("nightmare_dicebound", {"type": "check", "ability": "Vision", "dc": 9}),
    ("vampire_smoke", {"type": "attack", "target": "hunter-cell"})])
def test_a_roll_that_waited_on_the_python_table_is_thrown_here(name, press, tmp_path):
    """The table was closed before the throw. No die had fallen, so both throw the same."""
    path, player = _scenario(name, tmp_path), Seat("guest-of-this-test")
    here, there = tmp_path / "table.sqlite.catalog.sqlite", tmp_path / "python.sqlite"

    def python(database, body):
        app = build_app(str(path), db=str(database), campaign_id="table", seed=5, manual=True,
                        provider=ScriptedProvider(), validate=True)
        app._hold_live_rolls()
        seat = app._party_pcs()[0].id
        asked = {"method": "POST", "path": "/api/act", "body": body, "gm": False, "seat": seat}
        status, answer = serve.catalog_dispatch(app, asked)
        app.store.close()
        assert status == 200, answer
        return seat

    seat = python(here, press)
    assert _campaign(here).procedure_state["pending"]["resume"]
    shutil.copy(here, there)
    python(there, {"type": "continue_roll"})
    with _host(path, tmp_path / "table.sqlite", player):
        assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
        status, answer = player.ask("/api/act", {"type": "continue_roll"})
        assert status == 200, answer
    assert not _differences(_saved(here), _saved(there))


def test_a_round_that_no_one_can_throw_does_not_hold_up_the_table(tmp_path):
    """The Python table let a round wait in a game with no dice pool, and then refused everything."""
    path, player = _scenario("ember_hollow", tmp_path), Seat("guest-of-this-test")
    app = build_app(str(path), db=str(tmp_path / "table.sqlite.catalog.sqlite"), campaign_id="table", seed=5,
                    manual=True, provider=ScriptedProvider(), validate=True)
    app._hold_live_rolls()
    seat = app._party_pcs()[0].id
    serve.catalog_dispatch(app, {"method": "POST", "path": "/api/round", "body": {}, "gm": False, "seat": seat})
    assert app.engine.campaign.procedure_state["pending"]["name"] == "roll_round"
    app.store.close()
    with _host(path, tmp_path / "table.sqlite", player):
        assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
        assert not player.ask("/api/state")[1]["waiting"]
        for body in ({"type": "check", "ability": "STR", "dc": 9}, {"type": "continue_roll"}):
            status, answer = player.ask("/api/act", body)
            assert status == 200, answer


LANTERN = SCENARIOS / "fixtures" / "lantern_struggle.yaml"


@pytest.mark.parametrize("plays", [
    ("interpret", "refresh", "survey", "interpret"), ("unravel", "survey", "refresh"),
    ("refresh", "strike")])
def test_a_card_struggle_plays_the_same_live_without_python(plays, tmp_path):
    """The rules written as procedures deal, pay, aim and score as Python's table does."""
    store = StateStore(enable_mirror=False)
    campaign = load_scenario(str(LANTERN)).build_campaign("lantern", seed=5)
    store.create_campaign(campaign)
    engine, pc = Engine(campaign, store=store), campaign.entities["pc"]

    def shown(desk, thrown=False):
        # Each table throws its own die for a survey, and it raises one of these two.
        return {"piles": {row["id"]: row["count"] for row in desk["zones"]},
                "numbers": {row["id"]: row["current"] for key in ("resources", "tracks")
                            for row in desk[key]
                            if not (thrown and row["id"] in ("alarm", "resolve"))},
                "actions": {row["id"]: (row["blocked"], sorted(row["targets"]), row["cost"])
                            for row in desk["actions"]}}

    seat = Seat("guest-of-this-test")
    with _host(LANTERN, tmp_path / "table.sqlite", seat):
        assert seat.ask("/api/seats/claim", {"seat": "pc"})[0] == 200
        assert shown(seat.ask("/api/state")[1]["authored"]) == shown(panel(engine, pc))
        for turn, action in enumerate(plays):
            aimed = action in ("interpret", "unravel", "strike")
            ask = {"type": "kernel_action", "actor": "pc", "action": action,
                   "command_id": f"turn-{turn}", **({"target": "mark"} if aimed else {})}
            status, told = seat.ask("/api/act", ask)
            try:
                execute_action(ask, engine)
                played = True
            except EngineError as refused:
                played = False
                assert told["error"] == str(refused)
            assert (status == 200) == played, told
            thrown = "survey" in plays[:turn + 1]
            assert (shown(seat.ask("/api/state")[1]["authored"], thrown)
                    == shown(panel(engine, pc), thrown))
