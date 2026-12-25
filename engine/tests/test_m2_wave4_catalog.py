"""Catalog hosts for remaining wave 4 family mechanics.

A new catalog campaign pins a Rust check. Push, trauma, clocks, harm, clue
spends, declared powers, hunger, and retained Year Zero hits change that
campaign. A refused action leaves state unchanged. Historical unpinned saves
stay on the Python evaluator.
"""

import copy
import unittest

from dmcore import core_bridge, systems
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.scenario import Scenario

from tests._util import FakeRoller


def _campaign(ruleset, party, *, seed=7):
    scene = Scenario.from_dict({
        "id": "wave4", "ruleset": ruleset, "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "party": party,
    })
    built = scene.build_campaign("wave4", seed=seed)
    engine = Engine(built)
    engine.roller = FakeRoller()
    return engine


def _fitd_party(*, ada_stress=1, harm=None, hunger=None):
    ada = {
        "id": "ada", "name": "Ada", "hp": 9, "max_hp": 9,
        "stress": ada_stress, "max_stress": 9, "trauma": 0,
        "actions": {"Prowl": 2, "Hunt": 1, "Skirmish": 1},
    }
    if harm is not None:
        ada["harm"] = harm
    bo = {
        "id": "bo", "name": "Bo", "hp": 8, "max_hp": 8,
        "stress": 2, "max_stress": 9, "trauma": 0,
        "actions": {"Prowl": 3, "Hunt": 0, "Skirmish": 2},
    }
    return [ada, bo]


