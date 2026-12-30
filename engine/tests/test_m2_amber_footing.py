"""Change the footing from this seat's Warfare rank. No die.

The catalog decision is recorded here before a procedures campaign plays it.
Strict lower rank marks the footing change. A tie or an outranked seat leaves
the mark alone. Leave ends without requiring a better rank. Powers, the
creation auction, and stuff stay on the catalog. Amber stays a Python builtin.
"""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import COMPARE_RANK, amber_footing_document
from tests.host import (
    compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, run, Runner, Scenario, StateStore, systems,
)


TARGET = 2
ADA_WARFARE = 4
BO_WARFARE = 1
ADA_STRENGTH = 3
BO_STRENGTH = 5
ADA_PSYCHE = 6
BO_PSYCHE = 1


def _party(*, ada_warfare=ADA_WARFARE, bo_warfare=BO_WARFARE):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "ranks": {
                COMPARE_RANK: ada_warfare,
                "Strength": ADA_STRENGTH,
                "Psyche": ADA_PSYCHE,
                "Endurance": 4,
            },
            "stuff": 1,
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "ranks": {
                COMPARE_RANK: bo_warfare,
                "Strength": BO_STRENGTH,
                "Psyche": BO_PSYCHE,
                "Endurance": 3,
            },
            "stuff": -1,
        },
    ]


def _kept(result, resource, actor="ada"):
    return result["values"][json.dumps([actor, resource])]


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor, action="footing"):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


class WrittenAmberFooting(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_uses_strict_lower_wins_and_not_a_die(self):
        doc = amber_footing_document()
        self.assertEqual(diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "footing")
        self.assertNotIn("roll", [step["op"] for step in steps])
        self.assertEqual(steps[0], {
            "op": "compare", "as": "margin", "left": {"ref": "resource.rank"},
            "right": {"ref": "value.target"}, "lower_wins": True,
        })
        self.assertEqual(steps[1]["value"], {
            "calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}],
        })
        grant = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        leave = next(row for row in doc["procedures"] if row["id"] == "leave")
        self.assertTrue(leave.get("player_action"))
        self.assertNotIn("roll", [step["op"] for step in leave["steps"]])
        self.assertNotIn("compare", [step["op"] for step in leave["steps"]])
        profile = {
            "id": "amber-footing", "name": "Footing change", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "footing"
        )
        self.assertTrue(stored["steps"][0]["lower_wins"])
        self.assertEqual(stored["steps"][0]["left"], {"ref": "resource.rank"})
        self.assertEqual(stored["steps"][0]["right"], {"ref": "value.target"})
        self.assertEqual(stored["steps"][1]["value"]["calc"], "gt")

    def test_a_tie_leaves_the_mark_and_a_lower_rank_marks_the_pass(self):
        worse = run(
            amber_footing_document(target=TARGET, rank=ADA_WARFARE), "footing", {},
            actor="ada",
        )
        self.assertEqual(worse["outputs"]["margin"], TARGET - ADA_WARFARE)
        self.assertFalse(worse["outputs"]["success"])
        self.assertEqual(worse["outputs"]["mark"], 0)
        self.assertEqual(worse["outputs"]["leave"], 0)
        self.assertEqual(_kept(worse, "rank"), ADA_WARFARE)
        self.assertEqual(_kept(worse, "hp"), 10)
        self.assertEqual(_kept(worse, "mark"), 0)

        runner = Runner(amber_footing_document(target=TARGET))
        runner.values[("bo", "rank")] = TARGET
        tied = runner.start("footing", {}, actor="bo")
        self.assertEqual(tied["outputs"]["margin"], 0)
        self.assertFalse(tied["outputs"]["success"])
        self.assertEqual(tied["outputs"]["mark"], 0)
        self.assertEqual(_kept(tied, "hp", "bo"), 10)
        self.assertEqual(_kept(tied, "rank", "bo"), TARGET)
        self.assertEqual(_kept(tied, "mark", "bo"), 0)

        better = run(
            amber_footing_document(target=TARGET, rank=1), "footing", {},
            actor="ada",
        )
        self.assertEqual(better["outputs"]["margin"], 1)
        self.assertTrue(better["outputs"]["success"])
        self.assertEqual(better["outputs"]["mark"], 1)
        self.assertEqual(better["outputs"]["leave"], 0)

        left = run(
            amber_footing_document(target=TARGET, rank=ADA_WARFARE), "leave", {},
            actor="ada",
        )
        self.assertTrue(left["outputs"]["success"])
        self.assertEqual(left["outputs"]["mark"], 0)
        self.assertEqual(left["outputs"]["leave"], 1)
        self.assertEqual(_kept(left, "rank"), ADA_WARFARE)
        self.assertEqual(_kept(left, "hp"), 10)


class RustAmberFooting(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = amber_footing_document(target=TARGET)
        systems.save_profile({
            "id": "amber-footing", "name": "Footing change", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Corridor", "ruleset": "amber-footing",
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

    def test_the_compiler_compares_the_rank_with_the_target(self):
        doc = amber_footing_document(target=TARGET)
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "amber-footing", "name": "Footing change", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "footing"
        )
        self.assertTrue(stored["steps"][0]["lower_wins"])
        self.assertEqual(stored["steps"][0]["left"], {"ref": "resource.rank"})
        self.assertEqual(stored["steps"][0]["right"], {"ref": "value.target"})
        self.assertEqual(stored["steps"][1]["value"]["calc"], "gt")
        self.assertNotIn("roll", [step["op"] for step in stored["steps"]])
        leave = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "leave"
        )
        self.assertTrue(leave.get("player_action"))

    def test_a_new_campaign_uses_one_seats_rank_and_leaves_the_other(self):
        engine = self._open("amber-footing-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "rank"), ADA_WARFARE)
        self.assertEqual(_current(engine, "bo", "rank"), BO_WARFARE)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "leave"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)
        self.assertEqual(
            engine._resolve("ada").data["ranks"][COMPARE_RANK],
            ADA_WARFARE,
        )
        self.assertEqual(
            engine._resolve("bo").data["ranks"][COMPARE_RANK],
            BO_WARFARE,
        )

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "footing",
                 "target": "ada", "command_id": "footing-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "rank"), BO_WARFARE)

        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "footing",
             "command_id": "footing-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertIsNone(missed.get("roll"))
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "rank"), ADA_WARFARE)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "leave"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "rank"), BO_WARFARE)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(
            engine._resolve("bo").data["ranks"]["Strength"],
            BO_STRENGTH,
        )
        self.assertEqual(
            engine._resolve("ada").data["ranks"]["Psyche"],
            ADA_PSYCHE,
        )

        made = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "footing",
             "command_id": "footing-made"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertIsNone(made.get("roll"))
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "bo", "rank"), BO_WARFARE)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "leave"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "rank"), ADA_WARFARE)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(
            engine._resolve("bo").data["ranks"]["Psyche"],
            BO_PSYCHE,
        )

        left = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "leave",
             "command_id": "footing-leave"},
            engine,
        )
        self.assertTrue(left["hit"])
        self.assertIsNone(left.get("roll"))
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "leave"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "rank"), ADA_WARFARE)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "leave"), 0)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "leave"), 1)
        self.assertEqual(_current(restored, "ada", "rank"), ADA_WARFARE)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "leave"), 0)
        self.assertEqual(_current(restored, "bo", "rank"), BO_WARFARE)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
