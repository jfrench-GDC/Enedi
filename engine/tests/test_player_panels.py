"""Every profile's family has a panel in the Wasm desk. The panels are tested in ``web/src/panels.rs``."""
from __future__ import annotations

import unittest
from pathlib import Path

from dmcore.book import FAMILIES
from dmcore.systems import PROFILES

WEB = Path(__file__).resolve().parents[1] / "dmcore" / "web"


class TestPlayerPanelScaffold(unittest.TestCase):
    def test_engine_profiles_map_to_a_panel_family(self) -> None:
        family_ids = {family["id"] for family in FAMILIES}
        panels = (WEB.parents[2] / "web" / "src" / "panels.rs").read_text(encoding="utf-8")
        for ruleset_id, profile in PROFILES.items():
            family = profile["family"]
            self.assertIn(family, family_ids, ruleset_id)
            if family == "blank":
                continue
            self.assertIn(f'"{family}"', panels, ruleset_id)


if __name__ == "__main__":
    unittest.main()
