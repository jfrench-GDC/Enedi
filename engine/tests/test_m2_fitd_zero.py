"""Roll 2d6 and keep the lowest when this seat has no action dots.

The catalog decision is recorded here before a procedures campaign plays it.
A six marks the pass. A four or five is a partial that still succeeds. Under
four fails and leaves stress and the other seat alone. Critical does not apply
on a zero-dice pool. Catalog campaigns still roll zero-dice through
Engine.system_check. FitD stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import CHECK_ACTION, NATIVE_STILL, fitd_action_document, fitd_zero_document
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

# Seed 7's first d6s are 3, 2, then 4, 6. Ada's zero-dice pool keeps 2 and misses.
# A later keep of 4 is a partial. Bo's Prowl 3 is never read for Ada's roll.
ADA_PROWL = 0
BO_PROWL = 3
ADA_HUNT = 1
BO_HUNT = 0
ADA_STRESS = 1
BO_STRESS = 2


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 9, "max_hp": 9,
            "stress": ADA_STRESS, "max_stress": 9, "trauma": 0,
            "actions": {"Prowl": ADA_PROWL, "Hunt": ADA_HUNT, "Skirmish": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 8, "max_hp": 8,
            "stress": BO_STRESS, "max_stress": 9, "trauma": 0,
            "actions": {"Prowl": BO_PROWL, "Hunt": BO_HUNT, "Skirmish": 2},
        },
    ]


def _engine(faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "fitd", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Cut"}],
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
        "stress": data.get("stress"),
        "trauma": data.get("trauma"),
        "actions": copy.deepcopy(data.get("actions")),
        "conditions": list(data.get("conditions") or []),
        "inventory": list(entity.inventory),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class PythonFitdZero(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_fitd_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("fitd"), {"kind": "builtin"})
        self.assertIn("catalog fitd resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still rolls a FitD action from the catalog",
            NATIVE_STILL,
        )
        self.assertIn("zero-dice keep-lowest stays on the FitD catalog", NATIVE_STILL)
        self.assertEqual(fitd_action_document()["revision"], "m2-fitd-action")
        self.assertEqual(fitd_zero_document()["revision"], "m2-fitd-zero")
        self.assertNotEqual(
            fitd_zero_document()["revision"], fitd_action_document()["revision"],
        )

    def test_catalog_zero_dice_keeps_the_lowest_without_a_critical(self):
        engine = _engine([5, 2, 5, 6, 6, 6, 3, 1])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        missed = engine.system_check("ada", CHECK_ACTION)
        self.assertEqual(missed.detail["dice"], [5, 2])
        self.assertEqual(missed.natural, 2)
        self.assertEqual(missed.total, 2)
        self.assertEqual(missed.modifier, ADA_PROWL)
        self.assertEqual(missed.level, "failure")
        self.assertFalse(missed.success)
        self.assertTrue(missed.detail["zero_dice"])
        self.assertEqual(missed.detail["position"], "risky")
        self.assertEqual(missed.detail["effect"], "standard")
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        partial = engine.system_check("ada", CHECK_ACTION)
        self.assertEqual(partial.detail["dice"], [5, 6])
        self.assertEqual(partial.natural, 5)
        self.assertEqual(partial.level, "partial")
        self.assertTrue(partial.success)
        self.assertTrue(partial.detail["zero_dice"])
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        made = engine.system_check("ada", CHECK_ACTION)
        self.assertEqual(made.detail["dice"], [6, 6])
        self.assertEqual(made.natural, 6)
        self.assertEqual(made.level, "success")
        self.assertTrue(made.success)
        self.assertTrue(made.detail["zero_dice"])
        self.assertNotEqual(made.level, "critical")
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        under = engine.system_check("ada", CHECK_ACTION)
        self.assertEqual(under.detail["dice"], [3, 1])
        self.assertEqual(under.natural, 1)
        self.assertEqual(under.level, "failure")
        self.assertFalse(under.success)
        self.assertEqual(len(engine.campaign.event_log), events)

        critical = engines.fitd.action_roll([6, 6], rating=2)
        self.assertEqual(critical.level, "critical")
        zero_pair = engines.fitd.action_roll([6, 6], rating=0)
        self.assertTrue(zero_pair.detail["zero_dice"])
        self.assertEqual(zero_pair.natural, 6)
        self.assertEqual(zero_pair.level, "success")
        self.assertNotEqual(zero_pair.level, "critical")

    def test_the_acting_action_is_read_and_the_other_seat_is_not(self):
        engine = _engine([1, 1, 6, 6, 6])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        missed = engine.system_check("ada", CHECK_ACTION)
        self.assertEqual(missed.detail["dice"], [1, 1])
        self.assertEqual(missed.modifier, ADA_PROWL)
        self.assertTrue(missed.detail["zero_dice"])
        self.assertFalse(missed.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)

        made = engine.system_check("bo", CHECK_ACTION)
        self.assertEqual(made.detail["dice"], [6, 6, 6])
        self.assertEqual(made.modifier, BO_PROWL)
        self.assertFalse(made.detail["zero_dice"])
        self.assertEqual(made.level, "critical")
        self.assertTrue(made.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
        self.assertEqual(engine._resolve("ada").data["actions"][CHECK_ACTION], ADA_PROWL)
        self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
        self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)

    def test_the_procedure_reuses_roll_keep_lowest_and_the_partial_band(self):
        doc = fitd_zero_document()
        self.assertEqual(procedures.diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "action")
        self.assertEqual(steps[0], {
            "op": "roll", "as": "die", "count": {"lit": 2}, "sides": 6,
            "mode": "sum", "keep": "lowest", "keep_n": 1,
        })
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["name"], "total")
        self.assertEqual(steps[1]["value"], {"read": "die", "reading": "sum"})
        self.assertEqual(steps[2]["op"], "compare")
        self.assertEqual(steps[2]["right"], {"lit": 4})
        full = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "full"}
        )
        self.assertEqual(full["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertEqual(full["else"], [{
            "op": "branch", "when": {"ref": "success"}, "then": [{
                "op": "adjust", "resource": "partial", "amount": {"lit": 1},
            }],
        }])
        self.assertEqual(
            [step.get("resource") for step in steps if step.get("op") == "adjust"],
            [],
        )
        rating = next(row for row in doc["resources"] if row["id"] == "rating")
        self.assertEqual(rating["initial"], 0)
        profile = {
            "id": "fitd-zero", "name": "Zero-dice action", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "action"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["keep"], "lowest")
        self.assertEqual(stored["steps"][0]["keep_n"], 1)
        self.assertEqual(stored["steps"][0]["count"], {"lit": 2})

    def test_a_miss_leaves_marks_a_partial_raises_partial_and_a_six_marks(self):
        under = run(
            fitd_zero_document(), "action", {},
            force={"die": [3, 2]}, actor="ada",
        )
        self.assertEqual(under["outputs"]["total"], 2)
        self.assertEqual(under["outputs"]["margin"], -2)
        self.assertFalse(under["outputs"]["success"])
        self.assertEqual(under["outputs"]["mark"], 0)
        self.assertEqual(under["outputs"]["partial"], 0)
        self.assertEqual(_kept(under, "rating"), 0)
        self.assertEqual(_kept(under, "stress"), 0)
        self.assertEqual(_kept(under, "mark"), 0)
        self.assertEqual(_kept(under, "partial"), 0)

        mixed = run(
            fitd_zero_document(), "action", {},
            force={"die": [5, 4]}, actor="ada",
        )
        self.assertEqual(mixed["outputs"]["total"], 4)
        self.assertEqual(mixed["outputs"]["margin"], 0)
        self.assertTrue(mixed["outputs"]["success"])
        self.assertEqual(mixed["outputs"]["mark"], 0)
        self.assertEqual(mixed["outputs"]["partial"], 1)
        self.assertEqual(_kept(mixed, "rating"), 0)
        self.assertEqual(_kept(mixed, "stress"), 0)

        made = run(
            fitd_zero_document(), "action", {},
            force={"die": [6, 6]}, actor="ada",
        )
        self.assertEqual(made["outputs"]["total"], 6)
        self.assertEqual(made["outputs"]["margin"], 2)
        self.assertTrue(made["outputs"]["success"])
        self.assertEqual(made["outputs"]["mark"], 1)
        self.assertEqual(made["outputs"]["partial"], 0)
        self.assertEqual(_kept(made, "rating"), 0)
        self.assertEqual(_kept(made, "stress"), 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "action")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustFitdZero(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = fitd_zero_document()
        systems.save_profile({
            "id": "fitd-zero", "name": "Zero-dice action", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Alley", "ruleset": "fitd-zero",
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

    def test_a_new_campaign_uses_zero_dice_and_leaves_the_other(self):
        engine = self._open("fitd-zero-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
                self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
                self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
                self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "partial"), 0)
                self.assertEqual(_current(engine, "bo", "partial"), 0)
                self.assertEqual(engine._resolve("ada").data["actions"][CHECK_ACTION], ADA_PROWL)
                self.assertEqual(engine._resolve("bo").data["actions"][CHECK_ACTION], BO_PROWL)
                self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
                self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
                self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
                self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)

                # Seed 7's first two d6s are 3 then 2. Lowest 2 misses.
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "action",
                         "target": "ada", "command_id": "action-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "action",
                     "command_id": "action-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(_faces(engine), [3, 2])
                self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "partial"), 0)
                self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
                self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "partial"), 0)
                self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
                self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
                self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)
                self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
                self.assertEqual(engine._resolve("bo").data["actions"][CHECK_ACTION], BO_PROWL)

                # The next two are 4, 6. Lowest 4 is a partial for Ada.
                made = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "action",
                     "command_id": "action-partial"},
                    engine,
                )
                self.assertTrue(made["hit"])
                self.assertEqual(_faces(engine), [3, 2, 4, 6])
                self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "partial"), 1)
                self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
                self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "partial"), 0)
                self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
                self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
                self.assertEqual(engine._resolve("ada").data["actions"][CHECK_ACTION], ADA_PROWL)
                self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "mark"), 0)
        self.assertEqual(_current(restored, "ada", "partial"), 1)
        self.assertEqual(_current(restored, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(restored, "ada", "stress"), ADA_STRESS)
        self.assertEqual(_current(restored, "bo", "mark"), 0)
        self.assertEqual(_current(restored, "bo", "partial"), 0)
        self.assertEqual(_current(restored, "bo", "rating"), BO_PROWL)
        self.assertEqual(_current(restored, "bo", "stress"), BO_STRESS)
        self.assertEqual(systems.resolve_runtime("fitd"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("fitd-zero-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([3, 2, 6, 5])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "action"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "partial"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS)
        made = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "action"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "ada", "partial"), 1)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "partial"), 0)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
        self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
        self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
        self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
        self.assertEqual(systems.resolve_runtime("fitd"), {"kind": "builtin"})
