"""Every shipped rulebook on the real table program, with no Python to fall back on.

Each book is played over HTTP by two players and a GM: a success, a miss, a refusal, a
question left open while the program is killed, a command sent twice, and a table opened
again. A book that is only for reading is named in READ_ONLY. A new book that is in
neither list, or that a table cannot play by its own rules, fails here."""

import hashlib
import json
import os
import signal
import sqlite3
import subprocess
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path

import pytest

from tests.test_rebuilt_live import HOST, ROOT, Desk

# The action that the matrix tries in each book. All of them end in a success or a miss.
PLAYED = {
    "amber": "contest",
    "ash-ledger": "check-1",
    "brp": "test",
    "coc7": "test",
    "contextbound": "overcome",
    "d20": "check",
    "dicebound": "attempt",
    "ember-lite": "test",
    "fate": "overcome",
    "fifth": "check",
    "fitd": "act",
    "fourth": "skill",
    "gumshoe": "test",
    "gurps": "test",
    "icrpg": "attempt",
    "lantern-struggle": "survey",
    "ore": "test",
    "osr": "chance",
    "quorum": "test",
    "relay-compact": "test",
    "storyteller": "test",
    "tiny": "test",
    "vampire-masquerade": "test",
    "world-of-darkness": "test",
    "year-zero": "test",
}
# What has to be pressed before that action opens.
FIRST = {"dicebound": ["round"]}
# Books whose action asks nothing before it rolls.
AT_ONCE = {"ash-ledger", "lantern-struggle"}
# Books with a look and notes and no rules of their own.
READ_ONLY = {"deathtodice", "ui-smoke-rites"}


def _books():
    return {path.stem: json.loads(path.read_text(encoding="utf-8"))
            for path in sorted((ROOT / "rulesets").glob("*.json"))}


def test_every_shipped_book_is_played_or_only_read():
    from dmcore.systems import PROFILES

    books = _books()
    assert set(books) == set(PLAYED) | READ_ONLY
    assert set(PROFILES) <= set(books), "a built-in game without a rulebook file"
    for game, book in books.items():
        rules = (book.get("procedures") or {}).get("procedures")
        assert bool(rules) == (game in PLAYED), game
    for game, action in PLAYED.items():
        row = next(row for row in books[game]["procedures"]["procedures"] if row["id"] == action)
        assert row["player_action"], game
        assert "success" in [out["name"] for out in row["outputs"]], game


@contextmanager
def _table(folder, game, seed):
    book = (ROOT / "rulesets" / f"{game}.json").read_text(encoding="utf-8")
    for name in ("scenarios", "rulesets"):
        (folder / name).mkdir(parents=True, exist_ok=True)
    (folder / "rulesets" / f"{game}.json").write_text(book, "utf-8")
    from dmcore import creation
    sheets = [{**row["sheet"], "id": seat, "name": seat.title()} for seat, row in zip(
        ("ada", "bo"), (creation.premades(game) or [{"sheet": {}}]) * 2)]
    scenario = folder / "scenarios" / "cellar.yaml"
    scenario.write_text(json.dumps({
        "id": "cellar", "title": "The Cellar", "ruleset": game, "starting_location": "cellar",
        "locations": [{"id": "cellar", "name": "The Cellar", "description": "Cold stone."}],
        "party": sheets,
        "facts": [{"id": "trap", "text": "The floor is false.", "gm_only": True, "known_by": []}],
    }), "utf-8")
    env = {**os.environ, "ENEDI_HOST_TOKEN": "hosttok", "ENEDI_GUEST_TOKEN": "guesttok",
           "DM_PYTHON": "/nowhere/python", "PATH": "/nowhere", "ENEDI_CATALOG_SEED": str(seed)}
    env.pop("DM_PROVIDER", None)
    proc = subprocess.Popen(
        [str(HOST), "--db", str(folder / "t.sqlite"), "--campaign", "t",
         "--scenario", str(scenario)],
        env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        start_new_session=True)
    try:
        line = proc.stdout.readline()
        assert line, proc.stderr.read()
        yield "http://" + line.split()[1], proc
    finally:
        os.killpg(proc.pid, signal.SIGKILL)
        proc.wait()
        proc.stdout.close()
        proc.stderr.close()


class Table:
    """Two players and the GM at one table, which can be killed and opened again."""

    def __init__(self, folder, game, seed):
        self.folder, self.game, self.seed = folder, game, seed
        self.desks = {"ada": Desk("", "guesttok"), "bo": Desk("", "guesttok"),
                      "gm": Desk("", "hosttok")}
        self.count = 0
        self.open()
        for seat in ("ada", "bo"):
            status, state = self.desks[seat].ask("/api/seats/claim", {"seat": seat})
            assert status == 200, state
            if state.get("character_choice"):
                status, state = self.desks[seat].ask("/api/character/choose", {"mode": "written"})
                assert status == 200, (game, state)

    def open(self):
        self.running = _table(self.folder, self.game, self.seed)
        base, self.process = self.running.__enter__()
        for desk in self.desks.values():
            desk.base = base

    def close(self):
        children = Path(f"/proc/{self.process.pid}/task/{self.process.pid}/children")
        if children.is_file():
            assert not children.read_text().split(), f"{self.game} started another program"
        self.running.__exit__(None, None, None)

    def press(self, action, seat="ada", ident=None):
        self.count += 1
        return self.desks[seat].ask("/api/act", {
            "type": "kernel_action", "action": action,
            "command_id": ident or f"{seat}-{self.count}"})

    def seen(self, who):
        """What this desk shows, without the clock and the address of the table."""
        status, state = self.desks[who].ask("/api/state")
        assert status == 200, state
        return {key: value for key, value in state.items() if key not in ("join_url", "desk_port")}

    def everyone(self):
        return {who: self.seen(who) for who in self.desks}

    def saved(self):
        """The campaign as the file has it: dice, hidden numbers and all."""
        db = sqlite3.connect(self.folder / "t.sqlite")
        try:
            row = db.execute("SELECT state FROM session_host WHERE campaign_id='t'").fetchone()
        finally:
            db.close()
        return json.loads(row[0])["campaigns"]["t"]

    def settled(self):
        """The commands that changed the game. A refusal is kept too, as an answer to its own id."""
        db = sqlite3.connect(self.folder / "t.sqlite")
        try:
            rows = db.execute("SELECT id, body FROM session_command WHERE kind='receipts' "
                              "ORDER BY rowid").fetchall()
        finally:
            db.close()
        kept = [(ident, json.loads(body)) for ident, body in rows]
        return [(ident, body) for ident, body in kept if body.get("kind") != "refusal"]


