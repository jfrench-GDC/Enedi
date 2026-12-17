"""Roll a pool of d10s and succeed on a matching set at the difficulty.

The catalog decision is recorded here before a procedures campaign plays it.
Sets_from finds matching faces of width at least 2. The best set whose height
meets the difficulty succeeds, and the detail keeps that width and height. No
set is a miss. Strike, hit location, shock, killing, and buying dice stay on
the catalog. ORE stays a Python builtin. Penalty dice stay there for this
decision.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, ore_resolve_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import run
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

# A width-3 set of 2s misses difficulty 5. A width-2 set of 7s meets it.
MISS = [2, 2, 2, 9]
HIT = [7, 7, 2, 9]
DIFFICULTY = 5
# Seed 7's first 4d10 is 6,3,7,1 (no set). The next is 2,9,2,6 (width 2 height 2).
SEATED_DIFFICULTY = 2
ADA_BODY = 2
BO_BODY = 3
ADA_FIGHT = 5
BO_FIGHT = 4


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "stats": {"Body": ADA_BODY, "Sense": 2},
            "skills": {"Fight": ADA_FIGHT},
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "stats": {"Body": BO_BODY, "Sense": 1},
            "skills": {"Fight": BO_FIGHT},
        },
    ]


def _engine(faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "ore", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(),
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces)
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "stats": copy.deepcopy(data.get("stats")),
        "skills": copy.deepcopy(data.get("skills")),
        "conditions": list(data.get("conditions") or []),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class PythonOreResolve(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_ore_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("ore"), {"kind": "builtin"})
        self.assertIn("catalog ore resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still grades matching sets from the catalog",
            NATIVE_STILL,
        )

    def test_a_set_at_difficulty_succeeds_and_a_short_set_misses(self):
        engine = _engine(MISS + HIT + [8, 8])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        missed = engines.ore.resolve(MISS, difficulty=DIFFICULTY)
        self.assertFalse(missed.success)
        self.assertEqual(missed.detail["width"], 0)
        self.assertEqual(missed.detail["height"], 0)
        self.assertEqual(missed.detail["sets"], [(3, 2)])
        self.assertEqual(missed.level, "fail")

        made = engine.system_check("ada", "Fight", difficulty=DIFFICULTY, pool=4)
        self.assertEqual(made.detail["dice"], MISS)
        self.assertFalse(made.success)
        self.assertEqual(made.detail["width"], 0)
        self.assertEqual(made.detail["height"], 0)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        hit = engine.system_check("ada", "Fight", difficulty=DIFFICULTY, pool=4)
        self.assertEqual(hit.detail["dice"], HIT)
        self.assertTrue(hit.success)
        self.assertEqual(hit.detail["width"], 2)
        self.assertEqual(hit.detail["height"], 7)
        self.assertEqual(hit.level, "set")
        self.assertEqual(hit.detail["location"], "Torso")
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)
        self.assertEqual(engine._resolve("ada").data["skills"]["Fight"], ADA_FIGHT)
        self.assertEqual(engine._resolve("bo").data["skills"]["Fight"], BO_FIGHT)
        self.assertEqual(engine._resolve("bo").data["stats"]["Body"], BO_BODY)

        pure = engines.ore.resolve(HIT, difficulty=DIFFICULTY)
        self.assertTrue(pure.success)
        self.assertEqual(pure.detail["width"], 2)
        self.assertEqual(pure.detail["height"], 7)

        none = engines.ore.resolve([6, 3, 7, 1], difficulty=0)
        self.assertFalse(none.success)
        self.assertEqual(none.detail["width"], 0)
        self.assertEqual(none.detail["sets"], [])

    def test_the_procedure_reads_width_and_height_at_the_difficulty(self):
        doc = ore_resolve_document(difficulty=DIFFICULTY, dice=4)
        self.assertEqual(procedures.diagnose(doc), [])
        resolve = next(row for row in doc["procedures"] if row["id"] == "resolve")
        roll = resolve["steps"][0]
        self.assertEqual(roll, {
            "op": "roll", "as": "die", "count": {"lit": 4}, "sides": 10, "mode": "sum",
        })
        self.assertEqual(resolve["steps"][1]["value"], {
            "read": "die", "reading": "width", "at": {"ref": "value.difficulty"},
        })
        self.assertEqual(resolve["steps"][2]["value"], {
            "read": "die", "reading": "height", "at": {"ref": "value.difficulty"},
        })
        grant = next(
            step for step in resolve["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "ore-resolve", "name": "ORE resolve", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "resolve"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["count"], {"lit": 4})
        self.assertEqual(stored["steps"][0]["sides"], 10)
        self.assertEqual(stored["steps"][1]["value"]["reading"], "width")
        self.assertEqual(stored["steps"][2]["value"]["reading"], "height")

        # A wider short set must lose to a narrower tall set at the difficulty.
        mixed = run(
            ore_resolve_document(difficulty=DIFFICULTY, dice=5),
            "resolve", {}, force={"die": [2, 2, 2, 7, 7]}, actor="ada",
        )
        self.assertTrue(mixed["outputs"]["success"])
        self.assertEqual(mixed["outputs"]["width"], 2)
        self.assertEqual(mixed["outputs"]["height"], 7)
        self.assertEqual(mixed["outputs"]["mark"], 1)

        missed = run(doc, "resolve", {}, force={"die": MISS}, actor="ada")
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["width"], 0)
        self.assertEqual(missed["outputs"]["height"], 0)
        self.assertEqual(missed["outputs"]["mark"], 0)
        self.assertEqual(_kept(missed, "hp"), 10)
        self.assertEqual(_kept(missed, "mark"), 0)

        made = run(doc, "resolve", {}, force={"die": HIT}, actor="ada")
        self.assertTrue(made["outputs"]["success"])
        self.assertEqual(made["outputs"]["width"], 2)
        self.assertEqual(made["outputs"]["height"], 7)
        self.assertEqual(made["outputs"]["mark"], 1)
        self.assertEqual(_kept(made, "hp"), 10)
        self.assertEqual(_kept(made, "mark"), 1)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "resolve")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustOreResolve(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, difficulty=SEATED_DIFFICULTY):
        doc = ore_resolve_document(difficulty=difficulty, dice=4)
        systems.save_profile({
            "id": "ore-resolve", "name": "ORE resolve", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Yard", "ruleset": "ore-resolve",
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

    def test_a_new_campaign_marks_one_seat_and_leaves_the_other(self):
        engine = self._open("ore-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 9)

                # Seed 7: 6,3,7,1 misses. 2,9,2,6 is a set of 2s at difficulty 2.
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "resolve",
                         "target": "ada", "command_id": "resolve-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "resolve",
                     "command_id": "resolve-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(missed["roll"], 17)
                self.assertEqual(_faces(engine), [6, 3, 7, 1])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").data["skills"]["Fight"], ADA_FIGHT)
                self.assertEqual(engine._resolve("bo").data["skills"]["Fight"], BO_FIGHT)
                self.assertEqual(engine._resolve("bo").hp, 9)

                made = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "resolve",
                     "command_id": "resolve-hit"},
                    engine,
                )
                self.assertTrue(made["hit"])
                self.assertEqual(made["roll"], 19)
                self.assertEqual(_faces(engine), [6, 3, 7, 1, 2, 9, 2, 6])
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 9)
                self.assertEqual(engine._resolve("bo").data["stats"]["Body"], BO_BODY)
                self.assertEqual(engine._resolve("ada").data["stats"]["Body"], ADA_BODY)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
        self.assertEqual(systems.resolve_runtime("ore"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("ore-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([6, 3, 7, 1, 2, 9, 2, 6])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "resolve"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 17)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        made = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "resolve"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(made["roll"], 19)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("bo").hp, 9)
        self.assertEqual(engine._resolve("ada").data["skills"]["Fight"], ADA_FIGHT)
        self.assertEqual(engine._resolve("bo").data["skills"]["Fight"], BO_FIGHT)
        self.assertEqual(systems.resolve_runtime("ore"), {"kind": "builtin"})
