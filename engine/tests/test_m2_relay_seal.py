"""Seal this Relay Compact seat to the live Frame digest. No die.

The catalog overlay decision is recorded here before a procedures campaign
plays it. Engine.quorum_move seal writes this seat's seal to
frame_digest(frame). A seated empty Frame is refused. Each seal writes the
live digest and raises the shared matching-seal count. Drift, win, and
retrieve stay on their own seated or catalog paths. Relay Compact stays
declarative quorum_v1.
"""

import copy
import unittest

from dmcore.engine import Engine
from dmcore.scenario import Scenario

from tests._util import FakeRoller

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
            "ledger": [{"id": SEED, "text": "Relay online"}],
        },
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller([])
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "role": data.get("role"),
        "attention": data.get("attention"),
        "modifiers": copy.deepcopy(data.get("modifiers")),
        "conditions": list(data.get("conditions") or []),
        "inventory": list(entity.inventory),
    }


class PythonRelaySeal(unittest.TestCase):
    """The catalog overlay decision, recorded before the procedures route plays it."""

    def test_seal_writes_this_seat_and_consensus_needs_every_seat(self):
        engine = _engine()
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        engine.quorum_move("ada", "propose", text="Relay holds", cites=[SEED])
        closed = engine.quorum_move("bo", "pass")
        self.assertTrue(closed.get("pulse_closed"))
        digest = closed["digest"]
        sealed = engine.quorum_move("ada", "seal")
        self.assertEqual(sealed["digest"], digest)
        self.assertEqual(sealed["seals"]["ada"], digest)
        self.assertNotIn("bo", sealed["seals"])
        self.assertEqual(_sheet(engine, "bo")["role"], bo["role"])
        locked = engine.quorum_move("bo", "seal")
        self.assertTrue(locked.get("locked"))
        self.assertEqual(engine.campaign.status, "won")
        self.assertEqual(ada["hp"], engine._resolve("ada").hp)
