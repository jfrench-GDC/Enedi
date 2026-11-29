"""The dicebound economy (decision D-013).

The one property these tests must pin: **a card play that the pool cannot afford, or a
card the player does not hold, is *rejected* and leaves the world unchanged** — the same
boundary as an impossible transfer in Ember-Lite. The engine is the source of truth; the
player (or AI) only *proposes* a play. Also covered: the die model (blank faces, combined
faces, the per-face cap), rolling a round into a pool, and spending single vs combined
attribute costs.
"""
import copy
import unittest

from dmcore.dice import (Die, face_points, normalise_face, FACE_CAP,
                         attribute_points, POINT_BUDGET)
from dmcore.gate import Gate, modifier_for
from dmcore.engine import (Engine, EngineError, ItemNotFoundError, AbilityNotFoundError,
                          UnaffordableError, PendingAttackError, NoPendingAttackError,
                          ReactionError, NotHereError)
from dmcore.scenario import load_scenario, member_dice, dice_attributes
from ._util import make_campaign, FakeRoller, signature, BaseTest

DOCK = "scenarios/nightmare_dicebound.yaml"


def dock(armed=False):
    sc, eng, store = make_campaign(DOCK)
    if armed:
        # Combat setup has already found the tools. A tucked item cannot be
        # pocketed straight off the dock.
        eng._scene(eng._resolve("pc"))["revealed"] = ["knife", "crowbar", "lantern"]
        for item in ("knife", "crowbar", "lantern"):
            eng.take("pc", item)
    return sc, eng, store


# --------------------------------------------------------------------------- #
# The die model
# --------------------------------------------------------------------------- #
class TestDie(unittest.TestCase):
    def test_face_points_counts_parts(self):
        self.assertEqual(face_points({"Brawn": 3}), 3)
        self.assertEqual(face_points({"Brawn": 2, "Finesse": 1}), 3)  # combined, counted together
        self.assertEqual(face_points({}), 0)            # blank
        self.assertEqual(face_points(0), 0)             # blank token
        self.assertEqual(face_points("blank"), 0)       # blank token

    def test_blank_face_is_zero_and_kept(self):
        d = Die("glass", faces=[{"Finesse": 1}, "blank"])
        self.assertEqual(d.sides, 2)
        self.assertEqual(d.total_points, 1)
        self.assertEqual(d.roll_face(2), {})            # the blank face shows nothing

    def test_per_face_cap_is_enforced(self):
        self.assertTrue(Die("bad", faces=[{"Brawn": 4}]).validate(), "4 on a face must fail")
        self.assertFalse(Die("ok", faces=[{"Brawn": 3}]).validate(), "3 is the cap, not over it")
        self.assertFalse(Die("ok", faces=[{"Brawn": 2, "Finesse": 1}]).validate(), "combined, still <= cap")

    def test_roll_face_wraps_out_of_range(self):
        d = Die("x", faces=[{"Brawn": 1}, {"Finesse": 1}, {"Vision": 1}])
        self.assertEqual(d.roll_face(1), {"Brawn": 1})
        self.assertEqual(d.roll_face(4), {"Brawn": 1})   # (4-1) % 3 == 0 -> face[0]

    def test_scenario_dice_validate_clean(self):
        sc, _, _ = dock()
        for die in member_dice(sc.party[0]):
            self.assertEqual(die.validate(), [], f"die {die.id} should be valid: {die.validate()}")
        # and the cards' attributes are all reachable by some face
        attrs = dice_attributes(member_dice(sc.party[0]))
        self.assertTrue({"Brawn", "Finesse", "Vision", "Resolve"} <= attrs)
        self.assertNotIn("Sanity", attrs)
        totals = attribute_points(member_dice(sc.party[0]))
        self.assertEqual(sum(totals.values()), POINT_BUDGET)


