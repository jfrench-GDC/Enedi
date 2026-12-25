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
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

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

    def _open(self, campaign, ruleset, party, seed=7, runtime=None):
        scene = {
            "id": campaign, "title": "Hall", "ruleset": ruleset,
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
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
