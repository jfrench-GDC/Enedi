"""Find a core clue from this seat's own investigative rating with no die.

The catalog decision is recorded here before a procedures campaign plays it.
A rating of one or more finds the core clue. Spend buys extras on the catalog.
A rating of zero fails untrained and leaves the fact unset. The other seat's
rating is not read. General ability tests, contests, damage, and Health or
Stability refresh stay on the catalog. Gumshoe stays a Python builtin.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import CLUE_ABILITY, CLUE_FACT, gumshoe_clue_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, panel,
    replay_playthrough, run, Scenario, StateStore, systems,
)


# Ada is untrained. Bo holds Evidence Collection at 2. Streetwise stays unread.
ADA_RATING = 0
BO_RATING = 2
ADA_STREET = 1
BO_STREET = 3
ADA_ATHLETICS = 4
BO_ATHLETICS = 5

CLUE_TEXT = (
    "A torn corner of the blotter still carries a telegraph address. Someone "
    "peeled the rest away in a hurry, leaving only the case number and a "
    "dockside code."
)


def _party(*, ada_rating=ADA_RATING, bo_rating=BO_RATING):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 8, "max_hp": 8,
            "investigative": {
                CLUE_ABILITY: ada_rating,
                "Streetwise": ADA_STREET,
            },
            "general": {
                "Athletics": ADA_ATHLETICS,
                "Health": 8,
                "Stability": 8,
            },
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "investigative": {
                CLUE_ABILITY: bo_rating,
                "Streetwise": BO_STREET,
            },
            "general": {
                "Athletics": BO_ATHLETICS,
                "Health": 9,
                "Stability": 9,
            },
        },
    ]


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "clue")


def _knows(engine, actor):
    return engine.knows(actor, CLUE_FACT)


def _pages(engine, actor):
    return [entry["id"] for entry in engine.journal_for(actor)]


class WrittenGumshoeClue(unittest.TestCase):
    """The book itself, before a table plays it."""

    def test_the_procedure_grants_the_fact_and_uses_no_die(self):
        doc = gumshoe_clue_document()
        self.assertEqual(diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "clue")
        self.assertNotIn("roll", [step["op"] for step in steps])
        self.assertEqual(steps[0], {
            "op": "emit", "for": "scenario", "event": "learn",
            "payload": {"fact": CLUE_FACT},
        })
        clue = next(row for row in doc["procedures"] if row["id"] == "clue")
        self.assertEqual(clue["available"], {
            "calc": "gte", "of": [{"ref": "resource.rating"}, {"lit": 1}],
        })
        profile = {
            "id": "gumshoe-clue", "name": "Find the clue", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "clue"
        )
        self.assertEqual(stored["steps"][0]["payload"]["fact"], CLUE_FACT)
        self.assertEqual(stored["available"], clue["available"])

    def test_untrained_leaves_the_fact_and_a_trained_rating_grants_it(self):
        refused = run(
            gumshoe_clue_document(rating=0), "clue", {},
            actor="ada",
        )
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(refused.get("reason"), "unavailable")
        self.assertEqual(refused.get("events"), [])

        granted = run(
            gumshoe_clue_document(rating=2), "clue", {},
            actor="bo",
        )
        self.assertEqual(granted["status"], "completed")
        self.assertEqual(granted["events"], [{
            "id": "learn", "for": "scenario",
            "payload": {"fact": CLUE_FACT}, "source": "clue",
        }])


class RustGumshoeClue(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, ada_rating=ADA_RATING, bo_rating=BO_RATING, doc=None):
        doc = gumshoe_clue_document() if doc is None else doc
        systems.save_profile({
            "id": "gumshoe-clue", "name": "Find the clue", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Foyer", "ruleset": "gumshoe-clue",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(ada_rating=ada_rating, bo_rating=bo_rating),
            "facts": [{"id": CLUE_FACT, "text": CLUE_TEXT, "known_by": []}],
            "journal": [{
                "id": CLUE_FACT,
                "title": "The Torn Blotter",
                "text": CLUE_TEXT,
                "unlock": {"on": "learn", "fact": CLUE_FACT},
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
        doc = gumshoe_clue_document()
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "gumshoe-clue", "name": "Find the clue", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "clue"
        )
        self.assertEqual(steps[0]["effect"], {
            "op": "grant", "fact": f"actor.fact.{CLUE_FACT}",
        })
        self.assertEqual(imported["draft"]["rules"]["procedures"][0]["available"], {
            "kind": "compare",
            "op": "gte",
            "left": {"read": "actor.resource.rating"},
            "right": {"literal": 1},
        })
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = host["plan"]["document"]["procedures"][0]
        self.assertEqual(stored["steps"][0]["op"], "emit")
        self.assertEqual(stored["steps"][0]["payload"]["fact"], CLUE_FACT)
        branched = gumshoe_clue_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{
                "op": "emit", "for": "scenario", "event": "learn",
                "payload": {"fact": CLUE_FACT},
            }],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "emit")
        engine = self._open("gumshoe-branched", doc=branched)
        found = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "clue",
             "command_id": "clue-branched"},
            engine,
        )
        self.assertEqual(found["outcome"]["id"], "resolved")
        self.assertTrue(_knows(engine, "bo"))
        self.assertFalse(_knows(engine, "ada"))
        self.assertEqual(_pages(engine, "bo"), [CLUE_FACT])

    def test_the_pin_keeps_a_branch_that_takes_its_first_arm(self):
        doc = gumshoe_clue_document()
        profile = {
            "id": "gumshoe-clue", "name": "Find the clue", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        branched = gumshoe_clue_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{
                "op": "emit", "for": "scenario", "event": "learn",
                "payload": {"fact": CLUE_FACT},
            }],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "emit")
        engine = self._open("gumshoe-branched", doc=branched)
        found = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "clue",
             "command_id": "clue-branched"},
            engine,
        )
        self.assertEqual(found["outcome"]["id"], "resolved")
        self.assertTrue(_knows(engine, "bo"))
        self.assertFalse(_knows(engine, "ada"))
        self.assertEqual(_pages(engine, "bo"), [CLUE_FACT])

    def test_a_new_campaign_grants_one_seat_and_refuses_the_untrained(self):
        engine = self._open("gumshoe-rust")
        offer = _offer(engine, "bo")
        self.assertEqual(offer["target"], "self")
        self.assertFalse(offer["blocked"])
        self.assertEqual(_current(engine, "ada", "rating"), ADA_RATING)
        self.assertEqual(_current(engine, "bo", "rating"), BO_RATING)
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        self.assertFalse(_knows(engine, "ada"))
        self.assertFalse(_knows(engine, "bo"))
        self.assertNotIn(CLUE_FACT, _pages(engine, "ada"))
        self.assertNotIn(CLUE_FACT, _pages(engine, "bo"))

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "clue",
                 "target": "ada", "command_id": "clue-ada"},
                engine,
            )
        self.assertIn("yourself", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(engine.roller.history, [])
        self.assertFalse(_knows(engine, "ada"))
        self.assertFalse(_knows(engine, "bo"))

        with self.assertRaises(EngineError) as untrained:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "clue",
                 "command_id": "clue-miss"},
                engine,
            )
        self.assertIn("Requirement not met", str(untrained.exception))
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_current(engine, "ada", "rating"), ADA_RATING)
        self.assertFalse(_knows(engine, "ada"))
        self.assertFalse(_knows(engine, "bo"))
        self.assertNotIn(CLUE_FACT, _pages(engine, "ada"))
        self.assertEqual(
            engine._resolve("ada").data["investigative"]["Streetwise"],
            ADA_STREET,
        )
        self.assertEqual(
            engine._resolve("bo").data["investigative"][CLUE_ABILITY],
            BO_RATING,
        )

        found = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "clue",
             "command_id": "clue-found"},
            engine,
        )
        self.assertEqual(found["outcome"]["id"], "resolved")
        self.assertIsNone(found.get("roll"))
        self.assertEqual(engine.roller.history, [])
        self.assertTrue(_knows(engine, "bo"))
        self.assertFalse(_knows(engine, "ada"))
        self.assertEqual(_pages(engine, "bo"), [CLUE_FACT])
        self.assertNotIn(CLUE_FACT, _pages(engine, "ada"))
        self.assertEqual(_current(engine, "bo", "rating"), BO_RATING)
        self.assertEqual(_current(engine, "ada", "rating"), ADA_RATING)
        page = next(
            entry for entry in engine.journal_for("bo") if entry["id"] == CLUE_FACT
        )
        self.assertIn("blotter", page["text"].lower())
        self.assertEqual(
            engine._resolve("bo").data["general"]["Athletics"],
            BO_ATHLETICS,
        )
        self.assertEqual(
            engine._resolve("ada").data["investigative"][CLUE_ABILITY],
            ADA_RATING,
        )

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertTrue(_knows(restored, "bo"))
        self.assertFalse(_knows(restored, "ada"))
        self.assertEqual(_pages(restored, "bo"), [CLUE_FACT])
        self.assertEqual(_current(restored, "bo", "rating"), BO_RATING)
        self.assertEqual(_current(restored, "ada", "rating"), ADA_RATING)
