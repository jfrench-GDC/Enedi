"""A pinned Dicebound table and an unpinned one give the same result.

Each case plays the same action with the same dice on both, so the catalogue
engine is the expected value.
"""

import copy
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, dicebound_play, systems
from dmcore.engine import Engine
from dmcore.scenario import load_scenario
from dmcore.session import execute_action
from dmcore.state import StateStore
from tests._util import FakeRoller
from tests.test_dicebound import DOCK, dock, townsman_here, warp

# The rules check runs from the repository root, the engine suite from here.
DOCK_FILE = str(Path(__file__).resolve().parents[1] / DOCK)


def table(pinned, **rules):
    """The dock with its tools found, on a book tuned by ``rules``."""
    whole = systems.profile_for

    def tuned(name=None, **kwargs):
        profile = copy.deepcopy(whole(name, **kwargs))
        profile.setdefault("rules", {}).update(rules)
        return profile

    patcher = patch.object(systems, "profile_for", tuned)
    patcher.start()
    try:
        campaign = load_scenario(DOCK_FILE).build_campaign("parity")
        campaign.runtime = {
            key: value for key, value in campaign.runtime.items() if key != "dicebound"
        }
        if pinned:
            campaign.runtime["dicebound"] = dicebound_play.catalog_pin(tuned("dicebound"))
        store = StateStore(enable_mirror=False)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller())
        yield engine
        store.close()
    finally:
        patcher.stop()


def both(play, **rules):
    """Play one case on the pin and on the catalogue."""
    answers = []
    for pinned in (True, False):
        for engine in table(pinned, **rules):
            answers.append(play(engine))
            assert (dicebound_play.pinned(engine) is not None) is pinned
    return answers


def place_clocks(engine, *clocks):
    here = engine.campaign.entities[engine.campaign.current_location]
    here.data.pop("clock", None)
    here.data["clocks"] = [
        {"id": f"clock-{index}", "on": {"kind": "place_round"}, "shape": "schedule",
         "pauses_away": True, "beats": copy.deepcopy(beats)}
        for index, beats in enumerate(clocks)
    ]


def ailments(engine):
    return sorted(str(row.get("name") or "") for row in engine._ailments(engine._resolve("pc")))


def status(name, after, **extra):
    return {"after": after, "op": "status", "status": name, "text": f"{name} comes.", **extra}


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class CatalogueParity(unittest.TestCase):
    def clock_case(self, *clocks, faces=(1, 1, 1, 1), rounds=1):
        def play(engine):
            place_clocks(engine, *clocks)
            engine._resolve("pc").data["sanity"] = 10
            for _ in range(rounds):
                engine.roller = FakeRoller(faces=list(faces))
                execute_action({"type": "roll_round", "actor": "pc"}, engine)
            return ailments(engine)
        return both(play)

    def test_two_beats_due_together_both_fire(self):
        pinned, catalogue = self.clock_case(
            [status("Shaken", 1), status("Chilled", 1), status("Doomed", 9)])
        self.assertEqual(catalogue, ["Chilled", "Shaken"])
        self.assertEqual(pinned, catalogue)

    def test_a_second_clock_at_the_place_counts_too(self):
        pinned, catalogue = self.clock_case([status("Shaken", 1)], [status("Chilled", 1)])
        self.assertEqual(catalogue, ["Chilled", "Shaken"])
        self.assertEqual(pinned, catalogue)

    def test_a_beat_that_misses_its_chance_does_nothing(self):
        for face, expected in ((90, []), (10, ["Shaken"])):
            pinned, catalogue = self.clock_case(
                [status("Shaken", 1, chance=50)], faces=(1, 1, 1, 1, face))
            self.assertEqual(catalogue, expected)
            self.assertEqual(pinned, catalogue)

    def darkness(self, severity, sanity):
        def play(engine):
            warp(engine, "the-causeway")
            here = engine.campaign.entities["the-causeway"]
            here.data["environment"] = "darkness"
            here.data["weather"] = []
            engine._resolve("pc").data["sanity"] = 10
            engine.roller = FakeRoller(faces=[1, 1, 1, 1])
            execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
            return int(engine._resolve("pc").data["sanity"])
        return both(play, env_severity=severity, env_sanity=sanity)

    def test_darkness_costs_what_the_authored_ladder_says(self):
        toll = {"dim": 0, "fog": -1, "darkness": -2, "void": -6}
        for severity in (
            {"dim": 0, "fog": 1, "darkness": 2},
            {"dim": 0, "darkness": 1, "fog": 2},
            {"dim": 0, "fog": 1, "darkness": 1},
            {"dim": 0, "fog": 1, "darkness": 2, "void": 3},
        ):
            with self.subTest(severity=severity):
                pinned, catalogue = self.darkness(severity, toll)
                self.assertLess(catalogue, 10)
                self.assertEqual(pinned, catalogue)

    def test_mark_damage_rounds_the_same_way(self):
        for damage, mult in ((3, 1.5), (5, 0.5), (200, 1.005), (7, 1.0), (4, 2)):
            with self.subTest(damage=damage, mult=mult):
                _, engine, _ = dock(armed=True)
                foe = townsman_here(engine, hp=900)
                scaled, _ = dicebound_play._scale_on_pin(
                    engine, "pc", damage, foe, {"damage_mult": mult})
                self.assertEqual(scaled, int(round(damage * mult)))

    def test_hit_points_past_999_survive_a_blow(self):
        def play(engine):
            here = engine.campaign.entities[engine.campaign.current_location]
            here.data["environment"] = "lit"
            foe = townsman_here(engine, hp=2500)
            engine._ensure_fight(engine._resolve("pc"))
            engine._resolve("pc").data["pool"] = {"Brawn": 1}
            engine.roller = FakeRoller(faces=[15])
            execute_action({"type": "strike", "actor": "pc", "target": "red townsman", "attribute": "Brawn"}, engine)
            return foe.hp
        pinned, catalogue = both(play)
        self.assertTrue(2400 < catalogue < 2500, catalogue)
        self.assertEqual(pinned, catalogue)


if __name__ == "__main__":
    unittest.main()
