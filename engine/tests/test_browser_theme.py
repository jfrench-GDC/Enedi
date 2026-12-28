"""The browser client paints with the same Enedi tokens as Studio."""
from __future__ import annotations

import unittest
from pathlib import Path

from dmcore.serve import FONT_DIR, FONT_FILES, assets_payload, pack_request

WEB = Path(__file__).resolve().parents[1] / "dmcore" / "web"


class TestBrowserTheme(unittest.TestCase):
    def test_tokens_match_studio_enedi(self) -> None:
        css = (WEB / "tokens.css").read_text(encoding="utf-8")
        for value in ("#181511", "#2A2622", "#F5E8D0", "#851F1B", "#C4AA88", "Fraunces", "Outfit"):
            self.assertIn(value, css)
        # The navy and brass these replaced are retired in design/DESIGN.md.
        for retired in ("#121A24", "#1B2838", "#243447", "#C6A15A"):
            for name in ("tokens.css", "ui.css", "index.html", "gm.html", "app.html", "join.html"):
                self.assertNotIn(retired.lower(), (WEB / name).read_text(encoding="utf-8").lower(), name)
        self.assertNotIn("#ff5c00", css)
        self.assertNotIn("#0e0d0c", css)

    def test_play_faces_use_the_shared_sheet(self) -> None:
        for name in ("index.html", "app.html", "gm.html", "join.html", "rules.html", "editor.html"):
            html = (WEB / name).read_text(encoding="utf-8")
            self.assertIn('href="/tokens.css"', html, name)
            self.assertNotIn("#0e0d0c", html, name)
            self.assertNotIn("#ff5c00", html, name)

    def test_app_shell_has_studio_surfaces(self) -> None:
        html = (WEB / "app.html").read_text(encoding="utf-8")
        for label in ("Play", "Scenarios", "Rule Sets", "Pack Import", "Account", "Host", "Join table", "Player desk"):
            self.assertIn(label, html)

    def test_pack_scan_needs_a_real_folder(self) -> None:
        with self.assertRaises(ValueError):
            pack_request({"action": "scan", "local_path": "/no/such/enedi-pack"})

    def test_assets_use_scenario_shelves(self) -> None:
        payload = assets_payload()
        self.assertTrue(payload["ok"])
        self.assertIsInstance(payload["assets"], list)

    def test_studio_fonts_are_served_by_name(self) -> None:
        for name in FONT_FILES:
            self.assertTrue((FONT_DIR / name).is_file(), name)
