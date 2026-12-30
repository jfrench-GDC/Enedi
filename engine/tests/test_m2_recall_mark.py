"""Spend Insight to recall a mark that has already been seen.

The catalog decision is recorded here before a procedures campaign plays it.
Glance does not write the memory. Study can mark the sigil and still leave
``dock-barrel`` out of the journal. Recall spends one Insight, once, and writes
that existing passage for the acting character. A second recall does not spend.
Opening the barrel is still the pry, and it does not write the clue. Dicebound
stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import recall_mark_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, Scenario, StateStore, systems,
)


# The Slipway starter's existing passage. The procedure names the fact; it does not write this.
MARK = (
    "A strange sigil, pressed into the crimson wax sealing the barrel. I have seen "
    "that mark before, or dreamed I have. Somewhere in the margins of a case that never "
    "made the papers."
)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "recall_mark")


def _knows(engine, actor):
    return engine.knows(actor, "dock-barrel")


def _pages(engine, actor):
    return [entry["id"] for entry in engine.journal_for(actor)]


class RustRecallMark(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, *, insight, campaign, sigil=0, doc=None):
        doc = recall_mark_document(insight=insight, sigil=sigil) if doc is None else doc
        systems.save_profile({
            "id": "mark-recall", "name": "Recall the mark", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Slipway", "ruleset": "mark-recall",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10},
                {"id": "bo", "name": "Bo", "hp": 10},
            ],
            "facts": [{"id": "dock-barrel", "text": MARK, "known_by": []}],
            "journal": [{
                "id": "dock-barrel",
                "title": "The Red-Marked Barrel",
                "text": MARK,
                "unlock": {"on": "learn", "fact": "dock-barrel"},
            }],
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

    def test_the_compiler_grants_the_declared_fact_and_the_pin_keeps_a_branch(self):
        doc = recall_mark_document(insight=1)
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "mark-recall", "name": "Recall the mark", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "recall_mark"
        )
        self.assertEqual(steps[0]["effect"], {
            "op": "grant", "fact": "actor.fact.dock-barrel",
        })
        self.assertEqual(steps[1]["effect"]["account"], "actor.resource.recalled")
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["costs"], [{
            "account": "actor.resource.insight", "amount": {"literal": 1},
        }])
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["available"], {
            "kind": "all",
            "of": [
                {"kind": "compare", "op": "eq",
                 "left": {"read": "actor.resource.sigil"}, "right": {"literal": 1}},
                {"kind": "compare", "op": "eq",
                 "left": {"read": "actor.resource.recalled"}, "right": {"literal": 0}},
            ],
        })
        sigil = next(
            row for row in imported["draft"]["rules"]["resources"]
            if row["id"] == "sigil"
        )
        self.assertEqual(sigil["initial"], 0)
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["steps"][0]["op"], "emit")
        self.assertEqual(stored["steps"][0]["payload"]["fact"], "dock-barrel")
        self.assertEqual(stored["cost"], [{"resource": "insight", "amount": 1}])
        branched = recall_mark_document(insight=1)
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{
                "op": "emit", "for": "scenario", "event": "learn",
                "payload": {"fact": "dock-barrel"},
            }],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "emit")
        seen = recall_mark_document(insight=1, sigil=1)
        seen["procedures"][0]["steps"] = branched["procedures"][0]["steps"]
        engine = self._open(insight=1, sigil=1, campaign="recall-branched", doc=seen)
        granted = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "recall_mark",
             "command_id": "recall-branched"},
            engine,
        )
        self.assertEqual(granted["outcome"]["id"], "resolved")
        self.assertTrue(_knows(engine, "ada"))
        self.assertFalse(_knows(engine, "bo"))
        self.assertEqual(_pages(engine, "ada"), ["dock-barrel"])

    def test_the_pin_keeps_a_branch_that_takes_its_first_arm(self):
        doc = recall_mark_document(insight=1)
        profile = {
            "id": "mark-recall", "name": "Recall the mark", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        branched = recall_mark_document(insight=1)
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{
                "op": "emit", "for": "scenario", "event": "learn",
                "payload": {"fact": "dock-barrel"},
            }],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "emit")
        seen = recall_mark_document(insight=1, sigil=1)
        seen["procedures"][0]["steps"] = branched["procedures"][0]["steps"]
        engine = self._open(insight=1, sigil=1, campaign="recall-branched", doc=seen)
        granted = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "recall_mark",
             "command_id": "recall-branched"},
            engine,
        )
        self.assertEqual(granted["outcome"]["id"], "resolved")
        self.assertTrue(_knows(engine, "ada"))
        self.assertFalse(_knows(engine, "bo"))
        self.assertEqual(_pages(engine, "ada"), ["dock-barrel"])

    def test_an_unseen_mark_is_refused_before_it_spends(self):
        engine = self._open(insight=1, sigil=0, campaign="recall-unseen")
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        self.assertEqual(_current(engine, "ada", "sigil"), 0)
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "recall_mark",
                 "command_id": "recall-unseen"},
                engine,
            )
        self.assertIn("Requirement not met", str(refused.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_current(engine, "ada", "insight"), 1)
        self.assertEqual(_current(engine, "ada", "sigil"), 0)
        self.assertEqual(_current(engine, "ada", "recalled"), 0)
        self.assertEqual(_current(engine, "bo", "insight"), 1)
        self.assertEqual(_current(engine, "bo", "sigil"), 0)
        self.assertFalse(_knows(engine, "ada"))
        self.assertFalse(_knows(engine, "bo"))
        self.assertNotIn("dock-barrel", _pages(engine, "ada"))
        self.assertNotIn("dock-barrel", _pages(engine, "bo"))
        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

    def test_cp07_one_grant_survives_reload_without_opening_the_other_journal(self):
        request = {"type": "kernel_action", "actor": "ada", "action": "recall_mark",
                   "command_id": "private-grant"}
        engine = self._open(insight=1, sigil=1, campaign="private-grant")
        execute_action(request, engine)
        restored = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
        self.assertTrue(execute_action(request, restored)["duplicate"])
        self.assertTrue(_knows(restored, "ada"))
        self.assertFalse(_knows(restored, "bo"))
        self.assertEqual(_pages(restored, "ada"), ["dock-barrel"])
        self.assertNotIn("dock-barrel", _pages(restored, "bo"))
        self.assertNotIn(MARK, str(restored.journal_for("bo")))
        self.assertEqual(_current(restored, "ada", "insight"), 0)
        self.assertEqual(_current(restored, "bo", "insight"), 1)
        self.assertTrue(_offer(restored, "ada")["blocked"])
        self.assertFalse(_offer(restored, "bo")["blocked"])
        replay = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replay["ok"], replay.get("divergences"))

    def test_a_new_campaign_grants_the_fact_to_one_seat_and_a_second_recall_spends_nothing(self):
        engine = self._open(insight=1, sigil=1, campaign="recall-rust")
        offer = _offer(engine, "ada")
        self.assertEqual(offer["target"], "self")
        self.assertEqual(offer["cost"], {"insight": 1})
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "sigil"), 1)
        self.assertFalse(_knows(engine, "ada"))
        self.assertFalse(_knows(engine, "bo"))
        self.assertNotIn("dock-barrel", _pages(engine, "ada"))

        seen = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "recall_mark",
             "command_id": "recall-once"},
            engine,
        )
        self.assertEqual(seen["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "ada", "insight"), 0)
        self.assertEqual(_current(engine, "ada", "recalled"), 1)
        self.assertTrue(_knows(engine, "ada"))
        self.assertFalse(_knows(engine, "bo"))
        self.assertEqual(_pages(engine, "ada"), ["dock-barrel"])
        self.assertNotIn("dock-barrel", _pages(engine, "bo"))
        page = next(entry for entry in engine.journal_for("ada") if entry["id"] == "dock-barrel")
        self.assertIn("seen that mark before", page["text"].lower())
        self.assertIn("margins of a case", page["text"].lower())
        self.assertEqual(_current(engine, "bo", "insight"), 1)
        self.assertEqual(_current(engine, "bo", "recalled"), 0)
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        self.assertFalse(_offer(engine, "bo")["blocked"])

        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "recall_mark",
                 "command_id": "recall-again"},
                engine,
            )
        self.assertIn("Requirement not met", str(refused.exception))
        self.assertEqual(_current(engine, "ada", "insight"), 0)
        self.assertEqual(_current(engine, "ada", "recalled"), 1)
        self.assertEqual(_pages(engine, "ada").count("dock-barrel"), 1)
        self.assertFalse(_knows(engine, "bo"))

        again = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "recall_mark",
             "command_id": "recall-once"},
            engine,
        )
        self.assertTrue(again.get("duplicate"))
        self.assertEqual(_current(engine, "ada", "insight"), 0)

        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "recall_mark",
                 "target": "ada", "command_id": "recall-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(_current(engine, "bo", "insight"), 1)
        self.assertEqual(_current(engine, "bo", "recalled"), 0)
        self.assertFalse(_knows(engine, "bo"))
        self.assertTrue(_knows(engine, "ada"))

        other = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "recall_mark",
             "command_id": "recall-bo"},
            engine,
        )
        self.assertEqual(other["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "bo", "insight"), 0)
        self.assertEqual(_current(engine, "bo", "recalled"), 1)
        self.assertTrue(_knows(engine, "bo"))
        self.assertEqual(_pages(engine, "bo"), ["dock-barrel"])
        self.assertEqual(_current(engine, "ada", "insight"), 0)
        self.assertEqual(_pages(engine, "ada").count("dock-barrel"), 1)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(),
        )
        self.assertTrue(_knows(restored, "ada"))
        self.assertTrue(_knows(restored, "bo"))
        self.assertEqual(_current(restored, "ada", "insight"), 0)
        self.assertEqual(_current(restored, "bo", "insight"), 0)
        self.assertEqual(_pages(restored, "ada"), ["dock-barrel"])
        self.assertEqual(_pages(restored, "bo"), ["dock-barrel"])
        self.assertEqual(_offer(restored, "ada")["blocked"], "Requirement not met")

    def test_no_insight_is_refused_by_rust_and_leaves_the_seat_unchanged(self):
        engine = self._open(insight=0, sigil=1, campaign="recall-empty")
        self.assertEqual(_offer(engine, "ada")["blocked"], "Insufficient Insight")
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "recall_mark",
                 "command_id": "recall-empty"},
                engine,
            )
        self.assertIn("Insufficient Insight", str(refused.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertFalse(_knows(engine, "ada"))
        self.assertEqual(_current(engine, "ada", "recalled"), 0)
        self.assertNotIn("dock-barrel", _pages(engine, "ada"))
        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))
