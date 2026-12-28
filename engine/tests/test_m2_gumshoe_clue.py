"""Find a core clue from this seat's own investigative rating with no die.

The catalog decision is recorded here before a procedures campaign plays it.
A rating of one or more finds the core clue. Spend buys extras on the catalog.
A rating of zero fails untrained and leaves the fact unset. The other seat's
rating is not read. General ability tests, contests, damage, and Health or
Stability refresh stay on the catalog. Gumshoe stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import CLUE_ABILITY, CLUE_FACT, NATIVE_STILL, gumshoe_clue_document
from dmcore.contract import compile_profile
from dmcore.dice import roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import run
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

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


def _engine(faces=None):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "gumshoe", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Recover the page"}],
        "party": _party(),
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces or [])
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "investigative": copy.deepcopy(data.get("investigative")),
        "general": copy.deepcopy(data.get("general")),
        "conditions": list(data.get("conditions") or []),
    }


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "clue")


def _knows(engine, actor):
    return engine._knows_fact(engine.campaign.entities[actor], CLUE_FACT)


def _pages(engine, actor):
    return [entry["id"] for entry in engine.journal_for(actor)]


class PythonGumshoeClue(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_gumshoe_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("gumshoe"), {"kind": "builtin"})
        self.assertIn("catalog gumshoe resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still finds a catalog clue from the rating",
            NATIVE_STILL,
        )

    def test_a_trained_rating_finds_the_core_and_untrained_fails(self):
        engine = _engine()
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        core = engines.gumshoe.clue(2)
        self.assertTrue(core.success)
        self.assertEqual(core.level, "core")
        self.assertFalse(core.detail["extra"])

        found = engine.system_check("bo", CLUE_ABILITY, difficulty="clue")
        self.assertTrue(found.success)
        self.assertEqual(found.level, "core")
        self.assertEqual(found.natural, BO_RATING)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        missed = engine.system_check("ada", CLUE_ABILITY, difficulty="clue")
        self.assertFalse(missed.success)
        self.assertEqual(missed.level, "untrained")
        self.assertEqual(missed.margin, -1)
        self.assertEqual(engine.roller.history, [])
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)

        extra = engines.gumshoe.clue(1, spend=2)
        self.assertTrue(extra.success)
        self.assertEqual(extra.level, "extra")
        self.assertTrue(extra.detail["extra"])
        self.assertEqual(extra.margin, 2)

    def test_the_acting_rating_is_read_and_the_other_seat_is_not(self):
        engine = _engine()
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")

        missed = engine.system_check("ada", CLUE_ABILITY, difficulty="clue")
        self.assertFalse(missed.success)
        self.assertEqual(missed.natural, ADA_RATING)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        found = engine.system_check("bo", CLUE_ABILITY, difficulty="clue")
        self.assertTrue(found.success)
        self.assertEqual(found.natural, BO_RATING)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(
            engine._resolve("bo").data["investigative"]["Streetwise"],
            BO_STREET,
        )
        self.assertEqual(
            engine._resolve("ada").data["investigative"][CLUE_ABILITY],
            ADA_RATING,
        )
        self.assertEqual(
            engine._resolve("ada").data["general"]["Athletics"],
            ADA_ATHLETICS,
        )

    def test_general_tests_contests_and_damage_stay_on_the_catalog(self):
        engine = _engine([5, 5, 2, 4])
        tested = engine.system_check("bo", "Athletics", spend=0, dc=4)
        self.assertTrue(tested.success)
        self.assertEqual(tested.natural, 5)
        contested = engine.system_check(
            "bo", "Athletics", difficulty="contest", spend=0, pool=0,
        )
        self.assertEqual(contested.level, "a")
        damaged = engine.system_check("bo", "Athletics", difficulty="damage", bonus=1)
        self.assertEqual(damaged.detail["damage"], 5)
        self.assertEqual(engines.gumshoe.health_ladder(8).level, "ok")
        self.assertEqual(engines.gumshoe.stability_ladder(0).level, "shaken")
        self.assertEqual(
            engine._resolve("ada").data["investigative"][CLUE_ABILITY],
            ADA_RATING,
        )

    def test_the_procedure_grants_the_fact_and_uses_no_die(self):
        doc = gumshoe_clue_document()
        self.assertEqual(procedures.diagnose(doc), [])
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


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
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
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "gumshoe-clue", "name": "Find the clue", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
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
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "emit")
        engine = self._open("gumshoe-branched", doc=branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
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
        imported = core_bridge.import_checks(profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(procedures.diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "emit")
        engine = self._open("gumshoe-branched", doc=branched)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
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
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "bo")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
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
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertTrue(_knows(restored, "bo"))
        self.assertFalse(_knows(restored, "ada"))
        self.assertEqual(_pages(restored, "bo"), [CLUE_FACT])
        self.assertEqual(_current(restored, "bo", "rating"), BO_RATING)
        self.assertEqual(_current(restored, "ada", "rating"), ADA_RATING)
        self.assertEqual(systems.resolve_runtime("gumshoe"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("gumshoe-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([])
        self.assertEqual(_offer(engine, "ada")["blocked"], "Requirement not met")
        self.assertFalse(_offer(engine, "bo")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "rating"), ADA_RATING)
        self.assertEqual(_current(engine, "bo", "rating"), BO_RATING)
        with self.assertRaises(EngineError) as untrained:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "clue"},
                engine,
            )
        self.assertIn("Requirement not met", str(untrained.exception))
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertFalse(_knows(engine, "ada"))
        found = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "clue"},
            engine,
        )
        self.assertEqual(found["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertTrue(_knows(engine, "bo"))
        self.assertFalse(_knows(engine, "ada"))
        self.assertEqual(_pages(engine, "bo"), [CLUE_FACT])
        self.assertEqual(_current(engine, "bo", "rating"), BO_RATING)
        self.assertEqual(systems.resolve_runtime("gumshoe"), {"kind": "builtin"})
