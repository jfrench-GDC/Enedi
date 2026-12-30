"""Keep what each built-in game answered, once the Python rules agreed.

``python -m pytest -p tests.record_play tests/test_catalogue_play_parity.py``

Those tests ask the Rust table and the Python table the same thing and compare
the answers. With this plugin, every question and answer of a test that passed
is kept in ``core/tests/recorded``. ``core/tests/recorded_play.rs`` then asks
Rust the same questions again and needs no Python.

A game's next question holds almost the same campaign as its last answer, so
each value is kept as what changed since the one before.
"""

from __future__ import annotations

import hashlib
import json
import lzma
import os
from pathlib import Path

import enedi_core
import pytest

FOLDER = Path(__file__).resolve().parents[2] / "core" / "tests" / "recorded"
# What a question takes over from an earlier answer.
SAVED = ("campaign", "memory")
_play = enedi_core.play_catalogue
_heard: list[tuple[dict, object]] = []
_kept: dict[str, dict[str, str]] = {}


def _listen(request: str) -> str:
    answer = _play(request)
    _heard.append((json.loads(request), json.loads(answer)))
    return answer


def _size(value) -> int:
    return len(json.dumps(value, ensure_ascii=False))


def _same(old, new) -> bool:
    """Equal to the letter: 1 is not 1.0, and the order of the keys counts."""
    if type(old) is not type(new):
        return False
    if isinstance(old, dict):
        return len(old) == len(new) and all(
            one == other and _same(old[one], new[other]) for one, other in zip(old, new))
    if isinstance(old, list):
        return len(old) == len(new) and all(map(_same, old, new))
    return old == new


def _between(old, new) -> tuple[int, int]:
    """How much of the start and of the end the two share."""
    most, start, end = min(len(old), len(new)), 0, 0
    while start < most and _same(old[start], new[start]):
        start += 1
    while end < most - start and _same(old[-1 - end], new[-1 - end]):
        end += 1
    return start, end


def changed(old, new):
    """What to do to ``old`` to get ``new``, or None when they are the same."""
    if _same(old, new):
        return None
    ways = [{"is": new}]
    if isinstance(old, dict) and isinstance(new, dict):
        rows = {key: changed(old[key], row) if key in old else {"is": row} for key, row in new.items()}
        told = {"keys": {key: row for key, row in rows.items() if row is not None}}
        # The order of the keys is part of a campaign.
        stays = [key for key in old if key in new]
        if [*stays, *(key for key in new if key not in old)] != list(new):
            told["order"] = list(new)
        elif len(stays) < len(old):
            told["gone"] = [key for key in old if key not in new]
        ways.append(told)
    elif isinstance(old, str) and isinstance(new, str) and len(new) > 80:
        start, end = _between(old, new)
        ways.append({"at": start, "cut": len(old) - end - start, "put": new[start:len(new) - end]})
    elif isinstance(old, list) and isinstance(new, list) and old:
        start, end = _between(old, new)
        ways.append({"at": start, "cut": len(old) - end - start, "put": new[start:len(new) - end]})
        if len(new) < 1000:
            # A row past the end is told from the last one.
            rows = {str(at): changed(old[min(at, len(old) - 1)], row) for at, row in enumerate(new)}
            ways.append({"rows": {at: row for at, row in rows.items() if row is not None},
                         "long": len(new)})
    return min(ways, key=_size)


def _tape(shelf: dict[str, str]) -> str:
    """For each step: whether its campaign and memory go on from what was answered, what
    changed in the question, what changed in the answer, and which parts of the answer are too
    short for the next one to be told from, the parts there are, and whether it refused."""
    steps, asked, known = [], {}, {}
    for request, answer in _heard:
        for key in ("profile", "rules"):
            if key in request:
                text = json.dumps(request[key], ensure_ascii=False)
                name = hashlib.sha256(text.encode()).hexdigest()[:16]
                shelf[f"rules/{name}.json"] = text
                request[key] = name
        goes_on = {**asked, **{key: known[key] for key in SAVED if key in known}}
        question = min(([on, changed(base, request)]
                        for on, base in ((True, goes_on), (False, asked))), key=_size)
        asked = request
        if not isinstance(answer, dict):
            steps.append([*question, {"is": answer}, []])
            continue
        known.update({key: request[key] for key in SAVED if key in request})
        # A refusal shows the screen inside another answer.
        refused = isinstance(answer.get("body"), dict) and "state" in answer["body"]
        if refused:
            known["body"] = {"state": known.get("body")}
        told = changed({key: known.get(key) for key in answer}, answer)
        short = [key for key, row in answer.items()
                 if key not in SAVED and 2 * _size(row) < _size(known.get(key))]
        steps.append([*question, told, short, list(answer), refused])
        for key, row in answer.items():
            if key not in short:
                known[key] = row
        if refused:
            known["body"] = known["body"]["state"]
    return json.dumps(steps, ensure_ascii=False, separators=(",", ":"))


@pytest.hookimpl(wrapper=True)
def pytest_runtest_call(item):
    _heard.clear()
    enedi_core.play_catalogue = _listen
    try:
        result = yield
    finally:
        enedi_core.play_catalogue = _play
    if _heard:
        shelf = _kept.setdefault(item.path.stem, {})
        shelf[f"{item.name}.json"] = _tape(shelf)
    return result


def pytest_sessionfinish():
    FOLDER.mkdir(exist_ok=True)
    for name, shelf in _kept.items():
        # The parts of a run in several processes, told apart by ENEDI_PART.
        path = FOLDER / f"{name}{os.environ.get('ENEDI_PART', '')}.json.xz"
        path.write_bytes(packed(shelf))
        print(path.name, len(shelf), "entries", path.stat().st_size, "bytes")


def packed(shelf: dict[str, str]) -> bytes:
    rows = ",\n".join(f"{json.dumps(name)}: {text}" for name, text in sorted(shelf.items()))
    return lzma.compress(f"{{{rows}}}".encode(), preset=9)
