"""Roll this seat's resistance dice, keep the highest, and take the stress.

The catalog decision is recorded here before a procedures campaign plays it.
Stress rises by max(0, 6 - kept). A six costs nothing. Resist always marks
the pass. A catalog resistance writes that cost onto the acting sheet. The
other seat's stress stays put. A refused resistance leaves both sheets
unchanged. FitD stays a Python builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import (
    CHECK_ACTION,
    NATIVE_STILL,
    fitd_action_document,
    fitd_resist_document,
    fitd_zero_document,
)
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

# Seed 7's first d6s are 3, 2, then 4, 6, 1. Ada's Prowl 2 keeps 3 and takes
# three stress. Bo's Prowl 3 keeps 6 and takes none. Hunt stays unread.
ADA_PROWL = 2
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


class PythonFitdResist(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_fitd_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("fitd"), {"kind": "builtin"})
        self.assertIn("catalog fitd resolves as a built-in engine", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still rolls a FitD action from the catalog",
            NATIVE_STILL,
        )
        self.assertIn("zero-dice keep-lowest stays on the FitD catalog", NATIVE_STILL)
        self.assertIn(
            "Engine.system_check still rolls a FitD resistance from the catalog",
            NATIVE_STILL,
        )
        self.assertIn("critical resistance clear stays on the FitD catalog", NATIVE_STILL)
        self.assertEqual(fitd_action_document()["revision"], "m2-fitd-action")
        self.assertEqual(fitd_zero_document()["revision"], "m2-fitd-zero")
        self.assertEqual(fitd_resist_document()["revision"], "m2-fitd-resist")
        self.assertNotEqual(
            fitd_resist_document()["revision"], fitd_action_document()["revision"],
        )

    def test_catalog_resistance_costs_stress_and_critical_clears(self):
        engine = _engine([5, 3, 6, 1, 2, 4])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        # Prowess = Prowl + Finesse + Skirmish with dots → Ada has Prowl+Skirmish = 2.
        made = engine.system_check("ada", "Prowess", difficulty="resist")
        self.assertEqual(made.detail["dice"], [5, 3])
        self.assertEqual(made.natural, 5)
        self.assertEqual(made.total, 5)
        self.assertEqual(made.detail["rating"], 2)
        self.assertEqual(made.detail["stress"], 1)
        self.assertFalse(made.detail["critical"])
        self.assertTrue(made.success)
        self.assertEqual(made.level, "resist")
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS + 1)
        self.assertEqual(_sheet(engine, "bo"), bo)

        six = engine.system_check("ada", CHECK_ACTION, difficulty="resist")
        self.assertEqual(six.detail["dice"], [6, 1])
        self.assertEqual(six.natural, 6)
        self.assertEqual(six.detail["stress"], 0)
        self.assertTrue(six.success)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS + 1)
        self.assertEqual(_sheet(engine, "bo"), bo)

        under = engine.system_check("ada", CHECK_ACTION, difficulty="resist")
        self.assertEqual(under.detail["dice"], [2, 4])
        self.assertEqual(under.natural, 4)
        self.assertEqual(under.detail["stress"], 2)
        self.assertTrue(under.success)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS + 3)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)

        costly = engines.fitd.resistance_roll([4], rating=1)
        self.assertEqual(costly.detail["stress"], 2)
        self.assertTrue(costly.success)
        free = engines.fitd.resistance_roll([6, 2], rating=2)
        self.assertEqual(free.detail["stress"], 0)
        critical = engines.fitd.resistance_roll([6, 6], rating=2)
        self.assertTrue(critical.detail["critical"])
        self.assertEqual(critical.detail["stress"], 0)
        self.assertEqual(critical.detail["clear"], 1)
        self.assertEqual(critical.level, "critical")
        zero = engines.fitd.resistance_roll([5, 2], rating=0)
        self.assertEqual(zero.natural, 2)
        self.assertEqual(zero.detail["stress"], 4)
        self.assertFalse(zero.detail["critical"])
        self.assertEqual(engines.fitd.stress_cost("push"), 2)
        self.assertEqual(engines.fitd.stress_cost("assist"), 1)

    def test_the_acting_rating_is_read_and_the_other_seat_is_not(self):
        engine = _engine([1, 1, 6, 6, 6])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        missed = engine.system_check("ada", CHECK_ACTION, difficulty="resist")
        self.assertEqual(missed.detail["dice"], [1, 1])
        self.assertEqual(missed.modifier, ADA_PROWL)
        self.assertEqual(missed.detail["stress"], 5)
        self.assertTrue(missed.success)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS + 5)
        self.assertEqual(_sheet(engine, "bo"), bo)

        made = engine.system_check("bo", CHECK_ACTION, difficulty="resist")
        self.assertEqual(made.detail["dice"], [6, 6, 6])
        self.assertEqual(made.modifier, BO_PROWL)
        self.assertTrue(made.detail["critical"])
        self.assertEqual(made.detail["clear"], 1)
        self.assertTrue(made.success)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS + 5)
        self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
        self.assertEqual(engine._resolve("ada").data["actions"][CHECK_ACTION], ADA_PROWL)
        self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
        self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS - 1)

    def test_a_refused_resistance_leaves_the_sheet_unchanged(self):
        engine = _engine([6, 6, 6])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("absent", CHECK_ACTION, difficulty="resist")
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(engine.roller.history, [])

        engine._resolve("ada").data["trauma"] = 4
        engine._resolve("ada").data["stress"] = 9
        locked = _sheet(engine, "ada")
        signature = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            engine.system_check("ada", CHECK_ACTION, difficulty="resist")
        self.assertEqual(engine.campaign.state_signature(), signature)
        self.assertEqual(_sheet(engine, "ada"), locked)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(engine.roller.history, [])

    def test_an_unpinned_save_leaves_catalog_resistance_on_python(self):
        scene = Scenario.from_dict({
            "id": "t", "ruleset": "fitd", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Cut"}],
            "party": _party(),
        })
        engine = Engine(scene.build_campaign("old", pinned_runtime={"kind": "legacy"}))
        engine.roller = FakeRoller([5, 3])
        self.assertIsNone(engine._check_spec)
        made = engine.system_check("ada", "Prowess", difficulty="resist")
        self.assertEqual(made.detail["stress"], 1)
        self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
        self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)

    def test_the_procedure_reuses_roll_keep_highest_and_stress_delta(self):
        doc = fitd_resist_document()
        self.assertEqual(procedures.diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "resist")
        self.assertEqual(steps[0], {
            "op": "roll", "as": "die", "count": {"ref": "resource.rating"}, "sides": 6,
            "mode": "sum", "keep": "highest", "keep_n": 1,
        })
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["name"], "kept")
        self.assertEqual(steps[1]["value"], {"read": "die", "reading": "sum"})
        self.assertEqual(steps[2]["name"], "stress_delta")
        self.assertEqual(steps[2]["value"], {
            "calc": "max", "of": [
                {"lit": 0},
                {"calc": "sub", "of": [{"lit": 6}, {"ref": "kept"}]},
            ],
        })
        adjusts = [step for step in steps if step.get("op") == "adjust"]
        self.assertEqual(adjusts[0], {
            "op": "adjust", "resource": "stress", "amount": {"ref": "stress_delta"},
        })
        self.assertEqual(adjusts[1], {
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        })
        success = next(step for step in steps if step.get("name") == "success")
        self.assertEqual(success["value"], {"lit": True, "type": "boolean"})
        rating = next(row for row in doc["resources"] if row["id"] == "rating")
        self.assertEqual(rating["initial"], 2)
        self.assertGreaterEqual(rating["initial"], 1)
        profile = {
            "id": "fitd-resist", "name": "Resistance roll", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "resist"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["keep"], "highest")
        self.assertEqual(stored["steps"][0]["keep_n"], 1)
        self.assertEqual(stored["steps"][0]["count"], {"ref": "resource.rating"})

    def test_a_kept_face_raises_stress_a_six_costs_nothing_and_always_passes(self):
        under = run(
            fitd_resist_document(rating=2, stress=1), "resist", {},
            force={"die": [3, 2]}, actor="ada",
        )
        self.assertEqual(under["outputs"]["kept"], 3)
        self.assertEqual(under["outputs"]["stress_delta"], 3)
        self.assertTrue(under["outputs"]["success"])
        self.assertEqual(under["outputs"]["mark"], 1)
        self.assertEqual(under["outputs"]["stress"], 4)
        self.assertEqual(_kept(under, "rating"), 2)
        self.assertEqual(_kept(under, "stress"), 4)
        self.assertEqual(_kept(under, "mark"), 1)

        free = run(
            fitd_resist_document(rating=2, stress=1), "resist", {},
            force={"die": [6, 1]}, actor="ada",
        )
        self.assertEqual(free["outputs"]["kept"], 6)
        self.assertEqual(free["outputs"]["stress_delta"], 0)
        self.assertTrue(free["outputs"]["success"])
        self.assertEqual(free["outputs"]["mark"], 1)
        self.assertEqual(free["outputs"]["stress"], 1)
        self.assertEqual(_kept(free, "stress"), 1)

        mid = run(
            fitd_resist_document(rating=2, stress=2), "resist", {},
            force={"die": [4, 2]}, actor="ada",
        )
        self.assertEqual(mid["outputs"]["kept"], 4)
        self.assertEqual(mid["outputs"]["stress_delta"], 2)
        self.assertTrue(mid["outputs"]["success"])
        self.assertEqual(mid["outputs"]["stress"], 4)
        self.assertEqual(_kept(mid, "stress"), 4)

        # Stress that would pass the track max clamps at max; trauma stays catalog.
        capped = run(
            fitd_resist_document(rating=1, stress=8), "resist", {},
            force={"die": [1]}, actor="ada",
        )
        self.assertEqual(capped["outputs"]["kept"], 1)
        self.assertEqual(capped["outputs"]["stress_delta"], 5)
        self.assertEqual(capped["outputs"]["stress"], 9)
        self.assertEqual(_kept(capped, "stress"), 9)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "resist")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustFitdResist(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = fitd_resist_document()
        systems.save_profile({
            "id": "fitd-resist", "name": "Resistance roll", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Alley", "ruleset": "fitd-resist",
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

    def test_a_new_campaign_takes_one_seats_stress_and_leaves_the_other(self):
        engine = self._open("fitd-resist-rust")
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
                self.assertEqual(engine._resolve("ada").data["actions"][CHECK_ACTION], ADA_PROWL)
                self.assertEqual(engine._resolve("bo").data["actions"][CHECK_ACTION], BO_PROWL)
                self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
                self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
                self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
                self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)

                # Seed 7's first two d6s are 3 then 2. Highest 3 costs three stress.
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "resist",
                         "target": "ada", "command_id": "resist-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)

                taken = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "resist",
                     "command_id": "resist-cost"},
                    engine,
                )
                self.assertTrue(taken["hit"])
                self.assertEqual(_faces(engine), [3, 2])
                self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS + 3)
                self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
                self.assertEqual(engine._resolve("ada").data["stress"], ADA_STRESS)
                self.assertEqual(engine._resolve("bo").data["stress"], BO_STRESS)
                self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
                self.assertEqual(engine._resolve("bo").data["actions"][CHECK_ACTION], BO_PROWL)

                # The next three are 4, 6, 1. Highest 6 costs nothing for Bo.
                free = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "resist",
                     "command_id": "resist-free"},
                    engine,
                )
                self.assertTrue(free["hit"])
                self.assertEqual(_faces(engine), [3, 2, 4, 6, 1])
                self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
                self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS + 3)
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
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(restored, "ada", "stress"), ADA_STRESS + 3)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "rating"), BO_PROWL)
        self.assertEqual(_current(restored, "bo", "stress"), BO_STRESS)
        self.assertEqual(systems.resolve_runtime("fitd"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("fitd-resist-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([3, 2, 4, 6, 1])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
        taken = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "resist"},
            engine,
        )
        self.assertTrue(taken["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS + 3)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
        free = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "resist"},
            engine,
        )
        self.assertTrue(free["hit"])
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "stress"), BO_STRESS)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "stress"), ADA_STRESS + 3)
        self.assertEqual(_current(engine, "ada", "rating"), ADA_PROWL)
        self.assertEqual(_current(engine, "bo", "rating"), BO_PROWL)
        self.assertEqual(engine._resolve("ada").data["actions"]["Hunt"], ADA_HUNT)
        self.assertEqual(engine._resolve("bo").data["actions"]["Hunt"], BO_HUNT)
        self.assertEqual(systems.resolve_runtime("fitd"), {"kind": "builtin"})
