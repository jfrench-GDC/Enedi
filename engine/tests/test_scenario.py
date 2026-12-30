"""Scenario loading and validation.

The validator is the 'find disconnected locations' / 'missing reference' check the
concept asks for, expressed as a tiny demonstration of a living-world-graph
sanity check. The shipped scenario must validate clean.
"""
import os
import unittest

from dmcore.scenario import Scenario, load_scenario
from dmcore.state import Edge


SCEN = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "ember_hollow.yaml")
REQUIEM = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml")


class TestShippedScenario(unittest.TestCase):
    def setUp(self):
        self.sc = load_scenario(SCEN)

    def test_validates_clean(self):
        issues = self.sc.validate()
        self.assertEqual(issues, [], f"unexpected issues: {issues}")

    def test_relationship_edge_built(self):
        c = self.sc.build_campaign("c")
        edges = {(e.src, e.relation, e.dst) for e in c.edges}
        self.assertIn(("halven", "reacts_to", "rescued_wren"), edges)

    def test_party_and_enemies_instantiated(self):
        c = self.sc.build_campaign("c")
        self.assertIn("pc", c.entities)
        self.assertIn("enemy-Ashward", c.entities)
        self.assertEqual(c.entities["pc"].hp, 12)
        # party inventory refs expanded to item objects
        inv = {i.get("name") for i in c.entities["pc"].inventory}
        self.assertIn("Signet Ring of the Hollow", inv)

    def test_objectives_registered(self):
        c = self.sc.build_campaign("c")
        self.assertIn("Reach the Hollow", c.objectives)
        self.assertEqual(c.objectives["Reach the Hollow"]["status"], "open")


class TestValidation(unittest.TestCase):
    def _make(self, **over):
        data = {
            "id": "t", "ruleset": "ember-lite", "starting_location": "a",
            "locations": [
                {"id": "a", "name": "A", "exits": ["b"]},
                {"id": "b", "name": "B"},
            ],
        }
        data.update(over)
        return Scenario.from_dict(data)

    def test_disconnected_location_flagged(self):
        sc = self._make(locations=[
            {"id": "a", "name": "A"},            # start, no exits
            {"id": "b", "name": "B"},            # unreachable
        ])
        issues = sc.validate()
        self.assertTrue(any("unreachable" in i for i in issues), issues)

    def test_dangling_encounter_location(self):
        sc = self._make(encounters=[
            {"id": "e1", "name": "E1", "location": "nowhere",
             "enemies": [{"name": "Goblin", "hp": 3, "ac": 10}]}
        ])
        issues = sc.validate()
        self.assertTrue(any("unknown location" in i for i in issues), issues)

    def test_unsupported_ruleset_flagged(self):
        sc = self._make(ruleset="dnd-5e")
        self.assertTrue(any("not supported" in i for i in sc.validate()))

    def test_missing_starting_location(self):
        sc = self._make(starting_location="")
        self.assertTrue(any("no starting_location" in i for i in sc.validate()))

    def test_unknown_clock_verb_is_flagged(self):
        sc = self._make(locations=[
            {"id": "a", "name": "A", "exits": ["b"],
             "clock": [{"after_round": 2, "do": "omen_meter"}]},
            {"id": "b", "name": "B", "exits": ["a"]},
        ])
        issues = sc.validate()
        self.assertTrue(any("not supported" in i for i in issues), issues)

    def test_cast_off_off_the_dock_is_flagged(self):
        sc = self._make(locations=[
            {"id": "a", "name": "A", "exits": ["b"],
             "clock": [{"after_round": 2, "do": "cast_off"}]},
            {"id": "b", "name": "B", "exits": ["a"]},
        ])
        issues = sc.validate()
        self.assertTrue(any("must not use cast_off" in i for i in issues), issues)


class TestRequiemCanon(unittest.TestCase):
    def setUp(self):
        self.sc = load_scenario(REQUIEM)

    def test_the_authored_town_validates(self):
        self.assertEqual(self.sc.validate(), [])

    def test_linger_clocks_are_authored_on_key_places(self):
        dock = self.sc.location("the-dock")
        self.assertEqual(
            [(b.get("after_round"), b.get("do")) for b in dock.clock],
            [(1, "note"), (2, "note"), (3, "cast_off"), (4, "climate"), (5, "close_in"), (6, "note")],
        )
        causeway = self.sc.location("the-causeway")
        self.assertEqual(
            [(b.get("after_round"), b.get("do")) for b in causeway.clock],
            [(1, "note"), (2, "note"), (3, "note")],
        )
        # ClickUp atmospheric linger beats (beyond fog/darkness toll) on key places.
        crypt = self.sc.location("the-crypt")
        self.assertEqual(crypt.clock[0].get("do"), "note")
        self.assertIn("mouse", (crypt.clock[0].get("text") or "").lower())
        tunnels = self.sc.location("the-smugglers-tunnels")
        self.assertEqual(
            [(b.get("after_round"), b.get("do")) for b in tunnels.clock],
            [(1, "note"), (3, "note")],
        )
        self.assertNotIn(
            "cast_off",
            {b.get("do") for loc in self.sc.locations.values() for b in (loc.clock or [])
             if loc.id != "the-dock"},
        )

    def test_the_people_keep_their_ids_and_take_their_names(self):
        self.assertEqual(self.sc.npcs["the-inn-keeper"].name, "Gideon Craddock")
        self.assertEqual(self.sc.npcs["the-abbey-minister"].name, "Father Malcolm Ainsley")
        self.assertEqual(self.sc.npcs["the-warehouse-night-watchman"].name, "Ewan Hale")
        self.assertEqual(self.sc.npcs["the-curio-shop-keeper"].name, "Mortimer Quilp")
        self.assertIn("anxious, superstitious", self.sc.npcs["the-captain"].personality)

    def test_charles_and_the_new_places_are_in_the_world(self):
        c = self.sc.build_campaign("c")
        self.assertIn("investigative journalist", c.entities["pc"].data["background"].lower())
        self.assertEqual(c.entities["enemy-The Bell-Horror"].name, "The Sealed Abomata")
        self.assertEqual(c.entities["enemy-Red Townsman"].name, "Red Townsman")
        self.assertIn("enemy-writhing-mass", c.entities)
        self.assertIsNotNone(self.sc.location("the-kiosk"))
        self.assertIn("the-kiosk", self.sc.location("the-causeway").exits)
        self.assertEqual(self.sc.location("the-causeway").environment, "fog")
        square = self.sc.location("the-town-square")
        self.assertEqual(
            set(square.exits),
            {"the-causeway", "the-side-street", "the-fish-market", "minster-abbey"},
        )
        self.assertNotIn("the-inn", square.exits)
        self.assertIn("the-inn", self.sc.location("the-side-street").exits)
        self.assertIn("the-garden", self.sc.location("the-back-alley").exits)


if __name__ == "__main__":
    unittest.main()
