"""Each ruleset lists only the mechanics it has not already compiled."""

import unittest

from dmcore.systems import profile_for


class TestMechanicIndex(unittest.TestCase):
    def test_dicebound_runs_the_mapped_mechanics(self):
        profile = profile_for("dicebound")
        runnable = {row["id"]: row for row in profile["procedures"]["procedures"]}
        for ident in ("open_pool", "check", "gate", "attack", "boss_attack", "sanity_toll", "counter"):
            self.assertIn(ident, runnable)
        bind = runnable["bind"]
        self.assertEqual(bind["label"], "Bind a character")
        self.assertEqual(bind["group"], "Characters")
        self.assertNotEqual(bind["steps"][0]["op"], "note")
        self.assertIn("value.point_budget", str(bind["steps"]))
        self.assertIn("situational", runnable)
        self.assertEqual(runnable["situational"]["label"], "Resolve a situational check")
        self.assertEqual(profile["mechanic_catalogue"], [])

    def test_another_ruleset_does_not_receive_dicebound_mechanics(self):
        ember = profile_for("ember-lite")
        labels = {row["label"] for row in ember["procedures"]["procedures"]}
        labels.update(row["label"] for row in ember["mechanic_catalogue"])
        self.assertNotIn("Bind a character", labels)
        self.assertNotIn("Look harder", labels)
        brp = profile_for("coc7")
        names = {row["id"] for row in brp["mechanic_catalogue"]}
        runnable = {row["id"] for row in brp["procedures"]["procedures"]}
        self.assertNotIn("bind", names)
        self.assertNotIn("look", names)
        self.assertIn("check", runnable)
        self.assertIn("resolve", runnable)
        self.assertTrue(names.isdisjoint(runnable))


if __name__ == "__main__":
    unittest.main()
