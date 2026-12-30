"""Charles's pool, and the combat lock on non-combat verbs (decision D-033).

The pool is four d4 per round, authored per character. The lock refuses verbs
tagged ``noncombat`` while a foe is on the actor; the tags are data (system table
in the Dicebound rules, retaggable per scenario).
"""
import os
import tempfile
import unittest

import yaml

from dmcore import rulings
from dmcore.engine import CombatLockError, EngineError, PendingAttackError
from dmcore.scenario import Scenario, load_scenario

from ._util import FakeRoller, BaseTest, make_campaign
from .test_dicebound import dock, townsman_here

HERE = os.path.dirname(__file__)
DOCK_YAML = os.path.join(HERE, "python_games", "scenarios", "nightmare_dicebound.yaml")
EMBER = os.path.join(HERE, "python_games", "scenarios", "ember_hollow.yaml")


class TestCharlesPool(BaseTest):
    """Charles rolls four dice, each a d4, every round."""

    def test_charles_carries_four_d4(self):
        _, eng, _ = dock()
        dice = eng._resolve("pc").data["dice"]
        self.assertEqual(len(dice), 4)
        self.assertEqual([len(d["faces"]) for d in dice], [4, 4, 4, 4])

    def test_system_pool_is_four_d4(self):
        _, eng, _ = dock()
        rules = eng._rules()
        self.assertEqual((rules["die_count"], rules["die_sides"]), (4, 4))
        self.assertEqual(rulings.die_kind(rules, "pool")["sides"], 4)

    def test_a_round_rolls_four_d4_faces(self):
        _, eng, _ = dock()
        eng.roller = FakeRoller(faces=[1, 2, 3, 4])
        eng.roll_round("pc")
        result = next(r for r in reversed(eng._results) if r.get("kind") == "roll_round")
        self.assertEqual(len(result["shown"]), 4)

    def test_the_scenario_is_authored_with_valid_d4_faces(self):
        sc = load_scenario(DOCK_YAML)
        hard = [i for i in sc.validate() if not i.startswith("warning:")]
        self.assertEqual(hard, [])


def _stage_standoff(eng):
    """The Townsman has noticed the party; his first swing is not open yet."""
    loc = eng.campaign.entities.get(eng.campaign.current_location)
    if loc is not None:
        loc.data["environment"] = "lit"
    townsman_here(eng)
    pc = eng._resolve("pc")
    eng._ensure_fight(pc)
    pc.data["pool"] = {"Vision": 2, "Insight": 2, "Brawn": 1}
    return pc


def _open_swing(eng):
    pc = eng._resolve("pc")
    eng.roller = FakeRoller(faces=[10, 1])
    return eng.begin_pending_attack(pc, "red townsman")


