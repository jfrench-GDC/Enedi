"""Roll 1d6, add this seat's retrieve bonus, and meet the opacity.

The catalog overlay decision is recorded here before a procedures campaign
plays it. d6 + bonus ≥ opacity succeeds. Margin ≥ 3 is style on the catalog.
A seated miss leaves the mark and hit points alone. The other seat's bonus is
not read. Frame digest, recount_drift, consensus_sealed, win_predicate, and
quorum_move (including frame sealing) stay on the declarative relay-compact
overlay. Relay Compact stays declarative quorum_v1, not a procedures builtin.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, kernels, procedures, systems
from dmcore.blank_play import NATIVE_STILL, relay_retrieve_document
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

# Seed 7's first two d6s are 3 then 2. Ada's composer bonus 0 misses 4.
# Bo's scout bonus 2 ties at 4.
OPACITY = 4
ADA_BONUS = 0
BO_BONUS = 2
ADA_ROLE = "composer"
BO_ROLE = "scout"
ATTENTION = 5


def _party(*, ada_role=ADA_ROLE, bo_role=BO_ROLE, attention=ATTENTION):
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "role": ada_role, "attention": attention, "refresh_attention": attention,
            "abilities": {"STR": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "max_hp": 11,
            "role": bo_role, "attention": attention, "refresh_attention": attention,
            "abilities": {"STR": 2},
        },
    ]


def _catalog_engine(faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "relay-compact", "starting_location": "room",
        "locations": [{"id": "room", "name": "Room"}],
        "objectives": [{"name": "Try"}],
        "party": _party(),
        "facts": [{"id": "relay.status", "text": "Relay online"}],
        "quorum": {
            "ticks": 6, "opacity": OPACITY, "max_drift": 9,
            "cache": [
                {"id": "arrival.vector", "text": "Bearing 041"},
                {"id": "hold.tone", "text": "Hold tone clear"},
            ],
        },
    })
    engine = Engine(scene.build_campaign("c"))
    engine.roller = FakeRoller(faces)
    return engine


def _sheet(engine, actor):
    entity = engine._resolve(actor)
    data = entity.data
    return {
        "hp": entity.hp,
        "role": data.get("role"),
        "attention": data.get("attention"),
        "modifiers": copy.deepcopy(data.get("modifiers")),
        "conditions": list(data.get("conditions") or []),
        "inventory": list(entity.inventory),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


class PythonRelayRetrieve(unittest.TestCase):
    """The catalog overlay decision, recorded before the procedures route plays it."""

    def test_relay_compact_stays_declarative_quorum_v1(self):
        runtime = systems.resolve_runtime("relay-compact")
        self.assertEqual(runtime["kind"], "declarative")
        self.assertEqual(runtime["spec"]["host"], kernels.PROTOCOL_HOST)
        self.assertEqual(runtime["spec"]["protocol"]["id"], "quorum_v1")
        self.assertNotEqual(runtime["kind"], "builtin")
        self.assertNotEqual(runtime["kind"], "procedures")
        self.assertIn(
            "catalog relay-compact resolves as a declarative quorum_v1 overlay",
            NATIVE_STILL,
        )
        self.assertIn(
            "Engine.quorum_move still retrieves against opacity from the catalog",
            NATIVE_STILL,
        )

    def test_a_tie_retrieves_and_style_is_a_catalog_label(self):
        engine = _catalog_engine([3, 2, 6])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)
        cache_before = list(engine._quorum_state()["cache"])
        ledger_before = len(engine._quorum_state()["ledger"])

        missed = engine.quorum_move("ada", "retrieve")
        check = missed["check"]
        self.assertEqual(check["natural"], 3)
        self.assertEqual(check["modifier"], ADA_BONUS)
        self.assertEqual(check["total"], 3)
        self.assertEqual(check["margin"], -1)
        self.assertEqual(check["level"], "fail")
        self.assertFalse(check["success"])
        self.assertEqual(missed.get("note"), "retrieve failed — cache undisturbed")
        self.assertEqual(engine._quorum_state()["cache"], cache_before)
        ada_after = _sheet(engine, "ada")
        self.assertEqual(ada_after["role"], ada["role"])
        self.assertEqual(ada_after["hp"], ada["hp"])
        self.assertEqual(ada_after["attention"], ada["attention"] - 2)
        self.assertEqual(_sheet(engine, "bo"), bo)

        made = engine.quorum_move("bo", "retrieve")
        check = made["check"]
        self.assertEqual(check["natural"], 2)
        self.assertEqual(check["modifier"], BO_BONUS)
        self.assertEqual(check["total"], OPACITY)
        self.assertEqual(check["margin"], 0)
        self.assertEqual(check["level"], "success")
        self.assertTrue(check["success"])
        self.assertEqual(made["fact"]["id"], "arrival.vector")
        self.assertEqual(len(engine._quorum_state()["ledger"]), ledger_before + 1)
        self.assertEqual(
            [row["id"] for row in engine._quorum_state()["cache"]],
            ["hold.tone"],
        )
        bo_after = _sheet(engine, "bo")
        self.assertEqual(bo_after["role"], bo["role"])
        self.assertEqual(bo_after["hp"], bo["hp"])
        self.assertEqual(bo_after["attention"], bo["attention"] - 2)
        self.assertGreater(len(engine.campaign.event_log), events)

        style = engines.quorum.retrieve(6, 3, bonus=0)
        self.assertTrue(style.success)
        self.assertEqual(style.level, "style")
        self.assertEqual(style.margin, 3)
        scout = engines.quorum.retrieve(2, 4, bonus=2)
        self.assertTrue(scout.success)
        self.assertEqual(scout.total, 4)
        self.assertEqual(scout.modifier, 2)

        # Frame sealing and the rest of the protocol stay on the catalog overlay.
        digest = engines.quorum.frame_digest([
            {"id": "w1", "text": "Carrier holds", "cites": ["a"], "gap": False},
        ])
        self.assertTrue(isinstance(digest, str) and digest)
        self.assertEqual(
            engines.quorum.recount_drift([{"cites": [], "gap": False}]),
            1,
        )
        self.assertFalse(engines.quorum.consensus_sealed({}, ["ada", "bo"], digest))
        self.assertFalse(engines.quorum.win_predicate({}, ["ada", "bo"]))
        self.assertEqual(
            systems.resolve_runtime("relay-compact")["kind"],
            "declarative",
        )

    def test_the_acting_bonus_is_read_and_the_other_seat_is_not(self):
        engine = _catalog_engine([3])
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        missed = engine.quorum_move("ada", "retrieve")
        check = missed["check"]
        self.assertEqual(check["natural"], 3)
        self.assertEqual(check["modifier"], ADA_BONUS)
        self.assertEqual(check["total"], 3)
        self.assertFalse(check["success"])
        ada_after = _sheet(engine, "ada")
        self.assertEqual(ada_after["role"], ada["role"])
        self.assertEqual(ada_after["hp"], ada["hp"])
        self.assertEqual(ada_after["attention"], ada["attention"] - 2)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)
        self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)

    def test_the_procedure_reuses_roll_sum_compare_and_a_success_branch(self):
        doc = relay_retrieve_document(opacity=OPACITY)
        self.assertEqual(doc["revision"], "m2-relay-retrieve")
        self.assertEqual(procedures.diagnose(doc), [])
        steps = next(row["steps"] for row in doc["procedures"] if row["id"] == "retrieve")
        self.assertEqual(steps[0], {
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum",
        })
        self.assertEqual(steps[1]["op"], "set")
        self.assertEqual(steps[1]["name"], "total")
        self.assertEqual(steps[1]["value"]["of"][0], {"read": "die", "reading": "sum"})
        self.assertEqual(steps[1]["value"]["of"][1], {"ref": "resource.bonus"})
        self.assertEqual(steps[2]["op"], "compare")
        self.assertEqual(steps[2]["right"], {"ref": "value.opacity"})
        grant = next(
            step for step in steps
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "mark", "amount": {"lit": 1},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "relay-retrieve", "name": "Retrieve", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "retrieve"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["sides"], 6)
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.bonus"})
        self.assertEqual(stored["steps"][2]["right"], {"ref": "value.opacity"})

    def test_a_miss_leaves_the_mark_and_a_tie_marks(self):
        under = run(
            relay_retrieve_document(opacity=4, bonus=0), "retrieve", {},
            force={"die": [3]}, actor="ada",
        )
        self.assertEqual(under["outputs"]["total"], 3)
        self.assertFalse(under["outputs"]["success"])
        self.assertEqual(under["outputs"]["mark"], 0)
        self.assertEqual(_kept(under, "bonus"), 0)
        self.assertEqual(_kept(under, "hp"), 10)
        self.assertEqual(_kept(under, "mark"), 0)

        met = run(
            relay_retrieve_document(opacity=4, bonus=2), "retrieve", {},
            force={"die": [2]}, actor="ada",
        )
        self.assertEqual(met["outputs"]["total"], 4)
        self.assertTrue(met["outputs"]["success"])
        self.assertEqual(met["outputs"]["mark"], 1)
        self.assertEqual(_kept(met, "bonus"), 2)
        self.assertEqual(_kept(met, "hp"), 10)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "retrieve")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustRelayRetrieve(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        # Keep the catalog overlay visible under the patched rulesets dir so
        # resolve_runtime("relay-compact") still reads declarative quorum_v1.
        catalog = Path(__file__).resolve().parents[1] / "rulesets" / "relay-compact.json"
        root.joinpath("relay-compact.json").write_text(
            catalog.read_text(encoding="utf-8"), encoding="utf-8",
        )
        overlay = patch.object(systems, "OVERLAY_DIR", root)
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, opacity=OPACITY):
        doc = relay_retrieve_document(opacity=opacity)
        systems.save_profile({
            "id": "relay-retrieve", "name": "Retrieve", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Beacon", "ruleset": "relay-retrieve",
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

    def test_the_compiler_adds_the_bonus_after_the_die(self):
        doc = relay_retrieve_document()
        self.assertEqual(doc["revision"], "m2-relay-retrieve")
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "relay-retrieve", "name": "Retrieve", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "retrieve"
        )
        self.assertEqual(steps[0]["op"], "sum")
        self.assertEqual(steps[1]["right"], {"read": "actor.resource.bonus"})
        self.assertEqual(steps[2]["right"], {"read": "settings.value.opacity"})
        self.assertEqual(steps[3]["op"], "pass")
        self.assertEqual(steps[4]["pass"], [{
            "op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1},
        }])
        self.assertEqual(steps[4]["fail"], [])
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "retrieve"
        )
        self.assertEqual(stored["steps"][0]["mode"], "sum")
        self.assertEqual(stored["steps"][0]["sides"], 6)
        self.assertEqual(stored["steps"][1]["value"]["of"][1], {"ref": "resource.bonus"})

    def test_a_new_campaign_uses_one_seats_bonus_and_leaves_the_other(self):
        engine = self._open("relay-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "bonus"), ADA_BONUS)
                self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
                self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)

                # Seed 7's first two d6s are 3 then 2.
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "retrieve",
                         "target": "ada", "command_id": "retrieve-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "retrieve",
                     "command_id": "retrieve-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(missed["roll"], 3)
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history],
                    [3],
                )
                self.assertEqual(_current(engine, "ada", "bonus"), ADA_BONUS)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 11)
                self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
                self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)

                tied = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "retrieve",
                     "command_id": "retrieve-tie"},
                    engine,
                )
                self.assertTrue(tied["hit"])
                self.assertEqual(tied["roll"], 2)
                self.assertEqual(
                    [roll.dice[0] for roll in engine.roller.history],
                    [3, 2],
                )
                self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)
                self.assertEqual(_current(engine, "bo", "mark"), 1)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "bonus"), ADA_BONUS)
                self.assertEqual(_current(engine, "ada", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)
                self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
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
        self.assertEqual(_current(restored, "ada", "bonus"), ADA_BONUS)
        self.assertEqual(_current(restored, "bo", "mark"), 1)
        self.assertEqual(_current(restored, "bo", "bonus"), BO_BONUS)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
        runtime = systems.resolve_runtime("relay-compact")
        self.assertEqual(runtime["kind"], "declarative")
        self.assertEqual(runtime["spec"]["host"], kernels.PROTOCOL_HOST)

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("relay-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([3, 2])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "bonus"), ADA_BONUS)
        self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "retrieve"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 3)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        tied = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "retrieve"},
            engine,
        )
        self.assertTrue(tied["hit"])
        self.assertEqual(tied["roll"], 2)
        self.assertEqual(_current(engine, "bo", "mark"), 1)
        self.assertEqual(_current(engine, "ada", "mark"), 0)
        self.assertEqual(_current(engine, "bo", "bonus"), BO_BONUS)
        self.assertEqual(_current(engine, "ada", "bonus"), ADA_BONUS)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("ada").data["role"], ADA_ROLE)
        self.assertEqual(engine._resolve("bo").data["role"], BO_ROLE)
        runtime = systems.resolve_runtime("relay-compact")
        self.assertEqual(runtime["kind"], "declarative")
        self.assertNotEqual(runtime["kind"], "procedures")
