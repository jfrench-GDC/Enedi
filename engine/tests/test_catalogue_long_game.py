"""A long game on the Rust host costs no more per action than a short one."""

from __future__ import annotations

import sqlite3
import time
from statistics import median

from .test_catalogue_live_table import Seat, _host, _replayed, _scenario

ACTIONS = 1000


def test_action_1000_takes_about_as_long_as_action_50(tmp_path):
    path, database = _scenario("d20", tmp_path), tmp_path / "table.sqlite"
    gm, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
    took, thrown = [], 0
    with _host(path, database, gm, player):
        assert player.ask("/api/seats/claim", {"seat": "pc"})[0] == 200
        for turn in range(ACTIONS):
            # A check, then its dice, so that every second action adds to the roll log.
            body = {"type": "continue_roll"} if turn % 2 else {"type": "check", "ability": "STR", "dc": 12}
            began = time.perf_counter()
            status, reply = player.ask("/api/act", {**body, "command_id": f"c-{turn}"})
            took.append(time.perf_counter() - began)
            assert status == 200, reply
            thrown += turn % 2
        lines = reply["transcript_before"] + len(reply["transcript"])
        assert lines > ACTIONS / 2 > len(reply["transcript"])
    # The screen fills up over the first few hundred actions. After that nothing grows.
    early, middle, late = (median(took[at:at + 50]) for at in (50, 450, ACTIONS - 50))
    assert late < middle * 1.5, (early, middle, late)
    assert late < early * 2.5, (early, middle, late)
    # The save still has all of it, and it can be played again.
    with sqlite3.connect(f"{database}.catalog.sqlite") as saved:
        (rolls,), = saved.execute("SELECT COUNT(*) FROM roll_log")
        (rows, longest), = saved.execute("SELECT COUNT(*), MAX(LENGTH(state)) FROM action_log")
        (last,), = saved.execute("SELECT state ->> 'rolls_before' FROM action_log ORDER BY seq DESC LIMIT 1")
    assert (rolls, rows, last) == (thrown, thrown, thrown - 1)
    assert longest < 20_000
    replayed = _replayed(database)
    assert replayed["ok"], replayed


WRITTEN = """id: dock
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
    path, database = tmp_path / "dock.yaml", tmp_path / "table.sqlite"
    path.write_text(WRITTEN, encoding="utf-8")
    took = []

    def play(turn: int) -> tuple[int, dict]:
        return player.ask("/api/act", {"type": "kernel_action", "action": "mark", "actor": "ada",
                                       "command_id": f"c-{turn}"})

    gm, player = Seat("host-of-this-test"), Seat("guest-of-this-test")
    with _host(path, database, gm, player):
        assert player.ask("/api/seats/claim", {"seat": "ada"})[0] == 200
        for turn in range(ACTIONS):
            began = time.perf_counter()
            status, reply = play(turn)
            took.append(time.perf_counter() - began)
            assert status == 200, reply
    early, late = median(took[50:100]), median(took[-50:])
    assert late < early * 1.5, (early, late)

    def kept() -> tuple:
        with sqlite3.connect(database) as saved:
            (state,), = saved.execute("SELECT LENGTH(state) FROM session_host WHERE campaign_id='table'")
            return state, dict(saved.execute(
                "SELECT kind, COUNT(*) FROM session_command WHERE campaign_id='table' GROUP BY kind"))

    state, commands = kept()
    assert state < 50_000
    assert commands == {"receipts": ACTIONS, "log:table": ACTIONS}
    # A command from the start of the game is still known after a restart, and not played twice.
    with _host(path, database, gm, player):
        assert player.ask("/api/seats/claim", {"seat": "ada"})[0] == 200
        status, reply = play(0)
        assert status == 200, reply
        assert kept()[1] == commands
        assert play(ACTIONS)[0] == 200
    with sqlite3.connect(database) as saved:
        (last,), = saved.execute("SELECT MAX(body ->> 'seq') FROM session_command WHERE kind='log:table'")
    assert last == ACTIONS + 1
