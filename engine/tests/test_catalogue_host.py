"""A built-in game plays on the native host and goes on after a restart."""

from __future__ import annotations

import json
from pathlib import Path

from .test_native_desk_parity import GUEST_TOKEN, HOST_TOKEN, Desk, NativeTable

ROOT = Path(__file__).resolve().parents[1]
SCENARIO = ROOT / "tests" / "python_games" / "scenarios" / "nightmare_dicebound.yaml"


class Host:
    """The host on one save, asked as the GM or as the player in the seat."""

    def __init__(self, tmp_path: Path, monkeypatch) -> None:
        monkeypatch.setenv("DM_PYTHON", "/no/python/here")
        self.table = NativeTable(tmp_path, SCENARIO, SCENARIO.parents[1], seed="23")
        self.sign_in()

    def sign_in(self) -> None:
        self.desks = {True: Desk(self.table.port, HOST_TOKEN, gm=True),
                      False: Desk(self.table.port, GUEST_TOKEN)}
        for desk in self.desks.values():
            desk.post("/api/seats/claim", {"seat": "pc"})

    def restart(self) -> None:
        self.table.stop()
        self.table.start(SCENARIO)
        self.sign_in()


def _ask(host: Host, payload: dict) -> dict:
    desk = host.desks[payload["gm"]]
    if payload["method"] == "GET":
        status, body = desk.get(payload["path"])
    else:
        status, body = desk.post(payload["path"], payload["body"])
    return {"status": status, "body": body}


def test_a_built_in_game_glance_take_and_a_refused_strike_leave_the_save(tmp_path, monkeypatch):
    host = Host(tmp_path, monkeypatch)
    try:
        kept = _ask(
            host,
            {
                "method": "POST",
                "path": "/api/character",
                "seat": "pc",
                "gm": True,
                "body": {"skip": True, "hp": 15, "sanity": 10},
            },
        )
        assert kept["status"] == 200, kept
        glanced = _ask(
            host,
            {"method": "POST", "path": "/api/glance", "seat": "pc", "gm": True, "body": {}},
        )
        assert glanced["status"] == 200, glanced
        assert any(row.get("id") == "lantern" for row in glanced["body"].get("ground") or [])
        taken = _ask(
            host,
            {
                "method": "POST",
                "path": "/api/take",
                "seat": "pc",
                "gm": True,
                "body": {"item": "lantern"},
            },
        )
        assert taken["status"] == 200, taken
        hands = taken["body"].get("pc", {}).get("hands") or []
        inventory = taken["body"].get("pc", {}).get("inventory") or []
        held = [row.get("id") if isinstance(row, dict) else row for row in hands + inventory]
        assert "lantern" in held, taken
        refused = _ask(
            host,
            {
                "method": "POST",
                "path": "/api/strike",
                "seat": "pc",
                "gm": True,
                "body": {"target": "nobody", "attribute": "Brawn"},
            },
        )
        assert refused["status"] == 400, refused
        again = _ask(
            host,
            {"method": "GET", "path": "/api/state", "seat": "pc", "gm": True},
        )
        held_after = [
            row.get("id") if isinstance(row, dict) else row
            for row in (again["body"].get("pc", {}).get("hands") or [])
            + (again["body"].get("pc", {}).get("inventory") or [])
        ]
        assert "lantern" in held_after, again
    finally:
        host.table.stop()


def _held(state: dict) -> list:
    pc = state.get("pc") or {}
    rows = list(pc.get("hands") or []) + list(pc.get("inventory") or [])
    return [row.get("id") if isinstance(row, dict) else row for row in rows]


def _townsman(state: dict) -> dict | None:
    for row in state.get("enemies") or []:
        if isinstance(row, dict) and row.get("name") == "Red Townsman":
            return row
    return None


