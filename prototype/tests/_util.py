"""Shared test helpers.

The key tool here is :class:`FakeRoller`: it returns *prescribed* dice outcomes,
so tests of the combat / check paths are fully deterministic — no dependence on a
seed landing on a useful number. This is what lets us assert, e.g., that a natural
20 is a critical hit that doubles damage.
"""
from __future__ import annotations

import os
import threading
import unittest

from dmcore.dice import Roll
from dmcore.engine import Engine
from dmcore.scenario import load_scenario
from dmcore.state import StateStore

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


def make_campaign(scenario_path: str = "scenarios/ember_hollow.yaml",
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
        m = re.match(r"^(\d*)d(\d+)", formula.strip())
        count = int(m.group(1)) if m and m.group(1) else 1
        sides = int(m.group(2)) if m else 20
        faces = []
        for _ in range(count):
            # A fallback face must be legal for the die: 10 on a d20, but 4 on a d4
            # (a '10' on a d4 would silently make enemy damage absurd).
            faces.append(self.queue.pop(0) if self.queue else min(10, sides))
        r = Roll(formula=formula, dice=tuple(faces), modifier=0, kept=tuple(faces))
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
