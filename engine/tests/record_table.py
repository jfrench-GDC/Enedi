"""Keep what each built-in game's live table answered, once the Python table agreed.

``python -m pytest -p tests.record_table tests/test_catalogue_live_table.py``

This does for whole tables what ``record_play`` does for single actions. A
recording has the game's files, what each browser asked and was told, every
restart, what Stats was asked, and the rows of the save at the end.
``core/tests/recorded_tables.rs`` starts the real host, asks the same again and
needs no Python.
"""

from __future__ import annotations

import json
import os
import sqlite3
from contextlib import contextmanager
from pathlib import Path

import enedi_core
import pytest

from . import test_catalogue_live_table as live
from .record_play import FOLDER, _size, changed, packed

_ask, _open, _stats = live.Seat.ask, live._host, enedi_core.stats_query
# One ends in the Python table, two begin there, and the last one's dice are thrown anew each time.
NOT_KEPT = ("test_a_round_that_no_one_can_throw_does_not_hold_up_the_table",
            "test_a_roll_that_waited_on_the_python_table_is_thrown_here",
            "test_python_goes_on_from_a_table_that_rust_saved",
            "test_a_card_struggle_plays_the_same_live_without_python")
_kept: dict[str, dict[str, str]] = {}


class Tape:
    def __init__(self, folder: Path):
        self.folder, self.files, self.steps = folder, {}, []
        self.seats, self.told, self.saves = [], {}, set()

    def path(self, path) -> str:
        """Where a file is, from the game's own folder or from the shipped scenarios."""
        path = Path(path)
        if path.is_relative_to(self.folder):
            return str(path.relative_to(self.folder))
        return "shipped/" + str(path.relative_to(live.SCENARIOS))

    def keep(self, name: str) -> None:
        books = (self.folder / "rulesets").glob("*") if (self.folder / "rulesets").is_dir() else ()
        for file in [*books, *([] if name.startswith("shipped/") else [self.folder / name])]:
            self.files.setdefault(self.path(file), file.read_text(encoding="utf-8"))

    def plain(self, answer):
        """The answer as it is now, since a test may take things out of it later."""
        return json.loads(json.dumps(answer).replace(json.dumps(str(self.folder))[1:-1], "$folder"))

    def answer(self, key: str, answer):
        """What changed since the last answer of that kind."""
        before, self.told[key] = self.told.get(key), self.plain(answer)
        return changed(before, self.told[key])


_tape: Tape | None = None


def _heard(seat, path: str, body: dict | None = None):
    status, answer = _ask(seat, path, body)
    if _tape is not None:
        if seat not in _tape.seats:
            _tape.seats.append(seat)
        who = _tape.seats.index(seat)
        told = _tape.answer(f"{who} {path}", answer)
        _tape.steps.append({"ask": path, "who": who, "token": seat.token, "body": body,
                            "status": status, "told": told})
    return status, answer


@contextmanager
def _opened(scenario: Path, database: Path, *seats, gm: dict | None = None):
    with _open(scenario, database, *seats, gm=gm):
        if _tape is not None:
            name = _tape.path(scenario)
            _tape.keep(name)
            _tape.steps.append({"open": name, **({"gm": gm} if gm else {})})
            _tape.saves.add(Path(f"{database}.catalog.sqlite"))
        yield


def _asked(database: str, root: str, args: list[str]) -> str:
    answer = _stats(database, root, args)
    if _tape is not None and Path(database).name != "thrown.sqlite":  # Its dice differ each time.
        for at, word in enumerate(args):
            if args[at - 1] == "--scenario":
                name = _tape.path(word)
                _tape.keep(name)
                args = [*args[:at], name, *args[at + 1:]]
        if "batch" in args:
            _tape.saves.add(Path(database))
        _tape.steps.append({"stats": args, "save": Path(database).name,
                            "told": _tape.answer("stats", json.loads(answer))})
    return answer


def rows(database: Path) -> dict:
    """Every row of a save, by table, with written-out JSON opened."""
    with sqlite3.connect(database) as saved:
        saved.row_factory = sqlite3.Row
        names = [name for name, in saved.execute(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")]
        return {name: [{key: _open_json(row[key]) for key in row.keys()}
                       for row in saved.execute(f'SELECT * FROM "{name}"')] for name in names}


def _open_json(cell):
    if isinstance(cell, bytes):
        return cell.hex()
    if isinstance(cell, str) and cell[:1] in ("{", "["):
        try:
            return json.loads(cell)
        except ValueError:
            pass
    return cell


@pytest.hookimpl(wrapper=True)
def pytest_runtest_call(item):
    global _tape
    if "tmp_path" not in item.funcargs or item.originalname in NOT_KEPT:
        return (yield)
    _tape = Tape(item.funcargs["tmp_path"])
    live.Seat.ask, live._host, enedi_core.stats_query = _heard, _opened, _asked
    try:
        result = yield
        for database in sorted(_tape.saves):
            _tape.steps.append({"rows": database.name, "told": _tape.plain(rows(database))})
        text = json.dumps({"files": _tape.files, "steps": _tape.steps}, ensure_ascii=False,
                          separators=(",", ":"))
        if _tape.steps and "ask" not in _tape.steps[0]:  # A model's table opens another way.
            _kept.setdefault(item.path.stem, {})[f"{item.name}.json"] = text
            print(item.name, len(_tape.steps), "steps", len(text), "characters")
    finally:
        live.Seat.ask, live._host, enedi_core.stats_query = _ask, _open, _stats
        _tape = None
    return result


def pytest_sessionfinish():
    folder = FOLDER.parent / "recorded_tables"
    folder.mkdir(exist_ok=True)
    for name, shelf in _kept.items():
        path = folder / f"{name}{os.environ.get('ENEDI_PART', '')}.json.xz"
        path.write_bytes(packed(shelf))
        print(path.name, len(shelf), "entries", path.stat().st_size, "bytes", _size(shelf))