class CatalogWave4(unittest.TestCase):
    def test_a_new_fitd_campaign_pins_a_rust_check(self):
        engine = _campaign("fitd", _fitd_party())
        pin = engine.campaign.runtime.get("check", engine.campaign.runtime)
        self.assertEqual(pin["kind"], "checks")
        self.assertEqual(pin["executor"], "rust")
        self.assertIsNotNone(engine._check_spec)

    def test_fitd_push_adds_a_die_and_raises_stress(self):
        engine = _campaign("fitd", _fitd_party())
        engine.roller = FakeRoller([3, 6, 2])
        before = engine.campaign.state_signature()
        made = engine.system_check("ada", "Prowl", difficulty="push")
        self.assertEqual(made.detail["dice"], [3, 6, 2])
        self.assertEqual(made.natural, 6)
        self.assertTrue(made.success)
        self.assertEqual(engine._resolve("ada").data["stress"], 3)
        self.assertEqual(engine._resolve("bo").data["stress"], 2)
        self.assertNotEqual(engine.campaign.state_signature(), before)

    def test_fitd_push_refuses_a_full_trauma_track_and_leaves_state(self):
        party = _fitd_party(ada_stress=9)
        party[0]["trauma"] = 4
        engine = _campaign("fitd", party)
        engine.roller = FakeRoller([6, 6, 6])
        before = copy.deepcopy(engine.campaign.entities)
        signature = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("ada", "Prowl", difficulty="push")
        self.assertEqual(engine.campaign.state_signature(), signature)
        self.assertEqual(engine._resolve("ada").data["stress"], 9)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(engine.campaign.entities["bo"].data["stress"], before["bo"].data["stress"])

    def test_fitd_resistance_writes_the_reported_stress(self):
        engine = _campaign("fitd", _fitd_party())
        engine.roller = FakeRoller([5, 3])
        made = engine.system_check("ada", "Prowess", difficulty="resist")
        self.assertEqual(made.detail["stress"], 1)
        self.assertEqual(engine._resolve("ada").data["stress"], 2)
        self.assertEqual(engine._resolve("bo").data["stress"], 2)
        reopened = Engine(engine.campaign)
        self.assertEqual(reopened._resolve("ada").data["stress"], 2)
        self.assertEqual(reopened._resolve("bo").data["stress"], 2)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("absent", "Prowl", difficulty="resist")
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine._resolve("ada").data["stress"], 2)

    def test_fitd_harm_two_takes_a_die(self):
        engine = _campaign("fitd", _fitd_party(harm=[{"level": 2}]))
        engine.roller = FakeRoller([5])
        made = engine.system_check("ada", "Prowl")
        self.assertEqual(made.detail["dice"], [5])
        self.assertEqual(made.detail["rating"], 2)

    def test_fitd_harm_one_lessens_effect_and_clock_ticks(self):
        engine = _campaign("fitd", _fitd_party(harm=[{"level": 1}]))
        engine.roller = FakeRoller([6, 2])
        made = engine.system_check("ada", "Prowl")
        self.assertTrue(made.success)
        self.assertEqual(made.detail["effect"], "limited")
        self.assertEqual(made.detail["clock_ticks"], 1)
        clock = engine.campaign.entities["room"].data.get("progress_clock") or {}
        self.assertEqual(clock.get("filled"), 1)

    def test_fitd_harm_two_leaves_resistance_and_fortune_dice(self):
        engine = _campaign("fitd", _fitd_party(harm=[{"level": 2}]))
        engine.roller = FakeRoller([5, 3])
        resist = engine.system_check("ada", "Prowess", difficulty="resist")
        self.assertEqual(resist.detail["dice"], [5, 3])
        self.assertEqual(resist.detail["rating"], 2)
        engine.roller = FakeRoller([6, 2])
        fortune = engine.system_check("ada", "Prowl", difficulty="fortune", pool=2)
        self.assertEqual(fortune.detail["dice"], [6, 2])

    def test_fitd_clock_ticks_the_authored_amount_without_an_action_roll(self):
        engine = _campaign("fitd", _fitd_party())
        engine.roller = FakeRoller([1, 2])
        engine.system_check("ada", "Prowl", difficulty="clock", dc=3)
        clock = engine.campaign.entities["room"].data.get("progress_clock") or {}
        self.assertEqual(clock.get("filled"), 3)
        self.assertEqual(engine._resolve("bo").data["stress"], 2)

    def test_fitd_action_success_ticks_the_clock(self):
        engine = _campaign("fitd", _fitd_party())
        engine.roller = FakeRoller([6, 2])
        made = engine.system_check("ada", "Prowl")
        self.assertTrue(made.success)
        clock = engine.campaign.entities["room"].data.get("progress_clock") or {}
        self.assertEqual(clock.get("filled"), 2)
        missed_engine = _campaign("fitd", _fitd_party())
        missed_engine.roller = FakeRoller([2, 1])
        missed = missed_engine.system_check("ada", "Prowl")
        self.assertFalse(missed.success)
        clock = missed_engine.campaign.entities["room"].data.get("progress_clock") or {}
        self.assertEqual(clock.get("filled", 0), 0)

    def test_fitd_harm_and_trauma_write_the_sheet(self):
        engine = _campaign("fitd", _fitd_party(ada_stress=9))
        engine.system_check("ada", "Prowl", difficulty="harm")
        self.assertTrue(engine._resolve("ada").data.get("harm"))
        engine.system_check("ada", "Prowl", difficulty="trauma")
        self.assertEqual(engine._resolve("ada").data["trauma"], 1)
        self.assertEqual(engine._resolve("bo").data["trauma"], 0)

    def test_fitd_harm_records_the_requested_level_not_the_die(self):
        engine = _campaign("fitd", _fitd_party())
        engine.roller = FakeRoller([6, 6])
        engine.system_check("ada", "Prowl", difficulty="harm", dc=2)
        harm = engine._resolve("ada").data["harm"]
        self.assertEqual(harm[-1]["level"], 2)
        self.assertFalse(harm[-1].get("fatal"))
        self.assertEqual(engine._resolve("bo").data.get("harm"), None)

    def test_fitd_numeric_harm_keeps_the_earlier_level(self):
        engine = _campaign("fitd", _fitd_party(harm=2))
        engine.system_check("ada", "Prowl", difficulty="harm", dc=1)
        from dmcore.wave4_catalog import harm_level
        self.assertEqual(harm_level(engine._resolve("ada")), 2)
        levels = [
            row["level"] if isinstance(row, dict) else int(row)
            for row in engine._resolve("ada").data["harm"]
        ]
        self.assertIn(2, levels)
        self.assertIn(1, levels)

    def test_fitd_trauma_refuses_when_the_stress_track_is_not_full(self):
        engine = _campaign("fitd", _fitd_party(ada_stress=1))
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("ada", "Prowl", difficulty="trauma")
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine._resolve("ada").data["trauma"], 0)
        self.assertEqual(engine._resolve("ada").data["stress"], 1)

    def test_fitd_trauma_refuses_at_maximum_trauma_and_leaves_state(self):
        party = _fitd_party(ada_stress=9)
        party[0]["trauma"] = 4
        engine = _campaign("fitd", party)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("ada", "Prowl", difficulty="trauma")
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine._resolve("ada").data["trauma"], 4)
        self.assertEqual(engine._resolve("ada").data["stress"], 9)

    def test_fitd_push_refuses_at_maximum_trauma_while_stress_has_room(self):
        party = _fitd_party(ada_stress=1)
        party[0]["trauma"] = 4
        engine = _campaign("fitd", party)
        engine.roller = FakeRoller([6, 6, 6])
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("ada", "Prowl", difficulty="push")
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine._resolve("ada").data["stress"], 1)
        self.assertEqual(engine.roller.history, [])

    def test_fitd_assist_ignores_harm_and_succeeds_after_the_stress_cost(self):
        engine = _campaign("fitd", _fitd_party(harm=[{"level": 2}]))
        engine.roller = FakeRoller([2, 2])
        made = engine.system_check("ada", "Prowl", difficulty="assist")
        self.assertEqual(made.detail["dice"], [2, 2])
        self.assertTrue(made.success)
        self.assertEqual(made.detail["effect"], "standard")
        self.assertEqual(engine._resolve("ada").data["stress"], 2)
        self.assertEqual(engine._resolve("bo").data["stress"], 2)

    def test_fitd_assist_refuses_fatal_harm_and_leaves_state(self):
        engine = _campaign("fitd", _fitd_party(harm=[{"level": 4}]))
        engine.roller = FakeRoller([6, 6])
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("ada", "Prowl", difficulty="assist")
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine._resolve("ada").data["stress"], 1)
        self.assertEqual(engine.roller.history, [])

    def test_gumshoe_spend_two_and_a_general_test(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 8,
             "investigative": {"Evidence Collection": 3},
             "general": {"Athletics": 4}},
            {"id": "bo", "name": "Bo", "hp": 8,
             "investigative": {"Evidence Collection": 1},
             "general": {"Athletics": 2}},
        ]
        engine = _campaign("gumshoe", party)
        found = engine.system_check(
            "ada", "Evidence Collection", difficulty="clue", spend=2,
        )
        self.assertTrue(found.success)
        self.assertEqual(found.level, "extra")
        self.assertEqual(
            engine._resolve("ada").data["investigative"]["Evidence Collection"], 1,
        )
        self.assertEqual(
            engine._resolve("bo").data["investigative"]["Evidence Collection"], 1,
        )
        engine.roller = FakeRoller([4])
        tested = engine.system_check("ada", "Athletics", spend=1, dc=4)
        self.assertEqual(tested.natural, 4)
        self.assertEqual(tested.total, 5)
        self.assertTrue(tested.success)
        self.assertEqual(engine._resolve("ada").data["general"]["Athletics"], 3)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check(
                "bo", "Evidence Collection", difficulty="clue", spend=2,
            )
        self.assertEqual(engine.campaign.state_signature(), before)

    def test_gumshoe_spend_reduces_a_rating_stored_under_skills(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 8, "skills": {"Athletics": 4}},
            {"id": "bo", "name": "Bo", "hp": 8, "skills": {"Athletics": 2}},
        ]
        engine = _campaign("gumshoe", party)
        engine.roller = FakeRoller([4])
        tested = engine.system_check("ada", "Athletics", spend=2, dc=4)
        self.assertTrue(tested.success)
        self.assertEqual(engine._resolve("ada").data["skills"]["Athletics"], 2)
        self.assertEqual(engine._resolve("bo").data["skills"]["Athletics"], 2)
        engine.roller = FakeRoller([4])
        again = engine.system_check("ada", "Athletics", spend=2, dc=4)
        self.assertTrue(again.success)
        self.assertEqual(engine._resolve("ada").data["skills"]["Athletics"], 0)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("ada", "Athletics", spend=1, dc=4)
        self.assertEqual(engine.campaign.state_signature(), before)
        clue_party = [
            {"id": "ada", "name": "Ada", "hp": 8,
             "skills": {"Evidence Collection": 3}},
        ]
        clue_engine = _campaign("gumshoe", clue_party)
        found = clue_engine.system_check(
            "ada", "Evidence Collection", difficulty="clue", spend=2,
        )
        self.assertTrue(found.success)
        self.assertEqual(
            clue_engine._resolve("ada").data["skills"]["Evidence Collection"], 1,
        )
        self.assertIn("blotter-extra", clue_engine._resolve("ada").data["known_facts"])

    def test_amber_power_reads_the_flag_not_the_name(self):
        named = [
            {"id": "ada", "name": "Ada", "hp": 10,
             "ranks": {"Warfare": 2}, "powers": ["Pattern"], "power": 0},
            {"id": "bo", "name": "Bo", "hp": 10,
             "ranks": {"Warfare": 3}, "power": 1},
        ]
        engine = _campaign("amber", named)
        with self.assertRaises(EngineError):
            engine.system_check("ada", "Warfare", difficulty="power")
        used = engine.system_check("bo", "Warfare", difficulty="power")
        self.assertTrue(used.success)
        self.assertEqual(used.level, "declared")
        auction = engine.system_check("ada", "Warfare", difficulty="auction", dc=2)
        self.assertTrue(auction.success)
        self.assertEqual(engine._resolve("ada").data["ranks"]["Warfare"], 2)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("ada", "Warfare", difficulty="auction", dc=0)
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine._resolve("ada").data["ranks"]["Warfare"], 2)
        engine._resolve("ada").data["stuff"] = 1
        stuff = engine.system_check("ada", "Warfare", difficulty="stuff")
        self.assertTrue(stuff.success)
        self.assertIn(stuff.level, ("good", "bad", "neutral"))
        self.assertEqual(engine._resolve("ada").data["stuff"], 1)
        self.assertEqual(engine._resolve("ada").data["ranks"]["Warfare"], 2)
        engine._resolve("ada").data["stuff"] = 0
        leftover = engine.system_check("ada", "Warfare", difficulty="stuff")
        self.assertEqual(leftover.detail["stuff"], 0)
        self.assertEqual(leftover.level, "neutral")
        self.assertEqual(engine._resolve("ada").data["stuff"], 0)
        auction = engine.system_check("ada", "Warfare", difficulty="auction", pool=3)
        self.assertTrue(auction.success)
        self.assertEqual(engine._resolve("ada").data["ranks"]["Warfare"], 3)
        disagreed = engine.system_check(
            "ada", "Warfare", difficulty="auction", dc=2, target_rank=5,
        )
        self.assertTrue(disagreed.success)
        self.assertEqual(engine._resolve("ada").data["ranks"]["Warfare"], 2)

    def test_hunger_comes_from_the_sheet(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "hunger": 1,
             "attributes": {"Dexterity": 2}, "skills": {"Athletics": 1}},
            {"id": "bo", "name": "Bo", "hp": 10, "hunger": 0,
             "attributes": {"Dexterity": 2}, "skills": {"Athletics": 1}},
        ]
        engine = _campaign("vampire-masquerade", party)
        # Pool of 3. Last die is hunger and succeeds at 6. Difficulty 8 would
        # miss a 6 on a regular die.
        engine.roller = FakeRoller([2, 3, 6])
        hungry = engine.system_check("ada", "Dexterity+Athletics", dc=8)
        self.assertEqual(hungry.detail["dice"], [2, 3, 6])
        self.assertTrue(hungry.success)
        self.assertEqual(hungry.total, 1)
        engine.roller = FakeRoller([2, 3, 6])
        calm = engine.system_check("bo", "Dexterity+Athletics", dc=8)
        self.assertEqual(calm.detail["dice"], [2, 3, 6])
        self.assertFalse(calm.success)
        self.assertEqual(engine._resolve("bo").data.get("hunger"), 0)
        engine._check_spec["rules"]["again"] = 10
        engine.roller = FakeRoller([2, 3, 10, 7])
        exploded = engine.system_check("ada", "Dexterity+Athletics", dc=8)
        self.assertEqual(exploded.detail["dice"], [2, 3, 10, 7])
        self.assertEqual(exploded.total, 1)
        self.assertTrue(exploded.success)

    def test_year_zero_catalog_keeps_hits_and_push_rerolls_the_rest(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 4,
             "attributes": {"Strength": 2}, "skills": {"Fight": 2}},
            {"id": "bo", "name": "Bo", "hp": 4,
             "attributes": {"Strength": 1}, "skills": {"Fight": 1}},
        ]
        engine = _campaign("year-zero", party)
        engine.roller = FakeRoller([6, 2, 1, 3])
        first = engine.system_check("ada", "Strength+Fight")
        self.assertEqual(first.detail["dice"], [6, 2, 1, 3])
        self.assertEqual(engine._resolve("ada").data["kept"], 1)
        self.assertEqual(engine._resolve("ada").data["rolled"], 1)
        engine.roller = FakeRoller([6, 1, 2])
        pushed = engine.system_check("ada", "Strength+Fight", difficulty="push")
        self.assertEqual(pushed.detail["dice"], [6, 1, 2])
        self.assertEqual(engine._resolve("ada").data["kept"], 2)
        self.assertEqual(engine._resolve("ada").data["attribute_damage"], 1)
        self.assertEqual(engine._resolve("bo").data.get("kept", 0), 0)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("ada", "Strength+Fight", difficulty="push")
        self.assertEqual(engine.campaign.state_signature(), before)

    def test_year_zero_later_push_is_not_locked_by_attribute_damage(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 4,
             "attributes": {"Strength": 2}, "skills": {"Fight": 2}},
        ]
        engine = _campaign("year-zero", party)
        engine._resolve("ada").data["attribute_damage"] = 1
        engine.roller = FakeRoller([6, 2, 1, 3])
        engine.system_check("ada", "Strength+Fight")
        engine.roller = FakeRoller([6, 1, 2])
        pushed = engine.system_check("ada", "Strength+Fight", difficulty="push")
        self.assertEqual(pushed.detail["dice"], [6, 1, 2])
        self.assertEqual(engine._resolve("ada").data["kept"], 2)
        self.assertEqual(engine._resolve("ada").data["attribute_damage"], 2)
        engine.roller = FakeRoller([1, 2, 3, 4])
        engine.system_check("ada", "Strength+Fight")
        engine.roller = FakeRoller([6, 5, 4, 3])
        again = engine.system_check("ada", "Strength+Fight", difficulty="push")
        self.assertEqual(again.detail["dice"], [6, 5, 4, 3])
        self.assertEqual(engine._resolve("ada").data["attribute_damage"], 3)

    def test_year_zero_push_short_of_need_is_not_success(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 4,
             "attributes": {"Strength": 2}, "skills": {"Fight": 2}},
        ]
        engine = _campaign("year-zero", party)
        engine.roller = FakeRoller([1, 2, 3, 4])
        first = engine.system_check("ada", "Strength+Fight", dc=2)
        self.assertFalse(first.success)
        engine.roller = FakeRoller([6, 1, 2, 3])
        pushed = engine.system_check(
            "ada", "Strength+Fight", difficulty="push", dc=2,
        )
        self.assertEqual(engine._resolve("ada").data["kept"], 1)
        self.assertFalse(pushed.success)
        self.assertEqual(pushed.level, "fail")

    def test_an_unpinned_legacy_save_stays_on_python(self):
        scene = Scenario.from_dict({
            "id": "wave4", "ruleset": "fitd", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "party": _fitd_party(),
        })
        old = scene.build_campaign("old", pinned_runtime={"kind": "legacy"})
        engine = Engine(old)
        engine.roller = FakeRoller([6, 2])
        self.assertIsNone(engine._check_spec)
        made = engine.system_check("ada", "Prowl")
        self.assertTrue(made.success)
        self.assertEqual(engine._resolve("ada").data["stress"], 1)
        clock = engine.campaign.entities["room"].data.get("progress_clock")
        self.assertFalse(clock)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class CatalogWave4Reload(unittest.TestCase):
    def test_year_zero_retain_survives_reload(self):
        from pathlib import Path
        import tempfile
        from dmcore.state import StateStore

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        store = StateStore(enable_mirror=False)
        self.addCleanup(store.close)
        party = [
            {"id": "ada", "name": "Ada", "hp": 4,
             "attributes": {"Strength": 2}, "skills": {"Fight": 2}},
        ]
        scene = {
            "id": "yz", "title": "Yard", "ruleset": "year-zero",
            "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "party": party,
        }
        built = Scenario.from_dict(scene).build_campaign("yz", seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = store.upsert_scenario_version(
            "yz", scene, source="play",
        )
        store.create_campaign(built)
        engine = Engine(built, store=store, roller=FakeRoller([6, 1, 2, 3]))
        engine.system_check("ada", "Strength+Fight")
        restored = Engine(store.load_campaign("yz"), store=store)
        self.assertEqual(restored._resolve("ada").data["kept"], 1)
        self.assertEqual(systems.resolve_runtime("year-zero")["kind"], "authored")

    def test_fitd_resistance_stress_survives_reload(self):
        import tempfile
        from dmcore.state import StateStore

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        store = StateStore(enable_mirror=False)
        self.addCleanup(store.close)
        scene = {
            "id": "fitd", "title": "Score", "ruleset": "fitd",
            "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "party": _fitd_party(),
        }
        built = Scenario.from_dict(scene).build_campaign("fitd", seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = store.upsert_scenario_version(
            "fitd", scene, source="play",
        )
        store.create_campaign(built)
        engine = Engine(built, store=store, roller=FakeRoller([5, 3]))
        made = engine.system_check("ada", "Prowess", difficulty="resist")
        self.assertEqual(made.detail["stress"], 1)
        restored = Engine(store.load_campaign("fitd"), store=store)
        self.assertEqual(restored._resolve("ada").data["stress"], 2)
        self.assertEqual(restored._resolve("bo").data["stress"], 2)

    def test_a_failed_record_save_does_not_keep_catalog_consequences_without_the_check(self):
        import tempfile
        from unittest.mock import patch

        from dmcore.state import StateStore

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        store = StateStore(enable_mirror=False)
        self.addCleanup(store.close)
        scene = {
            "id": "fitd", "title": "Score", "ruleset": "fitd",
            "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "party": _fitd_party(),
        }
        built = Scenario.from_dict(scene).build_campaign("fitd", seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = store.upsert_scenario_version(
            "fitd", scene, source="play",
        )
        store.create_campaign(built)
        engine = Engine(built, store=store, roller=FakeRoller([5, 3]))
        before = store.load_campaign("fitd")
        original = store.save

        def fail_record_save(campaign):
            if campaign.roll_log:
                raise OSError("roll log save failed")
            return original(campaign)

        with patch.object(store, "save", side_effect=fail_record_save):
            with self.assertRaises(OSError):
                engine.system_check("ada", "Prowess", difficulty="resist")
        saved = store.load_campaign("fitd")
        self.assertEqual(saved.entities["ada"].data["stress"], before.entities["ada"].data["stress"])
        self.assertEqual(saved.entities["bo"].data["stress"], before.entities["bo"].data["stress"])
        self.assertEqual(saved.roll_log, [])
