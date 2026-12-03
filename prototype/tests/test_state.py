"""The persistent store: save/resume must be a faithful round-trip, and idempotent.

This is the 'SQLite graph' baseline the concept evaluates Mnestic against (O-012):
a campaign must be fully reconstructable from its rows, and re-saving must not
corrupt or duplicate state.
"""
import os
import tempfile
import unittest
from unittest.mock import patch

from dmcore.state import StateStore, Campaign, Entity, Edge, Fact, RollRecord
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

    def test_failed_campaign_write_is_not_committed_by_a_later_save(self):
        store = StateStore(":memory:")
        self.addCleanup(store.close)
        campaign = self._build()
        store.save(campaign)
        campaign.current_location = "uncommitted"
        with patch.object(store, "_upsert_entities", side_effect=ValueError("injected")):
            with self.assertRaisesRegex(ValueError, "injected"):
                store.save(campaign)
        store.set_campaign_head("slot", "s1", "c1")
        self.assertEqual(store.load_campaign("c1").current_location, "the-square")

    def test_lists_preserved(self):
        c = self._build()
        s = StateStore(":memory:")
        s.save(c)
        c2 = s.load_campaign("c1")
        self.assertEqual(c2.entities["pc"].inventory, [{"id": "ring", "name": "Ring"}])
        self.assertEqual(c2.facts[0].known_by, ["halven"])
        s.close()

    def test_deleted_entities_edges_facts_do_not_resurrect(self):
        c = self._build()
        c.entities["ghost"] = Entity(id="ghost", kind="npc", name="Ghost")
        s = StateStore(":memory:")
        s.save(c)
        del c.entities["ghost"]
        c.edges.clear()
        c.facts.clear()
        s.save(c)
        c2 = s.load_campaign("c1")
        self.assertNotIn("ghost", c2.entities)
        self.assertEqual(c2.edges, [])
        self.assertEqual(c2.facts, [])
        s.close()

    def test_utterances_round_trip(self):
        c = self._build()
        c.utterances.append({
            "id": "utt_1", "role": "player", "who": "Vessa",
            "text": "I look around.", "ts": "2026-01-01T00:00:00Z",
        })
        s = StateStore(":memory:")
        s.save(c)
        c2 = s.load_campaign("c1")
        self.assertEqual(len(c2.utterances), 1)
        self.assertEqual(c2.utterances[0]["text"], "I look around.")
        self.assertEqual(signature(c), signature(c2))
        s.close()

    def test_roll_outcome_updates_on_resave(self):
        c = self._build()
        c.roll_log.append(RollRecord(
            id="r1", campaign_id="c1", ts="t", actor="pc",
            formula="1d20", total=15, dice=[15], purpose="strike",
            outcome=None,
        ))
        s = StateStore(":memory:")
        s.save(c)
        c.roll_log[0].outcome = "hit"
        s.save(c)
        c2 = s.load_campaign("c1")
        self.assertEqual(c2.roll_log[0].outcome, "hit")
        s.close()


if __name__ == "__main__":
    unittest.main()