def _answers(state):
    return [row["id"] for row in state["authored"]["actions"]
            if row["id"].startswith("answer-") and not row["blocked"]]


def _pick(table, state):
    """One seed always answers alike, and the next one answers otherwise. A book without
    dice misses only that way."""
    found = _answers(state)
    return found[table.seed % len(found)]


def _play(table, stop=False):
    """Press the book's action and answer what it asks. With `stop`, the program is
    killed while the first question is open."""
    for action in FIRST.get(table.game, []):
        status, state = table.press(action)
        assert status == 200, (table.game, state)
        while _answers(state):
            status, state = table.press(_pick(table, state))
    status, state = table.press(PLAYED[table.game])
    assert status == 200, (table.game, state)
    asked = bool(_answers(state))
    assert asked != (table.game in AT_ONCE), table.game
    if stop and asked:
        before = table.everyone()
        kept = table.saved()
        table.close()
        table.open()
        assert table.everyone() == before, table.game
        assert table.saved() == kept, table.game
        # The question is Ada's alone.
        assert not _answers(before["bo"])
        assert table.press(_answers(state)[0], "bo")[0] == 400
        assert table.saved() == kept, table.game
    while _answers(state):
        status, state = table.press(_pick(table, state), ident=f"last-{table.count}")
        assert status == 200, (table.game, state)


def _ended(table):
    """Whether the action came off, by its own result."""
    applied = table.settled()[-1][1]["applied"]
    came_off = bool(applied["outputs"]["success"])
    assert applied["receipt"]["resolution"]["hit"] == came_off, table.game
    return came_off


def _matrix(folder, game):
    ends = {}
    for seed in range(1, 60):
        table = Table(folder / f"{seed}", game, seed)
        try:
            _play(table)
            came_off = _ended(table)
            if came_off in ends:
                continue
            ends[came_off] = _digest(table)
        finally:
            table.close()
        # The same seed gives the same game, and a killed table goes on with it.
        again = Table(folder / f"{seed}-again", game, seed)
        try:
            _play(again, stop=True)
            assert _ended(again) == came_off, (game, seed)
            assert _digest(again) == ends[came_off], (game, seed)
            _refused(again)
            _repeated(again)
            _reloaded(again)
        finally:
            again.close()
        if len(ends) == 2:
            return
    raise AssertionError(f"{game} never had both a success and a miss: {list(ends)}")


def _digest(table):
    kept = table.saved()
    session = {key: value for key, value in kept["session"].items() if key != "command_log"}
    session.pop("trace", None)
    text = json.dumps([kept.get("progress"), session, kept.get("last_rolls")], sort_keys=True)
    # A command's own name is in what it made. The two runs number theirs alike.
    return hashlib.sha256(text.encode()).hexdigest()


def _refused(table):
    """What a seat may not press changes nothing and rolls nothing."""
    before, kept, told = table.everyone(), table.saved(), len(table.settled())
    shut = [row["id"] for row in before["ada"]["authored"]["actions"] if row["blocked"]]
    for action in ["no-such-rule", *shut[:3]]:
        status, state = table.press(action)
        assert status == 400 and state["error"], (table.game, action)
    # Bo cannot act for Ada, whatever the request says.
    status, _ = table.desks["bo"].ask("/api/act", {
        "type": "play", "procedure": "no-such-rule", "actor": "ada", "command_id": "forged"})
    assert status == 400
    assert table.saved() == kept, table.game
    assert table.everyone() == before, table.game
    assert len(table.settled()) == told, table.game


def _repeated(table):
    """The same command sent twice is one command."""
    kept, rows = table.saved(), table.settled()
    ident, last = rows[-1]
    asked = last["payload"]
    pressed = asked.get("procedure") or PLAYED[table.game]
    table.desks["ada"].ask("/api/act", {
        "type": "kernel_action", "action": pressed, "command_id": ident})
    assert table.saved() == kept, table.game
    assert [row[0] for row in table.settled()] == [row[0] for row in rows], table.game


def _reloaded(table):
    """A table that is killed and opened again shows every desk what it showed."""
    before, kept, told = table.everyone(), table.saved(), table.settled()
    # The GM's secret is on the GM's desk and on no other.
    assert "The floor is false." in json.dumps(before["gm"])
    for seat in ("ada", "bo"):
        assert "The floor is false." not in json.dumps(before[seat])
    table.close()
    table.open()
    assert table.everyone() == before, table.game
    assert table.saved() == kept, table.game
    assert table.settled() == told, table.game


@pytest.mark.parametrize("part", range(5))
def test_every_shipped_book_succeeds_misses_refuses_and_survives(tmp_path, part):
    games = sorted(PLAYED)[part::5]
    with ThreadPoolExecutor(3) as pool:
        for done in [pool.submit(_matrix, tmp_path / game, game) for game in games]:
            done.result()
