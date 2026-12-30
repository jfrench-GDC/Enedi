"""Roll an authored fortune pool, or two dice keep-lowest when zero.

The catalog decision is recorded here before a procedures campaign plays it.
A six marks the pass. A four or five is a partial that still succeeds. Under
four fails and leaves stress and the other seat alone. Action, zero-dice, and
resistance stay on their documents. FitD stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import CHECK_ACTION, fitd_fortune_document
from tests.host import (
    Engine, EngineError, FakeRoller, Roller, Scenario, StateStore, compile_profile, diagnose,
    execute_action, panel, replay_playthrough, run, systems,
)


# Seed 7's first d6s are 3, 2, 4, then 6, 1, 1. Authored pool 3 keeps 4 (partial).
# Bo's same pool of three keeps 6 and marks. Stress and Hunt stay unread as pool.
ADA_PROWL = 2
BO_PROWL = 3
ADA_HUNT = 1
BO_HUNT = 0
ADA_STRESS = 1
BO_STRESS = 2
POOL = 3


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 9, "max_hp": 9,
            "stress": ADA_STRESS, "max_stress": 9, "trauma": 0,
            "actions": {"Prowl": ADA_PROWL, "Hunt": ADA_HUNT, "Skirmish": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 8, "max_hp": 8,
            "stress": BO_STRESS, "max_stress": 9, "trauma": 0,
            "actions": {"Prowl": BO_PROWL, "Hunt": BO_HUNT, "Skirmish": 2},
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class WrittenFitdFortune(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_branches_on_value_zero_and_reuses_the_partial_band(self):
        doc = fitd_fortune_document()
        self.assertEqual(diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "fortune")
        self.assertEqual(steps[0]["op"], "branch")
        self.assertEqual(steps[0]["when"], {"ref": "value.zero"})
        self.assertEqual(steps[0]["then"], [{
            "op": "roll", "as": "die", "count": {"lit": 2}, "sides": 6,
            "mode": "sum", "keep": "lowest", "keep_n": 1,
        }])
        self.assertEqual(steps[0]["else"], [{
            "op": "roll", "as": "die", "count": {"ref": "resource.rating"}, "sides": 6,
            "mode": "sum", "keep": "highest", "keep_n": 1,
        }])
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["name"], "total")
        self.assertEqual(steps[1]["value"], {"read": "die", "reading": "sum"})
        self.assertEqual(steps[2]["op"], "compare")
        self.assertEqual(steps[2]["right"], {"lit": 4})
        full = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "full"}
        )
        self.assertEqual(full["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertEqual(full["else"], [{
            "op": "branch", "when": {"ref": "success"}, "then": [{
                "op": "adjust", "resource": "partial", "amount": {"lit": 1},
            }],
        }])
        self.assertEqual(
            [step.get("resource") for step in steps if step.get("op") == "adjust"],
            [],
        )
        zero = next(row for row in doc["values"] if row["id"] == "zero")
        self.assertEqual(zero["initial"], 0)
        rating = next(row for row in doc["resources"] if row["id"] == "rating")
        self.assertEqual(rating["initial"], POOL)
        profile = {
            "id": "fitd-fortune", "name": "Fortune roll", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "fortune"
        )
        self.assertEqual(stored["steps"][0]["when"], {"ref": "value.zero"})
        self.assertEqual(stored["steps"][0]["else"][0]["keep"], "highest")
        self.assertEqual(stored["steps"][0]["else"][0]["keep_n"], 1)
        self.assertEqual(stored["steps"][0]["else"][0]["count"], {"ref": "resource.rating"})
        self.assertEqual(stored["steps"][0]["then"][0]["keep"], "lowest")
        self.assertEqual(stored["steps"][0]["then"][0]["count"], {"lit": 2})

    def test_a_miss_leaves_marks_a_partial_raises_partial_and_a_six_marks(self):
        under = run(
            fitd_fortune_document(pool=3), "fortune", {},
            force={"die": [3, 2, 1]}, actor="ada",
        )
        self.assertEqual(under["outputs"]["total"], 3)
        self.assertEqual(under["outputs"]["margin"], -1)
        self.assertFalse(under["outputs"]["success"])
        self.assertEqual(under["outputs"]["mark"], 0)
        self.assertEqual(under["outputs"]["partial"], 0)
        self.assertEqual(_kept(under, "rating"), 3)
        self.assertEqual(_kept(under, "stress"), 0)
        self.assertEqual(_kept(under, "mark"), 0)
        self.assertEqual(_kept(under, "partial"), 0)

        mixed = run(
            fitd_fortune_document(pool=3), "fortune", {},
            force={"die": [4, 2, 1]}, actor="ada",
        )
        self.assertEqual(mixed["outputs"]["total"], 4)
        self.assertEqual(mixed["outputs"]["margin"], 0)
        self.assertTrue(mixed["outputs"]["success"])
        self.assertEqual(mixed["outputs"]["mark"], 0)
        self.assertEqual(mixed["outputs"]["partial"], 1)
        self.assertEqual(_kept(mixed, "rating"), 3)
        self.assertEqual(_kept(mixed, "stress"), 0)

        made = run(
            fitd_fortune_document(pool=3), "fortune", {},
            force={"die": [6, 1, 2]}, actor="ada",
        )
        self.assertEqual(made["outputs"]["total"], 6)
        self.assertEqual(made["outputs"]["margin"], 2)
        self.assertTrue(made["outputs"]["success"])
        self.assertEqual(made["outputs"]["mark"], 1)
        self.assertEqual(made["outputs"]["partial"], 0)
        self.assertEqual(_kept(made, "rating"), 3)
        self.assertEqual(_kept(made, "stress"), 0)

        zero_miss = run(
            fitd_fortune_document(pool=3, zero=1), "fortune", {},
            force={"die": [3, 2]}, actor="ada",
        )
        self.assertEqual(zero_miss["outputs"]["total"], 2)
        self.assertFalse(zero_miss["outputs"]["success"])
        self.assertEqual(zero_miss["outputs"]["mark"], 0)
        self.assertEqual(zero_miss["outputs"]["partial"], 0)
        self.assertEqual(_kept(zero_miss, "stress"), 0)

        zero_partial = run(
            fitd_fortune_document(pool=3, zero=1), "fortune", {},
            force={"die": [5, 4]}, actor="ada",
        )
        self.assertEqual(zero_partial["outputs"]["total"], 4)
        self.assertTrue(zero_partial["outputs"]["success"])
        self.assertEqual(zero_partial["outputs"]["mark"], 0)
        self.assertEqual(zero_partial["outputs"]["partial"], 1)

        zero_hit = run(
            fitd_fortune_document(pool=3, zero=1), "fortune", {},
            force={"die": [6, 6]}, actor="ada",
        )
        self.assertEqual(zero_hit["outputs"]["total"], 6)
        self.assertTrue(zero_hit["outputs"]["success"])
        self.assertEqual(zero_hit["outputs"]["mark"], 1)
        self.assertEqual(zero_hit["outputs"]["partial"], 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "fortune")


class RustFitdFortune(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, zero: int = 0):
        doc = fitd_fortune_document(pool=POOL, zero=zero)
        systems.save_profile({
            "id": "fitd-fortune", "name": "Fortune roll", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Alley", "ruleset": "fitd-fortune",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(),
        }
        built = Scenario.from_dict(scene).build_campaign(campaign, seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, scene, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=FakeRoller())

    def test_a_new_campaign_uses_the_authored_pool_and_leaves_the_other(self):
        engine = self._open("fitd-fortune-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "rating"), POOL)
        self.assertEqual(_current(engine, "bo", "rating"), POOL)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "partial"), 0)
        self.assertEqual(_current(engine, "bo", "partial"), 0)
        self.assertEqual(engine._resolve("ada").data["actions"][CHECK_ACTION], ADA_PROWL)
        self.assertEqual(engine._resolve("bo").data["actions"][CHECK_ACTION], BO_PROWL)
        self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
        self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
        self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)

        # Seed 7's first three d6s are 3, 2, 4. Highest 4 is a partial.
        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "fortune",
                 "target": "ada", "command_id": "fortune-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "rating"), POOL)

        partial = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "fortune",
             "command_id": "fortune-partial"},
            engine,
        )
        self.assertTrue(partial["hit"])
        self.assertEqual(_faces(engine), [3, 2, 4])
        self.assertEqual(_current(engine, "ada", "rating"), POOL)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "partial"), 1)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
        self.assertEqual(_current(engine, "bo", "rating"), POOL)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "partial"), 0)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
        self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)
        self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
        self.assertEqual(engine._resolve("bo").data["actions"][CHECK_ACTION], BO_PROWL)

        # The next three are 6, 1, 1. Highest 6 marks for Bo.
        made = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "fortune",
             "command_id": "fortune-hit"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(_faces(engine), [3, 2, 4, 6, 1, 1])
        self.assertEqual(_current(engine, "bo", "rating"), POOL)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "partial"), 0)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
        self.assertEqual(_current(engine, "ada", "rating"), POOL)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "partial"), 1)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
        self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
        self.assertEqual(engine._resolve("ada").data["actions"][CHECK_ACTION], ADA_PROWL)
        self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "partial"), 1)
        self.assertEqual(_current(restored, "ada", "rating"), POOL)
        self.assertEqual(_current(restored, "ada", "stress"), ADA_STRESS)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "partial"), 0)
        self.assertEqual(_current(restored, "bo", "rating"), POOL)
        self.assertEqual(_current(restored, "bo", "stress"), BO_STRESS)

    def test_zero_dice_keeps_lowest_on_a_new_campaign(self):
        engine = self._open("fitd-fortune-zero-rust", zero=1)
        self.assertEqual(_current(engine, "ada", "rating"), POOL)
        engine.roller = Roller(seed=7)
        # Seed 7's first two d6s are 3 then 2. Lowest 2 misses.
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "fortune",
             "command_id": "fortune-zero-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(_faces(engine), [3, 2])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "partial"), 0)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)

        # Next two are 4, 6. Lowest 4 is a partial.
        partial = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "fortune",
             "command_id": "fortune-zero-partial"},
            engine,
        )
        self.assertTrue(partial["hit"])
        self.assertEqual(_faces(engine), [3, 2, 4, 6])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "partial"), 1)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
        self.assertEqual(_current(engine, "bo", "partial"), 0)
