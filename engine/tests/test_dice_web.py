"""The web player draws dice with the same geometry, engraving and wear as Studio.

``dmcore/web/dice.js`` and ``studio/src/dice`` are both held to
``tests/fixtures/dice-golden.json``; this runs the JS half (the Rust half is
``cargo test dice_golden``).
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

    def test_the_player_loads_the_dice_renderer(self) -> None:
        html = (WEB / "index.html").read_text(encoding="utf-8")
        boot = (WEB / "boot.js").read_text(encoding="utf-8")
        desk = (WEB.parents[2] / "web" / "src" / "desk.rs").read_text(encoding="utf-8")
        renderer = (WEB.parents[2] / "web" / "src" / "dice.rs").read_text(encoding="utf-8")
        self.assertIn('<script type="module" src="/boot.js"></script>', html)
        self.assertNotIn('src="/dice.js"', html)
        self.assertNotIn('src="/ui.js"', html)
        self.assertIn('from "/pkg/enedi_web.js"', boot)
        self.assertIn("await init()", boot)
        self.assertIn("dice::svg", desk)
        self.assertIn("pub fn svg", renderer)
        self.assertIn("dice-golden.json", renderer)

    def test_server_serves_the_renderer(self) -> None:
        serve = (HERE.parent / "dmcore" / "serve.py").read_text(encoding="utf-8")
        self.assertIn('if parsed.path == "/boot.js":', serve)
        self.assertIn('if parsed.path.startswith("/pkg/"):', serve)
        self.assertIn('"/dice.js": app._load_page("dice.js")', serve)

    @unittest.skipUnless(shutil.which("cargo"), "cargo is not installed")
    def test_the_rust_renderer_still_matches_the_shared_geometry(self) -> None:
        run = subprocess.run(
            [
                "cargo",
                "test",
                "--locked",
                "--manifest-path",
                str(HERE.parents[1] / "web" / "Cargo.toml"),
                "dice::",
            ],
            capture_output=True,
            text=True,
            timeout=180,
        )
        self.assertEqual(run.returncode, 0, run.stderr or run.stdout)

    def test_no_material_names_reach_the_player(self) -> None:
        html = (WEB / "index.html").read_text(encoding="utf-8")
        for word in ("Iron and Glass", "Iron die", "Glass die", "Bone die", "Ash die"):
            self.assertNotIn(word, html)


if __name__ == "__main__":
    unittest.main()