# --------------------------------------------------------------------------- #
# Rolling a round into a pool
# --------------------------------------------------------------------------- #
class TestRollRound(BaseTest):
    def test_round_builds_pool_from_faces(self):
        _, eng, _ = dock()
        # iron lands on face[0] = {Brawn:3}; glass on face[0] = {Finesse:1}
        eng.roller = FakeRoller(faces=[1, 1])
        pool = eng.roll_round("pc")
        self.assertEqual(pool, {"Brawn": 3, "Finesse": 1})

    def test_faces_are_stable_between_rounds(self):
        _, eng, _ = dock()
        ent = eng._resolve("pc")
        before = copy.deepcopy(ent.data["dice"])
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        eng.roller = FakeRoller(faces=[4, 6])     # a different roll, same faces
        eng.roll_round("pc")
        self.assertEqual(ent.data["dice"], before)  # re-rolling changes outcomes, not the die

    def test_pool_is_stored_on_entity(self):
        _, eng, _ = dock()
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["pool"], {"Brawn": 3, "Finesse": 1})

    def test_blank_face_contributes_nothing(self):
        _, eng, _ = dock()
        # glass value 5 -> (5-1)%6 = 4 -> a blank face; iron value 7 -> face[0] {Brawn:3}
        eng.roller = FakeRoller(faces=[7, 5])
        pool = eng.roll_round("pc")
        self.assertEqual(pool, {"Brawn": 3})
        self.assertNotIn("Finesse", pool)


# --------------------------------------------------------------------------- #
# Spending the pool on card abilities
# --------------------------------------------------------------------------- #
class TestUseAbility(BaseTest):
    def _roll_one_round(self, eng):
        eng.roller = FakeRoller(faces=[1, 1])
        return eng.roll_round("pc")  # -> {Brawn: 3, Finesse: 1}

    def test_single_attribute_spend(self):
        _, eng, _ = dock(armed=True)
        self._roll_one_round(eng)
        r = eng.use_ability("pc", "crowbar", "pry")
        # effect: grant coins + a journal entry; the Brawn point is spent
        self.assertIn("granted", r)
        self.assertTrue(eng.has_item("pc", "coins"))
        coins = eng._find_item(eng._resolve("pc"), "coins")
        self.assertIsInstance(coins, dict)
        self.assertEqual(coins.get("id"), "coins")
        self.assertEqual(eng._resolve("pc").data["pool"], {"Brawn": 2, "Finesse": 1})
        self.assertTrue(any(ev.type == "ability_used" for ev in eng.campaign.event_log))
        # the journal entry was recorded as a character fact
        self.assertTrue(any("Cargo Dispatch" in f.text for f in eng.campaign.facts))

    def test_combined_attribute_spend(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 1}  # combined spend
        # hard_stab is now a *gated* strike: a Finesse/cut check vs the Marauder, whose
        # cut-resistance bends the DC. d20 16 + Finesse proficiency 1 = 17 >= DC 15.
        eng.roller = FakeRoller(faces=[16, 5])
        before = eng._resolve("enemy-Night Marauder").hp
        r = eng.use_ability("pc", "knife", "hard_stab", target="night marauder")  # Finesse 1 + Brawn 1
        self.assertEqual(r["cost"], {"Finesse": 1, "Brawn": 1})
        self.assertEqual(r["result"], "success")
        # the *target* bent the gate: base 14 + cut-resist 1 = DC 15
        self.assertEqual(r["gate"]["target_mod"], 1)
        self.assertEqual(r["gate"]["effective_dc"], 15)
        self.assertEqual(eng._resolve("enemy-Night Marauder").hp, before - 4)
        self.assertEqual(eng._resolve("pc").data["pool"], {"Brawn": 2})  # both spent

    def test_miss_still_spends_the_dice(self):
        # A gate *fail* still commits the cost: the pool is drained even though nothing lands.
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 1}
        eng.roller = FakeRoller(faces=[1])   # d20 1 + prof 1 = 2 << DC 15 -> fail
        eng.use_ability("pc", "knife", "hard_stab", target="night marauder")
        self.assertEqual(eng._resolve("pc").data["pool"], {"Brawn": 2})  # the Finesse was spent
        self.assertEqual(eng._resolve("enemy-Night Marauder").hp, 6)     # ...but it landed nothing


    def test_check_success_applies_effect(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[15])     # d20 15 + Vision prof 1 >= the foggy DC
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["result"], "success")
        self.assertEqual(eng._resolve("pc").data["sanity"], 4)  # +1
        self.assertEqual(eng._resolve("pc").data["pool"], {})    # the Vision point spent

    def test_check_fail_applies_fail_effect_but_still_spends(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[3])      # d20 3 < DC 12 -> fail
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["result"], "fail")
        self.assertEqual(eng._resolve("pc").data["sanity"], 2)  # -1
        self.assertEqual(eng._resolve("pc").data["pool"], {})   # the dice are committed either way


