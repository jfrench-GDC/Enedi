"""The web player draws dice with the same geometry, engraving and wear as Studio.

``dmcore/web/dice.js`` and ``studio/src/dice`` are both held to
``tests/fixtures/dice-golden.json``; this runs the JS half (the Rust halves
are ``cargo test`` in ``studio/`` and ``web/``).
"""
from __future__ import annotations

import shutil
import subprocess
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
WEB = HERE.parent / "dmcore" / "web"


class TestDiceWeb(unittest.TestCase):
    @unittest.skipUnless(shutil.which("node"), "node is not installed")
    def test_web_dice_match_the_fixture_studio_is_held_to(self) -> None:
        run = subprocess.run(
            ["node", str(HERE / "js" / "dice_golden.test.mjs")],
            capture_output=True, text=True, timeout=60,
        )
        self.assertEqual(run.returncode, 0, run.stderr or run.stdout)

    def test_no_material_names_reach_the_player(self) -> None:
        html = (WEB / "index.html").read_text(encoding="utf-8")
        for word in ("Iron and Glass", "Iron die", "Glass die", "Bone die", "Ash die"):
            self.assertNotIn(word, html)


if __name__ == "__main__":
    unittest.main()
