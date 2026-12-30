"""Seal this seat to the live Frame digest. No die.

The catalog decision is recorded here before a procedures campaign plays it.
Engine.quorum_move seal writes this seat's seal to frame_digest(frame).
consensus_sealed is true only when every party seat sealed the same digest. A
seated empty Frame is refused. Each seal writes the live digest. Drift,
win_predicate, propose, and retrieve stay on their own seated or catalog
paths. Quorum stays a Python builtin.
"""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import quorum_seal_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, run, Runner, Scenario, StateStore, systems,
)
from tests.steps import digest_of


ADA_ROLE = "composer"
BO_ROLE = "scout"
DIGEST = digest_of(quorum_seal_document(), ["carrier"])


def _party(*, ada_role=ADA_ROLE, bo_role=BO_ROLE):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "role": ada_role, "attention": 5, "abilities": {"STR": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "max_hp": 11,
            "role": bo_role, "attention": 5, "abilities": {"STR": 2},
        },
    ]


def _kept(result, resource, actor="ada"):
    return result["values"][json.dumps([actor, resource])]


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "seal")


class WrittenQuorumSeal(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_sets_sealed_from_the_digest_and_uses_no_die(self):
        doc = quorum_seal_document()
        self.assertEqual(diagnose(doc), [])
        seal = next(row for row in doc["procedures"] if row["id"] == "seal")
        self.assertNotIn("roll", [step["op"] for step in seal["steps"]])
        self.assertEqual(seal["steps"][0], {
            "op": "adjust", "resource": "sealed",
            "set": {"ref": "zone.frame", "reading": "digest"},
        })
        self.assertEqual(seal["steps"][1], {
            "op": "adjust", "resource": "sealed_mark", "amount": {"lit": 1},
        })
        self.assertEqual(seal["available"], {"all": [
            {"calc": "gte", "of": [
                {"ref": "zone.frame", "reading": "digest"}, {"lit": 1},
            ]},
            {"calc": "eq", "of": [{"ref": "resource.sealed"}, {"lit": 0}]},
        ]})
        profile = {
            "id": "quorum-seal", "name": "Seal", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "seal"
        )
        self.assertEqual(stored["steps"][0]["set"], {
            "ref": "zone.frame", "reading": "digest",
        })
        self.assertEqual(stored["steps"][1]["amount"], {"lit": 1})
        standin = quorum_seal_document()
        standin["values"] = [
            {"id": "digest", "label": "Digest", "type": "number", "initial": DIGEST},
        ]
        standin["procedures"][0]["steps"][0]["set"] = {"ref": "value.digest"}
        profile["procedures"] = standin
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "seal"
        )
        self.assertEqual(stored["steps"][0]["set"], {"ref": "value.digest"})

    def test_an_empty_digest_is_refused_and_a_digest_seals(self):
        refused = run(
            quorum_seal_document(empty=True), "seal", {},
            actor="ada",
        )
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(refused.get("reason"), "unavailable")

        runner = Runner(quorum_seal_document())
        sealed = runner.start("seal", {}, actor="ada")
        self.assertEqual(sealed["status"], "completed")
        self.assertEqual(_kept(sealed, "sealed"), DIGEST)
        self.assertEqual(_kept(sealed, "sealed_mark"), 1)
        self.assertEqual(_kept(sealed, "hp"), 10)

        again = runner.start("seal", {}, actor="ada")
        self.assertEqual(again["status"], "refused")
        self.assertEqual(again.get("reason"), "unavailable")
        self.assertEqual(runner.values[("ada", "sealed")], DIGEST)
        self.assertEqual(runner.values[("ada", "sealed_mark")], 1)

        renamed = quorum_seal_document()
        renamed["zones"][0]["id"] = "ledger"
        seal = renamed["procedures"][0]
        seal["steps"][0]["set"]["ref"] = "zone.ledger"
        seal["available"]["all"][0]["of"][0]["ref"] = "zone.ledger"
        sealed = run(renamed, "seal", {}, actor="ada")
        self.assertEqual(sealed["status"], "completed")
        self.assertEqual(_kept(sealed, "sealed"), digest_of(renamed, ["carrier"]))