# --------------------------------------------------------------------------- #
# The situational gate (decision D-013 / open question O-019)
# --------------------------------------------------------------------------- #
class TestGate(unittest.TestCase):
    """The gate is a pure, derived DC: base + environment + target - choice, with the
    actor's proficiency added to the d20. No modifiers -> the old flat check."""

    def test_no_modifiers_is_the_flat_check(self):
        g = Gate(base=12, ability="Vision", tag="perception")
        self.assertEqual(g.effective_dc, 12)
        self.assertEqual(g.resolve(12).outcome, "success")  # 12 >= 12
        self.assertEqual(g.resolve(11).outcome, "fail")     # 11 < 12, no band

    def test_environment_and_target_add(self):
        # fog raises a Vision gate; a solid-ish target resists 'cut'. One table, two axes.
        g = Gate(base=12, ability="Vision", tag="perception",
                 environment={"Vision": 2}, target={"cut": 1, "Vision": 3})
        self.assertEqual(g.env_mod, 2)      # tag 'perception' misses -> falls back to ability
        self.assertEqual(g.target_mod, 3)   # 'perception' misses -> falls back to 'Vision'
        self.assertEqual(g.effective_dc, 17)  # 12 + 2 + 3

    def test_partial_band(self):
        g = Gate(base=14, partial=3)        # band is [11, 14)
        self.assertEqual(g.resolve(14).outcome, "success")
        self.assertEqual(g.resolve(13).outcome, "partial")
        self.assertEqual(g.resolve(11).outcome, "partial")
        self.assertEqual(g.resolve(10).outcome, "fail")

    def test_per_point_lowers_the_dc(self):
        # pouring more of the check attribute into the action shifts the success numbers
        g = Gate(base=12, per_point=2, spent=2)
        self.assertEqual(g.spent_mod, -4)
        self.assertEqual(g.effective_dc, 8)   # 12 - 4

    def test_proficiency_is_added_to_the_roll(self):
        g = Gate(base=12, proficiency=3)
        self.assertEqual(g.resolve(9).outcome, "success")  # 9 + 3 = 12 >= 12
        self.assertEqual(g.resolve(8).outcome, "fail")     # 8 + 3 = 11 < 12

    def test_dc_floor_is_one(self):
        g = Gate(base=2, per_point=3, spent=3)  # 2 - 9 -> floored at 1
        self.assertEqual(g.effective_dc, 1)