class TestCombatLock(BaseTest):

    def test_not_in_combat_before_a_foe_notices(self):
        _, eng, _ = dock()
        phase = eng.phase("pc")
        self.assertFalse(phase["in_combat"])
        self.assertEqual(phase["phase"], "exploration")
        self.assertEqual(phase["blocked"], [])
        self.assertIsNone(phase["reason"])

    def test_noncombat_verbs_are_open_out_of_combat(self):
        _, eng, _ = dock()
        eng._resolve("pc").data["pool"] = {"Vision": 2, "Insight": 2}
        eng.roller = FakeRoller(faces=[20])
        eng.read("pc", "jamersons-letter")
        eng.study_mark("pc", "barrel")
        eng.recall_mark("pc", "barrel")

    def test_standoff_blocks_noncombat_verbs(self):
        _, eng, _ = dock()
        pc = _stage_standoff(eng)
        before = (dict(pc.data["pool"]), len(eng.campaign.roll_log))
        for call in (
            lambda: eng.read("pc", "jamersons-letter"),
            lambda: eng.study_mark("pc", "barrel"),
            lambda: eng.recall_mark("pc", "barrel"),
            lambda: eng.talk("pc", "ask"),
            lambda: eng.take("pc", "crowbar"),
        ):
            with self.assertRaises(CombatLockError) as raised:
                call()
            self.assertEqual(str(raised.exception), "Not while the Red Townsman is on you")
            self.assertEqual(raised.exception.player_message,
                             "Not while the Red Townsman is on you.")
            self.assertIsInstance(raised.exception, EngineError)
        # A refusal changes nothing: no pool spent, no roll made.
        self.assertEqual((dict(pc.data["pool"]), len(eng.campaign.roll_log)), before)

    def test_open_swing_blocks_noncombat_verbs(self):
        _, eng, _ = dock()
        _stage_standoff(eng)
        _open_swing(eng)
        for call in (
            lambda: eng.read("pc", "jamersons-letter"),
            lambda: eng.study_mark("pc", "barrel"),
            lambda: eng.recall_mark("pc", "barrel"),
        ):
            with self.assertRaises(CombatLockError):
                call()

    def test_combat_and_either_verbs_still_work(self):
        _, eng, _ = dock(armed=True)
        pc = _stage_standoff(eng)
        # combat: readying the knife is a combat verb and is not locked out.
        eng.equip("pc", "knife")
        self.assertIn("knife", pc.data.get("hands") or [])
        # either: glance, and rolling the next round (which opens the swing).
        eng.glance("pc")
        eng.roller = FakeRoller(faces=[1, 2, 3, 4])
        eng.roll_round("pc", tick_clock=False)

    def test_retagging_a_verb_lifts_the_lock_for_that_verb(self):
        _, eng, _ = dock()
        pc = _stage_standoff(eng)
        pc.data["verb_phase"] = {"read": "either"}
        eng.read("pc", "jamersons-letter")
        with self.assertRaises(CombatLockError):
            eng.study_mark("pc", "barrel")
        self.assertEqual(eng.verb_phase("read", "pc"), "either")
        self.assertEqual(eng.verb_phase("study", "pc"), "noncombat")  # session alias

    def test_retagging_a_combat_verb_noncombat_locks_it(self):
        _, eng, _ = dock()
        pc = _stage_standoff(eng)
        pc.data["verb_phase"] = {"look": "noncombat"}
        with self.assertRaises(CombatLockError):
            eng.look("pc")

    def test_lock_lifts_when_the_foe_is_gone(self):
        _, eng, _ = dock()
        pc = _stage_standoff(eng)
        with self.assertRaises(CombatLockError):
            eng.read("pc", "jamersons-letter")
        foe = eng._resolve("enemy-Red Townsman")
        foe.data["hp"] = 0  # dead
        eng._settle_threat()
        self.assertFalse(eng.phase("pc")["in_combat"])
        eng.read("pc", "jamersons-letter")

    def test_lock_lifts_when_the_foe_leaves_the_place(self):
        _, eng, _ = dock()
        _stage_standoff(eng)
        eng._resolve("enemy-Red Townsman").data["location"] = "somewhere-else"
        self.assertFalse(eng.phase("pc")["in_combat"])
        eng.read("pc", "jamersons-letter")

    def test_a_staged_blow_is_combat_even_without_the_threat_flag(self):
        _, eng, _ = dock()
        pc = _stage_standoff(eng)
        _open_swing(eng)
        eng._scene(pc)["threat"] = False
        self.assertTrue(eng.phase("pc")["in_combat"])
        self.assertTrue(eng.phase("pc")["pending_attack"])
        with self.assertRaises(CombatLockError):
            eng.read("pc", "jamersons-letter")

    def test_phase_query_lists_the_verbs(self):
        _, eng, _ = dock()
        _stage_standoff(eng)
        phase = eng.phase("pc")
        self.assertEqual(phase["phase"], "combat")
        self.assertEqual([f["name"] for f in phase["foes"]], ["Red Townsman"])
        self.assertEqual(phase["reason"], "Not while the Red Townsman is on you.")
        self.assertEqual(phase["round"], 1)
        self.assertEqual(
            phase["blocked"],
            ["read", "recall_mark", "study_mark", "take", "talk"],
        )
        self.assertEqual(phase["verbs"]["strike"], {"phase": "combat", "allowed": True})
        self.assertEqual(phase["verbs"]["look"], {"phase": "either", "allowed": True})
        self.assertEqual(phase["verbs"]["read"], {"phase": "noncombat", "allowed": False})
        self.assertIn("equip", phase["allowed"])

    def test_the_action_path_returns_the_same_refusal(self):
        from dmcore.session import execute_action
        _, eng, _ = dock()
        _stage_standoff(eng)
        with self.assertRaises(CombatLockError) as raised:
            execute_action({"type": "read", "actor": "pc", "item": "jamersons-letter"}, eng)
        self.assertEqual(raised.exception.player_message, "Not while the Red Townsman is on you.")
        with self.assertRaises(CombatLockError):
            execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, eng)

    def test_existing_pending_attack_refusals_are_unchanged(self):
        _, eng, _ = dock(armed=True)
        _stage_standoff(eng)
        _open_swing(eng)
        with self.assertRaises(PendingAttackError):
            eng.equip("pc", "knife")

    def test_other_rulesets_are_unaffected(self):
        _, eng, _ = make_campaign(EMBER)
        self.assertEqual(eng.verb_phase_table("pc"), {})
        self.assertEqual(eng.phase("pc")["blocked"], [])
        self.assertEqual(eng.phase("pc")["verbs"], {})


class TestVerbPhaseAuthoring(unittest.TestCase):

    def _scenario(self, extra):
        with open(DOCK_YAML, encoding="utf-8") as fh:
            data = yaml.safe_load(fh)
        data.update(extra)
        return data

    def test_scenario_verb_phase_reaches_the_party(self):
        with tempfile.TemporaryDirectory() as tmp:
            from ._util import copy_scenario
            path = copy_scenario(DOCK_YAML, tmp, "dock.yaml")
            data = self._scenario({"verb_phase": {"read": "either", "study": "combat"}})
            with open(path, "w", encoding="utf-8") as fh:
                yaml.safe_dump(data, fh, sort_keys=False, allow_unicode=True)
            _, eng, _ = make_campaign(path)
        self.assertEqual(eng.verb_phase("read", "pc"), "either")
        self.assertEqual(eng.verb_phase("study_mark", "pc"), "combat")
        self.assertEqual(eng.verb_phase("talk", "pc"), "noncombat")

    def test_validation_refuses_unknown_verbs_and_phases(self):
        base = load_scenario(DOCK_YAML)
        self.assertEqual([i for i in base.validate() if "verb_phase" in i], [])
        base.verb_phase = {"dance": "either", "read": "sometimes"}
        issues = [i for i in base.validate() if "verb_phase" in i]
        self.assertEqual(len(issues), 2)
        self.assertTrue(any("unknown verb" in i for i in issues))
        self.assertTrue(any("must be one of" in i for i in issues))

    def test_system_table_is_in_the_catalog_and_normalises(self):
        rules = rulings.merge_rules("dice", {"verb_phase": {"read": "either", "x": "bogus"}})
        self.assertEqual(rules["verb_phase"]["read"], "either")
        self.assertEqual(rules["verb_phase"]["talk"], "noncombat")
        self.assertNotIn("x", rules["verb_phase"])
        ids = [s["id"] for s in rulings.catalog_for("dice")]
        self.assertIn("combat_lock", ids)
        self.assertNotIn("combat_lock", [s["id"] for s in rulings.catalog_for("d20")])
