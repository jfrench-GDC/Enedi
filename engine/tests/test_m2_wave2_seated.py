"""Wave 2 catalog decisions on the seated Rust check route.

Sheet modifiers, bonus and penalty dice, opposed degrees, invocations and
point costs run through execute_action on a new catalog campaign. Python
gameplay stays disabled. A refused action leaves state unchanged. An
unpinned historical save stays on the Python evaluator.
"""

import copy
import unittest

from dmcore import core_bridge, systems
from dmcore.coc import opposed
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError, RollParked
from dmcore.playtest_stats import replay_playthrough
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore, _spec_digest

from tests._util import FakeRoller


def _party_ember():
    return [
        {"id": "ada", "name": "Ada", "hp": 10, "abilities": {"STR": 4, "WIS": 3}},
        {"id": "bo", "name": "Bo", "hp": 10, "abilities": {"STR": 1, "WIS": 0}},
    ]


def _party_coc(ada=40, bo=55, skill="Spot Hidden"):
    return [
        {"id": "ada", "name": "Ada", "hp": 10, "skills": {skill: ada}},
        {"id": "bo", "name": "Bo", "hp": 10, "skills": {skill: bo}},
    ]


def _party_fate(ada_points=1, bo_points=3):
    return [
        {"id": "ada", "name": "Ada", "hp": 10, "fate_points": ada_points,
         "skills": {"Fight": 2}, "aspects": ["Quick"], "physical_stress": [1, 2]},
        {"id": "bo", "name": "Bo", "hp": 10, "fate_points": bo_points,
         "skills": {"Fight": 4}, "aspects": ["Steady"], "physical_stress": [1, 2]},
    ]