class TestSituationalGate(BaseTest):
    """The gate, wired through the engine: the Dock's fog and the Marauder's cut
    resistance actually bend the DC of the player's checks."""

    def test_fog_bends_the_vision_gate(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[15])   # d20 15 + Vision prof 1 = 16 >= DC 14
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["gate"]["env_mod"], 2)        # the Dock's fog
        self.assertEqual(r["gate"]["effective_dc"], 14)  # base 12 + 2
        self.assertEqual(r["result"], "success")

    def test_marauder_resist_bends_the_cut_gate(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Finesse": 1, "Brawn": 1}
        eng.roller = FakeRoller(faces=[16])   # d20 16 + Finesse prof 1 = 17 >= DC 15
        r = eng.use_ability("pc", "knife", "hard_stab", target="night marauder")
        self.assertEqual(r["gate"]["target_mod"], 1)     # the Marauder resists 'cut'
        self.assertEqual(r["gate"]["effective_dc"], 15)  # base 14 + 1
        self.assertEqual(r["result"], "success")

    def test_partial_band_fires_the_partial_effect(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[11])   # d20 11 + prof 1 = 12, inside [11, 14)
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["result"], "partial")
        # the near-miss effect (a glimpse) fires, not the full success or the fail swing
        self.assertTrue(any("glimpse" in f.text for f in eng.campaign.facts))
        self.assertEqual(eng._resolve("pc").data["sanity"], 3)  # partial: no sanity swing

    def test_a_flat_check_when_nothing_modifies_it(self):
        # fork-robustness: with no environment/target/proficiency, a check reduces to the
        # old 1d20-vs-DC. A fresh campaign with an empty location has no modifiers.
        _, eng, _ = dock(armed=True)
        eng.campaign.current_location = None  # no fog, no environment
        eng._resolve("pc").data["proficiency"] = {}  # strip the investigator's bonuses
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[12])
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["gate"]["env_mod"], 0)
        self.assertEqual(r["gate"]["effective_dc"], 12)  # base only
        self.assertEqual(r["result"], "success")  # 12 >= 12


# --------------------------------------------------------------------------- #
# Rejections leave the world unchanged — the headline property
# --------------------------------------------------------------------------- #
class TestRejections(BaseTest):
    def test_not_in_hand_is_rejected(self):
        _, eng, _ = dock()
        before = signature(eng.campaign)
        with self.assertRaises(ItemNotFoundError):
            eng.use_ability("pc", "coins", "pry")        # 'coins' is not in the hand yet
        self.assertEqual(before, signature(eng.campaign))

    def test_unknown_ability_is_rejected(self):
        _, eng, _ = dock(armed=True)
        before = signature(eng.campaign)
        with self.assertRaises(AbilityNotFoundError):
            eng.use_ability("pc", "knife", "teleport")   # the knife has no such ability
        self.assertEqual(before, signature(eng.campaign))

    def test_unaffordable_is_rejected_and_unchanged(self):
        _, eng, _ = dock(armed=True)
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")                             # pool {Brawn: 3, Finesse: 1}
        # The strike leaves the Marauder alive, so it answers: gate 16 succeeds, its
        # counterattack d20 5 misses. Resolve that before testing the next play.
        eng.roller = FakeRoller(faces=[16, 5])
        eng.use_ability("pc", "knife", "hard_stab", target="night marauder")  # spends the Finesse
        eng.resolve_pending("pc")
        before = signature(eng.campaign)
        with self.assertRaises(UnaffordableError):
            eng.use_ability("pc", "knife", "quick_slash", target="night marauder")  # no Finesse left
        self.assertEqual(before, signature(eng.campaign))  # the world did not move


