"""Family panels are painted by the Wasm desk. The old panel JavaScript is not served."""
from __future__ import annotations

import shutil
import subprocess
import unittest
from pathlib import Path

from dmcore.book import FAMILIES
from dmcore.systems import PROFILES

WEB = Path(__file__).resolve().parents[1] / "dmcore" / "web"
SERVE = Path(__file__).resolve().parents[1] / "dmcore" / "serve.py"


class TestPlayerPanelScaffold(unittest.TestCase):
    def test_index_loads_wasm_panels_and_not_family_javascript(self) -> None:
        html = (WEB / "index.html").read_text(encoding="utf-8")
        boot = (WEB / "boot.js").read_text(encoding="utf-8")
        desk = (WEB.parents[2] / "web" / "src" / "desk.rs").read_text(encoding="utf-8")
        panels = (WEB.parents[2] / "web" / "src" / "panels.rs").read_text(encoding="utf-8")
        serve = SERVE.read_text(encoding="utf-8")
        self.assertIn('<script type="module" src="/boot.js"></script>', html)
        self.assertNotIn('src="/panels.js"', html)
        self.assertNotIn("/panels.js", serve)
        self.assertNotIn('parsed.path.startswith("/panels/")', serve)
        self.assertIn('from "/pkg/enedi_web.js"', boot)
        self.assertIn("await init()", boot)
        self.assertIn("panels::you", desk)
        self.assertIn("panels::pack_html", desk)
        self.assertIn("panels::hands", desk)
        self.assertIn("panels::play", desk)
        for family in FAMILIES:
            if family["id"] == "blank":
                continue
            self.assertNotIn(f'src="/panels/{family["id"]}.js"', html, family["id"])
            self.assertIn(f'"{family["id"]}"', panels, family["id"])

    @unittest.skipUnless(shutil.which("cargo"), "cargo is not installed")
    def test_the_rust_panels_still_paint_each_family(self) -> None:
        run = subprocess.run(
            [
                "cargo",
                "test",
                "--locked",
                "--manifest-path",
                str(WEB.parents[2] / "web" / "Cargo.toml"),
                "panels::",
            ],
            capture_output=True,
            text=True,
            timeout=180,
        )
        self.assertEqual(run.returncode, 0, run.stderr or run.stdout)

    def test_engine_profiles_map_to_a_panel_family(self) -> None:
        family_ids = {family["id"] for family in FAMILIES}
        panels = (WEB.parents[2] / "web" / "src" / "panels.rs").read_text(encoding="utf-8")
        for ruleset_id, profile in PROFILES.items():
            family = profile["family"]
            self.assertIn(family, family_ids, ruleset_id)
            if family == "blank":
                continue
            self.assertIn(f'"{family}"', panels, ruleset_id)


class TestPanelCompletenessMarkers(unittest.TestCase):
    """Hands-required families stay painted by the Wasm panel module."""

    _HANDS_REQUIRED = ("gumshoe", "fate", "fourth")

    def test_hands_required_families_paint_hands(self) -> None:
        panels = (WEB.parents[2] / "web" / "src" / "panels.rs").read_text(encoding="utf-8")
        self.assertIn("pub fn hands", panels)
        for family_id in self._HANDS_REQUIRED:
            self.assertIn(f'"{family_id}"', panels, family_id)


if __name__ == "__main__":
    unittest.main()
