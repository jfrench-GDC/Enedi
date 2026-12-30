"""Roll 1d6, add this seat's retrieve bonus, and meet the opacity.

The catalog overlay decision is recorded here before a procedures campaign
plays it. d6 + bonus ≥ opacity succeeds. Margin ≥ 3 is style on the catalog.
A seated miss leaves the mark and hit points alone. The other seat's bonus is
not read. Frame digest, recount_drift, consensus_sealed, win_predicate, and
quorum_move (including frame sealing) stay on the declarative relay-compact
overlay. Relay Compact stays declarative quorum_v1, not a procedures builtin.
"""

import copy
import unittest

from dmcore import engines, systems
from dmcore.engine import Engine
from dmcore.scenario import Scenario

from tests._util import FakeRoller

# Seed 7's first two d6s are 3 then 2. Ada's composer bonus 0 misses 4.
# Bo's scout bonus 2 ties at 4.
OPACITY = 4
ADA_BONUS = 0
BO_BONUS = 2
ADA_ROLE = "composer"
BO_ROLE = "scout"
ATTENTION = 5


def _party(*, ada_role=ADA_ROLE, bo_role=BO_ROLE, attention=ATTENTION):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "role": ada_role, "attention": attention, "refresh_attention": attention,
            "abilities": {"STR": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "max_hp": 11,
            "role": bo_role, "attention": attention, "refresh_attention": attention,
            "abilities": {"STR": 2},
        },
    ]


def _catalog_engine(faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "relay-compact", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(),
        "facts": [{"id": "relay.status", "text": "Relay online"}],
        "quorum": {
            "ticks": 6, "opacity": OPACITY, "max_drift": 9,
            "cache": [
                {"id": "arrival.vector", "text": "Bearing 041"},
                {"id": "hold.tone", "text": "Hold tone clear"},
            ],
        },
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces)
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


class PythonRelayRetrieve(unittest.TestCase):
    """The catalog overlay decision, recorded before the procedures route plays it."""

    def test_a_tie_retrieves_and_style_is_a_catalog_label(self):
        engine = _catalog_engine([3, 2, 6])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)
        cache_before = list(engine._quorum_state()["cache"])
        ledger_before = len(engine._quorum_state()["ledger"])

        missed = engine.quorum_move("ada", "retrieve")
        check = missed["check"]
        self.assertEqual(check["natural"], 3)
        self.assertEqual(check["modifier"], ADA_BONUS)
        self.assertEqual(check["total"], 3)
        self.assertEqual(check["margin"], -1)
        self.assertEqual(check["level"], "fail")
        self.assertFalse(check["success"])
        self.assertEqual(missed.get("note"), "retrieve failed — cache undisturbed")
        self.assertEqual(engine._quorum_state()["cache"], cache_before)
        ada_after = _sheet(engine, "ada")
        self.assertEqual(ada_after["role"], ada["role"])
        self.assertEqual(ada_after["hp"], ada["hp"])
        self.assertEqual(ada_after["attention"], ada["attention"] - 2)
        self.assertEqual(_sheet(engine, "bo"), bo)

        made = engine.quorum_move("bo", "retrieve")
        check = made["check"]
        self.assertEqual(check["natural"], 2)
        self.assertEqual(check["modifier"], BO_BONUS)
        self.assertEqual(check["total"], OPACITY)
        self.assertEqual(check["margin"], 0)
        self.assertEqual(check["level"], "success")
        self.assertTrue(check["success"])
        self.assertEqual(made["fact"]["id"], "arrival.vector")
        self.assertEqual(len(engine._quorum_state()["ledger"]), ledger_before + 1)
        self.assertEqual(
            [row["id"] for row in engine._quorum_state()["cache"]],
            ["hold.tone"],
        )
        bo_after = _sheet(engine, "bo")
        self.assertEqual(bo_after["role"], bo["role"])
        self.assertEqual(bo_after["hp"], bo["hp"])
        self.assertEqual(bo_after["attention"], bo["attention"] - 2)
        self.assertGreater(len(engine.campaign.event_log), events)

        style = engines.quorum.retrieve(6, 3, bonus=0)
        self.assertTrue(style.success)
        self.assertEqual(style.level, "style")
        self.assertEqual(style.margin, 3)
        scout = engines.quorum.retrieve(2, 4, bonus=2)
        self.assertTrue(scout.success)
        self.assertEqual(scout.total, 4)
        self.assertEqual(scout.modifier, 2)

        # Frame sealing and the rest of the protocol stay on the catalog overlay.
        digest = engines.quorum.frame_digest([
            {"id": "w1", "text": "Carrier holds", "cites": ["a"], "gap": False},
        ])
        self.assertTrue(isinstance(digest, str) and digest)
        self.assertEqual(
            engines.quorum.recount_drift([{"cites": [], "gap": False}]),
            1,
        )
        self.assertFalse(engines.quorum.consensus_sealed({}, ["ada", "bo"], digest))
        self.assertFalse(engines.quorum.win_predicate({}, ["ada", "bo"]))
        self.assertEqual(
            systems.resolve_runtime("relay-compact")["kind"],
            "declarative",
        )

    def test_the_acting_bonus_is_read_and_the_other_seat_is_not(self):
        engine = _catalog_engine([3])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        missed = engine.quorum_move("ada", "retrieve")
        check = missed["check"]
        self.assertEqual(check["natural"], 3)
        self.assertEqual(check["modifier"], ADA_BONUS)
        self.assertEqual(check["total"], 3)
        self.assertFalse(check["success"])
        ada_after = _sheet(engine, "ada")
        self.assertEqual(ada_after["role"], ada["role"])
        self.assertEqual(ada_after["hp"], ada["hp"])
        self.assertEqual(ada_after["attention"], ada["attention"] - 2)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)
        self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
