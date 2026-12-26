"""New Dicebound tables play the pool, a face, and a fist on the Rust pin.

A save whose runtime has no Dicebound document stays on the catalog engine.
The dock clock and the enemy blow still follow the opened pool; those later
decisions are not this pin's procedure steps.
"""

import copy
import unittest

from dmcore import core_bridge
from dmcore.engine import Engine, EngineError
from dmcore.session import execute_action
from dmcore.state import StateStore
from tests._util import FakeRoller
from tests.test_dicebound import dock, townsman_here


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class DiceboundRoutes(unittest.TestCase):
    def test_a_new_dock_table_pins_the_dicebound_document(self):
        _, engine, _ = dock()
        held = engine.campaign.runtime.get("dicebound")
        self.assertEqual(engine.campaign.runtime.get("kind"), "checks")
        self.assertEqual(held.get("kind"), "procedures")
        self.assertEqual(held.get("revision"), "dicebound-routes-1")
        ids = [row["id"] for row in held["document"]["procedures"]]
        self.assertEqual(ids, ["open_pool", "change_face", "strike_brawn", "strike_finesse"])

    def test_opening_the_pool_uses_the_shown_faces_and_survives_reload(self):
        _, engine, store = dock()
        engine.roller = FakeRoller(faces=[1, 2, 1, 1])
        rolled = execute_action(
            {"type": "roll_round", "actor": "pc", "tick_clock": False}, engine,
        )
        self.assertEqual(rolled["pool"], {"Brawn": 2, "Vision": 1, "Insight": 1})
        self.assertEqual(
            [row["die"] for row in rolled["shown"]],
            ["iron", "glass", "bone", "ash"],
        )
        self.assertFalse(rolled.get("clock"))
        loaded = Engine(store.load_campaign(engine.campaign.id), store=store)
        self.assertEqual(loaded._resolve("pc").data.get("pool"), rolled["pool"])
        self.assertEqual(
            loaded.campaign.runtime["dicebound"]["digest"],
            engine.campaign.runtime["dicebound"]["digest"],
        )

    def test_a_blank_face_takes_one_point_and_a_full_face_stays_put(self):
        _, engine, store = dock()
        pc = engine._resolve("pc")
        pc.data["face_points"] = 1
        before = copy.deepcopy(pc.data["dice"])
        spent = execute_action(
            {"type": "spend_face", "actor": "pc", "die": "iron", "face": 3, "attribute": "Insight"},
            engine,
        )
        self.assertEqual(spent["face_now"], {"Insight": 1})
        self.assertEqual(spent["face_points"], 0)
        self.assertEqual(pc.data["dice"][0]["faces"][3], {"Insight": 1})
        loaded = Engine(store.load_campaign(engine.campaign.id), store=store)
        self.assertEqual(loaded._resolve("pc").data["dice"][0]["faces"][3], {"Insight": 1})
        pc.data["face_points"] = 1
        held = copy.deepcopy(pc.data["dice"])
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "spend_face", "actor": "pc", "die": "iron", "face": 0, "attribute": "Brawn"},
                engine,
            )
        self.assertEqual(pc.data["dice"], held)
        self.assertEqual(pc.data["face_points"], 1)

    def test_a_fist_spends_brawn_and_a_fifteen_hits_the_townsman(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        townsman_here(engine)
        pc.data["pool"] = {"Brawn": 2}
        engine.roller = FakeRoller(faces=[15])
        struck = execute_action(
            {"type": "strike", "actor": "pc", "target": "red townsman", "attribute": "Brawn"},
            engine,
        )
        self.assertEqual(struck["d20"], 15)
        self.assertTrue(struck["hit"])
        self.assertFalse(struck["critical"])
        self.assertEqual(struck["damage"], 1)
        self.assertEqual(pc.data["pool"], {"Brawn": 1})
        self.assertEqual(engine._resolve("enemy-Red Townsman").hp, 5)

    def test_an_unpinned_save_still_opens_the_pool_on_the_catalog(self):
        from pathlib import Path
        from dmcore.scenario import load_scenario
        from tests.test_dicebound import DOCK

        scenario = load_scenario(str(Path(__file__).resolve().parents[1] / DOCK))
        campaign = scenario.build_campaign("legacy-dock")
        runtime = dict(campaign.runtime)
        runtime.pop("dicebound")
        campaign.runtime = runtime
        store = StateStore(enable_mirror=False)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller(faces=[1, 2, 1, 1]))
        pool = engine.roll_round("pc", tick_clock=False)
        self.assertEqual(pool, {"Brawn": 2, "Vision": 1, "Insight": 1})
        self.assertNotIn("dicebound", engine.campaign.runtime)
        store.close()

    def test_a_combined_face_adds_every_pip(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        pc.data["dice"][0]["faces"][0] = {"Brawn": 2, "Insight": 1}
        engine.roller = FakeRoller(faces=[1, 4, 4, 4])
        rolled = execute_action(
            {"type": "roll_round", "actor": "pc", "tick_clock": False}, engine,
        )
        self.assertEqual(rolled["shown"][0]["face"], {"Brawn": 2, "Insight": 1})
        self.assertEqual(rolled["pool"].get("Brawn"), 2)
        self.assertEqual(rolled["pool"].get("Insight"), 1)


if __name__ == "__main__":
    unittest.main()
