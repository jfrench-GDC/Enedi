"""Shared test helpers.

The key tool here is :class:`FakeRoller`: it returns *prescribed* dice outcomes,
so tests of the combat / check paths are fully deterministic — no dependence on a
seed landing on a useful number. This is what lets us assert, e.g., that a natural
20 is a critical hit that doubles damage.
"""
from __future__ import annotations

import os
import shutil
import sqlite3
import threading
import unittest
from contextlib import closing

from dmcore.dice import Roll
from dmcore.engine import Engine
from dmcore.scenario import load_scenario
from dmcore.state import StateStore


def hold_presence_stream(opener, url: str):
    """Keep a claimed seat or GM desk attached for the rest of an HTTP test."""
    response = opener.open(url, timeout=5)
    while True:
        line = response.fp.readline()
        if not line:
            raise AssertionError("presence stream closed before the first event")
        if line in (b"\n", b"\r\n"):
            break
    return response


def copy_scenario(src: str, dest_dir: str, name: str | None = None) -> str:
    """Copy a scenario YAML into ``dest_dir``, including a sibling ``journal_file``.

    Slipway (and any scenario with ``journal_file:``) refuses to load unless the
    journal sits next to the scenario path.
    """
    os.makedirs(dest_dir, exist_ok=True)
    dest = os.path.join(dest_dir, name or os.path.basename(src))
    shutil.copyfile(src, dest)
    try:
        import yaml
        with open(src, encoding="utf-8") as fh:
            head = yaml.safe_load(fh) or {}
    except Exception:
        head = {}
    rel = str((head or {}).get("journal_file") or "").strip()
    if rel and not os.path.isabs(rel):
        sibling = os.path.join(os.path.dirname(os.path.abspath(src)), rel)
        if os.path.isfile(sibling):
            shutil.copyfile(sibling, os.path.join(dest_dir, os.path.basename(rel)))
    return dest

# Keep open SQLite stores referenced until the test ends (prevents the
# "unclosed database" ResourceWarning from garbage collection), then close them.
_LOCAL = threading.local()


def _track(store):
    if not hasattr(_LOCAL, "stores"):
        _LOCAL.stores = []
    _LOCAL.stores.append(store)
    return store


def _drain():
    for s in getattr(_LOCAL, "stores", []):
        try:
            s.close()
        except Exception:
            pass
    _LOCAL.stores = []


class BaseTest(unittest.TestCase):
    """All engine/store tests inherit this so DB connections close cleanly."""

    def tearDown(self) -> None:
        _drain()


def make_campaign(scenario_path: str = "tests/python_games/scenarios/ember_hollow.yaml",
                  campaign_id: str = "test-camp",
                  db: str = ":memory:") -> tuple:
    """Load the default scenario, build a campaign, and return (scenario, engine, store)."""
    here = os.path.dirname(__file__)
    path = scenario_path if os.path.isabs(scenario_path) else os.path.join(here, "..", scenario_path)
    sc = load_scenario(path)
    store = _track(StateStore(db))
    c = sc.build_campaign(campaign_id)
    store.create_campaign(c)
    eng = Engine(c, store=store, roller=FakeRoller())
    return sc, eng, store


class FakeRoller:
    """A roller that pops prescribed faces (one value per die) in order.

    ``queue`` is a list of *faces* (ints). Each call to :meth:`roll` consumes as
    many faces as the formula has dice, builds a :class:`Roll`, and returns it.
    When the queue is empty it falls back to deterministic faces of 10 (a reliable
    'middle' roll that neither crits nor fumbles).
    """

    def __init__(self, faces=None):
        self.queue = list(faces) if faces else []
        self.history = []

    def roll(self, formula):
        import re
        text = str(formula or "").strip()
        m = re.match(r"^(\d*)d(\d+)([+-]\d+)?$", text, re.I)
        if not m:
            # Flat number or unknown — still consume nothing useful.
            m = re.match(r"^(\d*)d(\d+)", text, re.I)
        count = int(m.group(1)) if m and m.group(1) else 1
        sides = int(m.group(2)) if m else 20
        mod = int(m.group(3)) if m and m.group(3) else 0
        faces = []
        for _ in range(count):
            # Clamp queued values to the die so a leftover '10' meant for a d20
            # cannot silently become 10 damage on a d4. Allow 0 through: percentile
            # tests prescribe a units digit of 0, and `_percentile_digit` treats
            # face 0 the same as the d10 zero face.
            raw = self.queue.pop(0) if self.queue else min(10, sides)
            value = int(raw)
            if value == 0:
                faces.append(0)
            else:
                faces.append(max(1, min(value, sides)))
        r = Roll(formula=text, dice=tuple(faces), modifier=mod, kept=tuple(faces))
        self.history.append(r)
        return r


def signature(campaign):
    """A timestamp-free state signature, for comparing 'before' and 'after'.

    Two equal signatures mean the world is identical except for volatile
    timestamps — which is exactly the property a *rejected* action must preserve.
    """
    s = campaign.state_signature()
    for key in ("created_at", "updated_at"):
        s.pop(key, None)
    # drop volatile timestamps inside the append-only logs without dropping rows
    for r in s.get("rolls", []):
        r.pop("ts", None)
    for ev in s.get("events", []):
        ev.pop("ts", None)
    return s


def save_on_the_python_rules(database, scenario, campaign: str) -> None:
    """Leave a built-in game's save that is pinned to the Python rules, which
    the host refuses to open."""
    from dmcore.serve import build_app

    app = build_app(str(scenario), db=f"{database}.catalog.sqlite", campaign_id=campaign, seed=5, manual=True)
    app.engine.campaign.procedure_state = {**(app.engine.campaign.procedure_state or {}), "executor": "python"}
    app.engine._save()
    app.engine.store.close()


WRITTEN_TABLE = (
    "id: room\ntitle: Room\nstarting_location: hall\n"
    "locations:\n- id: hall\n  name: Hall\nparty:\n- id: pc\n"
    "procedures:\n- id: mark\n  player_action: true\n  steps:\n"
    "  - op: set\n    name: found\n    type: number\n    value: {lit: 1}\n"
)


def refused_unchanged(database, campaign: str) -> str:
    """The words the table host refuses a written game's save with, after
    checking that every byte beside the save is what it was."""
    from pathlib import Path

    import enedi_core

    folder = Path(database).parent
    scenario = folder / "written-table.yaml"
    with closing(sqlite3.connect(database)) as file:
        (played,), = file.execute("SELECT scenario_id FROM campaigns WHERE id = ?", (campaign,))
    if played != campaign:
        # A table that goes to another written game leaves this save waiting.
        scenario.write_text(WRITTEN_TABLE.replace("id: room", "id: another-game", 1), encoding="utf-8")
        enedi_core.refuse_old_save(str(scenario), str(database), campaign)
    scenario.write_text(WRITTEN_TABLE.replace("id: room", f"id: {played}", 1), encoding="utf-8")
    files = {path: path.read_bytes() for path in folder.iterdir() if path.is_file()}
    try:
        enedi_core.refuse_old_save(str(scenario), str(database), campaign)
    except ValueError as refused:
        assert {path: path.read_bytes() for path in folder.iterdir() if path.is_file()} == files
        return str(refused)
    raise AssertionError(f"{campaign} was not refused")
