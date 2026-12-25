"""Seat wave 3 combat, supplies, injury, recovery, and progression on Rust.

Each family records the catalog decision, then plays the authored procedure
with Python evaluation disabled. A new catalog campaign pins that overlay
beside its check program. A refused action leaves state unchanged. An
unpinned played save stays on Python.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, procedures, systems
from dmcore.contract import compile_profile
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore
from dmcore.wave3_play import (
    d20_wave3_document,
    fifth_wave3_document,
    fourth_wave3_document,
    gurps_wave3_document,
    icrpg_wave3_document,
    ore_wave3_document,
    osr_wave3_document,
    tiny_wave3_document,
)

from tests._util import FakeRoller

FAMILIES = ("d20", "fifth", "fourth", "osr", "tiny", "icrpg", "gurps", "ore")


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    wanted = {resource, f"actor.{resource}"}
    return next(row["current"] for row in rows if row["id"] in wanted)


def _offer(engine, actor, action):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


def _play(engine, actor, action, command_id, target=None):
    command = {
        "type": "kernel_action", "actor": actor, "action": action,
        "command_id": command_id,
    }
    if target is not None:
        command["target"] = target
    return execute_action(command, engine)


class CatalogWave3(unittest.TestCase):
    def test_wave3_families_stay_python_builtins(self):
        for name in FAMILIES:
            with self.subTest(name=name):
                self.assertEqual(systems.resolve_runtime(name), {"kind": "builtin"})

    def test_new_catalog_campaigns_pin_the_wave3_overlay(self):
        for name in FAMILIES:
            with self.subTest(name=name):
                scene = {
                    "id": f"{name}-pin", "title": "Hall", "ruleset": name,
                    "starting_location": "hall",
                    "locations": [{"id": "hall", "name": "Hall"}],
                    "party": [{"id": "ada", "name": "Ada", "hp": 10}],
                }
                built = Scenario.from_dict(scene).build_campaign(f"{name}-pin")
                self.assertEqual(built.runtime["kind"], "checks")
                self.assertEqual(
                    built.runtime["procedures"]["revision"], f"m2-{name}-wave3",
                )
                old = Scenario.from_dict(scene).build_campaign(
                    f"{name}-old", pinned_runtime={"kind": "legacy"},
                )
                self.assertIsNone(old.runtime)

    def test_catalog_records_combat_supplies_injury_recovery_and_progression(self):
        self.assertTrue(engines.d20sys.save(11, 4, 15).success)
        self.assertFalse(engines.d20sys.attack(1, 9, 10).success)
        self.assertTrue(engines.d20sys.take20(0, 20).success)
        self.assertEqual(engines.d20sys.initiative(11, 4).total, 15)
        self.assertEqual(engines.d20sys.hit_points(-1).level, "dying")
        self.assertTrue(engines.d20sys.confirm(11, 4, 15).success)
        self.assertEqual(engines.d20sys.damage(4, modifier=2, multiply=2).total, 10)
        self.assertTrue(engines.d20sys.opportunity(leaving_threatened=True).success)
        self.assertEqual(engines.d20sys.hit_points(0).level, "disabled")

        self.assertTrue(engines.fifth.attack(11, 4, 15).success)
        self.assertTrue(engines.fifth.death_save(11).success)
        self.assertFalse(engines.fifth.death_save(5).success)
        self.assertEqual(engines.fifth.concentration(11, 4, 12).difficulty, 10)
        self.assertEqual(engines.fifth.damage(4, modifier=2).total, 6)

        self.assertTrue(engines.fourth.attack(11, 4, 15).success)
        self.assertEqual(engines.fourth.spend_surge(4, 10, 1).detail["healed"], 2)
        self.assertTrue(engines.fourth.bloodied(5, 10))
        self.assertEqual(engines.fourth.skill_challenge(2, 0, need=2).level, "complete")
        self.assertEqual(engines.fourth.degree(10), "critical")
        self.assertEqual(engines.fourth.draw_steel(17).level, "high")
        self.assertEqual(engines.fourth.trespasser(10).detail["sparks"], 2)
        self.assertEqual(engines.fourth.spend_surge(9, 10, 1).detail["hp"], 10)

        self.assertTrue(engines.osr.attack(11, 4, 15).success)
        self.assertTrue(engines.osr.torch_clock(0).success)
        self.assertTrue(engines.osr.wandering(1).success)
        self.assertTrue(engines.osr.thief(20, 35).success)
        self.assertTrue(engines.osr.morale(7, 7).success)
        self.assertTrue(engines.osr.attack(20, -5, 25).success)
        self.assertTrue(engines.osr.chance(1).success)
        self.assertEqual(engines.osr.reaction(12).level, "friendly")
        self.assertTrue(engines.osr.initiative(4, 3).success)

        self.assertTrue(engines.tiny.advantage([1, 2, 5]).success)
        self.assertFalse(engines.tiny.disadvantage([4]).success)
        self.assertTrue(engines.tiny.evade([3, 5]).success)

        self.assertTrue(engines.icrpg.attempt(11, 4, 12, hard=True).success)
        self.assertTrue(engines.icrpg.attempt(5, 4, 12, easy=True).success)
        self.assertEqual(engines.icrpg.effort(3).total, 3)
        self.assertEqual(engines.icrpg.wear(10, 3).total, 7)
        self.assertEqual(engines.icrpg.dying(4).detail["rounds"], 4)
        self.assertEqual(engines.icrpg.effort(3, ultimate=True, ultimate_die=4).total, 7)
        self.assertEqual(engines.icrpg.timer(3).detail["remaining"], 3)
        self.assertTrue(engines.icrpg.tick(1).detail["happens"])

        self.assertTrue(engines.gurps.defense([3, 2, 4], 9).success)
        self.assertEqual(engines.gurps.damage_after_dr(6, 2).total, 4)
        self.assertEqual(engines.gurps.spend_fp(1, 1)["fp"], 0)
        contest = engines.gurps.contest([3, 2, 4], 9, [6, 1, 1], 7)
        self.assertEqual(contest.level, "a")
        self.assertEqual(engines.gurps.grade(4, 9), "critical")
        self.assertEqual(engines.gurps.grade(18, 18), "critical-fail")

        struck = engines.ore.strike([6, 6, 3, 1], difficulty=5)
        self.assertTrue(struck.success)
        self.assertEqual(struck.detail["width"], 2)
        self.assertEqual(struck.detail["location"], "Right arm")
        self.assertEqual(engines.ore.apply_penalty(4, 1), 3)
        boxes = engines.ore.apply_shock(engines.ore.empty_locations(), "Torso", 1)
        self.assertEqual(boxes["Torso"]["shock"], 1)
        boxes = engines.ore.apply_killing(boxes, "Torso", 1)
        self.assertEqual(boxes["Torso"]["killing"], 1)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class DocumentsWave3(unittest.TestCase):
    def test_each_document_compiles_and_keeps_costs_in_authored_data(self):
        docs = {
            "d20": d20_wave3_document(),
            "fifth": fifth_wave3_document(),
            "fourth": fourth_wave3_document(),
            "osr": osr_wave3_document(),
            "tiny": tiny_wave3_document(),
            "icrpg": icrpg_wave3_document(),
            "gurps": gurps_wave3_document(),
            "ore": ore_wave3_document(),
        }
        for name, doc in docs.items():
            with self.subTest(name=name):
                self.assertEqual(procedures.diagnose(doc), [])
                host = compile_profile({
                    "id": f"{name}-wave3", "name": name, "family": "blank",
                    "sheet": "written", "runtime_status": "procedures",
                    "built_in": False, "procedures": doc,
                })
                self.assertTrue(host["ok"], host.get("diagnostics"))
                ids = {row["id"] for row in doc["procedures"]}
                self.assertTrue(ids)
        leftovers = {
            "d20": {"confirm", "damage", "opportunity", "hit_points"},
            "fifth": {"damage"},
            "fourth": {"degrees", "draw_steel", "trespasser"},
            "osr": {"chance", "reaction", "initiative"},
            "icrpg": {"effort_d4", "effort_d6", "effort_d8", "effort_d10",
                      "effort_d12", "timer", "tick", "milestone"},
            "gurps": {"success"},
            "ore": {"strike"},
        }
        for name, needed in leftovers.items():
            ids = {row["id"] for row in docs[name]["procedures"]}
            self.assertTrue(needed <= ids, (name, needed - ids))
        d20 = next(row for row in docs["d20"]["procedures"] if row["id"] == "initiative")
        self.assertIn("resource.dex", str(d20))
        fifth = next(row for row in docs["fifth"]["procedures"] if row["id"] == "concentration")
        self.assertIn("resource.constitution", str(fifth))

    def test_renamed_supply_key_still_refuses_at_zero(self):
        doc = d20_wave3_document()
        for row in doc["resources"]:
            if row["id"] == "slots":
                row["id"] = "charges"
                row["label"] = "Charges"
        spend = next(row for row in doc["procedures"] if row["id"] == "spend_slot")
        spend["cost"] = [{"resource": "charges", "amount": 1}]
        spend["available"] = {
            "calc": "gte", "of": [{"ref": "resource.charges"}, {"lit": 1}],
        }
        for step in spend["steps"]:
            if step.get("name") == "slots":
                step["value"] = {"ref": "resource.charges"}
        self.assertEqual(procedures.diagnose(doc), [])
        host = compile_profile({
            "id": "d20-renamed", "name": "Renamed", "family": "blank",
            "sheet": "written", "runtime_status": "procedures",
            "built_in": False, "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RenamedWave3(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def test_renamed_slot_key_still_spends_and_refuses_at_zero(self):
        doc = d20_wave3_document()
        for row in doc["resources"]:
            if row["id"] == "slots":
                row["id"] = "charges"
                row["label"] = "Charges"
        spend = next(row for row in doc["procedures"] if row["id"] == "spend_slot")
        spend["cost"] = [{"resource": "charges", "amount": 1}]
        spend["available"] = {
            "calc": "gte", "of": [{"ref": "resource.charges"}, {"lit": 1}],
        }
        for step in spend["steps"]:
            if step.get("name") == "slots":
                step["value"] = {"ref": "resource.charges"}
        systems.save_profile({
            "id": "d20-renamed", "name": "Renamed", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": "d20-renamed", "title": "Hall", "ruleset": "d20-renamed",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10,
                 "abilities": {"STR": 4, "WIS": 4}},
                {"id": "bo", "name": "Bo", "hp": 10,
                 "abilities": {"STR": 1, "WIS": 1}},
            ],
        }
        built = Scenario.from_dict(scene).build_campaign("d20-renamed", seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            "d20-renamed", scene, source="play",
        )
        self.store.create_campaign(built)
        engine = Engine(built, store=self.store, roller=FakeRoller())
        with core_bridge.python_gameplay_disabled():
            _play(engine, "ada", "spend_slot", "renamed-slot")
            self.assertEqual(_current(engine, "ada", "charges"), 0)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "spend_slot", "renamed-slot-empty")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(_current(engine, "bo", "charges"), 1)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustWave3(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, ruleset, doc, party):
        systems.save_profile({
            "id": ruleset, "name": ruleset, "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Hall", "ruleset": ruleset,
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": party,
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

    def _reload(self, engine):
        saved = self.store.load_campaign(engine.campaign.id)
        return Engine(
            saved, store=self.store, roller=roller_from_campaign(saved),
        )

    def test_d20_save_attack_slot_and_reload(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 4, "WIS": 4, "DEX": 2}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1, "DEX": 1}},
        ]
        engine = self._open("d20-wave3", "d20-wave3", d20_wave3_document(), party)
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada", "save")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertFalse(offer["blocked"])
                self.assertEqual(_current(engine, "ada", "modifier"), 4)
                self.assertEqual(_current(engine, "bo", "modifier"), 1)
                engine.roller = Roller(seed=7)
                # Seed 7 d20: 11 then 5. Ada save 11+4=15 meets 15. Bo 5+1 misses.
                saved = _play(engine, "ada", "save", "d20-save-ada")
                self.assertTrue(saved["hit"])
                self.assertEqual(_current(engine, "ada", "mark"), 1)
                missed = _play(engine, "bo", "save", "d20-save-bo")
                self.assertFalse(missed["hit"])
                self.assertEqual(_current(engine, "bo", "mark"), 0)
                self.assertEqual(_current(engine, "ada", "hp"), 10)

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError):
                    _play(engine, "ada", "attack", "d20-self", target="ada")
                self.assertEqual(engine.campaign.state_signature(), before)

                # Next d20s: 13 then 2. Ada attack 13+4=17 hits AC 15 and wounds Bo.
                hit = _play(engine, "ada", "attack", "d20-atk", target="bo")
                self.assertTrue(hit["hit"])
                self.assertEqual(_current(engine, "bo", "hp"), 9)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                miss = _play(engine, "bo", "attack", "d20-miss", target="ada")
                self.assertFalse(miss["hit"])
                self.assertEqual(_current(engine, "ada", "hp"), 10)

                spent = _play(engine, "ada", "spend_slot", "d20-slot")
                self.assertEqual(_current(engine, "ada", "slots"), 0)
                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError):
                    _play(engine, "ada", "spend_slot", "d20-slot-empty")
                self.assertEqual(engine.campaign.state_signature(), before)
                self.assertEqual(_current(engine, "bo", "slots"), 1)

                taken = _play(engine, "ada", "take20", "d20-take20")
                self.assertTrue(taken["hit"])
                # Next d20 is 3. Ada initiative 3+DEX 2=5. Wisdom 4 is not added.
                _play(engine, "ada", "initiative", "d20-init")
                self.assertEqual(_current(engine, "ada", "order"), 5)
                self.assertEqual(_current(engine, "ada", "dex"), 2)
                self.assertEqual(_current(engine, "ada", "hp"), 10)
                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = self._reload(engine)
        self.assertEqual(_current(restored, "ada", "mark"), 4)
        self.assertEqual(_current(restored, "bo", "hp"), 9)
        self.assertEqual(_current(restored, "ada", "slots"), 0)
        self.assertEqual(_current(restored, "ada", "order"), 5)
        self.assertEqual(systems.resolve_runtime("d20"), {"kind": "builtin"})

    def test_fifth_death_save_hit_die_and_rest(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 4, "WIS": 4, "CON": 1}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1, "CON": 0}},
        ]
        engine = self._open("fifth-wave3", "fifth-wave3", fifth_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = Roller(seed=7)
            # 11 succeeds the death save. 5 misses.
            self.assertTrue(_play(engine, "ada", "death_save", "fifth-death-ada")["hit"])
            self.assertFalse(_play(engine, "bo", "death_save", "fifth-death-bo")["hit"])
            self.assertEqual(_current(engine, "ada", "mark"), 1)
            self.assertEqual(_current(engine, "bo", "mark"), 0)

            # Concentration DC is max(10, 12//2)=10. Next faces 13 and 2.
            # Ada adds Constitution 1, not Wisdom 4. Bo adds Constitution 0.
            self.assertTrue(_play(engine, "ada", "concentration", "fifth-conc-ada")["hit"])
            self.assertFalse(_play(engine, "bo", "concentration", "fifth-conc-bo")["hit"])
            self.assertEqual(_current(engine, "ada", "constitution"), 1)

            _play(engine, "ada", "spend_hit_die", "fifth-hd")
            self.assertEqual(_current(engine, "ada", "hit_dice"), 0)
            self.assertEqual(_current(engine, "ada", "hp"), 11)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "spend_hit_die", "fifth-hd-empty")
            self.assertEqual(engine.campaign.state_signature(), before)
            _play(engine, "ada", "rest", "fifth-rest")
            self.assertEqual(_current(engine, "ada", "hit_dice"), 1)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "bo", "rest", "fifth-rest-none")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(_current(engine, "bo", "hp"), 10)
            # Next d20s: 3 then 18. Ada 3+4 misses AC 15. Bo 18+1 hits and wounds Ada.
            self.assertFalse(_play(engine, "ada", "attack", "fifth-atk-miss", target="bo")["hit"])
            self.assertEqual(_current(engine, "bo", "hp"), 10)
            self.assertTrue(_play(engine, "bo", "attack", "fifth-atk-hit", target="ada")["hit"])
            self.assertEqual(_current(engine, "ada", "hp"), 10)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "ada", "hit_dice"), 1)
        self.assertEqual(_current(restored, "ada", "hp"), 10)
        self.assertEqual(_current(restored, "bo", "hp"), 10)

    def test_fourth_attack_surge_bloodied_and_challenge(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 4, "max_hp": 10,
             "abilities": {"STR": 9, "WIS": 4}},
            {"id": "bo", "name": "Bo", "hp": 4, "max_hp": 10,
             "abilities": {"STR": 8, "WIS": 1}},
        ]
        engine = self._open(
            "fourth-wave3", "fourth-wave3", fourth_wave3_document(), party,
        )
        with core_bridge.python_gameplay_disabled():
            self.assertFalse(_offer(engine, "ada", "bloodied")["blocked"])
            _play(engine, "ada", "bloodied", "fourth-blood")
            self.assertEqual(_current(engine, "ada", "mark"), 1)
            engine.roller = Roller(seed=7)
            # 11+4=15 meets defence 15 and wounds Bo. 5+1 misses.
            self.assertTrue(_play(engine, "ada", "attack", "fourth-atk", target="bo")["hit"])
            self.assertEqual(_current(engine, "bo", "hp"), 3)
            self.assertFalse(_play(engine, "bo", "attack", "fourth-miss", target="ada")["hit"])
            self.assertEqual(_current(engine, "ada", "hp"), 4)
            _play(engine, "ada", "spend_surge", "fourth-surge")
            self.assertEqual(_current(engine, "ada", "hp"), 6)
            self.assertEqual(_current(engine, "ada", "surges"), 0)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "spend_surge", "fourth-surge-empty")
            self.assertEqual(engine.campaign.state_signature(), before)
            _play(engine, "ada", "skill_challenge", "fourth-ch1")
            self.assertEqual(_current(engine, "ada", "successes"), 1)
            self.assertEqual(_current(engine, "ada", "mark"), 2)
            _play(engine, "ada", "skill_challenge", "fourth-ch2")
            self.assertEqual(_current(engine, "ada", "successes"), 2)
            self.assertEqual(_current(engine, "bo", "successes"), 0)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "ada", "hp"), 6)
        self.assertEqual(_current(restored, "bo", "hp"), 3)

    def test_osr_attack_torch_thief_and_morale(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10,
             "abilities": {"STR": 4}, "skills": {"Open Locks": 90}},
            {"id": "bo", "name": "Bo", "hp": 10,
             "abilities": {"STR": 1}, "skills": {"Open Locks": 20}},
        ]
        engine = self._open("osr-wave3", "osr-wave3", osr_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = Roller(seed=7)
            self.assertTrue(_play(engine, "ada", "attack", "osr-atk", target="bo")["hit"])
            self.assertEqual(_current(engine, "bo", "hp"), 9)
            self.assertFalse(_play(engine, "bo", "attack", "osr-miss", target="ada")["hit"])
            _play(engine, "ada", "torch", "osr-torch")
            self.assertEqual(_current(engine, "ada", "torch"), 0)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "torch", "osr-torch-out")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(_current(engine, "bo", "torch"), 1)
            # After two d20s, seed 7 continues 4, then 84, then 1 and 1.
            self.assertFalse(_play(engine, "ada", "wandering", "osr-wander")["hit"])
            self.assertTrue(_play(engine, "ada", "thief", "osr-thief")["hit"])
            self.assertTrue(_play(engine, "ada", "morale", "osr-morale")["hit"])
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "bo", "hp"), 9)
        self.assertEqual(_current(restored, "ada", "torch"), 0)

    def test_tiny_advantage_wound_and_fallen(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 2},
            {"id": "bo", "name": "Bo", "hp": 2},
        ]
        engine = self._open("tiny-wave3", "tiny-wave3", tiny_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = Roller(seed=7)
            # 3d6: 3,2,4 highest 4 misses. Next 6,1,1 highest 6 hits.
            self.assertFalse(_play(engine, "ada", "advantage", "tiny-adv-ada")["hit"])
            self.assertTrue(_play(engine, "bo", "advantage", "tiny-adv-bo")["hit"])
            # Next d6 is 5, which meets 5. Next 2d6 are 1 and 3, highest 3 misses.
            self.assertTrue(_play(engine, "ada", "disadvantage", "tiny-dis")["hit"])
            self.assertFalse(_play(engine, "ada", "evade", "tiny-evade")["hit"])
            _play(engine, "ada", "wound", "tiny-wound-1")
            self.assertEqual(_current(engine, "ada", "hp"), 1)
            _play(engine, "ada", "wound", "tiny-wound-2")
            self.assertEqual(_current(engine, "ada", "hp"), 0)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "wound", "tiny-wound-empty")
            self.assertEqual(engine.campaign.state_signature(), before)
            _play(engine, "ada", "fallen", "tiny-fallen")
            self.assertEqual(_current(engine, "ada", "mark"), 2)
            self.assertEqual(_current(engine, "bo", "hp"), 2)
            self.assertEqual(_current(engine, "bo", "mark"), 1)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "ada", "hp"), 0)
        self.assertEqual(_current(restored, "ada", "mark"), 2)

    def test_icrpg_hard_effort_wear_and_dying(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "stats": {"DEX": 4, "STR": 1}},
            {"id": "bo", "name": "Bo", "hp": 1, "stats": {"DEX": 1, "STR": 8}},
        ]
        engine = self._open(
            "icrpg-wave3", "icrpg-wave3", icrpg_wave3_document(target=12, hp=1), party,
        )
        with core_bridge.python_gameplay_disabled():
            engine.roller = Roller(seed=7)
            # Hard target 15. 11+4=15 meets. 5+1 misses.
            self.assertTrue(_play(engine, "ada", "hard", "icrpg-hard-ada")["hit"])
            self.assertFalse(_play(engine, "bo", "hard", "icrpg-hard-bo")["hit"])
            # Easy target 9. Next 13+4 meets. 2+1 misses.
            self.assertTrue(_play(engine, "ada", "easy", "icrpg-easy-ada")["hit"])
            self.assertFalse(_play(engine, "bo", "easy", "icrpg-easy-bo")["hit"])
            # After four d20s, seed 7's next d6 is 1. Default effort die is 6.
            _play(engine, "ada", "effort_d6", "icrpg-effort")
            self.assertEqual(_current(engine, "ada", "effort"), 1)
            _play(engine, "ada", "wear", "icrpg-wear", target="bo")
            self.assertEqual(_current(engine, "bo", "hp"), 0)
            self.assertEqual(_current(engine, "ada", "hp"), 1)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "dying", "icrpg-dying-up")
            self.assertEqual(engine.campaign.state_signature(), before)
            # Next d6 is 5. Bo is at zero and writes five dying rounds.
            _play(engine, "bo", "dying", "icrpg-dying")
            self.assertEqual(_current(engine, "bo", "rounds"), 5)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "bo", "hp"), 0)
        self.assertEqual(_current(restored, "bo", "rounds"), 5)

    def test_gurps_defense_contest_injury_fatigue_and_points(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "fp": 1,
             "skills": {"Guns": 9}, "stats": {"Dodge": 9}},
            {"id": "bo", "name": "Bo", "hp": 10, "fp": 1,
             "skills": {"Guns": 7}, "stats": {"Dodge": 7}},
        ]
        engine = self._open("gurps-wave3", "gurps-wave3", gurps_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = Roller(seed=7)
            # 3d6 3+2+4=9 meets Dodge 9. Next 6+1+1=8 over Dodge 7? 8 > 7 miss.
            self.assertTrue(_play(engine, "ada", "defense", "gurps-def-ada")["hit"])
            self.assertFalse(_play(engine, "bo", "defense", "gurps-def-bo")["hit"])
            # Contest: next 3d6 5+1+3=9 vs 9 margin 0; 5+1+5=11 vs 7 margin -4. Ada wins.
            self.assertTrue(
                _play(engine, "ada", "contest", "gurps-contest", target="bo")["hit"]
            )
            _play(engine, "ada", "injury", "gurps-injury", target="bo")
            self.assertEqual(_current(engine, "bo", "hp"), 6)
            self.assertEqual(_current(engine, "ada", "hp"), 10)
            _play(engine, "ada", "spend_fp", "gurps-fp")
            self.assertEqual(_current(engine, "ada", "fp"), 0)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "spend_fp", "gurps-fp-empty")
            self.assertEqual(engine.campaign.state_signature(), before)
            _play(engine, "ada", "award_points", "gurps-points")
            self.assertEqual(_current(engine, "ada", "points"), 1)
            self.assertEqual(_current(engine, "bo", "points"), 0)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "bo", "hp"), 6)
        self.assertEqual(_current(restored, "ada", "points"), 1)

    def test_ore_strike_shock_killing_and_buy_die(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10},
            {"id": "bo", "name": "Bo", "hp": 10},
        ]
        engine = self._open(
            "ore-wave3", "ore-wave3", ore_wave3_document(difficulty=2), party,
        )
        with core_bridge.python_gameplay_disabled():
            engine.roller = Roller(seed=7)
            # Seed 7's first 4d10 is 6,3,7,1 with no set. The next is 2,9,2,6.
            miss = _play(engine, "ada", "strike", "ore-miss", target="bo")
            self.assertFalse(miss["hit"])
            self.assertEqual(_current(engine, "bo", "hp"), 10)
            hit = _play(engine, "bo", "strike", "ore-strike", target="ada")
            self.assertTrue(hit["hit"])
            self.assertEqual(_current(engine, "ada", "hp"), 8)
            _play(engine, "ada", "shock", "ore-shock-1")
            _play(engine, "ada", "shock", "ore-shock-2")
            self.assertEqual(_current(engine, "ada", "shock"), 2)
            _play(engine, "ada", "shock", "ore-shock-3")
            self.assertEqual(_current(engine, "ada", "shock"), 1)
            self.assertEqual(_current(engine, "ada", "killing"), 1)
            _play(engine, "ada", "killing", "ore-kill")
            self.assertEqual(_current(engine, "ada", "shock"), 0)
            self.assertEqual(_current(engine, "ada", "killing"), 2)
            _play(engine, "ada", "buy_die", "ore-buy")
            self.assertEqual(_current(engine, "ada", "pool"), 5)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "buy_die", "ore-buy-empty")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(_current(engine, "bo", "pool"), 4)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "ada", "hp"), 8)
        self.assertEqual(_current(restored, "bo", "hp"), 10)
        self.assertEqual(_current(restored, "ada", "pool"), 5)

    def test_a_played_unpinned_save_stays_on_python(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10,
             "abilities": {"STR": 4, "WIS": 4}},
            {"id": "bo", "name": "Bo", "hp": 10,
             "abilities": {"STR": 1, "WIS": 1}},
        ]
        engine = self._open("d20-python", "d20-wave3", d20_wave3_document(), party)
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller(faces=[])
        taken = _play(engine, "ada", "take20", "python-take20")
        self.assertTrue(taken["hit"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "mark"), 1)
        self.assertEqual(_current(engine, "bo", "mark"), 0)

    def test_hidden_target_is_refused_and_leaves_hit_points(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10,
             "abilities": {"STR": 4, "WIS": 4}},
            {"id": "bo", "name": "Bo", "hp": 10,
             "abilities": {"STR": 1, "WIS": 1}},
        ]
        engine = self._open("d20-hidden", "d20-wave3", d20_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.campaign.entities["bo"].data["hidden"] = True
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "attack", "d20-hidden", target="bo")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(_current(engine, "bo", "hp"), 10)

    def test_fifth_concentration_adds_constitution_not_wisdom(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 8, "CON": 0}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 0, "CON": 4}},
        ]
        engine = self._open(
            "fifth-con", "fifth-wave3", fifth_wave3_document(), party,
        )
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_current(engine, "ada", "constitution"), 0)
            self.assertEqual(_current(engine, "ada", "modifier"), 8)
            engine.roller = FakeRoller(faces=[9, 6])
            # DC 10. Ada 9+CON 0 misses. Wisdom 8 would have held.
            missed = _play(engine, "ada", "concentration", "fifth-con-ada")
            self.assertFalse(missed["hit"])
            self.assertEqual(_current(engine, "ada", "mark"), 0)
            # Bo 6+CON 4 meets. Wisdom 0 would have missed.
            held = _play(engine, "bo", "concentration", "fifth-con-bo")
            self.assertTrue(held["hit"])
            self.assertEqual(_current(engine, "bo", "mark"), 1)
            self.assertEqual(_current(engine, "ada", "hp"), 10)

    def test_d20_initiative_adds_dexterity_not_wisdom(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 8, "DEX": 1}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1, "DEX": 0}},
        ]
        engine = self._open("d20-dex", "d20-wave3", d20_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_current(engine, "ada", "dex"), 1)
            self.assertEqual(_current(engine, "ada", "modifier"), 8)
            engine.roller = FakeRoller(faces=[10])
            _play(engine, "ada", "initiative", "d20-dex-init")
            # 10+DEX 1=11. Wisdom 8 would have written 18.
            self.assertEqual(_current(engine, "ada", "order"), 11)
            self.assertEqual(_current(engine, "ada", "hp"), 10)
            self.assertEqual(_current(engine, "bo", "order"), 0)

    def test_osr_natural_twenty_hits_under_the_target(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "abilities": {"STR": 1}},
            {"id": "bo", "name": "Bo", "hp": 10, "abilities": {"STR": 1}},
        ]
        engine = self._open(
            "osr-nat20", "osr-wave3", osr_wave3_document(attack_target=25), party,
        )
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[20, 1])
            hit = _play(engine, "ada", "attack", "osr-nat20", target="bo")
            self.assertTrue(hit["hit"])
            self.assertEqual(_current(engine, "bo", "hp"), 9)
            miss = _play(engine, "bo", "attack", "osr-nat1", target="ada")
            self.assertFalse(miss["hit"])
            self.assertEqual(_current(engine, "ada", "hp"), 10)

    def test_fourth_surge_stops_at_maximum_hit_points(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 9, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1}},
            {"id": "bo", "name": "Bo", "hp": 4, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1}},
        ]
        doc = fourth_wave3_document()
        for row in doc["resources"]:
            if row["id"] == "hp":
                row["initial"] = 9
        engine = self._open("fourth-surge-cap", "fourth-wave3", doc, party)
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_current(engine, "ada", "hp"), 9)
            _play(engine, "ada", "spend_surge", "fourth-surge-cap")
            # Quarter of 10 is 2, but catalog healing stops at maximum 10.
            self.assertEqual(_current(engine, "ada", "hp"), 10)
            self.assertEqual(_current(engine, "ada", "surges"), 0)
            self.assertEqual(_current(engine, "bo", "hp"), 9)

    def test_d20_confirm_damage_opportunity_and_bands(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 4, "WIS": 4, "DEX": 2}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1, "DEX": 1}},
        ]
        engine = self._open("d20-left", "d20-wave3", d20_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "confirm", "d20-confirm-early")
            self.assertEqual(engine.campaign.state_signature(), before)
            engine.roller = FakeRoller(faces=[20, 15, 6])
            threat = _play(engine, "ada", "attack", "d20-threat", target="bo")
            self.assertTrue(threat["hit"])
            self.assertEqual(_current(engine, "ada", "threat"), 1)
            confirmed = _play(engine, "ada", "confirm", "d20-confirm")
            self.assertTrue(confirmed["hit"])
            _play(engine, "ada", "damage", "d20-damage", target="bo")
            # d8 6 + Strength 4 = 10. Bo was already at 9.
            self.assertEqual(_current(engine, "bo", "hp"), -1)
            drawn = _play(engine, "ada", "opportunity", "d20-aoo")
            self.assertTrue(drawn["hit"])
            _play(engine, "bo", "hit_points", "d20-band")
            self.assertEqual(_current(engine, "bo", "band"), 1)
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "bo", "hp"), -1)
        self.assertEqual(_current(restored, "bo", "band"), 1)

    def test_fifth_damage_doubles_dice_on_a_critical(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 4, "WIS": 1, "CON": 1}},
            {"id": "bo", "name": "Bo", "hp": 20, "max_hp": 20,
             "abilities": {"STR": 1, "WIS": 1, "CON": 1}},
        ]
        engine = self._open("fifth-dmg", "fifth-wave3", fifth_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[20, 1])
            self.assertTrue(_play(engine, "ada", "attack", "fifth-crit", target="bo")["hit"])
            self.assertEqual(_current(engine, "ada", "critical"), 1)
            self.assertEqual(_current(engine, "bo", "hp"), 9)
            _play(engine, "ada", "damage", "fifth-dmg", target="bo")
            # Crit doubles the d8 only: 1*2 + Strength 4 = 6.
            self.assertEqual(_current(engine, "bo", "hp"), 3)
            self.assertEqual(_current(engine, "ada", "critical"), 0)
            self.assertEqual(_current(engine, "ada", "hp"), 10)

    def test_fourth_degrees_draw_steel_and_trespasser(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 4, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 4}},
            {"id": "bo", "name": "Bo", "hp": 4, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1}},
        ]
        engine = self._open(
            "fourth-left", "fourth-wave3", fourth_wave3_document(), party,
        )
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[16, 8, 8, 12])
            # 16+4=20 vs defence 15, margin 5, degree 1.
            self.assertTrue(_play(engine, "ada", "degrees", "fourth-deg")["hit"])
            self.assertEqual(_current(engine, "ada", "degree"), 1)
            # 2d10 8+8=16 +4 = 20, high tier.
            self.assertTrue(_play(engine, "ada", "draw_steel", "fourth-steel")["hit"])
            self.assertEqual(_current(engine, "ada", "tier"), 2)
            # 12+4=16 vs 15, margin 1, no spark yet.
            _play(engine, "ada", "trespasser", "fourth-tres")
            self.assertEqual(_current(engine, "ada", "sparks"), 0)
            self.assertEqual(_current(engine, "bo", "degree"), 0)

    def test_osr_chance_reaction_and_initiative(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "abilities": {"STR": 4}},
            {"id": "bo", "name": "Bo", "hp": 10, "abilities": {"STR": 1}},
        ]
        engine = self._open("osr-left", "osr-wave3", osr_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[1, 6, 6, 4, 2])
            self.assertTrue(_play(engine, "ada", "chance", "osr-chance")["hit"])
            reacted = _play(engine, "ada", "reaction", "osr-react")
            self.assertTrue(reacted["hit"])
            self.assertEqual(_current(engine, "ada", "reaction"), 4)
            order = _play(engine, "ada", "initiative", "osr-init")
            self.assertTrue(order["hit"])
            self.assertEqual(_current(engine, "ada", "order"), 4)
            self.assertEqual(_current(engine, "bo", "order"), 0)

    def test_icrpg_sheet_effort_ultimate_timer_and_milestone(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "stats": {"DEX": 4},
             "fields": {"effort_die": 8}},
            {"id": "bo", "name": "Bo", "hp": 10, "stats": {"DEX": 1},
             "fields": {"effort_die": 6}},
        ]
        engine = self._open(
            "icrpg-left", "icrpg-wave3", icrpg_wave3_document(), party,
        )
        engine.campaign.entities["ada"].data["fields"] = {"effort_die": 8}
        engine.campaign.entities["bo"].data["fields"] = {"effort_die": 6}
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_current(engine, "ada", "effort_die"), 8)
            self.assertTrue(_offer(engine, "ada", "effort_d6")["blocked"])
            self.assertFalse(_offer(engine, "ada", "effort_d8")["blocked"])
            engine.roller = FakeRoller(faces=[20, 5, 7, 3, 2])
            hard = _play(engine, "ada", "hard", "icrpg-ult-hard")
            self.assertTrue(hard["hit"])
            self.assertEqual(_current(engine, "ada", "ultimate"), 1)
            _play(engine, "ada", "effort_d8", "icrpg-ult-effort")
            # d8 5 plus ultimate d12 7.
            self.assertEqual(_current(engine, "ada", "effort"), 12)
            self.assertEqual(_current(engine, "ada", "ultimate"), 0)
            _play(engine, "ada", "timer", "icrpg-timer")
            self.assertEqual(_current(engine, "ada", "timer"), 3)
            _play(engine, "ada", "tick", "icrpg-tick")
            self.assertEqual(_current(engine, "ada", "timer"), 2)
            _play(engine, "ada", "milestone", "icrpg-mile")
            self.assertEqual(_current(engine, "ada", "milestones"), 1)
            self.assertEqual(_current(engine, "bo", "milestones"), 0)
            self.assertEqual(_current(engine, "bo", "effort_die"), 6)

    def test_gurps_catalog_criticals(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "fp": 1,
             "skills": {"Guns": 9}, "stats": {"Dodge": 9}},
            {"id": "bo", "name": "Bo", "hp": 10, "fp": 1,
             "skills": {"Guns": 18}, "stats": {"Dodge": 7}},
        ]
        engine = self._open("gurps-crit", "gurps-wave3", gurps_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[1, 1, 2, 6, 6, 6])
            crit = _play(engine, "ada", "success", "gurps-crit")
            self.assertTrue(crit["hit"])
            self.assertEqual(_current(engine, "ada", "grade"), 2)
            failed = _play(engine, "bo", "success", "gurps-crit-fail")
            self.assertFalse(failed["hit"])
            self.assertEqual(_current(engine, "bo", "grade"), -1)
            self.assertEqual(_current(engine, "ada", "hp"), 10)

    def test_ore_penalty_and_hit_location(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10},
            {"id": "bo", "name": "Bo", "hp": 10},
        ]
        doc = ore_wave3_document(difficulty=2)
        for row in doc["values"]:
            if row["id"] == "penalty":
                row["initial"] = 1
        engine = self._open("ore-left", "ore-wave3", doc, party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[6, 6, 3])
            hit = _play(engine, "ada", "strike", "ore-pen-hit", target="bo")
            self.assertTrue(hit["hit"])
            self.assertEqual(_current(engine, "ada", "location"), 6)
            self.assertEqual(_current(engine, "bo", "hp"), 8)
        refused = ore_wave3_document(difficulty=2)
        for row in refused["values"]:
            if row["id"] == "penalty":
                row["initial"] = 4
        engine = self._open("ore-empty", "ore-empty", refused, party)
        with core_bridge.python_gameplay_disabled():
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "strike", "ore-empty", target="bo")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(_current(engine, "bo", "hp"), 10)

    def test_wave3_python_module_only_loads_rust_overlays(self):
        from pathlib import Path
        source = Path(__file__).resolve().parents[1] / "dmcore" / "wave3_play.py"
        text = source.read_text(encoding="utf-8")
        self.assertNotIn('"op": "roll"', text)
        self.assertIn("core_bridge.wave3_document", text)
        loaded = d20_wave3_document()
        self.assertEqual(loaded["revision"], "m2-d20-wave3")
        self.assertEqual(
            core_bridge.wave3_document("d20")["revision"], loaded["revision"],
        )

    def test_wear_spends_the_effort_it_applies(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "stats": {"DEX": 4}},
            {"id": "bo", "name": "Bo", "hp": 10, "stats": {"DEX": 1}},
        ]
        engine = self._open("icrpg-wear-spend", "icrpg-wave3", icrpg_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[4])
            _play(engine, "ada", "effort_d6", "icrpg-effort-once")
            self.assertEqual(_current(engine, "ada", "effort"), 4)
            _play(engine, "ada", "wear", "icrpg-wear-once", target="bo")
            self.assertEqual(_current(engine, "bo", "hp"), 6)
            self.assertEqual(_current(engine, "ada", "effort"), 0)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "wear", "icrpg-wear-again", target="bo")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(_current(engine, "bo", "hp"), 6)

    def test_confirm_clears_the_threat(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10,
             "abilities": {"STR": 4, "WIS": 4, "DEX": 2}},
            {"id": "bo", "name": "Bo", "hp": 10,
             "abilities": {"STR": 1, "WIS": 1, "DEX": 1}},
        ]
        engine = self._open("d20-confirm-once", "d20-wave3", d20_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[20, 15, 15])
            self.assertTrue(_play(engine, "ada", "attack", "d20-threat-once", target="bo")["hit"])
            self.assertEqual(_current(engine, "ada", "threat"), 1)
            confirmed = _play(engine, "ada", "confirm", "d20-confirm-once")
            self.assertTrue(confirmed["hit"])
            self.assertEqual(_current(engine, "ada", "threat"), 0)
            mark = _current(engine, "ada", "mark")
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "confirm", "d20-confirm-again")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertEqual(_current(engine, "ada", "mark"), mark)

    def test_contest_awards_a_critical_success_over_a_failed_margin(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "fp": 1,
             "skills": {"Guns": 2}, "stats": {"Dodge": 9}},
            {"id": "bo", "name": "Bo", "hp": 10, "fp": 1,
             "skills": {"Guns": 9}, "stats": {"Dodge": 7}},
        ]
        engine = self._open("gurps-contest-crit", "gurps-wave3", gurps_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            # Ada 1+1+2=4 is a critical success, margin 2-4=-2.
            # Bo 3+3+4=10 fails Guns 9, margin -1. Catalog still awards Ada.
            engine.roller = FakeRoller(faces=[1, 1, 2, 3, 3, 4])
            won = _play(engine, "ada", "contest", "gurps-contest-crit", target="bo")
            self.assertTrue(won["hit"])
            self.assertEqual(_current(engine, "ada", "mark"), 1)
            self.assertEqual(_current(engine, "bo", "mark"), 0)
            catalog = engines.gurps.contest([1, 1, 2], 2, [3, 3, 4], 9)
            self.assertEqual(catalog.level, "a")

    def test_fifth_critical_does_not_double_the_next_damage(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 4, "WIS": 1, "CON": 1}},
            {"id": "bo", "name": "Bo", "hp": 30, "max_hp": 30,
             "abilities": {"STR": 1, "WIS": 1, "CON": 1}},
        ]
        doc = fifth_wave3_document()
        for row in doc["resources"]:
            if row["id"] == "hp":
                row["initial"] = 30
        engine = self._open("fifth-crit-once", "fifth-wave3", doc, party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[20, 1, 3])
            self.assertTrue(_play(engine, "ada", "attack", "fifth-crit-once", target="bo")["hit"])
            _play(engine, "ada", "damage", "fifth-dmg-crit", target="bo")
            # Crit: 1*2 + Strength 4 = 6. Attack already wounded 1, so 30-1-6=23.
            self.assertEqual(_current(engine, "bo", "hp"), 23)
            self.assertEqual(_current(engine, "ada", "critical"), 0)
            _play(engine, "ada", "damage", "fifth-dmg-plain", target="bo")
            # Next damage is not doubled: 3 + 4 = 7.
            self.assertEqual(_current(engine, "bo", "hp"), 16)

    def test_python_overlay_attack_wounds_the_other_seat(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10,
             "abilities": {"STR": 4, "WIS": 4, "DEX": 2}},
            {"id": "bo", "name": "Bo", "hp": 10,
             "abilities": {"STR": 1, "WIS": 1, "DEX": 1}},
        ]
        engine = self._open("d20-python-attack", "d20-wave3", d20_wave3_document(), party)
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        offer = _offer(engine, "ada", "attack")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertFalse(offer["blocked"])
        self.assertEqual(offer["target"], "other")
        self.assertEqual([row["id"] for row in offer["targets"]], ["bo"])
        engine.roller = FakeRoller(faces=[13])
        hit = _play(engine, "ada", "attack", "python-atk", target="bo")
        self.assertTrue(hit["hit"])
        self.assertEqual(_current(engine, "bo", "hp"), 9)
        self.assertEqual(_current(engine, "ada", "hp"), 10)
        engine.campaign.entities["bo"].data["hidden"] = True
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            _play(engine, "ada", "attack", "python-hidden", target="bo")
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_current(engine, "bo", "hp"), 9)

    def test_negative_damage_does_not_heal_the_target(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": -5, "WIS": 1, "DEX": 1}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1, "DEX": 1}},
        ]
        engine = self._open("d20-neg-damage", "d20-wave3", d20_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_current(engine, "ada", "damage_mod"), -5)
            engine.roller = FakeRoller(faces=[1])
            _play(engine, "ada", "damage", "d20-neg-dmg", target="bo")
            self.assertEqual(_current(engine, "bo", "hp"), 10)
            self.assertEqual(_current(engine, "ada", "hp"), 10)
        fifth = self._open("fifth-neg-damage", "fifth-wave3", fifth_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_current(fifth, "ada", "damage_mod"), -5)
            fifth.roller = FakeRoller(faces=[1])
            _play(fifth, "ada", "damage", "fifth-neg-dmg", target="bo")
            self.assertEqual(_current(fifth, "bo", "hp"), 10)
            self.assertEqual(_current(fifth, "ada", "hp"), 10)

    def test_negative_initiative_is_kept(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 8, "DEX": -5}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1, "DEX": 0}},
        ]
        engine = self._open("d20-neg-init", "d20-wave3", d20_wave3_document(), party)
        with core_bridge.python_gameplay_disabled():
            self.assertEqual(_current(engine, "ada", "dex"), -5)
            engine.roller = FakeRoller(faces=[1])
            _play(engine, "ada", "initiative", "d20-neg-init")
            # 1+DEX -5 = -4. A floor of 0 would hide the total and tie with an unrolled seat.
            self.assertEqual(_current(engine, "ada", "order"), -4)
            self.assertEqual(_current(engine, "bo", "order"), 0)
            self.assertEqual(_current(engine, "ada", "hp"), 10)
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "ada", "order"), -4)
        self.assertEqual(_current(restored, "bo", "order"), 0)

    def test_python_icrpg_seeds_the_effort_die_field(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "stats": {"DEX": 4},
             "fields": {"effort_die": 8}},
            {"id": "bo", "name": "Bo", "hp": 10, "stats": {"DEX": 1},
             "fields": {"effort_die": 6}},
        ]
        engine = self._open(
            "icrpg-python-field", "icrpg-wave3", icrpg_wave3_document(), party,
        )
        engine.campaign.entities["ada"].data["fields"] = {"effort_die": 8}
        engine.campaign.entities["bo"].data["fields"] = {"effort_die": 6}
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        self.assertEqual(engine.campaign.procedure_state.get("executor"), None)
        self.assertEqual(_current(engine, "ada", "effort_die"), 8)
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertTrue(_offer(engine, "ada", "effort_d6")["blocked"])
        self.assertFalse(_offer(engine, "ada", "effort_d8")["blocked"])
        engine.roller = FakeRoller(faces=[5])
        _play(engine, "ada", "effort_d8", "python-icrpg-effort")
        self.assertEqual(_current(engine, "ada", "effort"), 5)
        self.assertEqual(_current(engine, "bo", "effort_die"), 6)

    def test_python_target_sheet_error_is_a_stored_refusal(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "stats": {"DEX": 4},
             "fields": {"effort_die": 8}},
            {"id": "bo", "name": "Bo", "hp": 10, "stats": {"DEX": 1},
             "fields": {"effort_die": 6}},
        ]
        engine = self._open(
            "icrpg-python-bad-sheet", "icrpg-wave3", icrpg_wave3_document(), party,
        )
        engine.campaign.entities["ada"].data["fields"] = {"effort_die": 8}
        engine.campaign.entities["bo"].data["fields"] = {"effort_die": 6}
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller(faces=[5])
        _play(engine, "ada", "effort_d8", "python-icrpg-effort-ready")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_current(engine, "ada", "effort"), 5)
        engine.campaign.entities["bo"].data["fields"] = {"effort_die": "not a number"}
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            _play(engine, "ada", "wear", "python-bad-target-sheet", target="bo")
        self.assertEqual(engine.campaign.state_signature(), before)
        stored = self.store.seated_command(engine.campaign.id, "python-bad-target-sheet")
        self.assertIsNotNone(stored)
        self.assertFalse(stored["result"]["ok"])
        engine.campaign.entities["bo"].data["fields"] = {"effort_die": 6}
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "effort"), 5)
        with self.assertRaises(EngineError):
            _play(engine, "ada", "wear", "python-bad-target-sheet", target="bo")
        self.assertEqual(_current(engine, "bo", "hp"), 10)
        self.assertEqual(_current(engine, "ada", "effort"), 5)

    def test_python_helper_call_writes_the_other_seat(self):
        row = procedures.construct("share", "Share", [
            {"op": "call", "procedure": "give", "inputs": {}},
        ])
        helper = procedures.construct("give", "Give", [
            {"op": "adjust", "resource": "grain", "target": "other", "amount": {"lit": 2}},
        ])
        row["player_action"] = True
        helper["player_action"] = False
        doc = procedures.document([row, helper], revision="python-helper", resources=[
            {"id": "grain", "label": "Grain", "min": 0, "max": 5, "initial": 1,
             "owner": "personal", "other_write": True},
        ])
        party = [
            {"id": "ada", "name": "Ada", "hp": 10},
            {"id": "bo", "name": "Bo", "hp": 10},
        ]
        engine = self._open("python-helper-share", "python-helper", doc, party)
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        offer = _offer(engine, "ada", "share")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertFalse(offer["blocked"])
        self.assertEqual(offer["target"], "other")
        self.assertEqual([seat["id"] for seat in offer["targets"]], ["bo"])
        _play(engine, "ada", "share", "python-helper-share", target="bo")
        self.assertEqual(_current(engine, "bo", "grain"), 3)
        self.assertEqual(_current(engine, "ada", "grain"), 1)
        engine.campaign.entities["bo"].data["hidden"] = True
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError):
            _play(engine, "ada", "share", "python-helper-hidden", target="bo")
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_current(engine, "bo", "grain"), 3)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class CatalogCampaignWave3(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, ruleset, party, seed=7):
        scene = {
            "id": campaign, "title": "Hall", "ruleset": ruleset,
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": party,
        }
        built = Scenario.from_dict(scene).build_campaign(campaign, seed=seed)
        built.seed = seed
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, scene, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=FakeRoller())

    def _reload(self, engine):
        saved = self.store.load_campaign(engine.campaign.id)
        return Engine(
            saved, store=self.store, roller=roller_from_campaign(saved),
        )

    def test_catalog_d20_leftovers_run_on_rust(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 4, "WIS": 4, "DEX": 2},
             "skills": {"Open Lock": 7}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1, "DEX": 1}},
        ]
        # Seed 9: check 15, attack 20, confirm 12, damage d8 5.
        engine = self._open("d20-catalog", "d20", party, seed=9)
        engine.roller = Roller(seed=9)
        self.assertEqual(engine.campaign.runtime["procedures"]["revision"], "m2-d20-wave3")
        with core_bridge.python_gameplay_disabled():
            checked = execute_action(
                {"type": "check", "actor": "ada", "ability": "Open Lock",
                 "dc": 15, "command_id": "catalog-lock"},
                engine,
            )
            self.assertEqual(checked["result"]["natural"], 15)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "confirm", "catalog-confirm-early")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertTrue(_play(engine, "ada", "attack", "catalog-threat", target="bo")["hit"])
            self.assertEqual(_current(engine, "ada", "threat"), 1)
            self.assertTrue(_play(engine, "ada", "confirm", "catalog-confirm")["hit"])
            self.assertEqual(_current(engine, "ada", "threat"), 0)
            _play(engine, "ada", "damage", "catalog-damage", target="bo")
            # Attack wounds 1, then damage 5+Strength 4. Multiply stays 1.
            self.assertEqual(_current(engine, "bo", "hp"), 0)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                _play(engine, "ada", "confirm", "catalog-confirm-again")
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertTrue(_play(engine, "ada", "opportunity", "catalog-aoo")["hit"])
            _play(engine, "bo", "hit_points", "catalog-band")
            self.assertEqual(_current(engine, "bo", "band"), 2)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))
        restored = self._reload(engine)
        self.assertEqual(_current(restored, "bo", "hp"), 0)
        self.assertEqual(_current(restored, "bo", "band"), 2)
        self.assertEqual(_current(restored, "ada", "threat"), 0)

    def test_catalog_fifth_damage_runs_on_rust(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
             "abilities": {"STR": 4, "WIS": 1, "CON": 1}},
            {"id": "bo", "name": "Bo", "hp": 20, "max_hp": 20,
             "abilities": {"STR": 1, "WIS": 1, "CON": 1}},
        ]
        engine = self._open("fifth-catalog", "fifth", party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[20, 1])
            self.assertTrue(_play(engine, "ada", "attack", "catalog-fifth-crit", target="bo")["hit"])
            _play(engine, "ada", "damage", "catalog-fifth-dmg", target="bo")
            # Overlay hit points start at 10. Attack wounds 1, then crit damage 6.
            self.assertEqual(_current(engine, "bo", "hp"), 3)
            self.assertEqual(_current(engine, "ada", "critical"), 0)

    def test_catalog_fourth_leftovers_run_on_rust(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 4, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 4}},
            {"id": "bo", "name": "Bo", "hp": 4, "max_hp": 10,
             "abilities": {"STR": 1, "WIS": 1}},
        ]
        engine = self._open("fourth-catalog", "fourth", party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[16, 8, 8, 12])
            self.assertTrue(_play(engine, "ada", "degrees", "catalog-deg")["hit"])
            self.assertEqual(_current(engine, "ada", "degree"), 1)
            self.assertTrue(_play(engine, "ada", "draw_steel", "catalog-steel")["hit"])
            self.assertEqual(_current(engine, "ada", "tier"), 2)
            _play(engine, "ada", "trespasser", "catalog-tres")
            self.assertEqual(_current(engine, "ada", "sparks"), 0)
            self.assertEqual(_current(engine, "bo", "degree"), 0)

    def test_catalog_osr_leftovers_run_on_rust(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "abilities": {"STR": 4}},
            {"id": "bo", "name": "Bo", "hp": 10, "abilities": {"STR": 1}},
        ]
        engine = self._open("osr-catalog", "osr", party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[1, 6, 6, 4, 2])
            self.assertTrue(_play(engine, "ada", "chance", "catalog-chance")["hit"])
            _play(engine, "ada", "reaction", "catalog-react")
            self.assertEqual(_current(engine, "ada", "reaction"), 4)
            self.assertTrue(_play(engine, "ada", "initiative", "catalog-init")["hit"])
            self.assertEqual(_current(engine, "ada", "order"), 4)

    def test_catalog_tiny_wound_runs_on_rust(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 2},
            {"id": "bo", "name": "Bo", "hp": 2},
        ]
        engine = self._open("tiny-catalog", "tiny", party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[5, 2, 1])
            self.assertTrue(_play(engine, "ada", "advantage", "catalog-tiny-adv")["hit"])
            _play(engine, "ada", "wound", "catalog-tiny-wound")
            self.assertEqual(_current(engine, "ada", "hp"), 1)
            self.assertEqual(_current(engine, "bo", "hp"), 2)

    def test_catalog_icrpg_leftovers_run_on_rust(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "stats": {"DEX": 4},
             "fields": {"effort_die": 8}},
            {"id": "bo", "name": "Bo", "hp": 10, "stats": {"DEX": 1},
             "fields": {"effort_die": 6}},
        ]
        engine = self._open("icrpg-catalog", "icrpg", party)
        engine.campaign.entities["ada"].data["fields"] = {"effort_die": 8}
        engine.campaign.entities["bo"].data["fields"] = {"effort_die": 6}
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[20, 5, 7, 3, 2])
            self.assertTrue(_play(engine, "ada", "hard", "catalog-icrpg-hard")["hit"])
            _play(engine, "ada", "effort_d8", "catalog-icrpg-effort")
            self.assertEqual(_current(engine, "ada", "effort"), 12)
            _play(engine, "ada", "timer", "catalog-icrpg-timer")
            self.assertEqual(_current(engine, "ada", "timer"), 3)
            _play(engine, "ada", "tick", "catalog-icrpg-tick")
            self.assertEqual(_current(engine, "ada", "timer"), 2)
            _play(engine, "ada", "milestone", "catalog-icrpg-mile")
            self.assertEqual(_current(engine, "ada", "milestones"), 1)
            self.assertEqual(_current(engine, "bo", "milestones"), 0)

    def test_catalog_gurps_criticals_run_on_rust(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10, "fp": 1,
             "skills": {"Guns": 9}, "stats": {"Dodge": 9}},
            {"id": "bo", "name": "Bo", "hp": 10, "fp": 1,
             "skills": {"Guns": 18}, "stats": {"Dodge": 7}},
        ]
        engine = self._open("gurps-catalog", "gurps", party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[1, 1, 2, 6, 6, 6])
            self.assertTrue(_play(engine, "ada", "success", "catalog-gurps-crit")["hit"])
            self.assertEqual(_current(engine, "ada", "grade"), 2)
            self.assertFalse(_play(engine, "bo", "success", "catalog-gurps-fail")["hit"])
            self.assertEqual(_current(engine, "bo", "grade"), -1)

    def test_catalog_ore_penalty_and_location_run_on_rust(self):
        party = [
            {"id": "ada", "name": "Ada", "hp": 10},
            {"id": "bo", "name": "Bo", "hp": 10},
        ]
        engine = self._open("ore-catalog", "ore", party)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[6, 6, 3, 1])
            hit = _play(engine, "ada", "strike", "catalog-ore-strike", target="bo")
            self.assertTrue(hit["hit"])
            self.assertEqual(_current(engine, "ada", "location"), 6)
            self.assertLess(_current(engine, "bo", "hp"), 10)

    def test_historical_catalog_save_stays_on_python(self):
        scene = {
            "id": "d20-old", "title": "Hall", "ruleset": "d20",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10,
                 "abilities": {"STR": 2, "DEX": 3, "WIS": 1},
                 "skills": {"Open Lock": 7}},
            ],
        }
        built = Scenario.from_dict(scene).build_campaign(
            "d20-old", pinned_runtime={"kind": "legacy"},
        )
        self.assertIsNone(built.runtime)
        engine = Engine(built, roller=FakeRoller([12]))
        self.assertIsNone(engine.procedure_doc)
        out = engine.system_check("ada", "Open Lock", dc=15)
        self.assertTrue(out.success)
        self.assertEqual(out.total, 19)
        with self.assertRaises(EngineError):
            engine.kernel_action("ada", "confirm")

    def test_ember_catalog_campaign_does_not_pin_wave3(self):
        scene = {
            "id": "ember-n", "title": "Hall", "ruleset": "ember-lite",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "ada", "name": "Ada", "hp": 10}],
        }
        built = Scenario.from_dict(scene).build_campaign("ember-n")
        self.assertEqual(built.runtime["kind"], "checks")
        self.assertNotIn("procedures", built.runtime)
        self.assertIsNone(Engine(built).procedure_doc)
