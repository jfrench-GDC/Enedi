import json
import tempfile
import unittest
from pathlib import Path

from tools.quality.visual_diff import difference_report, different_pixels, encode_png, main


class VisualDiff(unittest.TestCase):
    def test_a_changed_pixel_is_caught_and_a_match_is_not(self):
        before = encode_png(2, 2, bytes([245, 232, 208] * 4))
        after = bytearray(before)
        # The encoder is not a pixel buffer; rebuild the changed image.
        changed = encode_png(2, 2, bytes([245, 232, 208] * 3 + [133, 31, 27]))
        self.assertEqual(different_pixels(before, before), 0)
        self.assertEqual(different_pixels(before, changed), 1)
        self.assertIsNot(after, None)

    def test_a_report_records_the_pixel_count(self):
        before = encode_png(2, 2, bytes([245, 232, 208] * 4))
        changed = encode_png(2, 2, bytes([245, 232, 208] * 3 + [133, 31, 27]))
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            left = root / "before.png"
            right = root / "after.png"
            report_path = root / "diff.json"
            left.write_bytes(before)
            right.write_bytes(changed)
            self.assertEqual(difference_report(left, right)["pixels_differ"], 1)
            code = main(["visual_diff.py", str(left), str(right), "--report", str(report_path)])
            recorded = json.loads(report_path.read_text())
        self.assertEqual(code, 1)
        self.assertEqual(recorded["pixels_differ"], 1)


if __name__ == "__main__":
    unittest.main()