# --------------------------------------------------------------------------- #
# The enemy's answer: a pending attack + a dice-powered reaction window
# --------------------------------------------------------------------------- #
class TestCombatLoop(BaseTest):
    """When the player strikes a living enemy, the enemy's d20 is rolled *and shown*
    but not resolved; the player may spend leftover dice on a defence reaction, then
    resolve. Damage is rolled only on a hit. A killing blow provokes nothing."""

    def _stage(self, eng, foe_d20, pool):
        """Set the pool and stage one counterattack from the Marauder."""
        eng._resolve("pc").data["pool"] = pool
        eng.roller = FakeRoller(faces=[foe_d20])
        return eng.begin_pending_attack(eng._resolve("pc"), "night marauder")

    def test_counterattack_is_staged_not_instant(self):
        _, eng, _ = dock()
        p = self._stage(eng, foe_d20=10, pool={"Brawn": 1})
        # The d20 is visible now...
        self.assertEqual(p["d20"], 10)
        self.assertEqual(p["ac"], 10)            # the pc's AC
        self.assertEqual(p["attacker_name"], "Night Marauder")
        self.assertTrue(p["would_hit"])          # 10 + 0 >= 10
        # ...but nothing has been dealt yet.
        self.assertEqual(eng._resolve("pc").hp, 8)
        self.assertIn("pending_attack", eng._resolve("pc").data)

    def test_reaction_raises_ac_and_can_dodge_a_would_be_hit(self):
        _, eng, _ = dock()
        self._stage(eng, foe_d20=10, pool={"Brawn": 1})  # would hit AC 10
        p = eng.react("pc", "block")            # Brawn 1 -> +2 AC
        self.assertEqual(p["effective_ac"], 12)
        self.assertFalse(p["would_hit"])        # 10 < 12 now
        self.assertEqual(eng._resolve("pc").data["pool"], {})  # the Brawn was spent

    def test_unaffordable_reaction_is_rejected(self):
        _, eng, _ = dock()
        self._stage(eng, foe_d20=10, pool={"Finesse": 1})  # can't pay Brawn 1 for Block
        before = signature(eng.campaign)
        with self.assertRaises(UnaffordableError):
            eng.react("pc", "block")
        self.assertEqual(before, signature(eng.campaign))

    def test_cannot_use_a_reaction_twice(self):
        _, eng, _ = dock()
        self._stage(eng, foe_d20=10, pool={"Brawn": 3})
        eng.react("pc", "block")
        with self.assertRaises(ReactionError):
            eng.react("pc", "block")

    def test_resolve_rolls_damage_only_on_a_hit(self):
        _, eng, _ = dock()
        # d20 2 misses AC 10: no damage die is rolled at all.
        self._stage(eng, foe_d20=2, pool={"Brawn": 1})
        res = eng.resolve_pending("pc")
        self.assertFalse(res["hit"])
        self.assertEqual(res["damage"], 0)
        self.assertEqual(res["damage_dice"], [])
        self.assertEqual(eng._resolve("pc").hp, 8)
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))

    def test_resolve_deals_the_rolled_damage(self):
        _, eng, _ = dock()
        eng._resolve("pc").data["pool"] = {"Brawn": 1}
        # d20 15 hits AC 10; the Marauder's 1d4 then rolls a 3.
        eng.roller = FakeRoller(faces=[15, 3])
        eng.begin_pending_attack(eng._resolve("pc"), "night marauder")
        before = eng._resolve("pc").hp
        res = eng.resolve_pending("pc")
        self.assertTrue(res["hit"])
        self.assertEqual(res["damage"], 3)
        self.assertEqual(res["damage_dice"], [3])
        self.assertEqual(eng._resolve("pc").hp, before - 3)

    def test_pending_blocks_further_actions(self):
        _, eng, _ = dock()
        self._stage(eng, foe_d20=10, pool={"Finesse": 1})
        with self.assertRaises(PendingAttackError):
            eng.use_ability("pc", "knife", "quick_slash", target="night marauder")
        with self.assertRaises(PendingAttackError):
            eng.roll_round("pc")

    def test_react_without_pending_is_rejected(self):
        _, eng, _ = dock()
        with self.assertRaises(NoPendingAttackError):
            eng.react("pc", "block")
        with self.assertRaises(NoPendingAttackError):
            eng.resolve_pending("pc")

    def test_killing_blow_produces_no_counterattack(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 1}
        eng._resolve("enemy-Night Marauder").data["hp"] = 2  # hard_stab's 4 damage will kill it
        eng.roller = FakeRoller(faces=[16])  # gate d20 16 + Finesse 1 = 17 >= DC 15
        r = eng.use_ability("pc", "knife", "hard_stab", target="night marauder")
        self.assertIsNone(r.get("pending_attack"))        # the foe is down; it cannot answer
        self.assertFalse(eng._resolve("enemy-Night Marauder").alive())
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))


