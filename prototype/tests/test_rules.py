"""Ember-Lite rules: pure resolution. No RNG, no state — fully deterministic."""
import unittest

from dmcore import rules


class TestCheck(unittest.TestCase):
    def test_success(self):
        o = rules.resolve_check(natural=12, modifier=3, dc=15)
        self.assertTrue(o.success)
        self.assertEqual(o.total, 15)
        self.assertEqual(o.margin, 0)

    def test_fail(self):
        o = rules.resolve_check(natural=10, modifier=0, dc=15)
        self.assertFalse(o.success)
        self.assertEqual(o.margin, -5)

    def test_threshold_is_inclusive(self):
        o = rules.resolve_check(natural=13, modifier=2, dc=15)
        self.assertTrue(o.success)  # 15 == 15 meets the DC


class TestAttack(unittest.TestCase):
    def test_critical_always_hits_and_doubles(self):
        o = rules.resolve_attack(natural=20, to_hit=0, ac=10, damage_total=4,
                                 damage_formula="1d8")
        self.assertTrue(o.critical)
        self.assertTrue(o.hit)
        self.assertEqual(o.damage, 8)  # 4 * 2

    def test_fumble_always_misses(self):
        o = rules.resolve_attack(natural=1, to_hit=5, ac=10, damage_total=4)
        self.assertTrue(o.fumble)
        self.assertFalse(o.hit)
        self.assertEqual(o.damage, 0)

    def test_normal_hit(self):
        o = rules.resolve_attack(natural=10, to_hit=3, ac=13, damage_total=6)
        self.assertTrue(o.hit)
        self.assertEqual(o.damage, 6)

    def test_normal_miss_no_damage(self):
        o = rules.resolve_attack(natural=10, to_hit=0, ac=13, damage_total=6)
        self.assertFalse(o.hit)
        self.assertEqual(o.damage, 0)

    def test_critical_miss_ac_still_hits(self):
        # A natural 20 hits even against an impossible AC.
        o = rules.resolve_attack(natural=20, to_hit=0, ac=99, damage_total=5)
        self.assertTrue(o.hit)
        self.assertEqual(o.damage, 10)


if __name__ == "__main__":
    unittest.main()