def test_a_built_in_game_gm_act_keeps_a_secret_across_restart(tmp_path, monkeypatch):
    secret = "the tide covers a locked chest"
    host = Host(tmp_path, monkeypatch)
    try:
        noted = _ask(
            host,
            {
                "method": "POST",
                "path": "/api/gm/act",
                "seat": "",
                "gm": True,
                "body": {"op": "add_fact", "text": secret, "secret": True, "reveal": False},
            },
        )
        assert noted["status"] == 200, noted
        world = _ask(host, {"method": "GET", "path": "/api/gm/world", "seat": "", "gm": True})
        assert world["status"] == 200, world
        texts = [row.get("text") for row in world["body"].get("facts") or [] if isinstance(row, dict)]
        assert secret in texts, world
        player = _ask(host, {"method": "GET", "path": "/api/state", "seat": "pc", "gm": False})
        assert player["status"] == 200, player
        assert secret not in json.dumps(player["body"]), player
        refused = _ask(
            host,
            {
                "method": "POST",
                "path": "/api/gm/act",
                "seat": "pc",
                "gm": False,
                "body": {"op": "add_fact", "text": secret, "secret": True, "reveal": False},
            },
        )
        assert refused["status"] == 403, refused

        host.restart()
        resumed = host
        world = _ask(resumed, {"method": "GET", "path": "/api/gm/world", "seat": "", "gm": True})
        texts = [row.get("text") for row in world["body"].get("facts") or [] if isinstance(row, dict)]
        assert secret in texts, world
        player = _ask(resumed, {"method": "GET", "path": "/api/state", "seat": "pc", "gm": False})
        assert secret not in json.dumps(player["body"]), player
    finally:
        host.table.stop()


def _continue(process: Host, reply: dict) -> dict:
    """Press Continue for each roll the command stops on."""
    while reply["status"] == 200 and reply["body"].get("roll_continue"):
        reply = _ask(process, {"method": "POST", "path": "/api/act", "seat": "pc", "gm": True,
                               "body": {"type": "continue_roll"}})
    return reply


def test_a_built_in_game_strikes_a_real_foe_and_keeps_it_across_restart(tmp_path, monkeypatch):
    host = Host(tmp_path, monkeypatch)
    try:
        kept = _ask(
            host,
            {
                "method": "POST",
                "path": "/api/character",
                "seat": "pc",
                "gm": True,
                "body": {"skip": True, "hp": 15, "sanity": 10},
            },
        )
        assert kept["status"] == 200, kept
        glanced = _ask(
            host,
            {"method": "POST", "path": "/api/glance", "seat": "pc", "gm": True, "body": {}},
        )
        assert glanced["status"] == 200, glanced
        taken = _ask(
            host,
            {
                "method": "POST",
                "path": "/api/take",
                "seat": "pc",
                "gm": True,
                "body": {"item": "lantern"},
            },
        )
        assert taken["status"] == 200, taken
        assert "lantern" in _held(taken["body"]), taken
        foe = None
        for _ in range(8):
            rounded = _continue(host, _ask(
                host,
                {"method": "POST", "path": "/api/round", "seat": "pc", "gm": True, "body": {}},
            ))
            assert rounded["status"] == 200, rounded
            foe = _townsman(rounded["body"])
            if foe:
                break
        assert foe is not None, "Red Townsman did not appear after eight rounds"
        before = foe.get("hp", foe.get("hit_points"))
        struck = _continue(host, _ask(
            host,
            {
                "method": "POST",
                "path": "/api/strike",
                "seat": "pc",
                "gm": True,
                "body": {"target": foe["id"], "attribute": "Brawn"},
            },
        ))
        assert struck["status"] == 200, struck
        after_state = _ask(
            host,
            {"method": "GET", "path": "/api/state", "seat": "pc", "gm": True},
        )
        wounded = _townsman(after_state["body"])
        assert wounded is not None, after_state
        wounded_hp = wounded.get("hp", wounded.get("hit_points"))
        assert wounded_hp is not None
        assert before is not None, foe
        assert wounded_hp < before, (
            f"a strike must wound Red Townsman: before {before}, after {wounded_hp}, {after_state}"
        )

        host.restart()
        resumed = host
        state = _ask(
            resumed,
            {"method": "GET", "path": "/api/state", "seat": "pc", "gm": True},
        )
        assert state["status"] == 200, state
        assert "lantern" in _held(state["body"]), state
        kept_foe = _townsman(state["body"])
        assert kept_foe is not None, state
        assert kept_foe.get("hp", kept_foe.get("hit_points")) == wounded_hp, state
    finally:
        host.table.stop()