class Wave2SeatedRoute(unittest.TestCase):
    def setUp(self):
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, ruleset, party, seed=7, runtime=None, locations=None):
        scene = {
            "id": campaign, "title": "Hall", "ruleset": ruleset,
            "starting_location": "hall",
            "locations": locations or [{"id": "hall", "name": "Hall"}],
            "party": party,
        }
        built = Scenario.from_dict(scene).build_campaign(
            campaign, seed=seed, pinned_runtime=runtime,
        )
        built.seed = seed
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, scene, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=Roller(seed=seed))

    def _reload(self, engine):
        loaded = self.store.load_campaign(engine.campaign.id)
        return Engine(
            loaded, store=self.store, roller=roller_from_campaign(loaded),
        )

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_ember_sheet_modifier_uses_only_the_acting_seat(self):
        engine = self._open("ember-wave2", "ember-lite", _party_ember())
        self.assertEqual(engine.campaign.runtime["kind"], "checks")
        self.assertEqual(engine.campaign.runtime["executor"], "rust")
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller([11])
            missed = execute_action(
                {"type": "check", "actor": "ada", "ability": "WIS", "dc": 15,
                 "command_id": "ember-miss"},
                engine,
            )
            self.assertFalse(missed["result"]["success"])
            self.assertEqual(missed["result"]["modifier"], 3)
            self.assertEqual(missed["result"]["total"], 14)
            self.assertEqual(engine._resolve("ada").hp, 10)
            self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], 0)

            engine.roller = FakeRoller([12])
            tied = execute_action(
                {"type": "check", "actor": "ada", "ability": "WIS", "dc": 15,
                 "command_id": "ember-tie"},
                engine,
            )
            self.assertEqual(tied["result"]["modifier"], 3)
            self.assertEqual(tied["result"]["total"], 15)
            self.assertTrue(tied["result"]["success"])
            self.assertEqual(engine._resolve("ada").data["modifiers"]["WIS"], 3)
            self.assertEqual(engine._resolve("bo").data["modifiers"]["WIS"], 0)

            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "check", "actor": "missing", "ability": "WIS", "dc": 15,
                     "command_id": "ember-absent"},
                    engine,
                )
            self.assertEqual(engine.campaign.state_signature(), before)

            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = self._reload(engine)
        self.assertEqual(restored.campaign.runtime["digest"], engine.campaign.runtime["digest"])
        self.assertEqual(restored._resolve("ada").data["modifiers"]["WIS"], 3)
        self.assertEqual(restored._resolve("bo").data["modifiers"]["WIS"], 0)
        self.assertEqual(systems.resolve_runtime("ember-lite"), {"kind": "builtin"})

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_bonus_and_penalty_dice_keep_the_acting_rating(self):
        for ruleset in ("coc7", "brp"):
            engine = self._open(f"{ruleset}-dice", ruleset, _party_coc(ada=25, bo=95))
            with core_bridge.python_gameplay_disabled():
                engine.roller = FakeRoller([10, 4, 6])
                helped = execute_action(
                    {"type": "check", "actor": "ada", "ability": "Spot Hidden",
                     "bonus": 1, "command_id": f"{ruleset}-bonus"},
                    engine,
                )
                self.assertEqual(helped["result"]["roll"], 6)
                self.assertTrue(helped["result"]["success"])
                self.assertEqual(engine._resolve("ada").data["skills"]["Spot Hidden"], 25)
                self.assertEqual(engine._resolve("bo").data["skills"]["Spot Hidden"], 95)

                engine.roller = FakeRoller([2, 8, 1])
                hurt = execute_action(
                    {"type": "check", "actor": "ada", "ability": "Spot Hidden",
                     "penalty": 1, "command_id": f"{ruleset}-penalty"},
                    engine,
                )
                self.assertEqual(hurt["result"]["roll"], 81)
                self.assertFalse(hurt["result"]["success"])
                self.assertEqual(engine._resolve("bo").data["skills"]["Spot Hidden"], 95)

                retry = execute_action(
                    {"type": "check", "actor": "ada", "ability": "Spot Hidden",
                     "penalty": 1, "command_id": f"{ruleset}-penalty"},
                    engine,
                )
                self.assertTrue(retry["duplicate"])
                self.assertEqual(retry["result"]["roll"], 81)

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_opposed_degrees_use_rating_then_the_lower_roll(self):
        engine = self._open("coc-opposed", "coc7", _party_coc(ada=65, bo=55))
        self.assertTrue(engine.campaign.runtime["spec"].get("opposed"))
        with core_bridge.python_gameplay_disabled():
            before = copy.deepcopy(engine.campaign.entities)
            with self.assertRaises(EngineError) as aimed:
                execute_action(
                    {"type": "opposed", "actor": "ada", "ability": "Spot Hidden",
                     "target": "ada", "command_id": "opposed-self"},
                    engine,
                )
            self.assertIn("another actor", str(aimed.exception).lower())
            self.assertEqual(engine.campaign.entities, before)
            self.assertEqual(engine.roller.history, [])

            with self.assertRaises(EngineError) as missing:
                execute_action(
                    {"type": "opposed", "actor": "ada", "ability": "Spot Hidden",
                     "command_id": "opposed-none"},
                    engine,
                )
            self.assertIn("no target", str(missing.exception).lower())
            self.assertEqual(engine.campaign.entities, before)

            # Hard beats regular.
            engine.roller = FakeRoller([2, 0, 4, 0])
            won = execute_action(
                {"type": "opposed", "actor": "ada", "ability": "Spot Hidden",
                 "target": "bo", "command_id": "opposed-degree"},
                engine,
            )
            self.assertTrue(won["result"]["success"])
            self.assertEqual(won["result"]["winner"], "a")
            self.assertEqual(won["result"]["degree"], "hard")
            self.assertEqual(won["result"]["opposition"], "regular")
            self.assertEqual(engine._resolve("bo").data["skills"]["Spot Hidden"], 55)

            # Same regular degree: higher rating wins.
            engine.roller = FakeRoller([5, 1, 4, 0])
            rated = execute_action(
                {"type": "opposed", "actor": "ada", "ability": "Spot Hidden",
                 "target": "bo", "command_id": "opposed-rating"},
                engine,
            )
            self.assertEqual(rated["result"]["degree"], "regular")
            self.assertEqual(rated["result"]["opposition"], "regular")
            self.assertEqual(
                opposed("regular", 65, 51, "regular", 55, 40), "a",
            )
            self.assertEqual(rated["result"]["winner"], "a")
            self.assertTrue(rated["result"]["success"])

            # Same degree and rating: the lower roll wins.
            engine = self._open("coc-roll", "coc7", _party_coc(ada=50, bo=50))
            engine.roller = FakeRoller([4, 0, 2, 0])
            lower = execute_action(
                {"type": "opposed", "actor": "ada", "ability": "Spot Hidden",
                 "target": "bo", "command_id": "opposed-roll"},
                engine,
            )
            self.assertEqual(lower["result"]["roll"], 40)
            self.assertEqual(lower["result"]["opposition_roll"], 20)
            self.assertEqual(opposed("regular", 50, 40, "regular", 50, 20), "b")
            self.assertEqual(lower["result"]["winner"], "b")
            self.assertFalse(lower["result"]["success"])

            brp = self._open("brp-opposed", "brp", _party_coc(ada=65, bo=55))
            brp.roller = FakeRoller([2, 0, 4, 0])
            brp_won = execute_action(
                {"type": "opposed", "actor": "ada", "ability": "Spot Hidden",
                 "target": "bo", "command_id": "brp-opposed-degree"},
                brp,
            )
            self.assertEqual(brp_won["result"]["winner"], "a")
            self.assertEqual(brp._resolve("bo").data["skills"]["Spot Hidden"], 55)

            renamed = self._open(
                "coc-renamed", "coc7", _party_coc(ada=65, bo=55, skill="Notice"),
            )
            renamed.roller = FakeRoller([2, 0, 4, 0])
            mapped = execute_action(
                {"type": "opposed", "actor": "ada", "ability": "Notice",
                 "target": "bo", "command_id": "opposed-renamed"},
                renamed,
            )
            self.assertEqual(mapped["result"]["winner"], "a")
            self.assertEqual(renamed._resolve("bo").data["skills"]["Notice"], 55)

            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = self._reload(engine)
        self.assertEqual(restored._resolve("ada").data["skills"]["Spot Hidden"], 50)
        self.assertEqual(systems.resolve_runtime("coc7"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("brp"), {"kind": "builtin"})

        historical = self._open(
            "coc-legacy", "coc7", _party_coc(), runtime={"kind": "legacy"},
        )
        self.assertIsNone(historical._check_spec)
        historical.roller = FakeRoller([2, 0, 4, 0])
        old = execute_action(
            {"type": "opposed", "actor": "ada", "ability": "Spot Hidden",
             "target": "bo"},
            historical,
        )
        self.assertEqual(old["result"]["winner"], "a")
        self.assertIsNone(historical.campaign.runtime)

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_invoke_spends_one_point_and_a_missing_point_rolls_nothing(self):
        for ruleset in ("fate", "contextbound"):
            engine = self._open(f"{ruleset}-invoke", ruleset, _party_fate())
            self.assertTrue(engine.campaign.runtime["spec"].get("costs"))
            with core_bridge.python_gameplay_disabled():
                engine.roller = FakeRoller([2, 2, 2, 2])
                tied = execute_action(
                    {"type": "check", "actor": "ada", "ability": "Fight",
                     "purpose": "invoke", "dc": 4, "invokes": 1,
                     "command_id": f"{ruleset}-tie"},
                    engine,
                )
                self.assertTrue(tied["result"]["success"])
                self.assertEqual(tied["result"]["total"], 4)
                self.assertEqual(engine._resolve("ada").data["fate_points"], 0)
                self.assertEqual(engine._resolve("bo").data["fate_points"], 3)
                self.assertEqual(engine._resolve("ada").data["aspects"], ["Quick"])
                self.assertEqual(engine._resolve("bo").data["physical_stress"], [1, 2])

                rolled = list(engine.roller.history)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as refused:
                    execute_action(
                        {"type": "check", "actor": "ada", "ability": "Fight",
                         "purpose": "invoke", "dc": 4, "invokes": 1,
                         "command_id": f"{ruleset}-empty"},
                        engine,
                    )
                self.assertIn("fate point", str(refused.exception))
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, rolled)
                self.assertEqual(engine._resolve("ada").data["fate_points"], 0)
                self.assertEqual(engine._resolve("bo").data["fate_points"], 3)

                retry = execute_action(
                    {"type": "check", "actor": "ada", "ability": "Fight",
                     "purpose": "invoke", "dc": 4, "invokes": 1,
                     "command_id": f"{ruleset}-tie"},
                    engine,
                )
                self.assertTrue(retry["duplicate"])
                self.assertEqual(engine._resolve("ada").data["fate_points"], 0)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

            restored = self._reload(engine)
            self.assertEqual(restored._resolve("ada").data["fate_points"], 0)
            self.assertEqual(restored._resolve("bo").data["fate_points"], 3)
            self.assertEqual(systems.resolve_runtime(ruleset), {"kind": "builtin"})

        historical = self._open(
            "fate-legacy", "fate", _party_fate(), runtime={"kind": "legacy"},
        )
        self.assertIsNone(historical._check_spec)
        historical.roller = FakeRoller([2, 2, 2, 2])
        kept = execute_action(
            {"type": "check", "actor": "ada", "ability": "Fight",
             "purpose": "invoke", "dc": 4, "invokes": 1},
            historical,
        )
        self.assertTrue(kept["result"]["success"])
        # The historical seated check still leaves the spend to the table host.
        self.assertEqual(historical._resolve("ada").data["fate_points"], 1)

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_unpinned_opposed_keeps_the_recorded_family_and_refuses_self_by_name(self):
        fate = self._open("fate-opposed-legacy", "fate", _party_fate(), runtime={"kind": "legacy"})
        before = fate.campaign.state_signature()
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "opposed", "actor": "ada", "ability": "Fight", "target": "bo"},
                fate,
            )
        self.assertIn("opposed", str(refused.exception).lower())
        self.assertEqual(fate.campaign.state_signature(), before)

        ember = self._open(
            "ember-opposed-legacy", "ember-lite", _party_ember(), runtime={"kind": "legacy"},
        )
        before = ember.campaign.state_signature()
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "opposed", "actor": "ada", "ability": "WIS", "target": "bo"},
                ember,
            )
        self.assertEqual(ember.campaign.state_signature(), before)

        engine = self._open("coc-self-name", "coc7", _party_coc(ada=65, bo=55))
        before = engine.campaign.state_signature()
        with core_bridge.python_gameplay_disabled():
            with self.assertRaises(EngineError) as named:
                execute_action(
                    {"type": "opposed", "actor": "Ada", "ability": "Spot Hidden",
                     "target": "ada", "command_id": "opposed-name"},
                    engine,
                )
            self.assertIn("another actor", str(named.exception).lower())
            with self.assertRaises(EngineError) as cased:
                execute_action(
                    {"type": "opposed", "actor": "ada", "ability": "Spot Hidden",
                     "target": "ADA", "command_id": "opposed-case"},
                    engine,
                )
            self.assertIn("another actor", str(cased.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_ember_attack_hits_misses_and_leaves_a_refusal_unchanged(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "ac": 12, "to_hit": 2, "damage": "1d4",
             "abilities": {"STR": 4, "WIS": 3}},
            {"id": "bo", "name": "Bo", "hp": 10, "ac": 14, "to_hit": 0, "damage": "1d4",
             "abilities": {"STR": 1, "WIS": 0}},
        ]
        engine = self._open("ember-attack", "ember-lite", party)
        self.assertIn("attack", engine.campaign.runtime["spec"]["actions"])
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller([12, 3])
            hit = execute_action(
                {"type": "attack", "actor": "ada", "target": "bo", "command_id": "ember-hit"},
                engine,
            )
            self.assertTrue(hit["result"]["hit"])
            self.assertEqual(hit["result"]["damage"], 3)
            self.assertEqual(engine._resolve("bo").hp, 7)
            self.assertEqual(engine._resolve("ada").hp, 10)

            engine.roller = FakeRoller([1])
            missed = execute_action(
                {"type": "attack", "actor": "ada", "target": "bo", "command_id": "ember-miss"},
                engine,
            )
            self.assertFalse(missed["result"]["hit"])
            self.assertEqual(engine._resolve("bo").hp, 7)

            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "attack", "actor": "ada", "target": "missing",
                     "command_id": "ember-absent"},
                    engine,
                )
            self.assertEqual(engine.campaign.state_signature(), before)

            retry = execute_action(
                {"type": "attack", "actor": "ada", "target": "bo", "command_id": "ember-hit"},
                engine,
            )
            self.assertTrue(retry["duplicate"])
            self.assertEqual(engine._resolve("bo").hp, 7)

            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = self._reload(engine)
        self.assertEqual(restored._resolve("bo").hp, 7)
        self.assertEqual(restored._resolve("ada").hp, 10)

        historical = self._open(
            "ember-attack-legacy", "ember-lite", party, runtime={"kind": "legacy"},
        )
        historical.roller = FakeRoller([12, 3])
        old = execute_action(
            {"type": "attack", "actor": "ada", "target": "bo"},
            historical,
        )
        self.assertTrue(old["result"]["hit"])
        self.assertEqual(historical._resolve("bo").hp, 7)

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_brp_defence_bonus_insanity_ticks_and_chase(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "mov": 2, "sanity": 60,
             "skills": {"Fighting": 65, "Spot Hidden": 40},
             "characteristics": {"STR": 60, "SIZ": 70}},
            {"id": "bo", "name": "Bo", "hp": 10, "mov": 1, "sanity": 50,
             "skills": {"Fighting": 40, "Spot Hidden": 55},
             "characteristics": {"STR": 40, "SIZ": 50}},
        ]
        locations = [
            {"id": "hall", "name": "Hall", "exits": ["yard"]},
            {"id": "yard", "name": "Yard", "exits": ["hall", "gate"]},
            {"id": "gate", "name": "Gate", "exits": ["yard"]},
        ]
        engine = self._open("coc-combat", "coc7", party, locations=locations)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller([2, 0, 4, 0])
            dodged = execute_action(
                {"type": "defence", "actor": "ada", "target": "bo", "ability": "Fighting",
                 "mode": "dodge", "command_id": "coc-dodge"},
                engine,
            )
            self.assertEqual(dodged["result"]["defence"], "attacker")
            self.assertEqual(engine._resolve("bo").data["skills"]["Fighting"], 40)

            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "defence", "actor": "ada", "target": "bo", "ability": "Fighting",
                     "mode": "shrug", "command_id": "coc-bad-mode"},
                    engine,
                )
            self.assertEqual(engine.campaign.state_signature(), before)

            bonus = execute_action(
                {"type": "damage_bonus", "actor": "ada", "command_id": "coc-db"},
                engine,
            )
            self.assertEqual(bonus["result"]["formula"], "1d4")
            self.assertEqual(engine._resolve("ada").data["damage_bonus"], "1d4")
            self.assertEqual(engine._resolve("bo").data.get("damage_bonus"), None)

            steady = execute_action(
                {"type": "insanity", "actor": "ada", "loss": 4, "command_id": "coc-steady"},
                engine,
            )
            self.assertFalse(steady["result"]["temporary"])
            bout = execute_action(
                {"type": "insanity", "actor": "ada", "loss": 5, "day_loss": 12,
                 "command_id": "coc-bout"},
                engine,
            )
            self.assertTrue(bout["result"]["temporary"])
            self.assertTrue(bout["result"]["indefinite"])
            self.assertIn("temporary_insanity", engine._resolve("ada").data["conditions"])
            self.assertNotIn("temporary_insanity", engine._resolve("bo").data.get("conditions") or [])

            engine.roller = FakeRoller([40, 7])
            held = execute_action(
                {"type": "skill_tick", "actor": "ada", "ability": "Spot Hidden",
                 "command_id": "coc-hold"},
                engine,
            )
            self.assertFalse(held["result"]["success"])
            self.assertEqual(engine._resolve("ada").data["skills"]["Spot Hidden"], 40)

            engine.roller = FakeRoller([46, 7])
            grown = execute_action(
                {"type": "skill_tick", "actor": "ada", "ability": "Spot Hidden",
                 "command_id": "coc-tick"},
                engine,
            )
            self.assertTrue(grown["result"]["success"])
            self.assertEqual(grown["result"]["gain"], 7)
            self.assertEqual(engine._resolve("ada").data["skills"]["Spot Hidden"], 47)
            self.assertEqual(engine._resolve("bo").data["skills"]["Spot Hidden"], 55)

            moved = execute_action(
                {"type": "chase", "actor": "ada", "target": "yard", "command_id": "coc-chase"},
                engine,
            )
            self.assertEqual(moved["result"]["target"], "yard")
            self.assertEqual(engine._resolve("ada").data["location"], "yard")
            self.assertNotEqual(engine._resolve("bo").data.get("location"), "yard")

            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "chase", "actor": "bo", "target": "gate",
                     "command_id": "coc-chase-skip"},
                    engine,
                )
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(engine._resolve("ada").data["location"], "yard")
            self.assertNotEqual(engine._resolve("bo").data.get("location"), "gate")

            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = self._reload(engine)
        self.assertEqual(restored._resolve("ada").data["skills"]["Spot Hidden"], 47)
        self.assertEqual(restored._resolve("ada").data["damage_bonus"], "1d4")
        self.assertEqual(restored._resolve("ada").data["location"], "yard")

        renamed = self._open(
            "coc-renamed-tick", "coc7",
            [{"id": "ada", "name": "Ada", "hp": 10, "skills": {"Notice": 40}},
             {"id": "bo", "name": "Bo", "hp": 10, "skills": {"Notice": 55}}],
        )
        renamed.roller = FakeRoller([46, 3])
        ticked = execute_action(
            {"type": "skill_tick", "actor": "ada", "ability": "Notice",
             "command_id": "coc-renamed"},
            renamed,
        )
        self.assertEqual(ticked["result"]["gain"], 3)
        self.assertEqual(renamed._resolve("ada").data["skills"]["Notice"], 43)

        historical = self._open(
            "coc-combat-legacy", "coc7", party, runtime={"kind": "legacy"},
        )
        historical.roller = FakeRoller([2, 0, 4, 0])
        old = execute_action(
            {"type": "defence", "actor": "ada", "target": "bo", "ability": "Fighting",
             "mode": "fight_back"},
            historical,
        )
        self.assertEqual(old["result"]["defence"], "attacker")

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_fate_stress_absorb_consequence_concede_taken_out_and_aspects(self):
        for ruleset in ("fate", "contextbound"):
            engine = self._open(f"{ruleset}-stress", ruleset, _party_fate())
            with core_bridge.python_gameplay_disabled():
                absorbed = execute_action(
                    {"type": "stress", "actor": "ada", "amount": 2,
                     "command_id": f"{ruleset}-stress"},
                    engine,
                )
                self.assertEqual(absorbed["result"]["box"], 2)
                self.assertEqual(engine._resolve("ada").data["physical_stress"], [1])
                self.assertEqual(engine._resolve("bo").data["physical_stress"], [1, 2])

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError):
                    execute_action(
                        {"type": "stress", "actor": "ada", "amount": 2,
                         "command_id": f"{ruleset}-stress-miss"},
                        engine,
                    )
                self.assertEqual(engine.campaign.state_signature(), before)

                written = execute_action(
                    {"type": "consequence", "actor": "ada", "severity": "mild",
                     "aspect": "Bruised Ribs", "command_id": f"{ruleset}-mild"},
                    engine,
                )
                self.assertEqual(written["result"]["aspect"], "Bruised Ribs")
                self.assertEqual(engine._resolve("ada").data["consequences"]["mild"], "Bruised Ribs")
                self.assertEqual(engine._resolve("ada").data["aspects"], ["Quick"])

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError):
                    execute_action(
                        {"type": "consequence", "actor": "ada", "severity": "mild",
                         "aspect": "Again", "command_id": f"{ruleset}-mild-again"},
                        engine,
                    )
                self.assertEqual(engine.campaign.state_signature(), before)

                hit = execute_action(
                    {"type": "absorb", "actor": "bo", "shifts": 2,
                     "command_id": f"{ruleset}-absorb"},
                    engine,
                )
                self.assertFalse(hit["result"]["taken_out"])
                self.assertEqual(engine._resolve("bo").data["physical_stress"], [1])

                conceded = execute_action(
                    {"type": "concede", "actor": "ada", "command_id": f"{ruleset}-concede"},
                    engine,
                )
                self.assertTrue(conceded["result"]["conceded"])
                self.assertTrue(engine._resolve("ada").data["conceded"])

                out = execute_action(
                    {"type": "taken_out", "actor": "bo", "shifts": 3,
                     "command_id": f"{ruleset}-out"},
                    engine,
                )
                self.assertTrue(out["result"]["taken_out"])
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError):
                    execute_action(
                        {"type": "concede", "actor": "bo",
                         "command_id": f"{ruleset}-concede-late"},
                        engine,
                    )
                self.assertEqual(engine.campaign.state_signature(), before)

                text = execute_action(
                    {"type": "aspects", "actor": "ada", "aspect": "Quick",
                     "command_id": f"{ruleset}-aspect"},
                    engine,
                )
                self.assertEqual(text["result"]["aspects"], ["Quick"])
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError):
                    execute_action(
                        {"type": "aspects", "actor": "ada", "aspect": "Steady",
                         "command_id": f"{ruleset}-wrong-aspect"},
                        engine,
                    )
                self.assertEqual(engine.campaign.state_signature(), before)

                engine.roller = FakeRoller([2, 2, 2, 2])
                invoked = execute_action(
                    {"type": "check", "actor": "ada", "ability": "Fight",
                     "purpose": "invoke", "dc": 4, "invokes": 1, "aspect": "Quick",
                     "command_id": f"{ruleset}-invoke-aspect"},
                    engine,
                )
                self.assertTrue(invoked["result"]["success"])
                self.assertEqual(engine._resolve("ada").data["aspects"], ["Quick"])

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

            restored = self._reload(engine)
            self.assertEqual(restored._resolve("ada").data["physical_stress"], [1])
            self.assertEqual(restored._resolve("ada").data["consequences"]["mild"], "Bruised Ribs")
            self.assertEqual(restored._resolve("bo").data["taken_out"], True)

        historical = self._open(
            "fate-stress-legacy", "fate", _party_fate(), runtime={"kind": "legacy"},
        )
        kept = execute_action(
            {"type": "stress", "actor": "ada", "amount": 2},
            historical,
        )
        self.assertEqual(kept["result"]["box"], 2)
        self.assertEqual(historical._resolve("ada").data["physical_stress"], [1])

    def _old_check_pin(self, ruleset):
        pin = copy.deepcopy(systems.check_snapshot(ruleset))
        pin["spec"].pop("actions", None)
        pin["digest"] = _spec_digest(pin["spec"])
        return pin

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_absorb_marks_a_used_consequence_and_refuses_a_second_use(self):
        engine = self._open("fate-absorb-slot", "fate", _party_fate())
        with core_bridge.python_gameplay_disabled():
            first = execute_action(
                {"type": "absorb", "actor": "ada", "shifts": 4, "use_stress": False,
                 "command_id": "absorb-first"},
                engine,
            )
            self.assertTrue(first["result"]["mild"])
            self.assertTrue(first["result"]["moderate"])
            held = engine._resolve("ada").data["consequences"]
            self.assertIs(held["mild"], True)
            self.assertIs(held["moderate"], True)
            written = execute_action(
                {"type": "consequence", "actor": "ada", "severity": "mild",
                 "aspect": "Bruised Ribs", "command_id": "absorb-name"},
                engine,
            )
            self.assertEqual(written["result"]["aspect"], "Bruised Ribs")
            before = engine.campaign.state_signature()
            second = execute_action(
                {"type": "absorb", "actor": "ada", "shifts": 2, "use_stress": False,
                 "command_id": "absorb-second"},
                engine,
            )
            self.assertFalse(second["result"]["mild"])
            self.assertFalse(second["result"]["moderate"])
            self.assertTrue(second["result"]["severe"])
            self.assertEqual(engine._resolve("ada").data["consequences"]["mild"], "Bruised Ribs")
            self.assertIs(engine._resolve("ada").data["consequences"]["severe"], True)
            self.assertNotEqual(engine.campaign.state_signature(), before)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = self._reload(engine)
        self.assertEqual(restored._resolve("ada").data["consequences"]["mild"], "Bruised Ribs")
        self.assertIs(restored._resolve("ada").data["consequences"]["severe"], True)

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_an_old_check_pin_without_actions_keeps_the_catalog_leftovers(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "mov": 2, "sanity": 60,
             "skills": {"Fighting": 65, "Spot Hidden": 40},
             "characteristics": {"STR": 60, "SIZ": 70}},
            {"id": "bo", "name": "Bo", "hp": 10, "mov": 1, "sanity": 50,
             "skills": {"Fighting": 40, "Spot Hidden": 55},
             "characteristics": {"STR": 40, "SIZ": 50}},
        ]
        pin = self._old_check_pin("coc7")
        engine = self._open("coc-old-pin", "coc7", party, runtime=pin)
        self.assertIsNone((engine._check_spec or {}).get("actions"))
        engine.roller = FakeRoller([2, 0, 4, 0])
        dodged = execute_action(
            {"type": "defence", "actor": "ada", "target": "bo", "ability": "Fighting",
             "mode": "dodge", "command_id": "old-dodge"},
            engine,
        )
        self.assertEqual(dodged["result"]["defence"], "attacker")
        bonus = execute_action(
            {"type": "damage_bonus", "actor": "ada", "command_id": "old-db"},
            engine,
        )
        self.assertEqual(bonus["result"]["formula"], "1d4")
        self.assertEqual(engine.campaign.runtime["digest"], pin["digest"])
        self.assertNotIn("actions", engine.campaign.runtime["spec"])
        ember_pin = self._old_check_pin("ember-lite")
        ember = self._open(
            "ember-old-pin", "ember-lite",
            [{"id": "ada", "name": "Ada", "hp": 10, "ac": 12, "to_hit": 2, "damage": "1d4",
              "abilities": {"STR": 4}},
             {"id": "bo", "name": "Bo", "hp": 10, "ac": 14, "to_hit": 0, "damage": "1d4",
              "abilities": {"STR": 1}}],
            runtime=ember_pin,
        )
        ember.roller = FakeRoller([12, 3])
        hit = execute_action(
            {"type": "attack", "actor": "ada", "target": "bo", "command_id": "old-atk"},
            ember,
        )
        self.assertTrue(hit["result"]["hit"])
        self.assertEqual(ember.campaign.runtime["digest"], ember_pin["digest"])

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_stress_and_absorb_refuse_a_track_that_is_not_stress(self):
        engine = self._open("fate-track", "fate", _party_fate())
        engine._resolve("ada").data["loot"] = [1, 2]
        before = engine.campaign.state_signature()
        with core_bridge.python_gameplay_disabled():
            with self.assertRaises(EngineError) as refused:
                execute_action(
                    {"type": "stress", "actor": "ada", "amount": 1, "track": "loot",
                     "command_id": "bad-stress-track"},
                    engine,
                )
            self.assertIn("stress track", str(refused.exception))
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "absorb", "actor": "ada", "shifts": 1, "track": "fate_points",
                     "command_id": "bad-absorb-track"},
                    engine,
                )
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine._resolve("ada").data["loot"], [1, 2])
        self.assertEqual(engine._resolve("ada").data["fate_points"], 1)
        self.assertEqual(engine._resolve("ada").data["physical_stress"], [1, 2])
        self.assertEqual(engine._resolve("bo").data["physical_stress"], [1, 2])

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_a_missing_ac_matches_the_catalog_attack(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "to_hit": 0, "damage": "1d4",
             "abilities": {"STR": 4}},
            {"id": "bo", "name": "Bo", "hp": 10, "abilities": {"STR": 1}},
        ]
        pinned = self._open("ember-missing-ac", "ember-lite", party)
        pinned._resolve("bo").data.pop("ac", None)
        pinned.roller = FakeRoller([5, 2])
        with core_bridge.python_gameplay_disabled():
            hit = execute_action(
                {"type": "attack", "actor": "ada", "target": "bo",
                 "command_id": "missing-ac"},
                pinned,
            )
        self.assertEqual(hit["result"]["ac"], 0)
        self.assertTrue(hit["result"]["hit"])
        self.assertEqual(pinned._resolve("bo").hp, 8)
        catalog = self._open(
            "ember-missing-ac-legacy", "ember-lite", party, runtime={"kind": "legacy"},
        )
        catalog._resolve("bo").data.pop("ac", None)
        catalog.roller = FakeRoller([5, 2])
        old = execute_action(
            {"type": "attack", "actor": "ada", "target": "bo"},
            catalog,
        )
        self.assertEqual(old["result"]["ac"], 0)
        self.assertTrue(old["result"]["hit"])
        self.assertEqual(catalog._resolve("bo").hp, 8)

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_a_refused_invoke_leaves_fate_points_unspent(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "fate_points": 3,
             "skills": {"Fight": 2}, "aspects": ["Quick"], "physical_stress": [1, 2]},
        ]
        engine = self._open("fate-refuse-spend", "fate", party)
        engine.roller = FakeRoller([2, 2, 2, 2])
        with core_bridge.python_gameplay_disabled():
            spent = execute_action(
                {"type": "check", "actor": "ada", "ability": "Fight",
                 "purpose": "invoke", "dc": 0, "invokes": 1, "aspect": "Quick",
                 "command_id": "spend-two"},
                engine,
            )
            self.assertTrue(spent["result"]["success"])
            self.assertEqual(engine._resolve("ada").data.get("fate_points"), 2)
            before = engine.campaign.state_signature()
            rolled = list(engine.roller.history)
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "check", "actor": "ada", "ability": "Fight",
                     "purpose": "invoke", "dc": 0, "invokes": 1, "aspect": "Missing",
                     "command_id": "bad-aspect"},
                    engine,
                )
            with self.assertRaises(EngineError):
                execute_action(
                    {"type": "check", "actor": "ada", "ability": "NoSuch",
                     "purpose": "invoke", "dc": 0, "invokes": 1,
                     "command_id": "bad-ability"},
                    engine,
                )
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(engine.roller.history, rolled)
            self.assertEqual(engine._resolve("ada").data.get("fate_points"), 2)
        bare = Scenario.from_dict({
            "id": "fate-refuse-nostore", "title": "Hall", "ruleset": "fate",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": party,
        }).build_campaign("fate-refuse-nostore", seed=7)
        lone = Engine(bare, roller=FakeRoller([2, 2, 2, 2]))
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "check", "actor": "ada", "ability": "Fight",
                 "purpose": "invoke", "dc": 0, "invokes": 1, "aspect": "Missing"},
                lone,
            )
        self.assertEqual(lone._resolve("ada").data.get("fate_points"), 3)
        fixture = Engine(
            Scenario.from_dict({
                "id": "fate-fixture-points", "title": "Hall", "ruleset": "fate",
                "starting_location": "hall",
                "locations": [{"id": "hall", "name": "Hall"}],
                "party": party,
            }).build_campaign("fate-fixture-points", seed=7),
            roller=FakeRoller([3, 2, 2, 1]),
        )
        fixture.system_check("ada", "Fight", dc=1, invokes=1)
        self.assertEqual(fixture._resolve("ada").data.get("fate_points"), 3)

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_a_cased_skill_tick_writes_the_existing_skill(self):
        engine = self._open(
            "coc-cased-tick", "coc7",
            [{"id": "ada", "name": "Ada", "hp": 10, "skills": {"Spot Hidden": 40}},
             {"id": "bo", "name": "Bo", "hp": 10, "skills": {"Spot Hidden": 55}}],
        )
        engine.roller = FakeRoller([46, 7])
        with core_bridge.python_gameplay_disabled():
            grown = execute_action(
                {"type": "skill_tick", "actor": "ada", "ability": "spot hidden",
                 "command_id": "cased-tick"},
                engine,
            )
        self.assertTrue(grown["result"]["success"])
        self.assertEqual(grown["result"]["gain"], 7)
        skills = engine._resolve("ada").data["skills"]
        self.assertEqual(skills["Spot Hidden"], 47)
        self.assertNotIn("spot hidden", skills)
        self.assertEqual(engine._resolve("bo").data["skills"]["Spot Hidden"], 55)

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_chase_movement_resets_when_the_round_ends(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "mov": 1, "ac": 12, "to_hit": 0,
             "damage": "1d4", "skills": {"Fighting": 40},
             "characteristics": {"STR": 40, "SIZ": 50}},
            {"id": "bo", "name": "Bo", "hp": 10, "mov": 1, "ac": 12,
             "skills": {"Fighting": 40},
             "characteristics": {"STR": 40, "SIZ": 50}},
        ]
        locations = [
            {"id": "hall", "name": "Hall", "exits": ["yard"]},
            {"id": "yard", "name": "Yard", "exits": ["hall"]},
        ]
        engine = self._open("coc-chase-reset", "coc7", party, locations=locations)
        with core_bridge.python_gameplay_disabled():
            moved = execute_action(
                {"type": "chase", "actor": "ada", "target": "yard",
                 "command_id": "chase-out"},
                engine,
            )
            self.assertEqual(moved["result"]["chase_left"], 0)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError) as refused:
                execute_action(
                    {"type": "chase", "actor": "ada", "target": "hall",
                     "command_id": "chase-spent"},
                    engine,
                )
            self.assertIn("no movement left", str(refused.exception))
            self.assertEqual(engine.campaign.state_signature(), before)
            engine._advance_round(engine._resolve("ada"))
            back = execute_action(
                {"type": "chase", "actor": "ada", "target": "hall",
                 "command_id": "chase-back"},
                engine,
            )
            self.assertEqual(back["result"]["target"], "hall")
            self.assertEqual(engine._resolve("ada").data["location"], "hall")
            self.assertNotEqual(engine._resolve("bo").data.get("location"), "hall")

    def test_unpinned_leftover_input_refuses_as_an_engine_error(self):
        fate = self._open(
            "fate-legacy-bad", "fate", _party_fate(), runtime={"kind": "legacy"},
        )
        before = fate.campaign.state_signature()
        for spec in (
            {"type": "consequence", "actor": "ada", "severity": "extreme",
             "aspect": "Nope"},
            {"type": "stress", "actor": "ada", "amount": "nope"},
            {"type": "absorb", "actor": "ada", "shifts": "nope"},
            {"type": "taken_out", "actor": "ada", "shifts": "nope"},
        ):
            with self.assertRaises(EngineError):
                execute_action(spec, fate)
        self.assertEqual(fate.campaign.state_signature(), before)
        coc = self._open(
            "coc-legacy-bad", "coc7",
            [{"id": "ada", "name": "Ada", "hp": 10, "sanity": 50,
              "skills": {"Fighting": 40},
              "characteristics": {"STR": 40, "SIZ": 50}}],
            runtime={"kind": "legacy"},
        )
        before = coc.campaign.state_signature()
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "insanity", "actor": "ada", "loss": "nope"},
                coc,
            )
        self.assertEqual(coc.campaign.state_signature(), before)

    def test_unpinned_invalid_defence_mode_leaves_rolls_unchanged(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "skills": {"Fighting": 65}},
            {"id": "bo", "name": "Bo", "hp": 10, "skills": {"Fighting": 40}},
        ]
        engine = self._open(
            "coc-legacy-mode", "coc7", party, runtime={"kind": "legacy"},
        )
        engine.roller = FakeRoller([2, 0, 4, 0])
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "defence", "actor": "ada", "target": "bo",
                 "ability": "Fighting", "mode": "shrug"},
                engine,
            )
        self.assertIn("dodge", str(refused.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        dodged = execute_action(
            {"type": "defence", "actor": "ada", "target": "bo",
             "ability": "Fighting", "mode": "dodge"},
            engine,
        )
        self.assertEqual(dodged["result"]["defence"], "attacker")
        bare = Scenario.from_dict({
            "id": "coc-legacy-mode-bare", "title": "Hall", "ruleset": "coc7",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": party,
        }).build_campaign(
            "coc-legacy-mode-bare", seed=7, pinned_runtime={"kind": "legacy"},
        )
        lone = Engine(bare, roller=FakeRoller([2, 0, 4, 0]))
        before = lone.campaign.state_signature()
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "defence", "actor": "ada", "target": "bo",
                 "ability": "Fighting", "mode": "shrug"},
                lone,
            )
        self.assertEqual(lone.campaign.state_signature(), before)
        self.assertEqual(lone.roller.history, [])
        self.assertEqual(list(lone.campaign.roll_log), [])
        brp = self._open(
            "brp-legacy-mode", "brp", party, runtime={"kind": "legacy"},
        )
        brp.roller = FakeRoller([2, 0, 4, 0])
        before = brp.campaign.state_signature()
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "defence", "actor": "ada", "target": "bo",
                 "ability": "Fighting", "mode": "shrug"},
                brp,
            )
        self.assertEqual(brp.campaign.state_signature(), before)
        self.assertEqual(brp.roller.history, [])

    def test_unpinned_stress_and_absorb_honour_the_named_track(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "fate_points": 1,
             "skills": {"Fight": 2}, "aspects": ["Quick"],
             "physical_stress": [1, 2], "mental_stress": [1, 2]},
        ]
        engine = self._open(
            "fate-legacy-track", "fate", party, runtime={"kind": "legacy"},
        )
        stressed = execute_action(
            {"type": "stress", "actor": "ada", "amount": 1, "track": "mental_stress"},
            engine,
        )
        self.assertEqual(stressed["result"]["box"], 1)
        self.assertEqual(stressed["result"]["track"], "mental_stress")
        self.assertEqual(engine._resolve("ada").data["mental_stress"], [2])
        self.assertEqual(engine._resolve("ada").data["physical_stress"], [1, 2])
        absorbed = execute_action(
            {"type": "absorb", "actor": "ada", "shifts": 1, "track": "mental_stress"},
            engine,
        )
        self.assertEqual(absorbed["result"]["stress_box"], 2)
        self.assertEqual(absorbed["result"]["track"], "mental_stress")
        self.assertEqual(engine._resolve("ada").data["mental_stress"], [])
        self.assertEqual(engine._resolve("ada").data["physical_stress"], [1, 2])
        physical = execute_action(
            {"type": "stress", "actor": "ada", "amount": 2},
            engine,
        )
        self.assertEqual(physical["result"]["box"], 2)
        self.assertEqual(engine._resolve("ada").data["physical_stress"], [1])
        self.assertEqual(engine._resolve("ada").data["mental_stress"], [])
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "stress", "actor": "ada", "amount": 1, "track": "loot"},
                engine,
            )
        self.assertIn("stress track", str(refused.exception))
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "absorb", "actor": "ada", "shifts": 1, "track": "fate_points"},
                engine,
            )
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine._resolve("ada").data["physical_stress"], [1])
        self.assertEqual(engine._resolve("ada").data["mental_stress"], [])
        self.assertEqual(engine._resolve("ada").data["fate_points"], 1)

    @unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
    def test_defence_opposed_resume_keeps_the_saved_roll(self):
        """A defence that parks on the opposed draw finishes that saved roll.

        The pinned mode check must not consume the opposed request. Resume
        keeps the uninterrupted faces, and a refused command leaves the pause.
        """
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "skills": {"Fighting": 65}},
            {"id": "bo", "name": "Bo", "hp": 10, "skills": {"Fighting": 40}},
        ]
        spec = {
            "type": "defence", "actor": "ada", "target": "bo", "ability": "Fighting",
            "mode": "dodge", "command_id": "dodge-opposed",
        }
        faces = [2, 0, 4, 0, 9, 9, 1, 1]
        live = self._open("coc-defence-live", "coc7", party)
        with core_bridge.python_gameplay_disabled():
            live.roller = FakeRoller(faces)
            uninterrupted = execute_action(dict(spec, command_id="dodge-live"), live)
            self.assertEqual(uninterrupted["result"]["roll"], 20)
            self.assertEqual(uninterrupted["result"]["opposition_roll"], 40)
            self.assertEqual(uninterrupted["result"]["defence"], "attacker")

            engine = self._open("coc-defence-opposed", "coc7", party)
            engine.roller = FakeRoller(faces)
            engine.stop_at_roll_pause = True
            paused = execute_action(dict(spec), engine)
            self.assertEqual(paused["status"], "waiting_roll")
            pending = engine.campaign.procedure_state["pending"]
            self.assertEqual(pending["route"], "pinned")
            self.assertEqual(pending["name"], "defence")

            # Finish the mode pause with the hold still on, so the opposed
            # draw parks as the same defence command.
            engine.hold_roll_pause = True
            with self.assertRaises(RollParked):
                engine._finish_parked_pinned(pending, pending.get("resume") or {})
            held = engine.campaign.procedure_state["pending"]
            self.assertEqual(held["route"], "check")
            self.assertEqual(held["name"], "Fighting")
            self.assertEqual((held.get("resume") or {}).get("inputs", {}).get("versus"), "bo")
            self.assertEqual((held.get("spec") or {}).get("type"), "defence")
            self.assertEqual((held.get("spec") or {}).get("command_id"), "dodge-opposed")

            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError) as refused:
                execute_action(
                    {"type": "check", "actor": "ada", "ability": "Fighting",
                     "command_id": "other-while-opposed"},
                    engine,
                )
            self.assertIn("Waiting for the roll", str(refused.exception))
            self.assertEqual(engine.campaign.state_signature(), before)

            restored = self._reload(engine)
            restored.roller = FakeRoller(faces)
            finished = execute_action(dict(spec), restored)
            self.assertEqual(finished["result"]["roll"], 20)
            self.assertEqual(finished["result"]["opposition_roll"], 40)
            self.assertEqual(finished["result"]["defence"], "attacker")
            self.assertEqual(finished["result"], uninterrupted["result"])
            self.assertEqual([row.dice for row in restored.campaign.roll_log], [[2, 0]])
            self.assertNotIn("pending", restored.campaign.procedure_state or {})
            replayed = replay_playthrough(self.store, restored.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
