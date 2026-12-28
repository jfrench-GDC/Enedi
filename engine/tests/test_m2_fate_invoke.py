"""Spend one fate point to add +2 to a 4dF roll.

The catalog decision is recorded here before a procedures campaign plays it.
Four d3 faces lose two each, so 3 reads as +1 and 2 as 0. A tie meets the
target. A missing point spends nothing and does not add +2. The other seat's
points stay put. Fate and Contextbound stay Python builtins.
"""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import fate_invoke_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.procedures import run
from dmcore.provider import Provider, ProviderResponse
from dmcore.scenario import Scenario
from dmcore.serve import App, _request_ctx
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller

# Seed 7's first three 4dF rolls. Each face minus 2 is the Fudge face.
# Ada's Fight is 2 and the target is 4, so the first roll ties only with +2.
# The second roll is taken with no point left, so +2 is not added.
SEED_FACES = (
    (2, 1, 2, 3),
    (1, 1, 3, 1),
    (2, 3, 1, 3),
)
TARGET = 4
ADA_FIGHT = 2
BO_FIGHT = 4
ADA_FATE = 1
BO_FATE = 3
ADA_ASPECT = "Quick"
BO_ASPECT = "Steady"


def _fudge(faces) -> int:
    return sum(int(face) for face in faces) - 8


class _Quiet(Provider):
    name = "fake"

    def chat(self, messages, *, system=None, **kwargs):
        return ProviderResponse(text="")


def _pair():
    return Scenario.from_dict({
        "id": "t", "ruleset": "fate", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "fate_points": ADA_FATE,
             "skills": {"Fight": ADA_FIGHT}, "aspects": [ADA_ASPECT],
             "physical_stress": [1, 2]},
            {"id": "bo", "name": "Bo", "hp": 10, "fate_points": BO_FATE,
             "skills": {"Fight": BO_FIGHT}, "aspects": [BO_ASPECT],
             "physical_stress": [1, 2]},
        ],
    })


