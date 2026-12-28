"""RHSP panel modules: every family file exists and the PC payload carries sheet fields."""
from __future__ import annotations

import re
import shutil
import subprocess
import unittest
from pathlib import Path

from dmcore.book import FAMILIES
from dmcore.systems import PROFILES

WEB = Path(__file__).resolve().parents[1] / "dmcore" / "web"
PANELS = WEB / "panels"


class TestPlayerPanelScaffold(unittest.TestCase):
    def test_every_family_has_a_panel_module(self) -> None:
        ids = {family["id"] for family in FAMILIES if family["id"] != "blank"}
        for family_id in ids:
            path = PANELS / f"{family_id}.js"
            self.assertTrue(path.is_file(), family_id)
            text = path.read_text(encoding="utf-8")
            self.assertIn(f'register("{family_id}"', text)

    def test_index_loads_panels_registry_and_families(self) -> None:
        html = (WEB / "index.html").read_text(encoding="utf-8")
        boot = (WEB / "boot.js").read_text(encoding="utf-8")
        desk = (WEB.parents[2] / "web" / "src" / "desk.rs").read_text(encoding="utf-8")
        panels = (WEB.parents[2] / "web" / "src" / "panels.rs").read_text(encoding="utf-8")
        self.assertIn('<script type="module" src="/boot.js"></script>', html)
        self.assertNotIn('src="/panels.js"', html)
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

    def test_panels_js_exports_dmpanels(self) -> None:
        text = (WEB / "panels.js").read_text(encoding="utf-8")
        for name in (
            "register", "you", "pack", "hands", "play", "suggest", "chip",
            "packCards", "framedPack", "appendPlays", "pairs", "sortedPairs",
        ):
            self.assertIn(name, text)
        self.assertIn("authored.waiting", text)
        self.assertIn("wait-line", text)
        dicebound = (PANELS / "dicebound.js").read_text(encoding="utf-8")
        self.assertIn("wait-line", dicebound)
        self.assertIn("waiting", dicebound)

    def test_engine_profiles_map_to_a_panel_family(self) -> None:
        family_ids = {family["id"] for family in FAMILIES}
        for ruleset_id, profile in PROFILES.items():
            family = profile["family"]
            self.assertIn(family, family_ids, ruleset_id)
            if family == "blank":
                continue
            self.assertTrue((PANELS / f"{family}.js").is_file(), ruleset_id)


class TestPanelCompletenessMarkers(unittest.TestCase):
    """Family panels stay registered; Hands-required families stay non-null."""

    _HANDS_REQUIRED = ("gumshoe", "fate", "fourth")

    def test_panel_files_are_valid_register_iifes(self) -> None:
        for path in sorted(PANELS.glob("*.js")):
            text = path.read_text(encoding="utf-8")
            self.assertIn("(function", text, path.name)
            self.assertRegex(text, r"P\.register\(\"[a-z0-9-]+\",\s*\{")

    def test_every_family_still_registers_by_id(self) -> None:
        for family in FAMILIES:
            if family["id"] == "blank":
                continue
            text = (PANELS / f"{family['id']}.js").read_text(encoding="utf-8")
            self.assertRegex(
                text,
                rf'P\.register\("{re.escape(family["id"])}"',
                family["id"],
            )

    def test_hands_required_families_do_not_return_null_hands(self) -> None:
        for family_id in self._HANDS_REQUIRED:
            text = (PANELS / f"{family_id}.js").read_text(encoding="utf-8")
            self.assertIn("hands(", text, family_id)
            # A sole `hands() { return null; }` would fall through to Dicebound slots.
            self.assertFalse(
                re.search(
                    r"hands\s*\([^)]*\)\s*\{\s*return\s+null\s*;\s*\}",
                    text,
                ),
                f"{family_id} hands must return HTML, not null",
            )
            # Hands bodies build UI via section/track (may nest braces; scan the file).
            self.assertTrue(
                "P.section" in text or "P.track" in text,
                f"{family_id} hands panel missing section/track markup",
            )


if __name__ == "__main__":
    unittest.main()
