"""Recount shared drift from the live Frame and peek. No die.

The catalog decision is recorded here before a procedures campaign plays it.
engines.quorum.recount_drift counts warrants with no cites and not gap, then
adds 2 when peeked. The seated route writes that live total onto shared drift,
marks failed at or over max_drift, and raises drift_mark when under. A
max_drift of zero or an already failed seat is refused. Win, seal, and
retrieve stay on their own seated or catalog paths. Quorum stays a Python
builtin.
"""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import quorum_drift_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, run, Runner, Scenario, StateStore, systems,
)


UNGROUNDED = 1
PEEKED = 0
PEEKED_ON = 1
MAX_DRIFT = 3
ZERO_MAX = 0
ADA_ROLE = "composer"
BO_ROLE = "scout"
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
    values = result["values"]
    personal = json.dumps([actor, resource])
    if personal in values:
        return values[personal]
    return values[json.dumps(["shared", resource])]


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "drift")


class WrittenQuorumDrift(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_sets_drift_from_the_authored_total_and_uses_no_die(self):
        doc = quorum_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT,
        )
        self.assertEqual(diagnose(doc), [])
        drift = next(row for row in doc["procedures"] if row["id"] == "drift")
        self.assertNotIn("roll", [step["op"] for step in drift["steps"]])
        self.assertEqual(drift["steps"][0], {
            "op": "adjust", "resource": "drift",
            "set": {"ref": "zone.frame", "reading": "ungrounded"},
        })
        self.assertEqual(drift["steps"][1]["op"], "compare")
        self.assertEqual(drift["steps"][1], {
            "op": "compare", "as": "margin",
            "left": {"ref": "resource.drift"},
            "right": {"ref": "value.max_drift"},
        })
        self.assertEqual(drift["available"], {"all": [
            {"calc": "gte", "of": [{"ref": "value.max_drift"}, {"lit": 1}]},
            {"calc": "eq", "of": [{"ref": "resource.failed"}, {"lit": 0}]},
            {"calc": "eq", "of": [{"ref": "resource.drift_mark"}, {"lit": 0}]},
        ]})
        values = {row["id"]: row["initial"] for row in doc["values"]}
        self.assertEqual(values["ungrounded"], UNGROUNDED)
        self.assertEqual(values["peeked"], PEEKED)
        self.assertEqual(values["max_drift"], MAX_DRIFT)
        self.assertEqual(values["total"], UNGROUNDED + PEEKED * 2)
        self.assertEqual(doc["zones"][0]["initial"], ["rumour"])
        profile = {
            "id": "quorum-drift", "name": "Drift", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "drift"
        )
        self.assertEqual(stored["steps"][0]["set"], {
            "ref": "zone.frame", "reading": "ungrounded",
        })
        self.assertEqual(stored["steps"][1]["op"], "compare")
        self.assertEqual(stored["steps"][1]["left"], {"ref": "resource.drift"})
        standin = quorum_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT,
        )
        standin["procedures"][0]["steps"] = [
            {"op": "adjust", "resource": "drift", "set": {"ref": "value.total"}},
            {"op": "adjust", "resource": "drift_mark", "amount": {"lit": 1}},
        ]
        profile["procedures"] = standin
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "drift"
        )
        self.assertEqual(stored["steps"][0]["set"], {"ref": "value.total"})
        self.assertEqual(stored["steps"][1]["amount"], {"lit": 1})

        lost = quorum_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED_ON, max_drift=MAX_DRIFT,
        )
        lost_proc = next(row for row in lost["procedures"] if row["id"] == "drift")
        self.assertEqual(lost_proc["steps"][1], {
            "op": "adjust", "resource": "drift", "amount": {"lit": 2},
        })
        lost_values = {row["id"]: row["initial"] for row in lost["values"]}
        self.assertEqual(lost_values["peeked"], PEEKED_ON)
        self.assertEqual(lost_values["total"], UNGROUNDED + PEEKED_ON * 2)

    def test_zero_max_is_refused_and_under_max_marks_drift(self):
        refused = run(
            quorum_drift_document(
                ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=ZERO_MAX,
            ),
            "drift", {},
            actor="ada",
        )
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(refused.get("reason"), "unavailable")

        runner = Runner(quorum_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT,
        ))
        marked = runner.start("drift", {}, actor="ada")
        self.assertEqual(marked["status"], "completed")
        self.assertEqual(marked["values"]['["shared", "drift"]'], UNGROUNDED + PEEKED * 2)
        self.assertEqual(_kept(marked, "drift"), UNGROUNDED + PEEKED * 2)
        self.assertEqual(_kept(marked, "drift_mark"), 1)
        self.assertEqual(_kept(marked, "failed"), 0)
        self.assertEqual(_kept(marked, "hp"), 10)

        again = runner.start("drift", {}, actor="ada")
        self.assertEqual(again["status"], "refused")
        self.assertEqual(again.get("reason"), "unavailable")
        self.assertEqual(runner.values[("shared", "drift")], UNGROUNDED + PEEKED * 2)
        self.assertEqual(runner.values[("ada", "drift_mark")], 1)
        self.assertEqual(runner.values[("ada", "failed")], 0)
        personal = quorum_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT,
        )
        for resource in personal["resources"]:
            if resource["id"] == "drift":
                resource["owner"] = "personal"
        personal["procedures"][0]["steps"][0]["set"] = {"ref": "value.total"}
        runner = Runner(personal)
        marked = runner.start("drift", {}, actor="ada")
        self.assertEqual(marked["status"], "completed")
        self.assertEqual(runner.values[("ada", "drift")], UNGROUNDED + PEEKED * 2)

        lost = run(
            quorum_drift_document(
                ungrounded=UNGROUNDED, peeked=PEEKED_ON, max_drift=MAX_DRIFT,
            ),
            "drift", {},
            actor="ada",
        )
        self.assertEqual(lost["status"], "completed")
        self.assertEqual(lost["values"]['["shared", "drift"]'], UNGROUNDED + PEEKED_ON * 2)
        self.assertEqual(_kept(lost, "drift"), UNGROUNDED + PEEKED_ON * 2)
        self.assertEqual(_kept(lost, "failed"), 1)
        self.assertEqual(_kept(lost, "drift_mark"), 0)
        self.assertEqual(_kept(lost, "hp"), 10)


