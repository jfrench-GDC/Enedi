"""Roll a natural d20 at or over the save target.

The catalog decision is recorded here before a procedures campaign plays it.
A face at or over that target succeeds. One point under misses and changes
nothing a miss must leave alone. The other seat is not read. OSR stays a
Python builtin. Torch, ration, and arrow counts, wandering, thief
percentages, and morale stay on the catalog.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import osr_save_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, Roller, run, Scenario, StateStore, systems,
)


# Seed 7's first two d20s are 11 then 5. Ada meets 11. Bo is six under.
TARGET = 11
ADA_DEATH = 11
BO_DEATH = 15
ADA_OTHER = 13
BO_OTHER = 14


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class WrittenOsrSave(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_reuses_roll_sum_and_compare(self):
        doc = osr_save_document()
        self.assertEqual(diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "save")
        self.assertEqual(steps[0], {
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum",
        })
        self.assertEqual(steps[1], {
            "op": "set", "name": "total", "type": "number",
            "value": {"read": "die", "reading": "sum"},
        })
        self.assertEqual(steps[2]["op"], "compare")
        self.assertFalse(steps[2].get("lower_wins"))
        self.assertEqual(steps[2]["left"], {"ref": "total"})
        self.assertEqual(steps[2]["right"], {"ref": "value.target"})
        self.assertEqual(steps[3]["value"], {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        })
        grant = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "osr-save", "name": "Save throw", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "save"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["count"], {"lit": 1})
        self.assertEqual(stored["steps"][0]["sides"], 20)
        self.assertFalse(stored["steps"][2].get("lower_wins"))

    def test_a_tie_marks_and_one_under_leaves_the_mark(self):
        under = run(
            osr_save_document(target=12), "save", {},
            force={"die": [11]}, actor="ada",
        )
        self.assertEqual(under["outputs"]["total"], 11)
        self.assertFalse(under["outputs"]["success"])
        self.assertEqual(under["outputs"]["mark"], 0)
        self.assertEqual(_kept(under, "hp"), 10)
        self.assertEqual(_kept(under, "mark"), 0)

        met = run(
            osr_save_document(target=12), "save", {},
            force={"die": [12]}, actor="ada",
        )
        self.assertEqual(met["outputs"]["total"], 12)
        self.assertTrue(met["outputs"]["success"])
        self.assertEqual(met["outputs"]["mark"], 1)
        self.assertEqual(_kept(met, "hp"), 10)
        self.assertEqual(_kept(met, "mark"), 1)

        over = run(
            osr_save_document(target=12), "save", {},
            force={"die": [13]}, actor="ada",
        )
        self.assertEqual(over["outputs"]["total"], 13)
        self.assertTrue(over["outputs"]["success"])
        self.assertEqual(over["outputs"]["mark"], 1)
        self.assertEqual(_kept(over, "hp"), 10)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "save")


class RustOsrSave(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = osr_save_document(target=TARGET)
        systems.save_profile({
            "id": "osr-save", "name": "Save throw", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Crypt", "ruleset": "osr-save",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10,
                 "stats": {"Death": ADA_DEATH, "Spells": ADA_OTHER},
                 "skills": {"Open Locks": 20}},
                {"id": "bo", "name": "Bo", "hp": 9,
                 "stats": {"Death": BO_DEATH, "Spells": BO_OTHER},
                 "skills": {"Open Locks": 35}},
            ],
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

    def test_the_compiler_compares_the_natural_with_the_target(self):
        doc = osr_save_document(target=TARGET)
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "osr-save", "name": "Save throw", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "save"
        )
        self.assertEqual(steps[0]["op"], "sum")
        self.assertEqual(steps[0]["capture"], "die")
        self.assertEqual(steps[1]["op"], "add")
        self.assertEqual(steps[1]["right"], {"literal": 0})
        self.assertEqual(steps[1]["output"], "total")
        self.assertEqual(steps[2]["op"], "margin")
        self.assertEqual(steps[2]["left"], "total")
        self.assertEqual(steps[2]["right"], {"read": "settings.value.target"})
        self.assertEqual(steps[3]["op"], "pass")
        self.assertEqual(steps[4]["pass"], [{
            "op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1},
        }])
        self.assertEqual(steps[4]["fail"], [])
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "save"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][2]["right"], {"ref": "value.target"})

    def test_a_new_campaign_marks_one_seat_and_leaves_the_other(self):
        engine = self._open("osr-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)

        # Seed 7's first two d20s are 11 then 5.
        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "save",
                 "target": "ada", "command_id": "save-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)

        met = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "save",
             "command_id": "save-met"},
            engine,
        )
        self.assertTrue(met["hit"])
        self.assertEqual(met["roll"], 11)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 9)
        self.assertEqual(engine._resolve("ada").data["stats"]["Spells"], ADA_OTHER)
        self.assertEqual(engine._resolve("bo").data["stats"]["Death"], BO_DEATH)
        self.assertEqual(engine._resolve("ada").data["skills"]["Open Locks"], 20)
        self.assertEqual(engine._resolve("bo").data["skills"]["Open Locks"], 35)

        missed = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "save",
             "command_id": "save-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 5)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("bo").data["stats"]["Spells"], BO_OTHER)
        self.assertEqual(engine._resolve("ada").data["stats"]["Death"], ADA_DEATH)
        self.assertEqual(engine._resolve("bo").hp, 9)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
