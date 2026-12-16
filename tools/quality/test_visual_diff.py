import unittest

from tools.quality.visual_diff import different_pixels, encode_png


class VisualDiff(unittest.TestCase):
    def test_a_changed_pixel_is_caught_and_a_match_is_not(self):
        before = encode_png(2, 2, bytes([245, 232, 208] * 4))
        after = bytearray(before)
        # The encoder is not a pixel buffer; rebuild the changed image.
        changed = encode_png(2, 2, bytes([245, 232, 208] * 3 + [133, 31, 27]))
        self.assertEqual(different_pixels(before, before), 0)
        self.assertEqual(different_pixels(before, changed), 1)
        self.assertIsNot(after, None)


if __name__ == "__main__":
    unittest.main()