class RustQuorumSeal(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, empty=False):
        doc = quorum_seal_document(empty=empty)
        systems.save_profile({
            "id": "quorum-seal", "name": "Seal", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Beacon", "ruleset": "quorum-seal",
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

    def test_the_compiler_sets_sealed_from_the_digest(self):
        doc = quorum_seal_document()
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "quorum-seal", "name": "Seal", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "seal"
        )
        self.assertEqual(steps[0], {
            "op": "effect",
            "effect": {
                "op": "assign",
                "account": "actor.resource.sealed",
                "value": {"read": "actor.zone.frame", "reading": "digest"},
            },
        })
        self.assertEqual(steps[1], {
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.sealed_mark",
                "delta": {"literal": 1},
            },
        })
        self.assertEqual(steps[2]["effect"]["value"], {
            "read": "actor.resource.sealed",
            "reading": "matching",
            "at": {"ref": "zone.frame", "reading": "digest"},
        })
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["available"], {
            "kind": "all",
            "of": [
                {
                    "kind": "compare", "op": "gte",
                    "left": {"read": "actor.zone.frame", "reading": "digest"},
                    "right": {"literal": 1},
                },
                {
                    "kind": "compare", "op": "eq",
                    "left": {"read": "actor.resource.sealed"},
                    "right": {"literal": 0},
                },
            ],
        })
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["steps"][0]["set"], {
            "ref": "zone.frame", "reading": "digest",
        })
        standin = quorum_seal_document()
        standin["values"] = [
            {"id": "digest", "label": "Digest", "type": "number", "initial": DIGEST},
        ]
        standin["procedures"][0]["steps"][0]["set"] = {"ref": "value.digest"}
        profile["procedures"] = standin
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["steps"][0]["set"], {"ref": "value.digest"})
        both = quorum_seal_document()
        both["procedures"][0]["steps"] = [{
            "op": "adjust", "resource": "sealed",
            "set": {"ref": "zone.frame", "reading": "digest"}, "amount": {"lit": 1},
        }]
        profile["procedures"] = both
        with self.assertRaises(EngineError) as refused:
            call("import_checks", profile)
        self.assertIn("set or amount", str(refused.exception).lower())

    def test_a_new_campaign_seals_one_seat_and_leaves_the_other(self):
        engine = self._open("quorum-seal-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "sealed"), 0)
        self.assertEqual(_current(engine, "bo", "sealed"), 0)
        self.assertEqual(_current(engine, "ada", "sealed_mark"), 0)
        self.assertEqual(_current(engine, "bo", "sealed_mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "hp"), 10)

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "seal",
                 "target": "ada", "command_id": "seal-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "sealed"), 0)
        self.assertEqual(_current(engine, "bo", "sealed"), 0)

        sealed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "seal",
             "command_id": "seal-ada-ok"},
            engine,
        )
        self.assertEqual(sealed["outcome"]["id"], "resolved")
        self.assertIsNone(sealed.get("roll"))
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "sealed"), DIGEST)
        self.assertEqual(_current(engine, "ada", "sealed_mark"), 1)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "sealed"), 0)
        self.assertEqual(_current(engine, "bo", "sealed_mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        self.assertFalse(_offer(engine, "bo")["blocked"])

        other = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "seal",
             "command_id": "seal-bo"},
            engine,
        )
        self.assertEqual(other["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "bo", "sealed"), DIGEST)
        self.assertEqual(_current(engine, "bo", "sealed_mark"), 1)
        self.assertEqual(_current(engine, "ada", "sealed"), DIGEST)
        self.assertEqual(_current(engine, "ada", "sealed_mark"), 1)
        self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
        self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "sealed"), DIGEST)
        self.assertEqual(_current(restored, "bo", "sealed"), DIGEST)
        self.assertEqual(_current(restored, "ada", "sealed_mark"), 1)
        self.assertEqual(_current(restored, "bo", "sealed_mark"), 1)

    def test_an_empty_digest_campaign_refuses_before_the_write(self):
        engine = self._open("quorum-seal-empty", empty=True)
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as empty:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "seal",
                 "command_id": "seal-empty"},
                engine,
            )
        self.assertIn("Requirement not met", str(empty.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_current(engine, "ada", "sealed"), 0)
        self.assertEqual(_current(engine, "ada", "sealed_mark"), 0)
        self.assertEqual(_current(engine, "bo", "sealed"), 0)
