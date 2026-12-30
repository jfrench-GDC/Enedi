"""Roll this seat's resistance dice, keep the highest, and take the stress.

The catalog decision is recorded here before a procedures campaign plays it.
Stress rises by max(0, 6 - kept). A six costs nothing. Resist always marks
the pass. A catalog resistance writes that cost onto the acting sheet. The
other seat's stress stays put. A refused resistance leaves both sheets
unchanged. FitD stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import CHECK_ACTION, fitd_resist_document
from tests.host import (
    Engine, EngineError, FakeRoller, Roller, Scenario, StateStore, compile_profile, diagnose,
    execute_action, panel, replay_playthrough, run, systems,
)


# Seed 7's first d6s are 3, 2, then 4, 6, 1. Ada's Prowl 2 keeps 3 and takes
# three stress. Bo's Prowl 3 keeps 6 and takes none. Hunt stays unread.
ADA_PROWL = 2
BO_PROWL = 3
ADA_HUNT = 1
BO_HUNT = 0
ADA_STRESS = 1
BO_STRESS = 2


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


class WrittenFitdResist(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_reuses_roll_keep_highest_and_stress_delta(self):
        doc = fitd_resist_document()
        self.assertEqual(diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "resist")
        self.assertEqual(steps[0], {
            "op": "roll", "as": "die", "count": {"ref": "resource.rating"}, "sides": 6,
            "mode": "sum", "keep": "highest", "keep_n": 1,
        })
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["name"], "kept")
        self.assertEqual(steps[1]["value"], {"read": "die", "reading": "sum"})
        self.assertEqual(steps[2]["name"], "stress_delta")
        self.assertEqual(steps[2]["value"], {
            "calc": "max", "of": [
                {"lit": 0},
                {"calc": "sub", "of": [{"lit": 6}, {"ref": "kept"}]},
            ],
        })
        adjusts = [step for step in steps if step.get("op") == "adjust"]
        self.assertEqual(adjusts[0], {
            "op": "adjust", "resource": "stress", "amount": {"ref": "stress_delta"},
        })
        self.assertEqual(adjusts[1], {
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        })
        success = next(step for step in steps if step.get("name") == "success")
        self.assertEqual(success["value"], {"lit": True, "type": "boolean"})
        rating = next(row for row in doc["resources"] if row["id"] == "rating")
        self.assertEqual(rating["initial"], 2)
        self.assertGreaterEqual(rating["initial"], 1)
        profile = {
            "id": "fitd-resist", "name": "Resistance roll", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "resist"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["keep"], "highest")
        self.assertEqual(stored["steps"][0]["keep_n"], 1)
        self.assertEqual(stored["steps"][0]["count"], {"ref": "resource.rating"})

    def test_a_kept_face_raises_stress_a_six_costs_nothing_and_always_passes(self):
        under = run(
            fitd_resist_document(rating=2, stress=1), "resist", {},
            force={"die": [3, 2]}, actor="ada",
        )
        self.assertEqual(under["outputs"]["kept"], 3)
        self.assertEqual(under["outputs"]["stress_delta"], 3)
        self.assertTrue(under["outputs"]["success"])
        self.assertEqual(under["outputs"]["mark"], 1)
        self.assertEqual(under["outputs"]["stress"], 4)
        self.assertEqual(_kept(under, "rating"), 2)
        self.assertEqual(_kept(under, "stress"), 4)
        self.assertEqual(_kept(under, "mark"), 1)

        free = run(
            fitd_resist_document(rating=2, stress=1), "resist", {},
            force={"die": [6, 1]}, actor="ada",
        )
        self.assertEqual(free["outputs"]["kept"], 6)
        self.assertEqual(free["outputs"]["stress_delta"], 0)
        self.assertTrue(free["outputs"]["success"])
        self.assertEqual(free["outputs"]["mark"], 1)
        self.assertEqual(free["outputs"]["stress"], 1)
        self.assertEqual(_kept(free, "stress"), 1)

        mid = run(
            fitd_resist_document(rating=2, stress=2), "resist", {},
            force={"die": [4, 2]}, actor="ada",
        )
        self.assertEqual(mid["outputs"]["kept"], 4)
        self.assertEqual(mid["outputs"]["stress_delta"], 2)
        self.assertTrue(mid["outputs"]["success"])
        self.assertEqual(mid["outputs"]["stress"], 4)
        self.assertEqual(_kept(mid, "stress"), 4)

        # Stress that would pass the track max clamps at max; trauma stays catalog.
        capped = run(
            fitd_resist_document(rating=1, stress=8), "resist", {},
            force={"die": [1]}, actor="ada",
        )
        self.assertEqual(capped["outputs"]["kept"], 1)
        self.assertEqual(capped["outputs"]["stress_delta"], 5)
        self.assertEqual(capped["outputs"]["stress"], 9)
        self.assertEqual(_kept(capped, "stress"), 9)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "resist")


class RustFitdResist(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = fitd_resist_document()
        systems.save_profile({
            "id": "fitd-resist", "name": "Resistance roll", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Alley", "ruleset": "fitd-resist",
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

    def test_a_new_campaign_takes_one_seats_stress_and_leaves_the_other(self):
        engine = self._open("fitd-resist-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(engine._resolve("ada").data["actions"][CHECK_ACTION], ADA_PROWL)
        self.assertEqual(engine._resolve("bo").data["actions"][CHECK_ACTION], BO_PROWL)
        self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
        self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
        self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)

        # Seed 7's first two d6s are 3 then 2. Highest 3 costs three stress.
        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "resist",
                 "target": "ada", "command_id": "resist-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)

        taken = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "resist",
             "command_id": "resist-cost"},
            engine,
        )
        self.assertTrue(taken["hit"])
        self.assertEqual(_faces(engine), [3, 2])
        self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS + 3)
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
        self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)
        self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
        self.assertEqual(engine._resolve("bo").data["actions"][CHECK_ACTION], BO_PROWL)

        # The next three are 4, 6, 1. Highest 6 costs nothing for Bo.
        free = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "resist",
             "command_id": "resist-free"},
            engine,
        )
        self.assertTrue(free["hit"])
        self.assertEqual(_faces(engine), [3, 2, 4, 6, 1])
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
        self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS + 3)
        self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
        self.assertEqual(engine._resolve("ada").data["actions"][CHECK_ACTION], ADA_PROWL)
        self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(restored, "ada", "stress"), ADA_STRESS + 3)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "rating"), BO_PROWL)
        self.assertEqual(_current(restored, "bo", "stress"), BO_STRESS)
