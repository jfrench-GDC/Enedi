"""Dice: formula parsing, determinism, keep-highest/lowest, and error cases."""
import random
import unittest

from dmcore.dice import DiceError, Roll, parse_formula, roll_formula, Roller


class TestParseFormula(unittest.TestCase):
    def test_defaults(self):
        spec = parse_formula("d20")
        self.assertEqual(spec["count"], 1)
        self.assertEqual(spec["sides"], 20)
        self.assertEqual(spec["mod"], 0)

    def test_count_and_mod(self):
        spec = parse_formula("3d6+2")
        self.assertEqual((spec["count"], spec["sides"], spec["mod"]), (3, 6, 2))

    def test_negative_mod(self):
        spec = parse_formula("1d8-1")
        self.assertEqual(spec["mod"], -1)

    def test_keep_highest(self):
        spec = parse_formula("4d6kh3")
        self.assertEqual(spec["kh"], 3)
        self.assertEqual(spec["kl"], 0)

    def test_cannot_specify_both(self):
        with self.assertRaises(DiceError):
            parse_formula("4d6kh2kl2")

    def test_malformed_raises(self):
        for bad in ["", "abc", "3d", "d", "2d0", "1d", "2d6kh10"]:
            with self.assertRaises(DiceError):
                parse_formula(bad)


class TestRoll(unittest.TestCase):
    def test_total_is_natural_plus_modifier(self):
        r = Roll(formula="2d6+3", dice=(4, 5), modifier=3)
        self.assertEqual(r.natural, 9)
        self.assertEqual(r.total, 12)

    def test_kept_overrides_natural(self):
        r = Roll(formula="4d6kh3", dice=(1, 6, 4, 3), modifier=0, kept=(6, 4, 3))
        self.assertEqual(r.natural, 13)

    def test_determinism_with_seed(self):
        a = roll_formula("1d20", random.Random(42))
        b = roll_formula("1d20", random.Random(42))
        self.assertEqual(a.dice, b.dice)
        self.assertEqual(a.total, b.total)

    def test_roller_history(self):
        rng = Roller(seed=1)
        r1 = rng.roll("1d6")
        r2 = rng.roll("1d6")
        self.assertEqual(len(rng.history), 2)
        self.assertEqual((r1, r2), (rng.history[0], rng.history[1]))

    def test_keep_lowest(self):
        rng = random.Random(0)
        r = roll_formula("4d6kl2", rng)
        self.assertEqual(len(r.kept), 2)
        self.assertTrue(all(r.kept[i] <= r.kept[i + 1] for i in range(len(r.kept) - 1)))


if __name__ == "__main__":
    unittest.main()