class RustQuorumDrift(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(
        self,
        campaign,
        *,
        ungrounded=UNGROUNDED,
        peeked=PEEKED,
        max_drift=MAX_DRIFT,
    ):
        doc = quorum_drift_document(
            ungrounded=ungrounded, peeked=peeked, max_drift=max_drift,
        )
        systems.save_profile({
            "id": "quorum-drift", "name": "Drift", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Beacon", "ruleset": "quorum-drift",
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

    def test_the_compiler_sets_drift_from_the_total(self):
        doc = quorum_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT,
        )
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "quorum-drift", "name": "Drift", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["steps"][0]["set"], {
            "ref": "zone.frame", "reading": "ungrounded",
        })
        standin = quorum_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT,
        )
        standin["procedures"][0]["steps"] = [
            {"op": "adjust", "resource": "drift", "set": {"ref": "value.total"}},
            {"op": "adjust", "resource": "drift_mark", "amount": {"lit": 1}},
        ]
        profile["procedures"] = standin
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "drift"
        )
        self.assertEqual(steps[0], {
            "op": "effect",
            "effect": {
                "op": "assign",
                "account": "table.resource.drift",
                "value": {"read": "settings.value.total"},
            },
        })
        self.assertEqual(steps[1], {
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.drift_mark",
                "delta": {"literal": 1},
            },
        })
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["available"], {
            "kind": "all",
            "of": [
                {
                    "kind": "compare", "op": "gte",
                    "left": {"read": "settings.value.max_drift"},
                    "right": {"literal": 1},
                },
                {
                    "kind": "compare", "op": "eq",
                    "left": {"read": "actor.resource.failed"},
                    "right": {"literal": 0},
                },
                {
                    "kind": "compare", "op": "eq",
                    "left": {"read": "actor.resource.drift_mark"},
                    "right": {"literal": 0},
                },
            ],
        })
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["steps"][0]["set"], {"ref": "value.total"})
        both = quorum_drift_document(
            ungrounded=UNGROUNDED, peeked=PEEKED, max_drift=MAX_DRIFT,
        )
        both["procedures"][0]["steps"] = [{
            "op": "adjust", "resource": "drift",
            "set": {"ref": "zone.frame", "reading": "ungrounded"},
            "amount": {"lit": 1},
        }]
        profile["procedures"] = both
        with self.assertRaises(EngineError) as refused:
            call("import_checks", profile)
        self.assertIn("set or amount", str(refused.exception).lower())

    def test_a_new_campaign_marks_one_seat_and_leaves_the_other(self):
        engine = self._open("quorum-drift-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "drift"), 0)
        self.assertEqual(_current(engine, "bo", "drift"), 0)
        self.assertEqual(_current(engine, "ada", "drift_mark"), 0)
        self.assertEqual(_current(engine, "bo", "drift_mark"), 0)
        self.assertEqual(_current(engine, "ada", "failed"), 0)
        self.assertEqual(_current(engine, "bo", "failed"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "hp"), 10)

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "drift",
                 "target": "ada", "command_id": "drift-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "drift"), 0)
        self.assertEqual(_current(engine, "bo", "drift"), 0)

        marked = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "drift",
             "command_id": "drift-ada-ok"},
            engine,
        )
        self.assertEqual(marked["outcome"]["id"], "resolved")
        self.assertIsNone(marked.get("roll"))
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "drift"), UNGROUNDED + PEEKED * 2)
        self.assertEqual(_current(engine, "ada", "drift_mark"), 1)
        self.assertEqual(_current(engine, "ada", "failed"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        self.assertEqual(_current(engine, "bo", "drift"), UNGROUNDED + PEEKED * 2)
        self.assertEqual(_current(engine, "bo", "drift_mark"), 0)
        self.assertEqual(_current(engine, "bo", "failed"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        self.assertFalse(_offer(engine, "bo")["blocked"])

        other = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "drift",
             "command_id": "drift-bo"},
            engine,
        )
        self.assertEqual(other["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "bo", "drift"), UNGROUNDED + PEEKED * 2)
        self.assertEqual(_current(engine, "bo", "drift_mark"), 1)
        self.assertEqual(_current(engine, "ada", "drift"), UNGROUNDED + PEEKED * 2)
        self.assertEqual(_current(engine, "ada", "drift_mark"), 1)
        self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
        self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "drift"), UNGROUNDED + PEEKED * 2)
        self.assertEqual(_current(restored, "bo", "drift"), UNGROUNDED + PEEKED * 2)
        self.assertEqual(_current(restored, "ada", "drift_mark"), 1)
        self.assertEqual(_current(restored, "bo", "drift_mark"), 1)

    def test_a_peeked_campaign_marks_failed_at_max_drift(self):
        engine = self._open(
            "quorum-drift-peek",
            ungrounded=UNGROUNDED,
            peeked=PEEKED_ON,
            max_drift=MAX_DRIFT,
        )
        self.assertFalse(_offer(engine, "ada")["blocked"])
        lost = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "drift",
             "command_id": "drift-peek"},
            engine,
        )
        self.assertEqual(lost["outcome"]["id"], "resolved")
        self.assertEqual(
            _current(engine, "ada", "drift"),
            UNGROUNDED + PEEKED_ON * 2,
        )
        self.assertEqual(_current(engine, "ada", "failed"), 1)
        self.assertEqual(_current(engine, "ada", "drift_mark"), 0)
        self.assertEqual(
            _current(engine, "bo", "drift"),
            UNGROUNDED + PEEKED_ON * 2,
        )
        self.assertEqual(_current(engine, "bo", "failed"), 0)
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as again:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "drift",
                 "command_id": "drift-peek-again"},
                engine,
            )
        self.assertIn("Requirement not met", str(again.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_current(engine, "ada", "failed"), 1)

    def test_a_zero_max_campaign_refuses_before_the_write(self):
        engine = self._open(
            "quorum-drift-empty",
            ungrounded=UNGROUNDED,
            peeked=PEEKED,
            max_drift=ZERO_MAX,
        )
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as empty:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "drift",
                 "command_id": "drift-empty"},
                engine,
            )
        self.assertIn("Requirement not met", str(empty.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_current(engine, "ada", "drift"), 0)
        self.assertEqual(_current(engine, "ada", "drift_mark"), 0)
        self.assertEqual(_current(engine, "ada", "failed"), 0)
        self.assertEqual(_current(engine, "bo", "drift"), 0)
