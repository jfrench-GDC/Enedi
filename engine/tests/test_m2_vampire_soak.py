"""Soak a d10 pool and raise soaked by net successes on a Vampire seat.

The catalog overlay decision is recorded here before a procedures campaign
plays it. Each face at or over the difficulty is a success. Ones cancel one
success each. Net successes raise personal soaked by that count. Zero net
(miss or botch) leaves soaked at zero. Exploding tens, willpower, initiative,
health penalties, and Hunger dice stay on the catalog overlay. Vampire:
The Masquerade stays an authored storyteller overlay, not a procedures
builtin. World of Darkness stays authored the same way.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.blank_play import NATIVE_STILL, vampire_soak_document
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

# Faces with no successes and no ones miss. Ones with nothing left botch.
# Two successes with no ones soak by two. One success after a cancel soaks by one.
MISS = [2, 3, 4, 5, 2]
BOTCH = [1, 1, 2, 3, 4]
HIT = [6, 7, 2, 3, 4]
CANCEL_HIT = [1, 6, 7, 2, 3]
FULL_CANCEL = [1, 1, 6, 2, 3]
DIFFICULTY = 6
# Seed 7's first 5d10 is 6,3,7,1,2 — at difficulty 7 that is a botch.
# The next five are 9,2,6,10,1 — one net success after the cancel.
SEATED_DIFFICULTY = 7
ADA_STA = 3
BO_STA = 2
ADA_ATHLETICS = 2
BO_ATHLETICS = 3


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "attributes": {"Dexterity": 2, "Stamina": ADA_STA, "Wits": 2},
            "skills": {"Athletics": ADA_ATHLETICS, "Brawl": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 9, "max_hp": 9,
            "attributes": {"Dexterity": 1, "Stamina": BO_STA, "Wits": 1},
            "skills": {"Athletics": BO_ATHLETICS, "Brawl": 0},
        },
    ]


def _catalog_engine(faces):
    scene = Scenario.from_dict({
        "id": "t", "ruleset": "vampire-masquerade", "starting_location": "room",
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
        "attributes": copy.deepcopy(data.get("attributes")),
        "skills": copy.deepcopy(data.get("skills")),
        "conditions": list(data.get("conditions") or []),
        "health_marked": data.get("health_marked"),
    }


def _kept(result, resource, actor="ada"):
    import json
    return result["values"][json.dumps([actor, resource])]


def _faces(engine):
    return [roll.dice[0] for roll in engine.roller.history]


class PythonVampireSoak(unittest.TestCase):
    """The catalog overlay decision, recorded before the procedures route plays it."""

    def test_vampire_masquerade_stays_an_authored_storyteller_overlay(self):
        runtime = systems.resolve_runtime("vampire-masquerade")
        self.assertEqual(runtime["kind"], "authored")
        self.assertEqual(runtime["family"], "storyteller")
        self.assertEqual(runtime["sheet"], "storyteller")
        self.assertNotEqual(runtime["kind"], "builtin")
        self.assertNotEqual(runtime["kind"], "procedures")
        wod = systems.resolve_runtime("world-of-darkness")
        self.assertEqual(wod["kind"], "authored")
        self.assertEqual(wod["family"], "storyteller")
        self.assertEqual(wod["sheet"], "storyteller")
        self.assertIn(
            "catalog vampire-masquerade resolves as an authored storyteller overlay",
            NATIVE_STILL,
        )
        self.assertIn(
            "catalog world-of-darkness resolves as an authored storyteller overlay",
            NATIVE_STILL,
        )
        self.assertIn(
            "engines.storyteller.soak still grades a soak pool on a vampire catalog campaign",
            NATIVE_STILL,
        )
        self.assertIn(
            "Engine.system_check still grades a classic d10 pool from a vampire catalog campaign",
            NATIVE_STILL,
        )
        self.assertIn(
            "Hunger dice stay out of scope on the vampire-masquerade overlay",
            NATIVE_STILL,
        )
        # Storyteller soak stays seated separately; do not shrink that path.
        self.assertEqual(systems.resolve_runtime("storyteller"), {"kind": "builtin"})
        self.assertIn(
            "exploding tens are seated separately",
            NATIVE_STILL,
        )
        self.assertIn(
            "live recursive explode dice for builtin campaigns stay on the Storyteller catalog",
            NATIVE_STILL,
        )
        self.assertIn(
            "initiative and health penalties stay on the Storyteller catalog",
            NATIVE_STILL,
        )

    def test_catalog_soak_and_system_check_still_work_on_vampire(self):
        engine = _catalog_engine(MISS + HIT)
        ada = _sheet(engine, "ada")
        bo = _sheet(engine, "bo")
        events = len(engine.campaign.event_log)

        missed = engines.storyteller.soak(MISS, difficulty=DIFFICULTY)
        self.assertFalse(missed.success)
        self.assertEqual(missed.level, "fail")
        self.assertEqual(missed.total, 0)
        self.assertEqual(missed.detail["ones"], 0)

        soaked = engines.storyteller.soak(HIT, difficulty=DIFFICULTY)
        self.assertTrue(soaked.success)
        self.assertEqual(soaked.total, 2)
        self.assertEqual(soaked.detail["ones"], 0)

        cancelled = engines.storyteller.soak(CANCEL_HIT, difficulty=DIFFICULTY)
        self.assertTrue(cancelled.success)
        self.assertEqual(cancelled.total, 1)
        self.assertEqual(cancelled.detail["ones"], 1)

        botched = engines.storyteller.soak(BOTCH, difficulty=DIFFICULTY)
        self.assertFalse(botched.success)
        self.assertEqual(botched.level, "botch")
        self.assertEqual(botched.total, 0)

        full = engines.storyteller.soak(FULL_CANCEL, difficulty=DIFFICULTY)
        self.assertFalse(full.success)
        self.assertEqual(full.level, "botch")
        self.assertEqual(full.total, 0)

        check = engine.system_check("ada", "Stamina+Athletics", dc=DIFFICULTY)
        self.assertEqual(check.detail["dice"], MISS)
        self.assertFalse(check.success)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        hit_check = engine.system_check("ada", "Stamina+Athletics", dc=DIFFICULTY)
        self.assertEqual(hit_check.detail["dice"], HIT)
        self.assertTrue(hit_check.success)
        self.assertEqual(hit_check.total, 2)
        self.assertEqual(_sheet(engine, "ada"), ada)
        self.assertEqual(_sheet(engine, "bo"), bo)
        self.assertEqual(len(engine.campaign.event_log), events)
        self.assertEqual(
            engine._resolve("ada").data["attributes"]["Stamina"], ADA_STA,
        )
        self.assertEqual(
            engine._resolve("bo").data["attributes"]["Stamina"], BO_STA,
        )
        will = engines.storyteller.willpower_success(0, spent=1)
        self.assertTrue(will.success)
        self.assertEqual(will.total, 1)
        exploded = engines.storyteller.roll([10, 8, 9], difficulty=8, again=10)
        self.assertEqual(exploded.total, 3)
        self.assertEqual(engines.storyteller.health_penalty(2), -1)
        runtime = systems.resolve_runtime("vampire-masquerade")
        self.assertEqual(runtime["kind"], "authored")
        self.assertNotEqual(runtime["kind"], "procedures")

    def test_the_procedure_raises_soaked_by_net_successes(self):
        doc = vampire_soak_document(difficulty=DIFFICULTY, dice=5)
        self.assertEqual(doc["revision"], "m2-vampire-soak")
        self.assertEqual(procedures.diagnose(doc), [])
        pool = next(row for row in doc["procedures"] if row["id"] == "soak")
        roll = pool["steps"][0]
        self.assertEqual(roll, {
            "op": "roll", "as": "die", "count": {"lit": 5}, "sides": 10,
            "mode": "successes", "success_at": {"ref": "value.difficulty"},
            "cancel_ones": True,
        })
        self.assertNotIn("instrument", roll)
        self.assertEqual(pool["steps"][1]["value"], {
            "read": "die", "reading": "successes",
        })
        grant = next(
            step for step in pool["steps"]
            if step["op"] == "branch" and step["when"] == {"ref": "success"}
        )
        self.assertEqual(grant["then"], [{
            "op": "adjust", "resource": "soaked", "amount": {"ref": "successes"},
        }])
        self.assertFalse(grant.get("else"))
        profile = {
            "id": "vampire-soak", "name": "Vampire soak", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        stored = next(
            row for row in host["plan"]["document"]["procedures"]
            if row["id"] == "soak"
        )
        self.assertEqual(stored["steps"][0]["mode"], "successes")
        self.assertTrue(stored["steps"][0]["cancel_ones"])
        self.assertEqual(stored["steps"][0]["count"], {"lit": 5})
        self.assertNotIn("instrument", stored["steps"][0])

        missed = run(doc, "soak", {}, force={"die": MISS}, actor="ada")
        self.assertFalse(missed["outputs"]["success"])
        self.assertFalse(missed["outputs"]["botch"])
        self.assertEqual(missed["outputs"]["successes"], 0)
        self.assertEqual(missed["outputs"]["ones"], 0)
        self.assertEqual(missed["outputs"]["soaked"], 0)
        self.assertEqual(_kept(missed, "hp"), 10)
        self.assertEqual(_kept(missed, "soaked"), 0)

        botched = run(doc, "soak", {}, force={"die": BOTCH}, actor="ada")
        self.assertFalse(botched["outputs"]["success"])
        self.assertTrue(botched["outputs"]["botch"])
        self.assertEqual(botched["outputs"]["successes"], 0)
        self.assertEqual(botched["outputs"]["ones"], 2)
        self.assertEqual(botched["outputs"]["soaked"], 0)
        self.assertEqual(_kept(botched, "soaked"), 0)

        made = run(doc, "soak", {}, force={"die": HIT}, actor="ada")
        self.assertTrue(made["outputs"]["success"])
        self.assertFalse(made["outputs"]["botch"])
        self.assertEqual(made["outputs"]["successes"], 2)
        self.assertEqual(made["outputs"]["ones"], 0)
        self.assertEqual(made["outputs"]["soaked"], 2)
        self.assertEqual(_kept(made, "hp"), 10)
        self.assertEqual(_kept(made, "soaked"), 2)

        cancelled = run(doc, "soak", {}, force={"die": CANCEL_HIT}, actor="ada")
        self.assertTrue(cancelled["outputs"]["success"])
        self.assertEqual(cancelled["outputs"]["successes"], 1)
        self.assertEqual(cancelled["outputs"]["ones"], 1)
        self.assertEqual(cancelled["outputs"]["soaked"], 1)

        full = run(doc, "soak", {}, force={"die": FULL_CANCEL}, actor="ada")
        self.assertFalse(full["outputs"]["success"])
        self.assertTrue(full["outputs"]["botch"])
        self.assertEqual(full["outputs"]["successes"], 0)
        self.assertEqual(full["outputs"]["ones"], 2)
        self.assertEqual(full["outputs"]["soaked"], 0)


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "soak")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustVampireSoak(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        # Keep the catalog overlay visible under the patched rulesets dir so
        # resolve_runtime("vampire-masquerade") still reads authored storyteller.
        catalog = Path(__file__).resolve().parents[1] / "rulesets" / "vampire-masquerade.json"
        root.joinpath("vampire-masquerade.json").write_text(
            catalog.read_text(encoding="utf-8"), encoding="utf-8",
        )
        wod = Path(__file__).resolve().parents[1] / "rulesets" / "world-of-darkness.json"
        if wod.is_file():
            root.joinpath("world-of-darkness.json").write_text(
                wod.read_text(encoding="utf-8"), encoding="utf-8",
            )
        overlay = patch.object(systems, "OVERLAY_DIR", root)
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, *, difficulty=SEATED_DIFFICULTY):
        doc = vampire_soak_document(difficulty=difficulty, dice=5)
        systems.save_profile({
            "id": "vampire-soak", "name": "Vampire soak", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Alley", "ruleset": "vampire-soak",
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

    def test_a_new_campaign_soaks_one_seat_and_leaves_the_other(self):
        engine = self._open("vampire-soak-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertEqual(offer["target"], "self")
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "soaked"), 0)
                self.assertEqual(_current(engine, "bo", "soaked"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 9)

                # Seed 7: 6,3,7,1,2 botches at difficulty 7. 9,2,6,10,1 nets one.
                engine.roller = Roller(seed=7)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "soak",
                         "target": "ada", "command_id": "soak-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(engine.roller.history, [])
                self.assertEqual(_current(engine, "ada", "soaked"), 0)
                self.assertEqual(_current(engine, "bo", "soaked"), 0)

                missed = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "soak",
                     "command_id": "soak-miss"},
                    engine,
                )
                self.assertFalse(missed["hit"])
                self.assertEqual(missed["roll"], 19)
                self.assertEqual(_faces(engine), [6, 3, 7, 1, 2])
                self.assertEqual(_current(engine, "ada", "soaked"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(_current(engine, "bo", "soaked"), 0)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(
                    engine._resolve("ada").data["attributes"]["Stamina"], ADA_STA,
                )
                self.assertEqual(
                    engine._resolve("bo").data["attributes"]["Stamina"], BO_STA,
                )
                self.assertEqual(engine._resolve("bo").hp, 9)

                made = execute_action(
                    {"type": "kernel_action", "actor": "bo", "action": "soak",
                     "command_id": "soak-hit"},
                    engine,
                )
                self.assertTrue(made["hit"])
                self.assertEqual(made["roll"], 28)
                self.assertEqual(_faces(engine), [6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
                self.assertEqual(_current(engine, "bo", "soaked"), 1)
                self.assertEqual(_current(engine, "bo", "hp"), 10)
                self.assertEqual(_current(engine, "ada", "soaked"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                self.assertEqual(engine._resolve("ada").hp, 10)
                self.assertEqual(engine._resolve("bo").hp, 9)
                self.assertEqual(
                    engine._resolve("bo").data["attributes"]["Stamina"], BO_STA,
                )
                self.assertEqual(
                    engine._resolve("ada").data["attributes"]["Stamina"], ADA_STA,
                )

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=roller_from_campaign(self.store.load_campaign(engine.campaign.id)),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_current(restored, "ada", "soaked"), 0)
        self.assertEqual(_current(restored, "bo", "soaked"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
        runtime = systems.resolve_runtime("vampire-masquerade")
        self.assertEqual(runtime["kind"], "authored")
        self.assertEqual(runtime["family"], "storyteller")
        self.assertNotEqual(runtime["kind"], "procedures")
        self.assertEqual(systems.resolve_runtime("storyteller"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("vampire-soak-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller([6, 3, 7, 1, 2, 9, 2, 6, 10, 1])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        missed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "soak"},
            engine,
        )
        self.assertFalse(missed["hit"])
        self.assertEqual(missed["roll"], 19)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "soaked"), 0)
        self.assertEqual(_current(engine, "bo", "soaked"), 0)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        made = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "soak"},
            engine,
        )
        self.assertTrue(made["hit"])
        self.assertEqual(made["roll"], 28)
        self.assertEqual(_current(engine, "bo", "soaked"), 1)
        self.assertEqual(_current(engine, "ada", "soaked"), 0)
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(engine._resolve("bo").hp, 9)
        self.assertEqual(
            engine._resolve("ada").data["attributes"]["Stamina"], ADA_STA,
        )
        self.assertEqual(
            engine._resolve("bo").data["attributes"]["Stamina"], BO_STA,
        )
        runtime = systems.resolve_runtime("vampire-masquerade")
        self.assertEqual(runtime["kind"], "authored")
        self.assertNotEqual(runtime["kind"], "procedures")
        self.assertEqual(
            systems.resolve_runtime("world-of-darkness")["kind"],
            "authored",
        )
