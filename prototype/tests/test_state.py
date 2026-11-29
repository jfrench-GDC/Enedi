"""The persistent store: save/resume must be a faithful round-trip, and idempotent.

This is the 'SQLite graph' baseline the concept evaluates Mnestic against (O-012):
a campaign must be fully reconstructable from its rows, and re-saving must not
corrupt or duplicate state.
"""
import os
import tempfile
import unittest

from dmcore.state import StateStore, Campaign, Entity, Edge, Fact
from ._util import signature


class TestStoreRoundTrip(unittest.TestCase):
    def _build(self):
        c = Campaign(id="c1", scenario_id="s1", ruleset="ember-lite",
                     current_location="the-square")
        c.entities["pc"] = Entity(id="pc", kind="pc", name="Vessa",
                                  data={"hp": 12, "ac": 12, "inventory": [
                                      {"id": "ring", "name": "Ring"}]})
        c.edges.append(Edge("halven", "rescued_wren", "reacts_to",
                            {"note": "warms to rescuers"}))
        c.facts.append(Fact(id="f1", kind="world", text="the cold began three nights ago",
                            known_by=["halven"]))
        c.objectives["Reach the Hollow"] = {"status": "open"}
        return c

    def test_round_trip_equal(self):
        c = self._build()
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "s.sqlite")
            s1 = StateStore(path)
            s1.save(c)
            s1.close()
            s2 = StateStore(path)
            c2 = s2.load_campaign("c1")
            s2.close()
        self.assertEqual(signature(c), signature(c2))

    def test_idempotent_save_no_edge_duplication(self):
        c = self._build()
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "s.sqlite")
            s = StateStore(path)
            for _ in range(3):
                s.save(c)  # save repeatedly (the engine does this after every event)
            c2 = s.load_campaign("c1")
            s.close()
        # Three saves must not produce three copies of the edge.
        self.assertEqual(len(c2.edges), 1)
        self.assertEqual(len(c2.facts), 1)
        self.assertEqual(len(c2.entities), 1)

    def test_load_missing_raises(self):
        s = StateStore(":memory:")
        with self.assertRaises(KeyError):
            s.load_campaign("does-not-exist")
        s.close()

    def test_lists_preserved(self):
        c = self._build()
        s = StateStore(":memory:")
        s.save(c)
        c2 = s.load_campaign("c1")
        self.assertEqual(c2.entities["pc"].inventory, [{"id": "ring", "name": "Ring"}])
        self.assertEqual(c2.facts[0].known_by, ["halven"])
        s.close()


if __name__ == "__main__":
    unittest.main()