class TestD016(BaseTest):
    """The rules pass Open Code never applied: Resolve, a 10-point face budget,
    proficiency derived from those points, crits add force, excess spend is a
    capped d20 bonus, and a short spend changes nothing."""

    def test_proficiency_comes_from_the_faces(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        self.assertEqual(pc.data["proficiency"], {"Brawn": 2, "Finesse": 1, "Vision": 1})
        self.assertNotIn("Sanity", attribute_points(pc.data["dice"]))
        self.assertEqual(attribute_points(pc.data["dice"])["Resolve"], 1)
        self.assertFalse(pc.data["dice_chosen"])
        self.assertEqual(pc.inventory, [])

    def test_crit_adds_the_spent_attribute_to_the_listed_damage(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Brawn": 1, "Finesse": 1}
        eng.roller = FakeRoller(faces=[20])
        before = eng._resolve("enemy-Night Marauder").hp
        r = eng.use_ability("pc", "knife", "hard_stab", target="night marauder")
        self.assertEqual(r["result"], "crit")
        self.assertEqual(r["gate"]["force"], 1)          # the Finesse that was committed
        self.assertEqual(r["damage"], 5)                 # listed 4 + force 1
        self.assertEqual(eng._resolve("enemy-Night Marauder").hp, before - 5)
        # the cut resistance raised the DC; it did not shave the crit's damage
        self.assertEqual(r["gate"]["target_mod"], 1)

    def test_a_normal_hit_keeps_the_listed_damage(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Brawn": 1, "Finesse": 1}
        eng.roller = FakeRoller(faces=[16])
        r = eng.use_ability("pc", "knife", "hard_stab", target="night marauder")
        self.assertEqual(r["result"], "success")
        self.assertEqual(r["gate"]["target_mod"], 1)
        self.assertEqual(r["damage"], 4)

    def test_excess_spend_is_capped_at_three(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Brawn": 1, "Finesse": 6}
        # 11 + Finesse proficiency 1 + capped excess 3 = 15, which just clears DC 15.
        # An uncapped +5 would have made 17. The extra Finesse is still spent.
        eng.roller = FakeRoller(faces=[11])
        r = eng.use_ability("pc", "knife", "hard_stab", target="night marauder",
                            spend={"Finesse": 6, "Brawn": 1})
        self.assertEqual(r["gate"]["excess"], 3)
        self.assertEqual(r["gate"]["total"], 15)
        self.assertEqual(r["result"], "success")
        self.assertEqual(r["cost"], {"Finesse": 6, "Brawn": 1})
        self.assertEqual(eng._resolve("pc").data["pool"], {})

    def test_spend_below_the_cost_changes_nothing(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 3}
        before = signature(eng.campaign)
        with self.assertRaises(UnaffordableError):
            eng.use_ability("pc", "knife", "hard_stab", target="night marauder",
                            spend={"Finesse": 0, "Brawn": 1})
        self.assertEqual(before, signature(eng.campaign))

    def test_a_bad_forge_changes_nothing(self):
        _, eng, _ = dock()
        before = signature(eng.campaign)
        with self.assertRaises(EngineError):
            eng.set_dice("pc", [
                {"id": "iron", "faces": [{"Brawn": 3}] * 6},
                {"id": "glass", "faces": ["blank"] * 6},
            ])
        self.assertEqual(before, signature(eng.campaign))

    def test_take_moves_a_dock_item_into_the_hand(self):
        _, eng, _ = dock()
        self.assertFalse(eng.has_item("pc", "knife"))
        with self.assertRaises(NotHereError):
            eng.take("pc", "knife")
        eng._scene(eng._resolve("pc"))["revealed"] = ["knife"]
        eng.take("pc", "knife")
        self.assertTrue(eng.has_item("pc", "knife"))
        with self.assertRaises(NotHereError):
            eng.take("pc", "knife")


if __name__ == "__main__":
    unittest.main()
