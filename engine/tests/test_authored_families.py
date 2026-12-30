"""A custom ruleset made from a family runs on that family's engine (Studio's Rules builder).

Authoring a ruleset from the d20, percentile, Fate, OSR, … families used to give a book
with no engine; only the dice-pool and Storyteller families ran. Every studied family now
runs when it is forked, with the author's own rules, labels and sheet on top.
"""

from __future__ import annotations

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import mock

import yaml

from dmcore import book as books
from dmcore import systems
from dmcore.engine import Engine
from dmcore.engines import family_for
from dmcore.scenario import Scenario
from tests._util import FakeRoller

FIXTURES = Path(__file__).resolve().parent / "python_games" / "scenarios" / "fixtures"

# family → (fixture, the check to roll, extra system_check arguments)
CHECKS = {
    "amber": ("amber", "Warfare", {"target_rank": 5}),
    "brp": ("brp", "Spot Hidden", {}),
    "d20": ("d20", "Open Lock", {"dc": 15}),
    "fate": ("fate", "Fight", {"dc": 2}),
    "fifth": ("fifth", "Perception", {"dc": 15}),
    "fitd": ("fitd", "Hunt", {}),
    "fourth": ("fourth", "Athletics", {"dc": 15}),
    "gumshoe": ("gumshoe", "Evidence Collection", {"difficulty": "clue"}),
    "gurps": ("gurps", "Guns", {}),
    "icrpg": ("icrpg", "STR", {"dc": 12}),
    "ore": ("ore", "Fight", {"difficulty": 5}),
    "osr": ("osr", "Attack", {"dc": 12}),
    "storyteller": ("storyteller", "Athletics", {}),
    "tiny": ("tiny", "Brave", {}),
}


def _scenario(fixture: str, ruleset: str) -> Scenario:
    data = yaml.safe_load((FIXTURES / f"{fixture}_minimal.yaml").read_text(encoding="utf-8"))
    data["ruleset"] = ruleset
    return Scenario.from_dict(data)


def _roll(scenario: Scenario, ability: str, extra: dict):
    engine = Engine(scenario.build_campaign("authored-test"))
    engine.roller = FakeRoller([12] * 12)
    actor = scenario.party[0]["id"]
    out = engine.system_check(actor, ability, **extra)
    return out.total, out.level


class TestEveryFamilyRunsWhenForked(unittest.TestCase):
    def setUp(self):
        self._tmp = TemporaryDirectory()
        patch = mock.patch.object(systems, "OVERLAY_DIR", Path(self._tmp.name))
        patch.start()
        self.addCleanup(patch.stop)
        self.addCleanup(self._tmp.cleanup)

    def test_a_forked_family_is_an_authored_engine(self):
        for family in CHECKS:
            with self.subTest(family=family):
                systems.save_profile({"name": f"Mine {family}", "family": family})
                profile = systems.profile_for(f"mine-{family}", book=True)
                self.assertEqual(profile["runtime_status"], "authored")
                self.assertTrue(profile["engine"])
                self.assertEqual(profile["family"], family)
                self.assertEqual(systems.resolve_runtime(f"mine-{family}")["kind"], "authored")
                self.assertEqual(family_for(f"mine-{family}"), family)

    def test_a_forked_family_rolls_exactly_like_the_built_in(self):
        for family, (fixture, ability, extra) in CHECKS.items():
            with self.subTest(family=family):
                systems.save_profile({"name": f"Mine {family}", "family": family})
                custom = _scenario(fixture, f"mine-{family}")
                self.assertEqual(custom.validate(), [])
                self.assertEqual(_roll(custom, ability, extra), _roll(_scenario(fixture, family), ability, extra))

    def test_the_authors_rules_change_the_roll(self):
        systems.save_profile({"name": "Hard Fifth", "family": "fifth", "rules": {"dc_medium": 25}})
        systems.save_profile({"name": "Plain Fifth", "family": "fifth"})
        hard = _roll(_scenario("fifth", "hard-fifth"), "Perception", {})
        plain = _roll(_scenario("fifth", "plain-fifth"), "Perception", {})
        self.assertEqual(plain[1], "success")
        self.assertNotEqual(hard[1], "success")

    def test_a_written_profile_with_no_dice_is_still_only_a_profile(self):
        systems.save_profile({"id": "sheet-only", "name": "Sheet only", "sheet": "written"})
        profile = systems.profile_for("sheet-only")
        self.assertEqual(profile["runtime_status"], "book_only")
        self.assertFalse(profile["engine"])

    def test_the_assistant_can_edit_a_forked_engine_book(self):
        made = systems.save_profile({"name": "Edited d20", "family": "d20"})
        result = systems.apply_ruleset_ops(
            [{"op": "set", "path": "voice", "value": "Dry and exact."}],
            ruleset_id=made["id"],
            commit=True,
        )
        self.assertTrue(result["ok"], result.get("issues"))
        self.assertEqual(systems.profile_for(made["id"])["runtime_status"], "authored")

    def test_families_without_dice_of_their_own_stay_book_only(self):
        for family in ("blank", "dicebound", "ember", "quorum"):
            with self.subTest(family=family):
                systems.save_profile({"name": f"Mine {family}", "family": family})
                profile = systems.profile_for(f"mine-{family}", book=True)
                self.assertNotEqual(profile["runtime_status"], "authored")
                self.assertFalse(profile["engine"])

    def test_every_listed_family_is_a_real_family_with_an_engine(self):
        from dmcore.engines import BY_FAMILY

        for family, sheet in systems._AUTHORED_FAMILIES.items():
            with self.subTest(family=family):
                self.assertIn(family, books.family_ids())
                self.assertIn(family, BY_FAMILY)
                self.assertEqual(sheet, next(f["sheet"] for f in books.family_list() if f["id"] == family))


if __name__ == "__main__":
    unittest.main()
