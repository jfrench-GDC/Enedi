"""Roll 1d20, add this seat's own DEX, and meet the room target.

The catalog decision is recorded here before a procedures campaign plays it.
A total at or over the target succeeds. A natural 20 succeeds even when the
total is still under. A miss leaves the mark and hit points alone. The other
seat's stat is not read. Hard and easy stay on the catalog. ICRPG stays a
Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import CHECK_STAT, NATIVE_STILL, icrpg_attempt_document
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

# Seed 7's first two d20s are 11 then 5. Ada's DEX 0 misses 12. Bo's DEX 7 ties.
TARGET = 12
ADA_DEX = 0
BO_DEX = 7
ADA_STR = 4
BO_STR = 1


def _party(ada_dex, bo_dex, *, ada_str=ADA_STR, bo_str=BO_STR):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "stats": {"DEX": ada_dex, "STR": ada_str},
            "effort": {"Basic": 4, "Weapons": 6},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "max_hp": 11,
            "stats": {"DEX": bo_dex, "STR": bo_str},
            "effort": {"Basic": 4, "Weapons": 8},
        },
    ]


def _engine(ada_dex, bo_dex, faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "icrpg", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Open"}],
        "party": _party(ada_dex, bo_dex),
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
        "effort": copy.deepcopy(data.get("effort")),
        "conditions": list(data.get("conditions") or []),
        "inventory": list(entity.inventory),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class PythonIcrpgAttempt(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_icrpg_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("icrpg"), {"kind": "builtin"})
        self.assertIn("catalog icrpg resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still adds that actor's own stat to a d20 attempt",
            NATIVE_STILL,
        )

    def test_a_tie_hits_and_one_point_under_changes_nothing(self):
        engine = _engine(3, 2, [9, 8])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        tied = engine.system_check("ada", CHECK_STAT, dc=TARGET)
        self.assertEqual(tied.natural, 9)
        self.assertEqual(tied.modifier, 3)
        self.assertEqual(tied.total, TARGET)
        self.assertEqual(tied.margin, 0)
        self.assertEqual(tied.level, "success")
        self.assertTrue(tied.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        missed = engine.system_check("ada", CHECK_STAT, dc=TARGET)
        self.assertEqual(missed.natural, 8)
        self.assertEqual(missed.modifier, 3)
        self.assertEqual(missed.total, 11)
        self.assertEqual(missed.margin, -1)
        self.assertEqual(missed.level, "fail")
        self.assertFalse(missed.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)

        catalog = engines.icrpg.attempt(9, 3, TARGET)
        self.assertTrue(catalog.success)
        self.assertEqual(catalog.total, TARGET)
        hard = engines.icrpg.attempt(10, 2, TARGET, hard=True)
        self.assertFalse(hard.success)
        self.assertEqual(hard.difficulty, 15)
        easy = engines.icrpg.attempt(8, 2, TARGET, easy=True)
        self.assertTrue(easy.success)
        self.assertEqual(easy.difficulty, 9)

    def test_the_acting_stat_is_read_and_the_other_seat_is_not(self):
        engine = _engine(ADA_DEX, 16, [11])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        missed = engine.system_check("ada", CHECK_STAT, dc=TARGET)
        self.assertEqual(missed.natural, 11)
        self.assertEqual(missed.modifier, ADA_DEX)
        self.assertEqual(missed.total, 11)
        self.assertFalse(missed.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        engine.roller = FakeRoller([5])
        made = engine.system_check("bo", CHECK_STAT, dc=TARGET)
        self.assertEqual(made.natural, 5)
        self.assertEqual(made.modifier, 16)
        self.assertEqual(made.total, 21)
        self.assertTrue(made.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(engine._resolve("bo").data["stats"]["STR"], BO_STR)
        self.assertEqual(engine._resolve("ada").data["stats"][CHECK_STAT], ADA_DEX)
        self.assertEqual(engine._resolve("ada").data["stats"]["STR"], ADA_STR)

    def test_natural_20_succeeds_even_when_under_the_target(self):
        engine = _engine(0, 0, [20])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)
        crit = engine.system_check("ada", CHECK_STAT, dc=18)
        self.assertEqual(crit.natural, 20)
        self.assertEqual(crit.modifier, 0)
        self.assertEqual(crit.total, 20)
        self.assertEqual(crit.level, "critical")
        self.assertTrue(crit.success)
        self.assertTrue(crit.detail["ultimate"])
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)

        catalog = engines.icrpg.attempt(20, 0, 18)
        self.assertTrue(catalog.success)
        self.assertEqual(catalog.level, "critical")

    def test_the_procedure_reuses_roll_sum_compare_and_a_critical_branch(self):
        doc = icrpg_attempt_document()
        self.assertEqual(procedures.diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "attempt")
        self.assertEqual(steps[0], {
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum",
        })
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["name"], "total")
        self.assertEqual(steps[1]["value"]["of"][0], {"read": "die", "reading": "sum"})
        self.assertEqual(steps[1]["value"]["of"][1], {"ref": "resource.stat"})
        self.assertEqual(steps[2]["op"], "compare")
        self.assertEqual(steps[2]["right"], {"ref": "value.target"})
        critical = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "critical"}
        )
        self.assertEqual([step["op"] for step in critical["then"]], ["set"])
        self.assertEqual(critical["then"][0]["name"], "success")
        self.assertEqual(critical["then"][0]["value"], {"lit": True, "type": "boolean"})
        self.assertNotIn("adjust", [step["op"] for step in critical["then"]])
        grant = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        self.assertEqual(
            [step.get("resource") for step in steps if step.get("op") == "adjust"],
            [],
        )
        profile = {
            "id": "icrpg-attempt", "name": "Attempt", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "attempt"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["count"], {"lit": 1})
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.stat"})

    def test_a_miss_leaves_the_mark_and_a_natural_20_still_marks(self):
        under = run(
            icrpg_attempt_document(target=12, stat=0), "attempt", {},
            force={"die": [11]}, actor="ada",
        )
        self.assertEqual(under["outputs"]["total"], 11)
        self.assertEqual(under["outputs"]["margin"], -1)
        self.assertFalse(under["outputs"]["success"])
        self.assertEqual(under["outputs"]["mark"], 0)
        self.assertEqual(_kept(under, "stat"), 0)
        self.assertEqual(_kept(under, "hp"), 10)
        self.assertEqual(_kept(under, "mark"), 0)

        met = run(
            icrpg_attempt_document(target=12, stat=3), "attempt", {},
            force={"die": [9]}, actor="ada",
        )
        self.assertEqual(met["outputs"]["total"], 12)
        self.assertEqual(met["outputs"]["margin"], 0)
        self.assertTrue(met["outputs"]["success"])
        self.assertEqual(met["outputs"]["mark"], 1)
        self.assertEqual(_kept(met, "stat"), 3)
        self.assertEqual(_kept(met, "hp"), 10)

        crit = run(
            icrpg_attempt_document(target=18, stat=0), "attempt", {},
            force={"die": [20]}, actor="ada",
        )
        self.assertEqual(crit["outputs"]["total"], 20)
        self.assertEqual(crit["outputs"]["margin"], 2)
        self.assertTrue(crit["outputs"]["success"])
        self.assertEqual(crit["outputs"]["mark"], 1)
        self.assertEqual(_kept(crit, "stat"), 0)
        self.assertEqual(_kept(crit, "hp"), 10)

        # Natural 20 with a total still under the target still marks.
        under_crit = run(
            icrpg_attempt_document(target=25, stat=0), "attempt", {},
            force={"die": [20]}, actor="ada",
        )
        self.assertEqual(under_crit["outputs"]["total"], 20)
        self.assertEqual(under_crit["outputs"]["margin"], -5)
        self.assertTrue(under_crit["outputs"]["success"])
        self.assertEqual(under_crit["outputs"]["mark"], 1)
        self.assertEqual(_kept(under_crit, "hp"), 10)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "attempt")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustIcrpgAttempt(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = icrpg_attempt_document()
        systems.save_profile({
            "id": "icrpg-attempt", "name": "Attempt", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Chamber", "ruleset": "icrpg-attempt",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(ADA_DEX, BO_DEX),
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

    def test_a_new_campaign_uses_one_seats_stat_and_leaves_the_other(self):
        engine = self._open("icrpg-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "stat"), ADA_DEX)
                self.assertEqual(_current(engine, "bo", "stat"), BO_DEX)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").data["stats"][CHECK_STAT], ADA_DEX)
                self.assertEqual(engine._resolve("bo").data["stats"][CHECK_STAT], BO_DEX)
                self.assertEqual(engine._resolve("ada").data["stats"]["STR"], ADA_STR)
                self.assertEqual(engine._resolve("bo").data["stats"]["STR"], BO_STR)

                # Seed 7's first two d20s are 11 then 5.
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "attempt",
                         "target": "ada", "command_id": "attempt-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "stat"), BO_DEX)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "attempt",
                     "command_id": "attempt-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(missed["roll"], 11)
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history],
                    [11],
                )
                self.assertEqual(_current(engine, "ada", "stat"), ADA_DEX)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "stat"), BO_DEX)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 11)
                self.assertEqual(engine._resolve("ada").data["stats"]["STR"], ADA_STR)
                self.assertEqual(engine._resolve("bo").data["stats"][CHECK_STAT], BO_DEX)

                tied = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "attempt",
                     "command_id": "attempt-tie"},
                    engine,
                )
                self.assertTrue(tied["hit"])
                self.assertEqual(tied["roll"], 5)
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history],
                    [11, 5],
                )
                self.assertEqual(_current(engine, "bo", "stat"), BO_DEX)
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "stat"), ADA_DEX)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(engine._resolve("bo").data["stats"]["STR"], BO_STR)
                self.assertEqual(engine._resolve("ada").data["stats"][CHECK_STAT], ADA_DEX)
                self.assertEqual(engine._resolve("bo").hp, 11)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "stat"), ADA_DEX)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "stat"), BO_DEX)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
        self.assertEqual(systems.resolve_runtime("icrpg"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("icrpg-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([11, 5])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "stat"), ADA_DEX)
        self.assertEqual(_current(engine, "bo", "stat"), BO_DEX)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "attempt"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 11)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "stat"), BO_DEX)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        tied = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "attempt"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertEqual(tied["roll"], 5)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "stat"), BO_DEX)
        self.assertEqual(_current(engine, "ada", "stat"), ADA_DEX)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").data["stats"]["STR"], ADA_STR)
        self.assertEqual(engine._resolve("bo").data["stats"]["STR"], BO_STR)
        self.assertEqual(systems.resolve_runtime("icrpg"), {"kind": "builtin"})
