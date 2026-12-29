"""Rebuilt games on the real table program, over HTTP, with no Python to fall back on."""

import json
import os
import signal
import subprocess
import urllib.error
import urllib.request
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HOST = ROOT.parent / "core" / "target" / "debug" / "enedi_host"
HOST = Path(os.environ.get("CARGO_TARGET_DIR", HOST.parents[1])) / "debug" / "enedi_host"
SCENARIO = """id: cellar
title: The Cellar
ruleset: {game}
starting_location: cellar
locations:
- {{id: cellar, name: The Cellar, description: Cold stone.}}
party:
- {{id: ada, name: Ada, hp: 6, max_hp: 6, heritage: Human}}
- {{id: bo, name: Bo, hp: 6, max_hp: 6, heritage: Human}}
encounters:
- id: rats
  name: Rats
  location: cellar
  enemies:
  - {{id: rat, name: A rat, hp: 1, max_hp: 1, ac: 10, damage: 1d6}}
"""


class Desk:
    def __init__(self, base, token):
        self.base, self.cookies = base, {"dm_token": token}

    def ask(self, path, body=None):
        request = urllib.request.Request(
            self.base + path, None if body is None else json.dumps(body).encode(),
            {"Cookie": "; ".join(f"{k}={v}" for k, v in self.cookies.items()),
             "Content-Type": "application/json"})
        try:
            reply = urllib.request.urlopen(request, timeout=20)
        except urllib.error.HTTPError as error:
            reply = error
        for line in reply.headers.get_all("Set-Cookie") or []:
            name, _, value = line.split(";")[0].partition("=")
            self.cookies[name] = value
        return reply.status, json.loads(reply.read())


@contextmanager
def table(folder, game, scenario_text=None):
    """The table program on a scenario beside the rebuilt rulebook."""
    for name in ("scenarios", "rulesets"):
        (folder / name).mkdir(exist_ok=True)
    book = json.loads((ROOT / "rulesets" / "rebuilt" / f"{game}.json").read_text(encoding="utf-8"))
    (folder / "rulesets" / f"{game}.json").write_text(json.dumps({"id": game, "name": game, **book}), "utf-8")
    scenario = folder / "scenarios" / "cellar.yaml"
    scenario.write_text(scenario_text or SCENARIO.format(game=game), "utf-8")
    env = {**os.environ, "ENEDI_HOST_TOKEN": "hosttok", "ENEDI_GUEST_TOKEN": "guesttok",
           "DM_PYTHON": "/nowhere/python"}
    env.pop("DM_PROVIDER", None)
    proc = subprocess.Popen([str(HOST), "--db", str(folder / "t.sqlite"), "--campaign", "t",
                             "--scenario", str(scenario)],
                            env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
                            start_new_session=True)
    try:
        yield "http://" + proc.stdout.readline().split()[1]
    finally:
        os.killpg(proc.pid, signal.SIGKILL)
        proc.wait()


def _held(state):
    return {row["id"]: row["current"] for row in state["authored"]["resources"]}


def test_a_player_builds_a_character_by_the_books_own_form_and_plays_it(tmp_path):
    with table(tmp_path, "tiny") as base:
        ada = Desk(base, "guesttok")
        status, state = ada.ask("/api/seats/claim", {"seat": "ada"})
        assert status == 200, state
        choice = state["character_choice"]
        assert choice["schema"]["title"] and choice["schema"]["sections"]
        assert choice["written"]["name"] == "Ada"
        draft = {"name": "Isa", "heritage": "Dwarf"}
        status, state = ada.ask("/api/character/check", {"sheet": draft, "rev": 3})
        shown = state["character_choice"]["draft"]
        assert status == 200 and shown["rev"] == 3 and shown["result"]["issues"]
        status, state = ada.ask("/api/character/choose", {"mode": "build", "sheet": draft})
        assert status == 400 and state["error"] == shown["result"]["issues"][0]
        assert state["state"]["character_choice"], "still open"

        from dmcore import creation
        whole = {k: v for k, v in creation.catalog_drafts("tiny")[0].items() if k != "id"}
        whole["name"] = "Isa"
        checked = creation.check("tiny", whole)["sheet"]
        status, state = ada.ask("/api/character/choose", {"mode": "build", "sheet": whole, "command_id": "pick"})
        assert status == 200, state
        assert not state.get("character_choice")
        assert [row["name"] for row in state["party"]] == ["Isa", "Bo"]
        assert _held(state)["hp"] == checked["hp"]
        status, state = ada.ask("/api/character/choose", {"mode": "written"})
        assert status == 400

        bo = Desk(base, "guesttok")
        state = bo.ask("/api/seats/claim", {"seat": "bo"})[1]
        assert state["character_choice"]["written"]["name"] == "Bo"
        assert bo.ask("/api/character/choose", {"mode": "written"})[0] == 200

        status, state = ada.ask("/api/act", {"type": "kernel_action", "action": "evade", "command_id": "e1"})
        assert status == 200, state
        assert (_held(state)["actions"], _held(state)["evading"]) == (1, 1)
        status, state = ada.ask("/api/act", {"type": "kernel_action", "action": "attack-strike",
                                            "target": "rat", "command_id": "a1"})
        assert status == 200, state

    # The table closed while the attack waits for its odds. It opens where it stopped.
    with table(tmp_path, "tiny") as base:
        ada.base = base
        status, state = ada.ask("/api/state")
        assert status == 200, state
        assert not state.get("character_choice")
        labels = [row["label"] for row in state["authored"]["actions"]]
        assert "Even: two dice" in labels, labels
        even = next(row["id"] for row in state["authored"]["actions"] if row["label"] == "Even: two dice")
        # The question is Ada's: Bo is not offered the answers and cannot give one.
        bo.base = base
        status, state = bo.ask("/api/state")
        assert status == 200, state
        assert "Even: two dice" not in [row["label"] for row in state["authored"]["actions"]]
        for press in ({"type": "kernel_action", "action": even}, {"type": "procedure_answer", "value": "even"}):
            assert bo.ask("/api/act", {**press, "command_id": "b1"})[0] == 400
        status, state = ada.ask("/api/act", {"type": "kernel_action", "action": even, "command_id": "a2"})
        assert status == 200, state
        assert _held(state)["actions"] == 0
        status, again = ada.ask("/api/act", {"type": "kernel_action", "action": even, "command_id": "a2"})
        assert _held(again) == _held(state), "a retry is the same command"
        status, state = ada.ask("/api/act", {"type": "kernel_action", "action": "focus", "command_id": "f1"})
        assert status == 400 and state["error"] == "Insufficient Actions", state
