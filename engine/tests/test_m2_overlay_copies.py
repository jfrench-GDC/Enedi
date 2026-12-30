"""Vampire, World of Darkness and Relay Compact reuse the Storyteller and Quorum procedures.

Each overlay document is the original one under its own revision, so the original
file's tests cover the play. If a document stops being a copy, the first test here
fails, and that overlay needs its own play tests again. What the catalogue does with
an overlay is still checked for each one: here, and in ``test_m2_relay_*.py``.
"""

import copy
import unittest

from dmcore import blank_play, engines, systems
from dmcore.engine import Engine
from dmcore.scenario import Scenario

from tests._util import FakeRoller

# Faces with no successes and no ones miss. Ones with nothing left botch.
# Two successes with no ones soak by two. One success after a cancel soaks by one.
MISS = [2, 3, 4, 5, 2]
BOTCH = [1, 1, 2, 3, 4]
HIT = [6, 7, 2, 3, 4]
CANCEL_HIT = [1, 6, 7, 2, 3]
FULL_CANCEL = [1, 1, 6, 2, 3]
DIFFICULTY = 6
ADA_STA = 3
BO_STA = 2
ADA_ATHLETICS = 2
BO_ATHLETICS = 3


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "attributes": {"Dexterity": 2, "Stamina": ADA_STA, "Wits": 2},
            "skills": {"Athletics": ADA_ATHLETICS, "Brawl": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "attributes": {"Dexterity": 1, "Stamina": BO_STA, "Wits": 1},
            "skills": {"Athletics": BO_ATHLETICS, "Brawl": 0},
        },
    ]


def _catalog_engine(ruleset, faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": ruleset, "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(),
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces)
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "attributes": copy.deepcopy(data.get("attributes")),
        "skills": copy.deepcopy(data.get("skills")),
        "conditions": list(data.get("conditions") or []),
        "health_marked": data.get("health_marked"),
    }


COPIES = [
    ("storyteller", "vampire", "roll", [{}, {"difficulty": 7, "dice": 3}]),
    ("storyteller", "vampire", "soak", [{}, {"difficulty": 7, "dice": 3}]),
    ("storyteller", "vampire", "explode", [{}, {"difficulty": 6, "again": 9, "dice": 5}]),
    ("storyteller", "vampire", "again", [{}, {"difficulty": 6, "again": 9, "dice": 5}]),
    ("storyteller", "wod", "roll", [{}, {"difficulty": 7, "dice": 3}]),
    ("storyteller", "wod", "soak", [{}, {"difficulty": 7, "dice": 3}]),
    ("storyteller", "wod", "explode", [{}, {"difficulty": 6, "again": 9, "dice": 5}]),
    ("storyteller", "wod", "again", [{}, {"difficulty": 6, "again": 9, "dice": 5}]),
    ("quorum", "relay", "retrieve", [{}, {"opacity": 5, "bonus": 2}]),
    ("quorum", "relay", "seal", [{}, {"empty": True}]),
    ("quorum", "relay", "drift", [{}, {"ungrounded": 2, "peeked": 1, "max_drift": 4}]),
    ("quorum", "relay", "win", [{}, {"peeked": 1, "max_drift": 2, "matching_seals": 2}]),
]


class OverlayCopies(unittest.TestCase):
    def test_each_overlay_document_is_the_original_under_its_own_revision(self):
        for original, overlay, move, choices in COPIES:
            for choice in choices:
                with self.subTest(overlay=overlay, move=move, choice=choice):
                    first = getattr(blank_play, f"{original}_{move}_document")(**choice)
                    copied = getattr(blank_play, f"{overlay}_{move}_document")(**choice)
                    self.assertNotEqual(copied.pop("revision"), first.pop("revision"))
                    self.assertEqual(copied, first)

    def test_catalog_soak_and_system_check_still_work_on_each_storyteller_overlay(self):
        for ruleset in ("vampire-masquerade", "world-of-darkness"):
            with self.subTest(ruleset=ruleset):
                self._soak_and_check(ruleset)

    def _soak_and_check(self, ruleset):
        engine = _catalog_engine(ruleset, MISS + HIT)
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        missed = engines.storyteller.soak(MISS, difficulty=DIFFICULTY)
        self.assertFalse(missed.success)
        self.assertEqual(missed.level, "fail")
        self.assertEqual(missed.total, 0)
        self.assertEqual(missed.detail["ones"], 0)

        soaked = engines.storyteller.soak(HIT, difficulty=DIFFICULTY)
        self.assertTrue(soaked.success)
        self.assertEqual(soaked.total, 2)
        self.assertEqual(soaked.detail["ones"], 0)

        cancelled = engines.storyteller.soak(CANCEL_HIT, difficulty=DIFFICULTY)
        self.assertTrue(cancelled.success)
        self.assertEqual(cancelled.total, 1)
        self.assertEqual(cancelled.detail["ones"], 1)

        botched = engines.storyteller.soak(BOTCH, difficulty=DIFFICULTY)
        self.assertFalse(botched.success)
        self.assertEqual(botched.level, "botch")
        self.assertEqual(botched.total, 0)

        full = engines.storyteller.soak(FULL_CANCEL, difficulty=DIFFICULTY)
        self.assertFalse(full.success)
        self.assertEqual(full.level, "botch")
        self.assertEqual(full.total, 0)

        check = engine.system_check("ada", "Stamina+Athletics", dc=DIFFICULTY)
        self.assertEqual(check.detail["dice"], MISS)
        self.assertFalse(check.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        hit_check = engine.system_check("ada", "Stamina+Athletics", dc=DIFFICULTY)
        self.assertEqual(hit_check.detail["dice"], HIT)
        self.assertTrue(hit_check.success)
        self.assertEqual(hit_check.total, 2)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)
        self.assertEqual(
            engine._resolve("ada").data["attributes"]["Stamina"], ADA_STA,
        )
        self.assertEqual(
            engine._resolve("bo").data["attributes"]["Stamina"], BO_STA,
        )
        will = engines.storyteller.willpower_success(0, spent=1)
        self.assertTrue(will.success)
        self.assertEqual(will.total, 1)
        exploded = engines.storyteller.roll([10, 8, 9], difficulty=8, again=10)
        self.assertEqual(exploded.total, 3)
        self.assertEqual(engines.storyteller.health_penalty(2), -1)
        runtime = systems.resolve_runtime(ruleset)
        self.assertEqual(runtime["kind"], "authored")
        self.assertNotEqual(runtime["kind"], "procedures")
