"""Lock the Relay Compact Frame when live seals and drift clear the win. No die.

The catalog overlay decision is recorded here before a procedures campaign
plays it. A seated lock requires this seat's seal to match the live digest,
shared matching seals to meet the authored party size, shared drift under
max, and a grounded Frame. Relay Compact stays declarative quorum_v1.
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
        "objectives": [{"name": "Lock the Frame"}],
        "facts": [{"id": SEED, "text": "Relay online"}],
        "party": _party(),
        "quorum": {
            "ticks": 4,
            "ledger": [{"id": SEED, "text": "Relay online"}],
        },
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller([])
    return engine


class PythonRelayWin(unittest.TestCase):
    def test_catalog_pulse_close_locks_when_every_seat_seals(self):
        engine = _engine()
        engine.quorum_move("ada", "propose", text="Relay holds", cites=[SEED])
        engine.quorum_move("bo", "pass")
        engine.quorum_move("ada", "seal")
        locked = engine.quorum_move("bo", "seal")
        self.assertTrue(locked.get("locked"))
        self.assertEqual(engine.campaign.status, "won")
        self.assertTrue(
            engines.quorum.win_predicate(
                {
                    "ticks": 3,
                    "max_drift": MAX_DRIFT,
                    "drift": 0,
                    "frame": engine._quorum_state()["frame"],
                    "seals": locked["seals"],
                },
                ["ada", "bo"],
            ),
        )
