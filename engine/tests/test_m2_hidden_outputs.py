"""A finished rule never tells another seat a number it was not allowed to see."""

import json
import unittest

from dmcore import core_bridge, systems
from dmcore.engine import Engine
from dmcore.scenario import Scenario
from dmcore.session import _stored_receipt, execute_action
from dmcore.state import StateStore
from tests._util import FakeRoller


def _book(visibility):
    return {
        "version": 1, "revision": "1",
        "resources": [
            {"id": "shown", "label": "Shown", "min": 0, "max": 99, "initial": 10},
            {"id": "kept", "label": "Kept", "min": 0, "max": 99, "initial": 38,
             "visibility": visibility},
        ],
        "procedures": [{
            "id": "weigh", "label": "Weigh", "player_action": True,
            "steps": [
                {"op": "compare", "as": "margin", "left": {"ref": "resource.kept"},
                 "right": {"ref": "resource.shown"}},
                {"op": "commit"},
            ],
            "outputs": [{"name": "margin", "type": "number"}],
        }],
    }


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class HiddenOutputs(unittest.TestCase):
    def weigh(self, visibility):
        name = "hidden-" + visibility
        systems.save_profile({"id": name, "name": name, "family": "blank",
                              "procedures": _book(visibility), "procedures_intent": "replace",
                              "mechanics": {}})
        self.addCleanup(systems.delete_profile, name)
        store = StateStore(enable_mirror=False)
        self.addCleanup(store.close)
        scene = {
            "id": name + "-scene", "title": "Scales", "ruleset": name,
            "starting_location": "room", "locations": [{"id": "room", "name": "Room"}],
            "party": [{"id": "mara", "name": "Mara", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
        }
        campaign = Scenario.from_dict(scene).build_campaign(name + "-table", seed=7)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller())
        played = execute_action({"type": "kernel_action", "actor": "mara", "action": "weigh"}, engine)
        shared = json.dumps([
            {key: value for key, value in played.items() if key != "own"},
            _stored_receipt(engine, played),
            [row.payload for row in engine.campaign.event_log],
        ], default=str)
        return played, shared

    def test_an_open_number_is_shared(self):
        played, shared = self.weigh("public")
        self.assertEqual(played["margin"], 28)
        self.assertIn('"margin": 28', shared)

    def test_a_gm_number_reaches_nobody(self):
        played, shared = self.weigh("gm")
        self.assertNotIn("28", json.dumps(played))
        self.assertNotIn("margin", shared)

    def test_a_private_number_reaches_only_its_seat(self):
        played, shared = self.weigh("owner")
        self.assertEqual(played["own"]["margin"], 28)
        self.assertNotIn("margin", shared)


if __name__ == "__main__":
    unittest.main()