class PythonFateInvoke(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def tearDown(self):
        _request_ctx.seat = None
        _request_ctx.gm = False

    def test_fate_and_contextbound_stay_python_builtins(self):
        self.assertEqual(systems.resolve_runtime("fate"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("contextbound"), {"kind": "builtin"})

    def test_a_tie_adds_the_skill_and_plus_two_and_one_point_under_does_not(self):
        scene = _pair()
        engine = Engine(scene.build_campaign("c", pinned_runtime={"kind": "legacy"}))
        engine.roller = FakeRoller([3, 2, 2, 1, 3, 2, 2, 1])
        tied = engine.system_check("ada", "Fight", dc=TARGET, invokes=1)
        self.assertEqual(tied.natural, _fudge([3, 2, 2, 1]))
        self.assertEqual(tied.natural, 0)
        self.assertEqual(tied.modifier, ADA_FIGHT + 2)
        self.assertEqual(tied.total, TARGET)
        self.assertEqual(tied.margin, 0)
        self.assertTrue(tied.success)
        self.assertEqual(tied.level, "tie")
        self.assertEqual(engine.campaign.entities["ada"].data["fate_points"], ADA_FATE)
        self.assertEqual(engine.campaign.entities["bo"].data["fate_points"], BO_FATE)
        self.assertEqual(engine.campaign.entities["bo"].data["skills"]["Fight"], BO_FIGHT)

        missed = engine.system_check("ada", "Fight", dc=TARGET + 1, invokes=1)
        self.assertEqual(missed.total, TARGET)
        self.assertEqual(missed.margin, -1)
        self.assertFalse(missed.success)
        self.assertEqual(engine.campaign.entities["ada"].data["aspects"], [ADA_ASPECT])
        self.assertEqual(engine.campaign.entities["ada"].data["physical_stress"], [1, 2])
        self.assertEqual(engine.campaign.entities["bo"].data["aspects"], [BO_ASPECT])

        bound = Scenario.from_dict({
            "id": "t", "ruleset": "contextbound", "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}],
            "objectives": [{"name": "Try"}],
            "party": [{
                "id": "ada", "name": "Ada", "skills": {"Fight": ADA_FIGHT},
                "fate_points": ADA_FATE, "aspects": [ADA_ASPECT],
            }],
        })
        other = Engine(bound.build_campaign("cb", pinned_runtime={"kind": "legacy"}))
        other.roller = FakeRoller([3, 2, 2, 1])
        same = other.system_check("ada", "Fight", dc=TARGET, invokes=1)
        self.assertEqual(same.total, tied.total)
        self.assertTrue(same.success)
        self.assertEqual(other.campaign.entities["ada"].data["fate_points"], ADA_FATE)

    def test_a_missing_point_spends_nothing_and_does_not_add_plus_two(self):
        scene = _pair()
        campaign = scene.build_campaign("spend", seed=7)
        store = StateStore(":memory:")
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller([2, 2, 2, 2]))
        app = App(scene, engine, store, _Quiet(), token="t", base_campaign="spend", seed=7)
        _request_ctx.seat = "ada"
        _request_ctx.gm = False
        ok, err, payload = app.run_act({
            "type": "check", "ability": "Fight", "purpose": "invoke", "dc": TARGET,
        })
        self.assertTrue(ok, err)
        if payload.get("waiting") == "Waiting for the roll":
            ok, err, payload = app.run_act({"type": "continue_roll"})
            self.assertTrue(ok, err)
        check = payload["last_check"]
        self.assertEqual(check["natural"], 0)
        self.assertEqual(check["total"], TARGET)
        self.assertTrue(check["success"])
        self.assertEqual(engine.campaign.entities["ada"].data["fate_points"], ADA_FATE - 1)
        self.assertEqual(engine.campaign.entities["bo"].data["fate_points"], BO_FATE)
        rolled = len(engine.roller.history)
        self.assertEqual(rolled, 4)

        refused, reason, _ = app.run_act({
            "type": "check", "ability": "Fight", "purpose": "invoke", "dc": TARGET,
        })
        self.assertFalse(refused)
        self.assertIn("fate point", reason)
        self.assertEqual(engine.campaign.entities["ada"].data["fate_points"], 0)
        self.assertEqual(engine.campaign.entities["bo"].data["fate_points"], BO_FATE)
        self.assertEqual(len(engine.roller.history), rolled)
        self.assertEqual(engine.campaign.entities["ada"].data["aspects"], [ADA_ASPECT])
        self.assertEqual(engine.campaign.entities["ada"].data["physical_stress"], [1, 2])
        self.assertEqual(engine.campaign.entities["bo"].data["aspects"], [BO_ASPECT])
        self.assertEqual(engine.campaign.entities["bo"].data["physical_stress"], [1, 2])

    def test_the_procedure_maps_four_d3_faces_and_a_branch_only_adds_plus_two(self):
        doc = fate_invoke_document(target=TARGET, skill=ADA_FIGHT, fate=ADA_FATE)
        self.assertEqual(procedures.diagnose(doc), [])
        invoke = next(row for row in doc["procedures"] if row["id"] == "invoke")
        self.assertEqual(invoke["steps"][0]["op"], "roll")
        self.assertEqual(invoke["steps"][0]["count"], {"lit": 4})
        self.assertEqual(invoke["steps"][0]["sides"], 3)
        self.assertNotIn("instrument", invoke["steps"][0])
        self.assertEqual({step["op"] for step in invoke["steps"]},
                         {"roll", "set", "branch", "compare", "adjust", "commit"})
        spend = next(
            step for step in invoke["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "holding"}
        )
        self.assertNotIn("else", spend)
        self.assertEqual([step["op"] for step in spend["then"]], ["adjust", "set"])
        self.assertEqual(spend["then"][0]["amount"], {"lit": -1})
        self.assertEqual(spend["then"][1]["value"], {"lit": 2})
        self.assertEqual(
            next(step for step in invoke["steps"] if step.get("name") == "bonus")["value"],
            {"lit": 0},
        )
        profile = {
            "id": "fate-invoke", "name": "Fate invoke", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "invoke"
        )
        self.assertEqual(stored["steps"][0]["op"], "roll")
        self.assertEqual(stored["steps"][0]["sides"], 3)

    def test_a_tie_spends_and_a_missing_point_adds_nothing(self):
        held = fate_invoke_document(target=TARGET, skill=ADA_FIGHT, fate=ADA_FATE)
        tied = run(held, "invoke", {}, force={"dice": [2, 2, 2, 2]}, actor="ada")
        self.assertEqual(tied["outputs"]["natural"], 0)
        self.assertEqual(tied["outputs"]["bonus"], 2)
        self.assertEqual(tied["outputs"]["total"], TARGET)
        self.assertTrue(tied["outputs"]["success"])
        self.assertEqual(tied["outputs"]["fate"], 0)
        self.assertEqual(tied["outputs"]["mark"], 1)

        short = run(held, "invoke", {}, force={"dice": [1, 2, 2, 2]}, actor="ada")
        self.assertEqual(short["outputs"]["natural"], -1)
        self.assertEqual(short["outputs"]["bonus"], 2)
        self.assertEqual(short["outputs"]["total"], TARGET - 1)
        self.assertFalse(short["outputs"]["success"])
        self.assertEqual(short["outputs"]["fate"], 0)
        self.assertEqual(short["outputs"]["mark"], 0)

        # The same 0 would tie if +2 were added. It misses, and the point stays.
        empty = fate_invoke_document(target=TARGET, skill=ADA_FIGHT, fate=0)
        missed = run(empty, "invoke", {}, force={"dice": [2, 2, 2, 2]}, actor="ada")
        self.assertEqual(missed["outputs"]["natural"], 0)
        self.assertEqual(missed["outputs"]["bonus"], 0)
        self.assertEqual(missed["outputs"]["total"], ADA_FIGHT)
        self.assertFalse(missed["outputs"]["success"])
        self.assertEqual(missed["outputs"]["fate"], 0)
        self.assertEqual(missed["outputs"]["mark"], 0)

        mapped = run(empty, "invoke", {}, force={"dice": [3, 2, 1, 2]}, actor="ada")
        self.assertEqual(mapped["outputs"]["natural"], _fudge([3, 2, 1, 2]))
        self.assertEqual(mapped["outputs"]["natural"], 0)
        self.assertEqual(mapped["outputs"]["bonus"], 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "invoke")


def _sheet(engine, actor):
    return engine.campaign.entities[actor].data


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustFateInvoke(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = fate_invoke_document(target=TARGET, skill=0, fate=0)
        systems.save_profile({
            "id": "fate-invoke", "name": "Fate invoke", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Crossing", "ruleset": "fate-invoke",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10, "fate_points": ADA_FATE,
                 "skills": {"Fight": ADA_FIGHT}, "aspects": [ADA_ASPECT],
                 "physical_stress": [1, 2]},
                {"id": "bo", "name": "Bo", "hp": 10, "fate_points": BO_FATE,
                 "skills": {"Fight": BO_FIGHT}, "aspects": [BO_ASPECT],
                 "physical_stress": [1, 2]},
            ],
        }
        built = Scenario.from_dict(scene).build_campaign(campaign, seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, scene, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=Roller(seed=7))

    def test_a_new_campaign_spends_one_point_for_plus_two_and_leaves_the_other_seat(self):
        engine = self._open("fate-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "fate"), ADA_FATE)
                self.assertEqual(_current(engine, "bo", "fate"), BO_FATE)
                self.assertEqual(_current(engine, "ada", "fight"), ADA_FIGHT)
                self.assertEqual(_current(engine, "bo", "fight"), BO_FIGHT)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "shown"), 0)
                self.assertEqual(_sheet(engine, "ada")["aspects"], [ADA_ASPECT])
                self.assertEqual(_sheet(engine, "bo")["physical_stress"], [1, 2])

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "invoke",
                         "target": "ada", "command_id": "invoke-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])

                # 2, 1, 2, 3 is fudge 0. Fight 2 and +2 tie the target of 4.
                tied = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "invoke",
                     "command_id": "invoke-tie"},
                    engine,
                )
                self.assertTrue(tied["hit"])
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history],
                    list(SEED_FACES[0]),
                )
                self.assertEqual(_current(engine, "ada", "shown"), TARGET)
                self.assertEqual(_current(engine, "ada", "fate"), 0)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "fight"), ADA_FIGHT)
                self.assertEqual(_current(engine, "bo", "fate"), BO_FATE)
                self.assertEqual(_current(engine, "bo", "fight"), BO_FIGHT)
                self.assertEqual(_current(engine, "bo", "shown"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_sheet(engine, "ada")["fate_points"], ADA_FATE)
                self.assertEqual(_sheet(engine, "bo")["fate_points"], BO_FATE)
                self.assertEqual(_sheet(engine, "ada")["aspects"], [ADA_ASPECT])
                self.assertEqual(_sheet(engine, "bo")["aspects"], [BO_ASPECT])
                self.assertEqual(_sheet(engine, "ada")["physical_stress"], [1, 2])

                # 1, 1, 3, 1 is fudge -2. No point remains, so the total is 0, not 2.
                bare = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "invoke",
                     "command_id": "invoke-bare"},
                    engine,
                )
                self.assertFalse(bare["hit"])
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history[4:8]],
                    list(SEED_FACES[1]),
                )
                self.assertEqual(_current(engine, "ada", "shown"), 0)
                self.assertEqual(_current(engine, "ada", "fate"), 0)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "fate"), BO_FATE)
                self.assertEqual(_current(engine, "bo", "shown"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_sheet(engine, "bo")["skills"]["Fight"], BO_FIGHT)

                # 2, 3, 1, 3 is fudge 1. Bo's Fight is 4, so +2 makes 7. Ada stays at 0.
                spent = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "invoke",
                     "command_id": "invoke-bo"},
                    engine,
                )
                self.assertTrue(spent["hit"])
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history[8:]],
                    list(SEED_FACES[2]),
                )
                self.assertEqual(_current(engine, "bo", "shown"), _fudge(SEED_FACES[2]) + BO_FIGHT + 2)
                self.assertEqual(_current(engine, "bo", "shown"), 7)
                self.assertEqual(_current(engine, "bo", "fate"), BO_FATE - 1)
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "fight"), BO_FIGHT)
                self.assertEqual(_current(engine, "ada", "fate"), 0)
                self.assertEqual(_current(engine, "ada", "shown"), 0)
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                self.assertEqual(_current(engine, "ada", "fight"), ADA_FIGHT)
                self.assertEqual(_sheet(engine, "ada")["fate_points"], ADA_FATE)
                self.assertEqual(_sheet(engine, "bo")["fate_points"], BO_FATE)
                self.assertEqual(_sheet(engine, "ada")["physical_stress"], [1, 2])
                self.assertEqual(_sheet(engine, "bo")["physical_stress"], [1, 2])

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "fate"), 0)
        self.assertEqual(_current(restored, "ada", "shown"), 0)
        self.assertEqual(_current(restored, "ada", "mark"), 1)
        self.assertEqual(_current(restored, "ada", "fight"), ADA_FIGHT)
        self.assertEqual(_current(restored, "bo", "fate"), BO_FATE - 1)
        self.assertEqual(_current(restored, "bo", "shown"), 7)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "fight"), BO_FIGHT)
        self.assertEqual(_sheet(restored, "ada")["aspects"], [ADA_ASPECT])
        self.assertEqual(_sheet(restored, "bo")["aspects"], [BO_ASPECT])
        self.assertEqual(_sheet(restored, "ada")["fate_points"], ADA_FATE)
        self.assertEqual(_sheet(restored, "bo")["fate_points"], BO_FATE)
        self.assertEqual(systems.resolve_runtime("fate"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("contextbound"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("fate-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "fate"), ADA_FATE)
        self.assertEqual(_current(engine, "bo", "fate"), BO_FATE)
        tied = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "invoke"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "shown"), TARGET)
        self.assertEqual(_current(engine, "ada", "fate"), 0)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "fate"), BO_FATE)
        self.assertEqual(_current(engine, "bo", "shown"), 0)
        bare = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "invoke"},
            engine,
        )
        self.assertFalse(bare["hit"])
        self.assertEqual(_current(engine, "ada", "shown"), ADA_FIGHT)
        self.assertEqual(_current(engine, "ada", "fate"), 0)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "fate"), BO_FATE)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        spent = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "invoke"},
            engine,
        )
        self.assertFalse(spent["hit"])
        self.assertEqual(_current(engine, "bo", "shown"), _fudge([1, 1, 1, 1]) + BO_FIGHT + 2)
        self.assertEqual(_current(engine, "bo", "fate"), BO_FATE - 1)
        self.assertEqual(_current(engine, "ada", "fate"), 0)
        self.assertEqual(_current(engine, "ada", "shown"), ADA_FIGHT)
        self.assertEqual(_sheet(engine, "ada")["fate_points"], ADA_FATE)
        self.assertEqual(_sheet(engine, "bo")["fate_points"], BO_FATE)
        self.assertEqual(_sheet(engine, "ada")["aspects"], [ADA_ASPECT])
        self.assertEqual(_sheet(engine, "bo")["physical_stress"], [1, 2])
        self.assertEqual(systems.resolve_runtime("fate"), {"kind": "builtin"})
        self.assertEqual(systems.resolve_runtime("contextbound"), {"kind": "builtin"})
