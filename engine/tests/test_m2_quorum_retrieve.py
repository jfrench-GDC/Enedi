"""Roll 1d6, add this seat's retrieve bonus, and meet the opacity.

The catalog decision is recorded here before a procedures campaign plays it.
d6 + bonus ≥ opacity succeeds. Margin ≥ 3 is style on the catalog. A seated
miss leaves the mark and hit points alone. The other seat's bonus is not read.
Frame digest, recount_drift, consensus_sealed, win_predicate, and quorum_move
(including frame sealing) stay on the catalog. Quorum stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import quorum_retrieve_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, Roller, run, Scenario, StateStore, systems,
)


# Seed 7's first two d6s are 3 then 2. Ada's composer bonus 0 misses 4.
# Bo's scout bonus 2 ties at 4.
OPACITY = 4
ADA_BONUS = 0
BO_BONUS = 2
ADA_ROLE = "composer"
BO_ROLE = "scout"


def _party(*, ada_role=ADA_ROLE, bo_role=BO_ROLE):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "role": ada_role, "abilities": {"STR": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "max_hp": 11,
            "role": bo_role, "abilities": {"STR": 2},
        },
    ]


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class WrittenQuorumRetrieve(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_reuses_roll_sum_compare_and_a_success_branch(self):
        doc = quorum_retrieve_document(opacity=OPACITY)
        self.assertEqual(diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "retrieve")
        self.assertEqual(steps[0], {
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum",
        })
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["name"], "total")
        self.assertEqual(steps[1]["value"]["of"][0], {"read": "die", "reading": "sum"})
        self.assertEqual(steps[1]["value"]["of"][1], {"ref": "resource.bonus"})
        self.assertEqual(steps[2]["op"], "compare")
        self.assertEqual(steps[2]["right"], {"ref": "value.opacity"})
        grant = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "quorum-retrieve", "name": "Retrieve", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "retrieve"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["sides"], 6)
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.bonus"})
        self.assertEqual(stored["steps"][2]["right"], {"ref": "value.opacity"})

    def test_a_miss_leaves_the_mark_and_a_tie_marks(self):
        under = run(
            quorum_retrieve_document(opacity=4, bonus=0), "retrieve", {},
            force={"die": [3]}, actor="ada",
        )
        self.assertEqual(under["outputs"]["total"], 3)
        self.assertFalse(under["outputs"]["success"])
        self.assertEqual(under["outputs"]["mark"], 0)
        self.assertEqual(_kept(under, "bonus"), 0)
        self.assertEqual(_kept(under, "hp"), 10)
        self.assertEqual(_kept(under, "mark"), 0)

        met = run(
            quorum_retrieve_document(opacity=4, bonus=2), "retrieve", {},
            force={"die": [2]}, actor="ada",
        )
        self.assertEqual(met["outputs"]["total"], 4)
        self.assertTrue(met["outputs"]["success"])
        self.assertEqual(met["outputs"]["mark"], 1)
        self.assertEqual(_kept(met, "bonus"), 2)
        self.assertEqual(_kept(met, "hp"), 10)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "retrieve")


class RustQuorumRetrieve(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, opacity=OPACITY):
        doc = quorum_retrieve_document(opacity=opacity)
        systems.save_profile({
            "id": "quorum-retrieve", "name": "Retrieve", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Beacon", "ruleset": "quorum-retrieve",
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

    def test_the_compiler_adds_the_bonus_after_the_die(self):
        doc = quorum_retrieve_document()
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "quorum-retrieve", "name": "Retrieve", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "retrieve"
        )
        self.assertEqual(steps[0]["op"], "sum")
        self.assertEqual(steps[1]["right"], {"read": "actor.resource.bonus"})
        self.assertEqual(steps[2]["right"], {"read": "settings.value.opacity"})
        self.assertEqual(steps[3]["op"], "pass")
        self.assertEqual(steps[4]["pass"], [{
            "op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1},
        }])
        self.assertEqual(steps[4]["fail"], [])
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "retrieve"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["sides"], 6)
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.bonus"})

    def test_a_new_campaign_uses_one_seats_bonus_and_leaves_the_other(self):
        engine = self._open("quorum-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "bonus"), ADA_BONUS)
        self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
        self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)

        # Seed 7's first two d6s are 3 then 2.
        engine.roller = Roller(seed=7)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "retrieve",
                 "target": "ada", "command_id": "retrieve-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)

        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "retrieve",
             "command_id": "retrieve-miss"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 3)
        self.assertEqual(
            [roll.dice[0] for roll in engine.roller.history],
            [3],
        )
        self.assertEqual(_current(engine, "ada", "bonus"), ADA_BONUS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").hp, 10)
        self.assertEqual(engine._resolve("bo").hp, 11)
        self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
        self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)

        tied = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "retrieve",
             "command_id": "retrieve-tie"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertEqual(tied["roll"], 2)
        self.assertEqual(
            [roll.dice[0] for roll in engine.roller.history],
            [3, 2],
        )
        self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "bonus"), ADA_BONUS)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)
        self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
        self.assertEqual(engine._resolve("bo").hp, 11)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "bonus"), ADA_BONUS)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "bonus"), BO_BONUS)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
