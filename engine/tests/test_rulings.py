"""The rules page edits numbers the engine actually runs."""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import systems
from dmcore.rulings import catalog_for
from dmcore.systems import profile_for, save_profile


class TestRulings(unittest.TestCase):
    def own_shelf(self):
        """Saved rules go in a folder of this test's own, never the shipped one."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        shelf = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        shelf.start()
        self.addCleanup(shelf.stop)

    def test_each_model_lists_its_procedures(self):
        dice = [row["title"] for row in catalog_for("dice")]
        self.assertIn("Dice mechanics", dice)
        self.assertIn("Bare fist", dice)
        self.assertIn("Vitals", dice)
        self.assertIn("World", dice)
        self.assertIn("Character sheet", dice)
        percentile = [row["title"] for row in catalog_for("percentile")]
        self.assertIn("Percentile check", percentile)
        self.assertIn("Damage bonus", percentile)
        self.assertNotIn("Bare fist", percentile)
        d20 = [row["title"] for row in catalog_for("d20")]
        self.assertIn("Ability check", d20)
        self.assertIn("Attack", d20)

    def test_every_default_key_is_in_a_named_group(self):
        from dmcore.rulings import DEFAULTS, catalog_for

        for sheet, defaults in DEFAULTS.items():
            if not defaults:
                continue
            covered = {
                field["key"]
                for section in catalog_for(sheet)
                for field in section["fields"]
            }
            missing = sorted(set(defaults) - covered)
            self.assertEqual(
                missing,
                [],
                f"{sheet} still dumps {missing} outside named groups",
            )

    def test_defaults_match_the_procedures_already_in_the_engine(self):
        dice = profile_for("dicebound")["rules"]
        self.assertEqual(dice["starting_vitals"], 25)
        self.assertEqual(dice["vitals_per_level"], 5)
        self.assertEqual(dice["hand_slots"], 2)
        self.assertEqual(dice["fist_damage"], 1)
        self.assertFalse(dice["fist_crit"])
        self.assertEqual(dice["point_budget"], 10)
        self.assertEqual(dice["env_sanity"]["darkness"], -2)
        coc = profile_for("coc7")["rules"]
        self.assertEqual(coc["extreme_divisor"], 5)
        self.assertEqual(coc["hard_divisor"], 2)
        self.assertEqual(coc["fumble_from"], 96)
        ember = profile_for("ember-lite")["rules"]
        self.assertEqual(ember["dc_medium"], 15)
        self.assertEqual(ember["crit_natural"], 20)

    def test_a_saved_number_is_what_the_profile_returns(self):
        self.own_shelf()
        saved = save_profile({"id": "dicebound", "rules": {"fist_damage": 4, "starting_vitals": 30}})
        self.assertEqual(saved["rules"]["fist_damage"], 4)
        self.assertEqual(saved["rules"]["starting_vitals"], 30)
        self.assertEqual(saved["rules"]["hand_slots"], 2)
        self.assertEqual(profile_for("dicebound")["rules"]["fist_damage"], 4)

    def test_the_engine_deals_the_saved_fist_damage(self):
        from tests._util import FakeRoller, make_campaign
        from tests.test_dicebound import townsman_here
        self.own_shelf()
        save_profile({"id": "dicebound", "rules": {"fist_damage": 4}})
        _, eng, _ = make_campaign("tests/python_games/scenarios/nightmare_dicebound.yaml")
        townsman_here(eng)
        eng._scene(eng._resolve("pc"), create=True)["threat"] = True
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        eng.roller = FakeRoller(faces=[12])
        blow = eng.strike("pc", "red townsman", attribute="Brawn")
        self.assertEqual(blow["damage"], 4)
        self.assertFalse(blow["critical"])
