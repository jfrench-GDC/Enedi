import copy
import unittest

from tools.quality.contrast import check, contrast_ratio, load, validate


class ContrastTokens(unittest.TestCase):
    def test_committed_pairs_meet_aa(self):
        self.assertEqual(check(), [])
        self.assertGreater(contrast_ratio("851F1B", "F5E8D0"), 4.5)
        self.assertLess(contrast_ratio("851F1B", "181511"), 4.5)
        names = [pair["name"] for pair in load()["pairs"]]
        self.assertIn("text.kicker.on-ink", names)
        self.assertGreater(contrast_ratio("C4AA88", "181511"), 4.5)

    def test_warning_gold_on_paper_is_rejected(self):
        tokens = copy.deepcopy(load())
        tokens["pairs"].append(
            {"name": "text.warning.bad", "fg": "C6A15A", "bg": "F5E8D0"}
        )
        errors = validate(tokens)
        self.assertTrue(any("text.warning.bad" in error for error in errors))


if __name__ == "__main__":
    unittest.main()
