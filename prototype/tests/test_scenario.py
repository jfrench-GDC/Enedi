"""Scenario loading and validation.

The validator is the 'find disconnected locations' / 'missing reference' check the
concept asks for, expressed as a tiny demonstration of a living-world-graph
sanity check. The shipped scenario must validate clean.
"""
import os
import unittest

from dmcore.scenario import Scenario, load_scenario
from dmcore.state import Edge


SCEN = os.path.join(os.path.dirname(__file__), "..", "scenarios", "ember_hollow.yaml")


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


if __name__ == "__main__":
    unittest.main()
