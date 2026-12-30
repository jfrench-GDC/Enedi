"""Recount shared Relay Compact drift from the live Frame. No die.

The catalog overlay decision is recorded here before a procedures campaign
plays it. engines.quorum.recount_drift counts ungrounded warrants and adds 2
when peeked. The seated route writes that live total onto shared drift.
Relay Compact stays declarative quorum_v1.
"""

import unittest

from dmcore import engines
from dmcore.engine import Engine
from dmcore.scenario import Scenario

from tests._util import FakeRoller

MAX_DRIFT = 3
ADA_ROLE = "composer"
BO_ROLE = "scout"
SEED = "relay.status"


def _party(*, ada_role=ADA_ROLE, bo_role=BO_ROLE):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "role": ada_role, "attention": 5, "abilities": {"STR": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "max_hp": 11,
            "role": bo_role, "attention": 5, "abilities": {"STR": 2},
        },
    ]


def _engine():
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "relay-compact", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Hold the Frame"}],
        "facts": [{"id": SEED, "text": "Relay online"}],
        "party": _party(),
        "quorum": {
            "ticks": 4,
            "max_drift": MAX_DRIFT,
            "ledger": [{"id": SEED, "text": "Relay online"}],
        },
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller([])
    return engine


class PythonRelayDrift(unittest.TestCase):
    def test_catalog_recount_counts_ungrounded_warrants(self):
        engine = _engine()
        engine.quorum_move("ada", "propose", text="Loose rumour", cites=[], gap=True)
        closed = engine.quorum_move("bo", "pass")
        self.assertTrue(closed.get("pulse_closed"))
        self.assertEqual(
            engines.quorum.recount_drift([{"cites": [], "gap": False}]),
            1,
        )
        self.assertEqual(
            engines.quorum.recount_drift(
                [{"cites": [], "gap": False}], peeked=True,
            ),
            3,
        )
