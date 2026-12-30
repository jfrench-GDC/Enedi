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
from pathlib import Path

from dmcore.dice import (Die, face_points, normalise_face, FACE_CAP,
                         proficiency_from_dice,
                         FACE_POINT_BOSS, FACE_POINT_CHECK, FACE_POINT_COMBAT,
                         QUILP_SEED_POINTS, attribute_points, POINT_BUDGET,
                         conform_dice, validate_character_dice, dice_shape)
from dmcore.gate import Gate, modifier_for
from dmcore.engine import (Engine, EngineError, ActorDownError, ItemNotFoundError,
                          AbilityNotFoundError, UnaffordableError, PendingAttackError,
                          NoPendingAttackError, ReactionError, ReactionSpentError, NotHereError, NotInHandError,
                          HandNotReadyError)
from dmcore.scenario import load_scenario, member_dice, dice_attributes
from ._util import make_campaign, FakeRoller, signature, BaseTest

DOCK = str(Path(__file__).resolve().parent / "python_games" / "scenarios" / "nightmare_dicebound.yaml")


def dock(armed=False):
    sc, eng, store = make_campaign(DOCK)
    if armed:
        # Combat setup has already found the tools. The knife was talked off
        # the skiffman's belt; the rest were found on the dock. Stow after
        # take so the pack is stocked and hands start empty for the test.
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["crowbar", "lantern"]
        for item in ("crowbar", "lantern"):
            eng.take("pc", item)
            eng.unequip("pc", item)
        eng.add_item("pc", "knife")
        blade = eng._world_item("knife")
        if blade is not None:
            blade.data["at"] = None
            blade.data["held_by"] = "pc"
    return sc, eng, store


def townsman_here(eng, hp=6):
    """Stage a test target without changing the authored encounter schedule.

    Default HP is raised above the authored dock pacing (3) so combat math
    fixtures stay durable unless a test opts into the live value.
    """
    foe = eng._resolve("enemy-Red Townsman")
    foe.data["location"] = eng.campaign.current_location
    foe.data["hp"] = hp
    foe.data["max_hp"] = max(int(foe.data.get("max_hp") or 0), hp)
    return foe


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
        # Live book face_cap is 1; pass an explicit cap when pinning the Die helper.
        self.assertTrue(Die("bad", faces=[{"Brawn": 2}]).validate(face_cap=1), "2 on a face must fail")
        self.assertFalse(Die("ok", faces=[{"Brawn": 1}]).validate(face_cap=1), "1 is the cap")
        self.assertTrue(Die("bad", faces=[{"Brawn": 1, "Finesse": 1}]).validate(face_cap=1),
                        "combined over the cap must fail")

    def test_roll_face_wraps_out_of_range(self):
        d = Die("x", faces=[{"Brawn": 1}, {"Finesse": 1}, {"Vision": 1}])
        self.assertEqual(d.roll_face(1), {"Brawn": 1})
        self.assertEqual(d.roll_face(4), {"Brawn": 1})   # (4-1) % 3 == 0 -> face[0]

    def test_scenario_dice_validate_clean(self):
        sc, eng, _ = dock()
        rules = eng._rules()
        dice = member_dice(sc.party[0])
        self.assertEqual(validate_character_dice(
            [d.to_dict() for d in dice], rules), [])
        for die in dice:
            self.assertEqual(die.validate(), [], f"die {die.id} should be valid: {die.validate()}")
        # One specialty die each for the four attributes under 4×d4.
        self.assertEqual([d.id for d in dice], ["iron", "glass", "bone", "ash"])
        self.assertTrue(all(len(d.faces) == 4 for d in dice))
        attrs = dice_attributes(dice)
        self.assertTrue({"Brawn", "Finesse", "Vision", "Insight"} <= attrs)
        self.assertNotIn("Sanity", attrs)
        totals = attribute_points(dice)
        self.assertEqual(sum(totals.values()), POINT_BUDGET)
        self.assertEqual(totals, {
            "Brawn": 4, "Finesse": 2, "Vision": 2, "Insight": 2,
        })
        # face_cap 1: no face may carry more than one point under the live book.
        for die in dice:
            self.assertEqual(die.validate(face_cap=int(rules.get("face_cap") or 1)), [])

    def test_rules_profile_sets_die_count_and_sides(self):
        rules = {
            "die_count": 4, "die_sides": 4, "face_cap": 3, "point_budget": 10,
            "attributes": ["Brawn", "Finesse", "Vision", "Insight"],
        }
        self.assertEqual(dice_shape(rules), (4, 4, 3, 10))
        shaped = conform_dice([
            {"id": "iron", "faces": [{"Brawn": 3}] * 6},
            {"id": "glass", "faces": ["blank"] * 6},
        ], rules)
        self.assertEqual([d["id"] for d in shaped], ["iron", "glass", "bone", "ash"])
        self.assertEqual([len(d["faces"]) for d in shaped], [4, 4, 4, 4])
        forge = [
            {"id": "iron", "faces": [{"Brawn": 3}, {"Brawn": 2}, {"Finesse": 1}, {}]},
            {"id": "glass", "faces": [{"Vision": 1}, {"Insight": 1}, {}, {}]},
            {"id": "bone", "faces": [{"Finesse": 1}, {}, {}, {}]},
            {"id": "ash", "faces": [{"Brawn": 1}, {}, {}, {}]},
        ]
        self.assertEqual(validate_character_dice(forge, rules), [])
        self.assertTrue(validate_character_dice(
            [{"id": "iron", "faces": [{"Brawn": 3}] * 6},
             {"id": "glass", "faces": ["blank"] * 6}],
            rules,
        ))

    def test_shape_change_reopens_bind(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        pc.data["dice"] = [
            {"id": "iron", "faces": [{"Brawn": 3}] * 6},
            {"id": "glass", "faces": [{"Finesse": 1}] + [{}] * 5},
        ]
        pc.data["dice_chosen"] = True
        built = eng._aligned_dice(pc)
        self.assertFalse(pc.data["dice_chosen"])
        count, sides, _, _ = dice_shape(eng._rules())
        self.assertEqual(len(built), count)
        self.assertTrue(all(len(die.get("faces") or []) == sides for die in built))


# --------------------------------------------------------------------------- #
# Rolling a round into a pool
# --------------------------------------------------------------------------- #
class TestRollRound(BaseTest):
    def test_round_builds_pool_from_faces(self):
        _, eng, _ = dock()
        # Face 1 on each die: Brawn, Finesse, Insight, Brawn.
        n = len(eng.campaign.entities["pc"].data.get("dice") or [])
        eng.roller = FakeRoller(faces=[1] * max(2, n))
        pool = eng.roll_round("pc")
        self.assertEqual(pool, {
            "Brawn": 2, "Finesse": 1, "Insight": 1,
        })
        self.assertEqual(len(eng.campaign.entities["pc"].data["dice"]), n)
        for die in eng.campaign.entities["pc"].data["dice"]:
            self.assertEqual(len(die["faces"]), len(eng.campaign.entities["pc"].data["dice"][0]["faces"]))

    def test_faces_are_stable_between_rounds(self):
        _, eng, _ = dock()
        ent = eng._resolve("pc")
        before = copy.deepcopy(ent.data["dice"])
        n = len(before)
        eng.roller = FakeRoller(faces=[1] * n)
        eng.roll_round("pc")
        eng.roller = FakeRoller(faces=[4] * n)     # a different roll, same faces
        eng.roll_round("pc")
        self.assertEqual(ent.data["dice"], before)  # re-rolling changes outcomes, not the die

    def test_pool_is_stored_on_entity(self):
        _, eng, _ = dock()
        n = len(eng.campaign.entities["pc"].data.get("dice") or [])
        eng.roller = FakeRoller(faces=[1] * n)
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["pool"], {
            "Brawn": 2, "Finesse": 1, "Insight": 1,
        })

    def test_blank_face_contributes_nothing(self):
        _, eng, _ = dock()
        # Iron hits Brawn; glass/bone/ash land on blank faces.
        eng.roller = FakeRoller(faces=[1, 4, 3, 3])
        pool = eng.roll_round("pc")
        self.assertEqual(pool, {"Brawn": 1})
        self.assertNotIn("Finesse", pool)


# --------------------------------------------------------------------------- #
# Spending the pool on card abilities
# --------------------------------------------------------------------------- #
class TestUseAbility(BaseTest):
    def _roll_one_round(self, eng):
        # Face 1 on each of four d4s → Brawn 2, Finesse 1, Insight 1.
        eng.roller = FakeRoller(faces=[1, 1, 1, 1])
        return eng.roll_round("pc")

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
        self.assertEqual(eng._resolve("pc").data["pool"], {"Brawn": 1, "Finesse": 1, "Insight": 1})
        self.assertTrue(any(ev.type == "ability_used" for ev in eng.campaign.event_log))
        # the journal entry was recorded as a character fact
        self.assertTrue(any("Harbour Log" in f.text for f in eng.campaign.facts))

    def test_combined_attribute_spend(self):
        _, eng, _ = dock(armed=True)
        townsman_here(eng)
        eng._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 1}  # combined spend
        # hard_stab is now a *gated* strike: a Finesse/cut check vs the Red Townsman, whose
        # cut-resistance bends the DC. d20 16 + Finesse proficiency 1 = 17 >= DC 15.
        eng.roller = FakeRoller(faces=[16, 3, 5])  # gate, 1d6+1 damage, counter
        before = eng._resolve("enemy-Red Townsman").hp
        r = eng.use_ability("pc", "knife", "hard_stab", target="red townsman")  # Finesse 1 + Brawn 1
        self.assertEqual(r["cost"], {"Finesse": 1, "Brawn": 1})
        self.assertEqual(r["result"], "success")
        # the *target* bent the gate: base 14 + cut-resist 1 = DC 15
        self.assertEqual(r["gate"]["target_mod"], 1)
        self.assertEqual(r["gate"]["effective_dc"], 15)
        self.assertEqual(eng._resolve("enemy-Red Townsman").hp, before - 4)
        self.assertEqual(eng._resolve("pc").data["pool"], {"Brawn": 2})  # both spent

    def test_miss_still_spends_the_dice(self):
        # A gate *fail* still commits the cost: the pool is drained even though nothing lands.
        _, eng, _ = dock(armed=True)
        townsman_here(eng)
        eng._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 1}
        eng.roller = FakeRoller(faces=[1])   # d20 1 + prof 1 = 2 << DC 15 -> fail
        eng.use_ability("pc", "knife", "hard_stab", target="red townsman")
        self.assertEqual(eng._resolve("pc").data["pool"], {"Brawn": 2})  # the Finesse was spent
        self.assertEqual(eng._resolve("enemy-Red Townsman").hp, 6)     # ...but it landed nothing


    def test_check_success_applies_effect(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng._resolve("pc").data["sanity"] = 9    # room under max_sanity 10
        eng.roller = FakeRoller(faces=[15])     # d20 15 + Vision prof 1 >= the foggy DC
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["result"], "success")
        self.assertEqual(eng._resolve("pc").data["sanity"], 10)  # +1, capped at max
        self.assertEqual(eng._resolve("pc").data["pool"], {})    # the Vision point spent

    def test_check_fail_applies_fail_effect_but_still_spends(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[3])      # d20 3 < DC 12 -> fail
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["result"], "fail")
        self.assertEqual(eng._resolve("pc").data["sanity"], 9)  # 10 - 1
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
    """The gate, wired through the engine: the Slipway's fog and the Red Townsman's
    cut resistance actually bend the DC of the player's checks."""

    def test_a_carried_light_cancels_the_fog(self):
        # The Slipway is foggy, but a lantern in hand is tier 2: fog -> dim.
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[15])   # d20 15 + Vision prof 1 = 16 >= DC 12
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["gate"]["env_mod"], 0)        # light floors the fog at dim
        self.assertEqual(r["gate"]["effective_dc"], 12)  # base only
        self.assertEqual(r["result"], "success")

    def test_fog_bends_the_vision_gate_without_a_light(self):
        _, eng, _ = dock()
        warp(eng, "the-causeway")  # fog, no open lantern
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[15])   # d20 15 + Vision prof 1 = 16 >= DC 13
        r = eng.look("pc")
        self.assertEqual(r["gate"]["env_mod"], 1)        # fog, no active light
        self.assertEqual(r["gate"]["effective_dc"], 13)  # base 12 + fog 1
        self.assertEqual(r["result"], "success")

    def test_townsman_resist_bends_the_cut_gate(self):
        _, eng, _ = dock(armed=True)
        townsman_here(eng)
        eng._resolve("pc").data["pool"] = {"Finesse": 1, "Brawn": 1}
        eng.roller = FakeRoller(faces=[16])   # d20 16 + Finesse prof 1 = 17 >= DC 15
        r = eng.use_ability("pc", "knife", "hard_stab", target="red townsman")
        self.assertEqual(r["gate"]["target_mod"], 1)     # the Red Townsman resists 'cut'
        self.assertEqual(r["gate"]["effective_dc"], 15)  # base 14 + 1
        self.assertEqual(r["result"], "success")

    def test_partial_band_fires_the_partial_effect(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        # The hand-held lantern dims the fog: DC 12, band [9, 12).
        eng.roller = FakeRoller(faces=[9])    # d20 9 + Vision proficiency 2 = 11
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["result"], "partial")
        # the near-miss effect (a glimpse) fires, not the full success or the fail swing
        self.assertTrue(any("glimpse" in f.text for f in eng.campaign.facts))
        self.assertEqual(eng._resolve("pc").data["sanity"], 10)  # partial: no sanity swing

    def test_a_flat_check_when_nothing_modifies_it(self):
        # fork-robustness: with no environment/target/proficiency, a check reduces to the
        # old 1d20-vs-DC. A fresh campaign with an empty location has no modifiers.
        _, eng, _ = dock(armed=True)
        eng.campaign.current_location = None  # no fog, no environment
        for die in eng._resolve("pc").data["dice"]:
            die["faces"] = [{} for _ in (die.get("faces") or [])]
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
        townsman_here(eng)
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        before = signature(eng.campaign)
        with self.assertRaises(UnaffordableError):
            eng.use_ability("pc", "knife", "quick_slash", target="red townsman")  # no Finesse left
        self.assertEqual(before, signature(eng.campaign))  # the world did not move


# --------------------------------------------------------------------------- #
# Dicebound enemy open: round-start pending attack + reaction window (D-015)
# --------------------------------------------------------------------------- #
class TestCombatLoop(BaseTest):
    """Enemies open at the start of a new player round while fighting. The d20 is
    rolled and shown; the player may spend leftover pool on defence, then resolve.
    Damage rolls only on a hit. Statuses can skip an open."""

    def _wake_fight(self, eng):
        # Lit place: fog/omen rolls must not steal the enemy's prescribed faces.
        loc = eng.campaign.entities.get(eng.campaign.current_location)
        if loc is not None:
            loc.data["environment"] = "lit"
        townsman_here(eng)
        eng._ensure_fight(eng._resolve("pc"))

    def _stage(self, eng, foe_d20, pool):
        """Open a fight and stage one pending blow from the Red Townsman."""
        self._wake_fight(eng)
        eng._resolve("pc").data["pool"] = pool
        eng.roller = FakeRoller(faces=[foe_d20])
        return eng.begin_pending_attack(eng._resolve("pc"), "red townsman")

    def test_townsman_intro_holds_the_swing_until_the_next_round(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        go(eng, "the-causeway", "the-town-square")
        # Standing there without a move does not notice him.
        self.assertFalse(eng._scene(eng._resolve("pc")).get("threat"))
        line = eng.wake_encounter_here("pc")
        self.assertIn("fog parts like a curtain", line.lower())
        self.assertIn("Red Townsman is here", line)
        self.assertIn("muttering scripture", line.lower())
        pc = eng._resolve("pc")
        self.assertTrue(eng._scene(pc).get("threat"))
        self.assertIsNone(pc.data.get("pending_attack"))
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 10])
        eng.roll_round("pc")
        pending = pc.data.get("pending_attack")
        self.assertIsNotNone(pending)
        self.assertEqual(pending.get("attacker_name"), "Red Townsman")

    def test_close_in_introduces_him_without_a_swing(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        eng.roller = FakeRoller(faces=[1] * 40)
        # Dock schedule: cast_off@3, fog@4, close_in@5.
        for _ in range(5):
            eng.roll_round("pc")
        pc = eng._resolve("pc")
        self.assertTrue(eng._scene(pc).get("threat"))
        self.assertIsNone(pc.data.get("pending_attack"))
        clock = next(
            r for r in reversed(eng._results) if r.get("kind") == "roll_round"
        ).get("clock") or ""
        self.assertIn("fog parts like a curtain", clock.lower())
        self.assertIn("Red Townsman is here", clock)
        eng.roll_round("pc")
        self.assertIsNotNone(pc.data.get("pending_attack"))

    def test_roll_round_opens_enemy_attack_while_fighting(self):
        _, eng, _ = dock()
        self._wake_fight(eng)
        # Four pool faces, then enemy d20 10.
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 10])
        eng.roll_round("pc")
        pending = eng._resolve("pc").data.get("pending_attack")
        self.assertIsNotNone(pending)
        self.assertEqual(pending["d20"], 10)
        self.assertEqual(pending["attacker_name"], "Red Townsman")
        self.assertTrue(pending["would_hit"])
        self.assertEqual(eng._resolve("pc").hp, 15)  # not resolved yet

    def test_hit_wakes_threat_but_does_not_stage_a_counter(self):
        _, eng, _ = dock(armed=True)
        townsman_here(eng)
        eng._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 1}
        eng.roller = FakeRoller(faces=[16, 3])  # gate + damage; no counter die
        r = eng.use_ability("pc", "knife", "hard_stab", target="red townsman")
        self.assertIsNone(r.get("pending_attack"))
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))
        self.assertTrue(eng.in_combat("pc"))

    def test_cannot_leave_once_a_foe_has_seen_you(self):
        _, eng, _ = dock()
        # The square's Red Townsman is stationed and unnoticed. Slipping past is legal.
        go(eng, "the-causeway", "the-town-square", "the-causeway", "the-dock")
        self.assertFalse(eng._scene(eng._resolve("pc")).get("threat"))
        townsman_here(eng)
        # Staged on the dock but not yet noticed — the way out is still open.
        go(eng, "the-causeway", "the-dock")
        townsman_here(eng)
        self.assertFalse(eng._foes_block_exit("pc"))
        self._wake_fight(eng)
        with self.assertRaises(EngineError) as ctx:
            eng.set_location("the-causeway")
        self.assertIn("seen you", str(ctx.exception).lower())
        self.assertEqual(eng.campaign.current_location, "the-dock")
        with self.assertRaises(EngineError) as ctx:
            eng.depart("pc")
        self.assertIn("seen you", str(ctx.exception).lower())
        self.assertEqual(eng.campaign.current_location, "the-dock")
        with self.assertRaises(EngineError) as ctx:
            eng.force_exit("pc", "the-causeway")
        self.assertIn("seen you", str(ctx.exception).lower())
        # Clear the fight; leave works again (new round after the scrap).
        foe = eng._resolve("enemy-Red Townsman")
        eng.apply_damage(foe.id, 999, source="test")
        self.assertFalse(eng.in_combat("pc"))
        self.assertFalse(eng._foes_block_exit("pc"))
        eng._resolve("pc").data.pop("moved_round", None)
        eng.set_location("the-causeway")
        self.assertEqual(eng.campaign.current_location, "the-causeway")

    def test_a_missed_swing_starts_the_fight_and_shuts_the_door(self):
        _, eng, _ = dock(armed=True)
        townsman_here(eng)
        self.assertFalse(eng._foes_block_exit("pc"))
        eng._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 1}
        eng.roller = FakeRoller(faces=[1])  # gate fail — the blow does not land
        eng.use_ability("pc", "knife", "hard_stab", target="red townsman")
        self.assertTrue(eng.in_combat("pc"))
        with self.assertRaises(EngineError) as ctx:
            eng.set_location("the-causeway")
        self.assertIn("seen you", str(ctx.exception).lower())
        self.assertEqual(eng.campaign.current_location, "the-dock")

    def test_escape_phase_may_still_depart_while_a_foe_stands(self):
        _, eng, _ = dock()
        townsman_here(eng)
        self._wake_fight(eng)
        pc = eng._resolve("pc")
        self.assertTrue(eng._impart_fact_id(pc, "abomata-fallen"))
        eng._scene(pc, create=True)["captain"] = "overboard"
        out = eng.depart("pc")
        self.assertEqual(out.get("escaped"), "boat")
        self.assertEqual(eng.campaign.status, "won")

    def test_only_one_move_per_round(self):
        _, eng, _ = dock(armed=True)
        # No light inland — fog should toll when the walk advances the round.
        pc = eng._resolve("pc")
        before = int(pc.data.get("round_token", 0) or 0)
        sanity_before = int(pc.data.get("sanity") or 0)
        eng.roller = FakeRoller(faces=[20, 20, 20, 20])  # omen rolls stay quiet
        eng.set_location("the-causeway")
        self.assertEqual(eng.campaign.current_location, "the-causeway")
        self.assertEqual(int(pc.data.get("round_token", 0) or 0), before + 1)
        self.assertEqual(pc.data.get("env_round"), pc.data.get("round_token"))
        self.assertEqual(int(pc.data.get("sanity") or 0), sanity_before - 1)
        with self.assertRaises(EngineError) as ctx:
            eng.set_location("the-town-square")
        self.assertIn("already moved", str(ctx.exception).lower())
        self.assertEqual(eng.campaign.current_location, "the-causeway")
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 20])
        eng.roll_round("pc")
        eng.set_location("the-town-square")
        self.assertEqual(eng.campaign.current_location, "the-town-square")

    def test_reaction_raises_ac_and_can_dodge_a_would_be_hit(self):
        _, eng, _ = dock()
        self._stage(eng, foe_d20=10, pool={"Brawn": 1})  # would hit AC 10
        before = len(eng.campaign.roll_log)
        p = eng.react("pc", "block")            # player die vs the standing 10
        self.assertEqual(p["d20"], 10)          # the enemy face stayed
        self.assertEqual(p["die"], "enemy")
        self.assertEqual(p["effective_ac"], 12)
        self.assertFalse(p["would_hit"])        # 10 < 12 now
        self.assertEqual(eng._resolve("pc").data["pool"], {})  # the Brawn was spent
        counter = p["last_counter"]
        self.assertTrue(counter["success"])
        self.assertEqual(counter["die"], "player")
        self.assertTrue(counter["slipped"])
        fresh = eng.campaign.roll_log[before:]
        self.assertTrue(fresh)
        self.assertTrue(all(rec.actor == "pc" for rec in fresh))
        self.assertFalse(any("attacks" in (rec.purpose or "") for rec in fresh))

    def test_failed_counter_spends_and_leaves_the_blow(self):
        _, eng, _ = dock()
        self._stage(eng, foe_d20=14, pool={"Brawn": 1, "Finesse": 1})
        eng.roller = FakeRoller(faces=[4])  # 4 + Brawn proficiency still under 14
        before = len(eng.campaign.roll_log)
        p = eng.react("pc", "block")
        self.assertEqual(p["d20"], 14)
        self.assertEqual(p["dice"], [14])
        self.assertEqual(p["defence"], 0)
        self.assertEqual(p["effective_ac"], 10)
        self.assertTrue(p["would_hit"])
        self.assertFalse(p["last_counter"]["success"])
        self.assertEqual(p["last_counter"]["die"], "player")
        self.assertEqual(p["last_counter"]["d20"], 4)
        self.assertNotIn("Brawn", eng._resolve("pc").data["pool"])
        fresh = eng.campaign.roll_log[before:]
        # The player's die, then the damage die (and any omen it draws): the failed counter
        # lands the blow (D-038).
        self.assertGreaterEqual(len(fresh), 2)
        self.assertEqual(fresh[0].actor, "pc")
        self.assertEqual(p["last_counter"]["ability"], "Brawn")
        self.assertEqual(p["last_counter"]["proficiency"], 4)
        self.assertTrue(p["resolved"])
        self.assertTrue(p["hit"])
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))
        # No second try: there is no blow left to counter.
        eng.roller = FakeRoller(faces=[19])
        with self.assertRaises(NoPendingAttackError):
            eng.react("pc", "dodge")

    def test_attribute_bonus_is_proficiency_not_defence(self):
        _, eng, _ = dock()
        # Dodge is Finesse (two unlocked faces), defence 2. 9 + 2 loses to an enemy 12.
        self._stage(eng, foe_d20=12, pool={"Finesse": 1})
        eng.roller = FakeRoller(faces=[9])
        failed = eng.react("pc", "dodge")
        self.assertEqual(failed["d20"], 12)
        self.assertFalse(failed["last_counter"]["success"])
        self.assertEqual(failed["last_counter"]["total"], 11)
        self.assertEqual(failed["last_counter"]["proficiency"], 2)
        self.assertEqual(failed["last_counter"]["excess"], 0)
        self.assertEqual(failed["defence"], 0)
        self.assertTrue(failed["would_hit"])
        self.assertEqual(eng._resolve("pc").data["pool"], {})

    def test_authored_check_sets_the_counter_dc(self):
        _, eng, _ = dock()
        self._stage(eng, foe_d20=10, pool={"Vision": 1})
        pending = eng._resolve("pc").data["pending_attack"]
        for reaction in pending["reactions"]:
            if reaction["id"] == "cover":
                reaction["check"] = {"ability": "Vision", "dc": 18}
        eng.roller = FakeRoller(faces=[10])  # 10 + Vision 1 = 11, under the authored 18
        failed = eng.react("pc", "cover")
        self.assertEqual(failed["d20"], 10)
        self.assertFalse(failed["last_counter"]["success"])
        self.assertEqual(failed["last_counter"]["ability"], "Vision")
        self.assertEqual(failed["last_counter"]["dc"], 18)
        self.assertTrue(failed["would_hit"])
        self.assertNotIn("Vision", eng._resolve("pc").data["pool"])

    def test_defence_is_the_bonus_when_a_counter_names_no_attribute(self):
        _, eng, _ = dock()
        self._stage(eng, foe_d20=10, pool={})
        pending = eng._resolve("pc").data["pending_attack"]
        pending["reactions"].append({
            "id": "parry", "name": "Parry", "defence": 2, "cost": {},
        })
        eng.roller = FakeRoller(faces=[8])  # 8 + defence 2 meets the enemy 10
        held = eng.react("pc", "parry")
        self.assertEqual(held["d20"], 10)
        self.assertEqual(held["die"], "enemy")
        self.assertTrue(held["last_counter"]["success"])
        self.assertEqual(held["last_counter"]["die"], "player")
        self.assertEqual(held["last_counter"]["total"], 10)
        self.assertEqual(held["last_counter"]["excess"], 2)
        self.assertEqual(held["effective_ac"], 12)
        self.assertFalse(held["would_hit"])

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
        self.assertEqual(eng._resolve("pc").hp, 15)
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))

    def test_resolve_deals_the_rolled_damage(self):
        _, eng, _ = dock()
        self._wake_fight(eng)
        eng._resolve("pc").data["pool"] = {"Brawn": 1}
        # d20 15 hits AC 10; the attack die (2 -> Strike), then the Townsman's 1d4 rolls a 3.
        eng.roller = FakeRoller(faces=[15, 2, 3])
        eng.begin_pending_attack(eng._resolve("pc"), "red townsman")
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
            eng.use_ability("pc", "knife", "quick_slash", target="red townsman")
        with self.assertRaises(PendingAttackError):
            eng.roll_round("pc")

    def test_react_without_pending_is_rejected(self):
        _, eng, _ = dock()
        with self.assertRaises(NoPendingAttackError):
            eng.react("pc", "block")
        with self.assertRaises(NoPendingAttackError):
            eng.resolve_pending("pc")

    def test_boss_open_rolls_two_d20_keep_highest(self):
        _, eng, _ = dock()
        foe = townsman_here(eng)
        foe.data["tier"] = "boss"
        eng._ensure_fight(eng._resolve("pc"))
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 7, 14])  # pool then boss pair
        eng.roll_round("pc")
        pending = eng._resolve("pc").data.get("pending_attack")
        self.assertEqual(pending["dice"], [7, 14])
        self.assertEqual(pending["d20"], 14)
        self.assertEqual(pending["die"], "boss")
        self.assertEqual(pending["die_label"], "Boss Die")
        self.assertTrue(pending["would_hit"])  # 14 + 0 >= AC 10

    def test_abomata_attack_table_uses_sum_of_two_d20(self):
        _, eng, _ = dock()
        boss = eng._resolve("enemy-The Bell-Horror")
        self.assertTrue(boss.data.get("attack_table"))
        self.assertTrue(boss.data.get("weak_points"))
        boss.data["location"] = "the-dock"
        eng._ensure_fight(eng._resolve("pc"))
        # pool ×4, then boss pair 10+20 = 30 → Seal-Scream band
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 10, 20])
        eng.roll_round("pc")
        pending = eng._resolve("pc").data.get("pending_attack")
        self.assertEqual(pending["dice"], [10, 20])
        self.assertEqual(pending["d20"], 20)
        self.assertEqual(pending["table_total"], 30)
        self.assertEqual(pending["attack_name"], "Seal-Scream")
        self.assertEqual(pending["damage"], "1d10")
        self.assertEqual(pending["attack_extra"].get("sanity"), -1)

    def test_abomata_body_shot_glances_weak_point_hits_full(self):
        _, eng, _ = dock(armed=True)
        boss = eng._resolve("enemy-The Bell-Horror")
        boss.data["location"] = "the-dock"
        boss.data["hp"] = 20
        pc = eng._resolve("pc")
        eng.equip("pc", "knife")
        # Skip ready delay so the knife is live this round.
        pc.data["hand_ready"] = {"knife": 0}
        eng._ensure_fight(pc)
        # Marks stay locked until Look/Examine — aiming early is refused.
        pc.data["pool"] = {"Finesse": 2, "Brawn": 2}
        eng.roller = FakeRoller(faces=[20, 4])
        with self.assertRaises(EngineError) as ctx:
            eng.use_ability("pc", "knife", "hard_stab", target="cracked seal")
        self.assertIn("mark", str(ctx.exception).lower())
        # Crit body shot: 1d6+1+force with face 4 → 6, glances to 3
        pc.data["pool"] = {"Finesse": 2, "Brawn": 2}
        eng.roller = FakeRoller(faces=[20, 4])  # gate + damage die
        body = eng.use_ability("pc", "knife", "hard_stab", target="The Sealed Abomata")
        self.assertTrue(body.get("glancing"))
        self.assertEqual(body.get("damage"), 3)
        self.assertEqual(boss.hp, 17)
        # Examine unlocks the marks.
        studied = eng.examine("pc", "The Sealed Abomata")
        self.assertIn("cracked-seal", studied.get("weak_points") or [])
        self.assertIn("cracked-seal", (pc.data.get("known_weak_points") or {}).get(boss.id) or [])
        # Weak point: full weapon damage, plus the seal's authored wound.
        # The wound is larger than the HP left after the glance, so the
        # reported damage is what remained and the horror drops.
        pc.data["pool"] = {"Finesse": 2, "Brawn": 2}
        eng.roller = FakeRoller(faces=[20, 4])
        aimed = eng.use_ability("pc", "knife", "hard_stab", target="cracked seal")
        self.assertFalse(aimed.get("glancing"))
        self.assertEqual(aimed.get("damage"), 17)
        self.assertEqual(aimed.get("weak_point"), "cracked-seal")
        self.assertEqual(boss.hp, 0)

    def test_aimed_fist_into_the_known_seal_is_the_wound(self):
        """Bare fists stay at 1 on the body. The cracked seal is the wound."""
        _, eng, _ = dock()
        boss = eng._resolve("enemy-The Bell-Horror")
        boss.data["location"] = "the-dock"
        boss.data["hp"] = 22
        pc = eng._resolve("pc")
        eng._ensure_fight(pc)
        pc.data["known_weak_points"] = {boss.id: ["cracked-seal"]}
        pc.data["pool"] = {"Brawn": 2}
        eng.roller = FakeRoller(faces=[18])
        body = eng.strike("pc", boss.id, attribute="Brawn")
        self.assertTrue(body["hit"])
        self.assertNotIn("weak_point", body)
        self.assertEqual(body["damage"], 1)
        self.assertEqual(boss.hp, 21)
        eng.roller = FakeRoller(faces=[12])
        aimed = eng.strike("pc", "cracked-seal", attribute="Brawn")
        self.assertTrue(aimed["hit"])
        self.assertEqual(aimed.get("weak_point"), "cracked-seal")
        self.assertEqual(aimed["ac"], 1)
        self.assertEqual(aimed["damage"], 22)
        self.assertEqual(boss.hp, 0)

    def test_look_finds_abomata_weak_points(self):
        _, eng, _ = dock(armed=True)
        boss = eng._resolve("enemy-The Bell-Horror")
        boss.data["location"] = "the-dock"
        pc = eng._resolve("pc")
        eng._ensure_fight(pc)
        self.assertFalse((pc.data.get("known_weak_points") or {}).get(boss.id))
        pc.data["pool"] = {"Vision": 2}
        eng.roller = FakeRoller(faces=[20])  # perception success
        looked = eng.look("pc")
        self.assertIn(looked.get("result"), ("success", "crit"))
        marks = set(looked.get("weak_points") or [])
        self.assertEqual(marks, {"cracked-seal", "bell-eye"})
        known = set((pc.data.get("known_weak_points") or {}).get(boss.id) or [])
        self.assertEqual(known, {"cracked-seal", "bell-eye"})

    def test_marks_work_on_any_foe_with_authored_effects(self):
        """Weak points are a Dicebound mechanic — not Abomata-only."""
        _, eng, _ = dock(armed=True)
        foe = townsman_here(eng)
        foe.data["hp"] = 10
        foe.data["max_hp"] = 10
        # No body_shot:glance — unmarked hits stay full; the mark adds bonus + status.
        foe.data["weak_points"] = [{
            "id": "throat",
            "name": "throat",
            "hint": "A soft gap under the collar.",
            "damage_bonus": 2,
            "on_hit": {"status": "Confused"},
        }]
        pc = eng._resolve("pc")
        eng.equip("pc", "knife")
        pc.data["hand_ready"] = {"knife": 0}
        eng._ensure_fight(pc)
        # Body shot: full force (no glance without body_shot: glance).
        pc.data["pool"] = {"Finesse": 2, "Brawn": 2}
        eng.roller = FakeRoller(faces=[20, 4])
        body = eng.use_ability("pc", "knife", "hard_stab", target=foe.name)
        self.assertFalse(body.get("glancing"))
        self.assertEqual(body.get("damage"), 6)
        self.assertEqual(foe.hp, 4)
        foe.data["hp"] = 10
        eng.examine("pc", foe.name)
        pc.data["pool"] = {"Finesse": 2, "Brawn": 2}
        eng.roller = FakeRoller(faces=[20, 3])
        # Crit 1d6+1+force face 3 → 5, plus mark damage_bonus 2 → 7
        aimed = eng.use_ability("pc", "knife", "hard_stab", target="throat")
        self.assertEqual(aimed.get("weak_point"), "throat")
        self.assertEqual(aimed.get("damage"), 7)
        self.assertEqual(foe.hp, 3)
        statuses = foe.data.get("statuses") or []
        self.assertTrue(any(
            (isinstance(s, dict) and s.get("name") == "Confused")
            for s in statuses
        ))

    def test_knocked_down_skips_then_expires(self):
        _, eng, _ = dock()
        foe = townsman_here(eng)
        eng._ensure_fight(eng._resolve("pc"))
        eng._add_enemy_status(foe, "Knocked Down", rounds=1)
        eng.roller = FakeRoller(faces=[1, 1, 1, 1])  # pool only — no enemy die
        eng.roll_round("pc")
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))
        self.assertEqual(foe.data.get("statuses"), [])  # expired after the skip
        # Next round the foe can open again.
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 12])
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["pending_attack"]["d20"], 12)

    def test_confused_recovers_on_mind_threshold(self):
        _, eng, _ = dock()
        foe = townsman_here(eng)
        foe.data["mind"] = 3  # need 4+ on d6
        eng._ensure_fight(eng._resolve("pc"))
        eng._add_enemy_status(foe, "Confused")
        # pool ×4, confused d6=5 (≥4), attack d20=11
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 5, 11])
        eng.roll_round("pc")
        pending = eng._resolve("pc").data.get("pending_attack")
        self.assertIsNotNone(pending)
        self.assertEqual(pending["d20"], 11)
        self.assertFalse(any(
            str(s.get("kind")) == "confused" for s in (foe.data.get("statuses") or [])
        ))

    def test_confused_skips_when_recovery_fails(self):
        _, eng, _ = dock()
        foe = townsman_here(eng)
        foe.data["mind"] = 3  # need 4+
        eng._ensure_fight(eng._resolve("pc"))
        eng._add_enemy_status(foe, "Confused")
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 2])  # fail recovery; no attack die
        eng.roll_round("pc")
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))
        self.assertTrue(any(
            str(s.get("kind")) == "confused" for s in (foe.data.get("statuses") or [])
        ))

    def test_multi_foe_queue_promotes_after_resolve(self):
        _, eng, _ = dock()
        a = townsman_here(eng)
        from dmcore.state import Entity
        other = Entity(
            id="enemy-Other", kind="enemy", name="Other Thug",
            data={**copy.deepcopy(dict(a.data)), "statuses": [], "hp": 6},
        )
        eng.campaign.entities[other.id] = other
        eng._ensure_fight(eng._resolve("pc"))
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 2])  # pool then first foe miss
        eng.roll_round("pc")
        pc = eng._resolve("pc")
        first = pc.data.get("pending_attack")
        self.assertIsNotNone(first)
        self.assertEqual(first["d20"], 2)
        self.assertEqual(pc.data.get("pending_attack_queue"), [other.id])
        # Miss: no damage/omen die. Promote rolls the next foe's d20.
        eng.roller = FakeRoller(faces=[8])
        res = eng.resolve_pending("pc")
        self.assertTrue(res.get("next_pending"))
        nxt = pc.data.get("pending_attack")
        self.assertEqual(nxt["attacker"], other.id)
        self.assertEqual(nxt["d20"], 8)


class TestD016(BaseTest):
    """The rules pass Open Code never applied: Resolve, a 10-point face budget,
    proficiency derived from those points, crits add force, excess spend is a
    capped d20 bonus, and a short spend changes nothing."""

    def test_proficiency_counts_unlocked_faces_once_each(self):
        dice = [
            {"id": "open", "faces": [{"Finesse": 1}, {"Finesse": 2}, {"Brawn": 1}, {}]},
            {"id": "locked", "faces": [{"Finesse": 1}, {}, {}, {}]},
        ]
        table = proficiency_from_dice(dice, unlocked=1)
        self.assertEqual(table.get("Finesse"), 2)
        self.assertEqual(table.get("Brawn"), 1)
        self.assertEqual(proficiency_from_dice(dice, unlocked=2).get("Finesse"), 3)

    def test_proficiency_comes_from_the_faces(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        self.assertEqual(pc.data["proficiency"], {
            "Brawn": 4, "Finesse": 2, "Vision": 2, "Insight": 2,
        })
        self.assertNotIn("Sanity", attribute_points(pc.data["dice"]))
        self.assertEqual(attribute_points(pc.data["dice"])["Insight"], 2)
        self.assertFalse(pc.data["dice_chosen"])
        self.assertEqual([i.get("id") for i in pc.inventory], ["jamersons-letter"])

    def test_crit_adds_the_spent_attribute_to_the_listed_damage(self):
        _, eng, _ = dock(armed=True)
        townsman_here(eng)
        eng._resolve("pc").data["pool"] = {"Brawn": 1, "Finesse": 1}
        eng.roller = FakeRoller(faces=[20, 3, 5])
        before = eng._resolve("enemy-Red Townsman").hp
        r = eng.use_ability("pc", "knife", "hard_stab", target="red townsman")
        self.assertEqual(r["result"], "crit")
        self.assertEqual(r["gate"]["force"], 1)          # the Finesse that was committed
        self.assertEqual(r["effect"]["damage"], "1d6+2")
        self.assertEqual(r["damage"], 5)                 # 1d6+1 (4) + force 1
        self.assertEqual(eng._resolve("enemy-Red Townsman").hp, before - 5)
        # the cut resistance raised the DC; it did not shave the crit's damage
        self.assertEqual(r["gate"]["target_mod"], 1)

    def test_a_normal_hit_keeps_the_listed_damage(self):
        _, eng, _ = dock(armed=True)
        townsman_here(eng)
        eng._resolve("pc").data["pool"] = {"Brawn": 1, "Finesse": 1}
        eng.roller = FakeRoller(faces=[16, 3, 5])
        r = eng.use_ability("pc", "knife", "hard_stab", target="red townsman")
        self.assertEqual(r["result"], "success")
        self.assertEqual(r["gate"]["target_mod"], 1)
        self.assertEqual(r["damage"], 4)

    def test_excess_spend_is_capped_at_three(self):
        _, eng, _ = dock(armed=True)
        townsman_here(eng)
        eng._resolve("pc").data["pool"] = {"Brawn": 1, "Finesse": 6}
        # 11 + Finesse proficiency 2 + capped excess 3 = 16, which clears DC 15.
        # An uncapped +5 would have made 17. The extra Finesse is still spent.
        eng.roller = FakeRoller(faces=[11])
        r = eng.use_ability("pc", "knife", "hard_stab", target="red townsman",
                            spend={"Finesse": 6, "Brawn": 1})
        self.assertEqual(r["gate"]["excess"], 3)
        self.assertEqual(r["gate"]["total"], 16)
        self.assertEqual(r["result"], "success")
        self.assertEqual(r["cost"], {"Finesse": 6, "Brawn": 1})
        self.assertEqual(eng._resolve("pc").data["pool"], {})

    def test_spend_below_the_cost_changes_nothing(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 3}
        before = signature(eng.campaign)
        with self.assertRaises(UnaffordableError):
            eng.use_ability("pc", "knife", "hard_stab", target="red townsman",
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
        self.assertFalse(eng.has_item("pc", "crowbar"))
        with self.assertRaises(NotHereError):
            eng.take("pc", "crowbar")
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["crowbar"]
        eng.take("pc", "crowbar")
        self.assertTrue(eng.has_item("pc", "crowbar"))
        with self.assertRaises(NotHereError):
            eng.take("pc", "crowbar")


class TestDockFeatureGates(BaseTest):
    """Slipway seals: crate needs knife + Finesse 1; barrel needs pry + Brawn 1;
    look harder always spends Vision 1."""

    def test_crate_refuses_without_the_knife(self):
        _, eng, _ = dock()
        scene = eng._scene(eng._resolve("pc"), create=True)
        scene["features"] = ["crate"]
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        with self.assertRaises(EngineError) as caught:
            eng.examine("pc", "crate")
        self.assertIn("Fisher", str(caught.exception))

    def test_crate_opens_with_knife_and_brawn_one(self):
        _, eng, _ = dock()
        scene = eng._scene(eng._resolve("pc"), create=True)
        scene["features"] = ["crate"]
        eng.add_item("pc", "knife")
        blade = eng._world_item("knife")
        if blade is not None:
            blade.data["at"] = None
            blade.data["held_by"] = "pc"
        eng._resolve("pc").data["pool"] = {"Finesse": 1}
        eng.roller = FakeRoller(faces=[20])
        out = eng.examine("pc", "crate")
        self.assertTrue(out.get("opened"))
        self.assertIn("crowbar", out.get("found") or [])
        self.assertEqual(out.get("cost"), {"Finesse": 1})
        self.assertEqual(eng._resolve("pc").data.get("pool"), {})

    def test_barrel_refuses_without_the_pry(self):
        _, eng, _ = dock()
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        with self.assertRaises(EngineError) as caught:
            eng.examine("pc", "barrel")
        # Lantern still sits on the lid — clear it before the pry check matters.
        self.assertIn("lantern", str(caught.exception).lower())
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["lantern"]
        eng.take("pc", "lantern")
        with self.assertRaises(EngineError) as caught:
            eng.examine("pc", "barrel")
        self.assertIn("Iron Wedge", str(caught.exception))

    def test_barrel_opens_with_pry_and_brawn_two(self):
        _, eng, _ = dock()
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["crowbar", "lantern"]
        eng.take("pc", "lantern")
        eng.take("pc", "crowbar")
        eng._resolve("pc").data["pool"] = {"Brawn": 1}
        eng.roller = FakeRoller(faces=[20])
        out = eng.examine("pc", "barrel")
        self.assertTrue(out.get("opened"))
        self.assertIn("harbour-chart", out.get("found") or [])
        self.assertEqual(out.get("cost"), {"Brawn": 1})
        self.assertEqual(eng._resolve("pc").data.get("pool"), {})

    def test_look_harder_refuses_without_vision(self):
        _, eng, _ = dock()
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        with self.assertRaises(UnaffordableError):
            eng.look("pc")

    def test_barrel_mark_is_vision_then_an_insight_journal(self):
        """Glance hides the sigil. Vision reveals it. Insight writes the journal.

        A failed examine still spends Vision and leaves the mark hidden. Pry is
        a separate action and does not write the memory.
        """
        _, eng, _ = dock()
        glanced = eng.glance("pc")
        low = glanced["note"].lower()
        self.assertNotIn("sigil", low)
        self.assertNotIn("seen before", low)
        self.assertNotIn("crimson", low)
        pc = eng._resolve("pc")
        pc.data["pool"] = {"Vision": 1, "Insight": 1, "Brawn": 1}
        eng.roller = FakeRoller(faces=[1])
        missed = eng.study_mark("pc", "barrel")
        self.assertFalse(missed.get("revealed"))
        self.assertNotIn("sigil", missed["note"].lower())
        self.assertEqual(pc.data.get("pool"), {"Insight": 1, "Brawn": 1})
        scene = eng._scene(pc)
        self.assertNotIn("barrel", scene.get("marks_seen") or [])
        with self.assertRaises(EngineError):
            eng.recall_mark("pc", "barrel")
        self.assertEqual(pc.data.get("pool"), {"Insight": 1, "Brawn": 1})
        pc.data["pool"] = {"Vision": 1, "Insight": 1}
        eng.roller = FakeRoller(faces=[20])
        seen = eng.study_mark("pc", "barrel")
        self.assertTrue(seen.get("revealed"))
        self.assertIn("sigil", seen["note"].lower())
        self.assertNotIn("seen before", seen["note"].lower())
        self.assertEqual(pc.data.get("pool"), {"Insight": 1})
        self.assertIn("barrel", eng._scene(pc).get("marks_seen") or [])
        self.assertNotIn("dock-barrel", {e["id"] for e in eng.journal_for("pc")})
        pc.data["pool"] = {"Vision": 1, "Insight": 1}
        again = eng.study_mark("pc", "barrel")
        self.assertTrue(again.get("already"))
        self.assertEqual(pc.data.get("pool"), {"Vision": 1, "Insight": 1})
        memory = eng.recall_mark("pc", "barrel")
        self.assertIn("seen that mark before", memory["note"].lower())
        self.assertIn("margins of cases", memory["note"].lower())
        self.assertEqual(pc.data.get("pool"), {"Vision": 1})
        self.assertIn("dock-barrel", {e["id"] for e in eng.journal_for("pc")})
        pc.data["pool"] = {"Insight": 1}
        second = eng.recall_mark("pc", "barrel")
        self.assertTrue(second.get("already"))
        self.assertEqual(pc.data.get("pool"), {"Insight": 1})
        # Opening the barrel is still the pry, and it does not write the clue.
        _, other, _ = dock()
        other._scene(other._resolve("pc"), create=True)["revealed"] = ["crowbar", "lantern"]
        other.take("pc", "lantern")
        other.take("pc", "crowbar")
        other._resolve("pc").data["pool"] = {"Brawn": 1}
        other.roller = FakeRoller(faces=[20])
        opened = other.examine("pc", "barrel")
        self.assertTrue(opened.get("opened"))
        self.assertNotIn("dock-barrel", {e["id"] for e in other.journal_for("pc")})
        self.assertNotIn("barrel", other._scene(other._resolve("pc")).get("marks_seen") or [])

    def test_look_harder_spends_vision_one(self):
        _, eng, _ = dock()
        eng._resolve("pc").data["pool"] = {"Vision": 2, "Brawn": 1}
        eng.roller = FakeRoller(faces=[20])
        out = eng.look("pc")
        self.assertIn(out.get("result"), ("success", "crit"))
        self.assertEqual(eng._resolve("pc").data.get("pool"), {"Vision": 1, "Brawn": 1})


# --------------------------------------------------------------------------- #
# Location linger clocks (per-place after_round beats)
# --------------------------------------------------------------------------- #
def go(eng, *locations):
    """Walk the location graph, so the engine's move check stays in force.

    Dicebound allows one door per round; chained test walks clear the move lock
    between hops so multi-room paths stay concise (each hop still advances the
    round for environment / ready timers).
    """
    for loc in locations:
        if eng.campaign.ruleset == "dicebound":
            eng._resolve("pc").data.pop("moved_round", None)
        eng.set_location(loc)


def give(eng, item_id):
    """Put a world item into the pack (tests that skip scavenging)."""
    eng.add_item("pc", item_id)
    world = eng._world_item(item_id)
    if world is not None:
        world.data["held_by"] = "pc"
        world.data["at"] = None


def warp(eng, location):
    """Stand somewhere without walking the graph (gates still apply on later moves)."""
    eng.campaign.current_location = location
    eng.learn_places("pc", [location])


class TestLingerClocks(BaseTest):
    """Staying in a place counts rounds; leaving pauses that place's clock."""

    def test_dock_warns_then_casts_off_on_the_third_counted_roll(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")  # keep fog from rolling omens into the clock test
        eng.roller = FakeRoller(faces=[1, 1, 1, 1])
        eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "here")
        scene = eng._scene(eng._resolve("pc"))
        self.assertEqual(int(scene.get("clock_round", 0) or 0), 1)
        # Round 1 is the atmospheric note. Round 2 warns. Cast-off is round 3.
        whisper = next(
            r for r in reversed(eng._results) if r.get("kind") == "roll_round"
        ).get("clock")
        self.assertIn("whisper", (whisper or "").lower())
        eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "here")
        warning = next(
            r for r in reversed(eng._results) if r.get("kind") == "roll_round"
        ).get("clock")
        self.assertIn("will not stay", (warning or "").lower())
        eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "left")
        clock = next(
            r for r in reversed(eng._results) if r.get("kind") == "roll_round"
        ).get("clock")
        self.assertIn("pushes away", clock or "")

    def test_causeway_note_fires_after_three_rolls(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        go(eng, "the-causeway")
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 1, 1])
        eng.roll_round("pc")  # flitting lights
        eng.roll_round("pc")  # booming heart
        # Round-3 mist step stays unfired until the third counted roll.
        self.assertFalse(any(
            "takes a step" in (f.text or "").lower()
            for f in eng.campaign.facts
            if getattr(f, "kind", None) == "character"
        ))
        eng.roll_round("pc")
        rolled = next(r for r in reversed(eng._results) if r.get("kind") == "roll_round")
        self.assertIn("takes a step", (rolled.get("clock") or "").lower())
        self.assertTrue(any(
            "takes a step" in (f.text or "").lower()
            for f in eng.campaign.facts
            if getattr(f, "kind", None) == "character"
        ))

    def test_leaving_before_the_beat_does_not_fire_it(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        go(eng, "the-causeway")
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 1, 1, 1, 1])
        eng.roll_round("pc")
        eng.roll_round("pc")
        go(eng, "the-dock")
        eng.roll_round("pc")  # counted on the dock, not the causeway
        self.assertFalse(any(
            "takes a step" in (f.text or "").lower()
            for f in eng.campaign.facts
            if getattr(f, "kind", None) == "character"
        ))
        # Returning continues the causeway count; one more roll fires the mist note.
        go(eng, "the-causeway")
        eng.roll_round("pc")
        rolled = next(r for r in reversed(eng._results) if r.get("kind") == "roll_round")
        self.assertIn("takes a step", (rolled.get("clock") or "").lower())

    def test_returning_to_the_dock_does_not_double_fire_cast_off(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 1, 1, 1, 1])
        eng.roll_round("pc")
        eng.roll_round("pc")  # warning — he is still at the tiller
        eng.roll_round("pc")  # cast_off
        self.assertEqual(eng.captain_state("pc"), "left")
        go(eng, "the-causeway")
        eng.roll_round("pc")
        go(eng, "the-dock")
        eng.roll_round("pc")  # dock round 4 → climate fog
        self.assertEqual(eng.campaign.entities["the-dock"].data.get("weather"), ["fog"])
        eng.roll_round("pc")  # dock round 5 → close_in, not another cast_off
        self.assertEqual(eng.captain_state("pc"), "left")
        dock_scene = eng._resolve("pc").data["scenes"]["the-dock"]
        self.assertIn("1:note", dock_scene.get("clock_fired") or [])
        self.assertIn("2:note", dock_scene.get("clock_fired") or [])
        self.assertIn("3:cast_off", dock_scene.get("clock_fired") or [])
        self.assertIn("4:climate", dock_scene.get("clock_fired") or [])
        self.assertIn("5:close_in", dock_scene.get("clock_fired") or [])

    def test_insight_delays_cast_off_once(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        pc = eng._resolve("pc")
        # A miss spends Insight and leaves the round-3 departure.
        pc.data["pool"] = {"Insight": 1}
        eng.roller = FakeRoller(faces=[1])
        missed = eng.talk("pc", "wait")
        self.assertEqual(pc.data.get("pool") or {}, {})
        self.assertEqual(int(eng._scene(pc).get("captain_delay") or 0), 0)
        self.assertFalse(eng._scene(pc).get("captain_waited"))
        self.assertIn("will not stay", (missed.get("text") or "").lower())
        self.assertEqual(eng.captain_state("pc"), "here")
        # A hit pushes cast-off (and the beats after it) by three counted rounds.
        pc.data["pool"] = {"Insight": 1}
        eng.roller = FakeRoller(faces=[20])
        held = eng.talk("pc", "wait")
        self.assertEqual(pc.data.get("pool") or {}, {})
        self.assertTrue(eng._scene(pc).get("captain_waited"))
        self.assertEqual(int(eng._scene(pc).get("captain_delay") or 0), 3)
        self.assertIn("a while longer", (held.get("text") or "").lower())
        # A second success does not buy another three rounds, or spend again.
        pc.data["pool"] = {"Insight": 1}
        eng.roller = FakeRoller(faces=[20])
        again = eng.talk("pc", "wait")
        self.assertEqual(pc.data.get("pool"), {"Insight": 1})
        self.assertEqual(int(eng._scene(pc).get("captain_delay") or 0), 3)
        self.assertIn("already", (again.get("text") or "").lower())
        eng.roller = FakeRoller(faces=[1, 1, 1, 1] * 8)
        eng.roll_round("pc")
        eng.roll_round("pc")
        warning = next(
            r for r in reversed(eng._results) if r.get("kind") == "roll_round"
        ).get("clock")
        self.assertIn("will not stay", (warning or "").lower())
        self.assertEqual(eng.captain_state("pc"), "here")
        eng.roll_round("pc")  # authored round 3, now still waiting
        eng.roll_round("pc")
        eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "here")
        self.assertFalse(eng._scene(pc).get("threat"))
        eng.roll_round("pc")  # round 6 — he casts off
        self.assertEqual(eng.captain_state("pc"), "left")
        dock_scene = pc.data["scenes"]["the-dock"]
        self.assertIn("2:note", dock_scene.get("clock_fired") or [])
        self.assertIn("3:cast_off", dock_scene.get("clock_fired") or [])
        self.assertNotIn("5:close_in", dock_scene.get("clock_fired") or [])

    def test_atmospheric_crypt_note_does_not_change_environment(self):
        """ClickUp atmospheric linger is narrative; darkness toll stays on env."""
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        warp(eng, "the-crypt")
        here = eng.campaign.entities["the-crypt"]
        self.assertEqual(here.data.get("environment"), "darkness")
        eng.roller = FakeRoller(faces=[1, 1, 1, 1])
        eng.roll_round("pc")
        eng.roll_round("pc")
        rolled = next(r for r in reversed(eng._results) if r.get("kind") == "roll_round")
        self.assertIn("mouse", (rolled.get("clock") or "").lower())
        self.assertEqual(here.data.get("environment"), "darkness")


# --------------------------------------------------------------------------- #
# Hands and improvised objects (decision D-019)
# --------------------------------------------------------------------------- #


class TestHands(BaseTest):
    """Two hands, a round to ready, and the pack out of reach in combat."""

    def _wake(self, eng):
        loc = eng.campaign.entities.get(eng.campaign.current_location)
        if loc is not None:
            loc.data["environment"] = "lit"
        eng._scene(eng._resolve("pc"), create=True)["threat"] = True
        townsman_here(eng)

    def test_in_combat_a_pack_card_is_rejected_and_the_world_is_unchanged(self):
        _, eng, _ = dock(armed=True)
        self._wake(eng)
        eng._resolve("pc").data["pool"] = {"Finesse": 2, "Brawn": 2}
        before = signature(eng.campaign)
        with self.assertRaises(NotInHandError):
            eng.use_ability("pc", "knife", "quick_slash", target="red townsman")
        self.assertEqual(before, signature(eng.campaign))

    def test_a_readied_card_is_not_active_until_the_next_round(self):
        _, eng, _ = dock(armed=True)
        self._wake(eng)
        eng.equip("pc", "knife")
        eng._resolve("pc").data["pool"] = {"Finesse": 1}
        before = signature(eng.campaign)
        with self.assertRaises(HandNotReadyError):
            eng.use_ability("pc", "knife", "quick_slash", target="red townsman")
        self.assertEqual(before, signature(eng.campaign))
        # The next round makes it active — and opens the enemy (D-015).
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 2])  # pool + miss open
        eng.roll_round("pc")
        eng.resolve_pending("pc")
        eng.roller = FakeRoller(faces=[2])  # 1d4 damage
        r = eng.use_ability("pc", "knife", "quick_slash", target="red townsman")
        self.assertEqual(r["damage"], 2)
        self.assertEqual(eng._resolve("enemy-Red Townsman").hp, 4)
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))

    def test_both_hands_full_needs_a_named_swap(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "knife")
        eng.equip("pc", "crowbar")
        with self.assertRaises(EngineError):
            eng.equip("pc", "lantern")
        r = eng.equip("pc", "lantern", replace="knife")
        self.assertEqual(r["replaced"], "knife")
        self.assertEqual(sorted(eng._hands(eng._resolve("pc"))), ["crowbar", "lantern"])

    def test_unequip_stows_a_hand_item(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "knife")
        eng.unequip("pc", "knife")
        self.assertEqual(eng._hands(eng._resolve("pc")), [])
        with self.assertRaises(EngineError):
            eng.unequip("pc", "knife")

    def test_take_into_empty_hands_auto_equips(self):
        _, eng, _ = dock()
        eng.glance("pc")
        r = eng.take("pc", "lantern")
        self.assertEqual(r["id"], "lantern")
        self.assertEqual(eng._hands(eng._resolve("pc")), ["lantern"])
        # Gripped on pickup: active this round (not a pack-to-hand draw delay).
        self.assertTrue(eng._hand_ready(eng._resolve("pc"), "lantern"))
        self.assertEqual(eng._actor_light_tier(eng._resolve("pc")), 2)

    def test_clue_take_stays_in_the_pack_not_hands(self):
        _, eng, _ = dock()
        go(eng, "the-causeway")
        eng.learn_places("pc", ["the-causeway"])
        eng.examine("pc", "rubbish-bin")
        eng.take("pc", "lodging-receipt")
        self.assertEqual(eng._hands(eng._resolve("pc")), [])
        self.assertTrue(eng.has_item("pc", "lodging-receipt"))

    def test_clue_cannot_be_equipped(self):
        _, eng, _ = dock()
        eng.add_item("pc", "lodging-receipt")
        with self.assertRaises(EngineError):
            eng.equip("pc", "lodging-receipt")

    def test_take_fills_a_free_hand_then_the_pack(self):
        _, eng, _ = dock()
        eng.glance("pc")
        eng.take("pc", "lantern")
        eng._scene(eng._resolve("pc"))["revealed"].append("crowbar")
        eng.take("pc", "crowbar")  # second free hand
        self.assertEqual(eng._hands(eng._resolve("pc")), ["lantern", "crowbar"])
        eng.add_item("pc", "knife")
        blade = eng._world_item("knife")
        if blade is not None:
            blade.data["at"] = None
            blade.data["held_by"] = "pc"
        # Both hands full: a further take stays in the pack.
        # (knife was add_item, already held — equip would need a swap.)
        with self.assertRaises(EngineError):
            eng.equip("pc", "knife")
        self.assertEqual(eng._hands(eng._resolve("pc")), ["lantern", "crowbar"])

    def test_bare_fist_costs_one_attribute_and_deals_flat_damage(self):
        _, eng, _ = dock()
        self._wake(eng)
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        damage = int(eng._rules().get("fist_damage", 1))
        eng.roller = FakeRoller(faces=[15])  # hit, not a critical face
        r = eng.strike("pc", "red townsman", attribute="Brawn")
        self.assertTrue(r["hit"])
        self.assertFalse(r["critical"])
        self.assertEqual(r["damage"], damage)
        self.assertEqual(eng._resolve("pc").data["pool"], {"Brawn": 1})
        # Hit wakes the fight; enemies open on the next roll_round (D-015).
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))
        self.assertTrue(eng.in_combat("pc"))

    def test_bare_fist_without_brawn_or_finesse_is_rejected(self):
        _, eng, _ = dock()
        self._wake(eng)
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        before = signature(eng.campaign)
        with self.assertRaises(UnaffordableError):
            eng.strike("pc", "red townsman")
        self.assertEqual(before, signature(eng.campaign))

    def test_out_of_combat_the_pack_is_still_reachable(self):
        _, eng, _ = dock(armed=True)
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[15])
        r = eng.use_ability("pc", "lantern", "decipher")
        self.assertEqual(r["result"], "success")


class TestImprovised(BaseTest):
    """Room objects are grabbed and used in the same round; they are not loot."""

    def _at_inn(self, eng):
        go(eng, "the-causeway", "the-town-square", "the-side-street", "the-inn")
        eng.glance("pc")
        eng._scene(eng._resolve("pc"), create=True)["threat"] = True

    def test_improvised_object_is_used_same_round_and_breaks(self):
        _, eng, _ = dock()
        self._at_inn(eng)
        townsman_here(eng)
        eng._resolve("pc").data["pool"] = {"Finesse": 2}
        eng.roller = FakeRoller(faces=[9])  # 9 + Finesse 2 = 11 vs DC 12 -> partial
        r = eng.improvise("pc", "bottle", "hurl_bottle", target="red townsman")
        self.assertEqual(r["result"], "partial")
        self.assertTrue(r["improvised"])
        self.assertTrue(r["broken"])
        self.assertEqual(eng._resolve("enemy-Red Townsman").hp, 5)  # partial: 1 damage
        bottle = eng._resolve("bottle")
        self.assertIsNone(bottle.data.get("at"))
        self.assertEqual(bottle.data.get("uses"), 0)
        self.assertFalse(eng.has_item("pc", "bottle"))

    def test_improvised_objects_cannot_be_pocketed(self):
        _, eng, _ = dock()
        self._at_inn(eng)
        before = signature(eng.campaign)
        with self.assertRaises(EngineError):
            eng.take("pc", "bottle")
        self.assertEqual(before, signature(eng.campaign))

    def test_improvised_object_must_be_in_this_room(self):
        _, eng, _ = dock()
        with self.assertRaises(NotHereError):
            eng.improvise("pc", "bottle", "hurl_bottle", target="red townsman")

    def test_the_nail_board_is_a_one_swing_weapon_and_the_receipt_is_in_the_bin(self):
        _, eng, _ = dock()
        board = eng._resolve("nail-board")
        self.assertTrue(board.data.get("improvised"))
        self.assertEqual(board.data.get("at"), "the-dock")
        self.assertEqual(int(board.data.get("uses") or 0), 1)
        receipt = eng._resolve("lodging-receipt")
        self.assertEqual(receipt.data.get("at"), "the-causeway")
        self.assertEqual(receipt.data.get("feature"), "rubbish-bin")
        self.assertTrue(receipt.data.get("tucked"))
        dock_places = [
            str(f.get("id") or "")
            for f in (eng.campaign.entities["the-dock"].data.get("features") or [])
        ]
        self.assertNotIn("receipt-nail", dock_places)
        self.assertNotIn("nail-board", dock_places)

        go(eng, "the-causeway")
        opened = eng.examine("pc", "rubbish-bin")
        self.assertIn("lodging-receipt", opened.get("found") or [])
        go(eng, "the-dock")

        eng.glance("pc")
        townsman_here(eng)
        eng._scene(eng._resolve("pc"), create=True)["threat"] = True
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        eng.roller = FakeRoller(faces=[15])
        swung = eng.improvise("pc", "nail-board", "Swing", target="red townsman")
        self.assertEqual(swung["result"], "success")
        self.assertTrue(swung["broken"])
        self.assertEqual(eng._resolve("enemy-Red Townsman").hp, 4)
        self.assertIsNone(board.data.get("at"))
        self.assertEqual(board.data.get("uses"), 0)
        self.assertFalse(eng.has_item("pc", "nail-board"))


# --------------------------------------------------------------------------- #
# Environment status, light, and the Sanity track (decision D-018)
# --------------------------------------------------------------------------- #
class TestEnvironment(BaseTest):
    def test_fog_drains_one_sanity_per_round(self):
        _, eng, _ = dock()
        warp(eng, "the-causeway")  # fog with no open lantern; no walk toll yet
        eng.roller = FakeRoller(faces=[1, 1, 1, 1])
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["sanity"], 9)  # 10 - 1
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["sanity"], 8)

    def test_a_round_is_charged_once_not_per_action(self):
        _, eng, _ = dock()
        warp(eng, "the-causeway")
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        pc = eng._resolve("pc")
        self.assertEqual(pc.data["sanity"], 9)
        eng._tick_environment(pc)  # same token: the place has already charged
        self.assertEqual(pc.data["sanity"], 9)

    def test_dock_lantern_mitigates_fog_from_the_start(self):
        _, eng, _ = dock()
        # Burning on the barrel — no glance required for the flame to work.
        self.assertEqual(eng._actor_light_tier(eng._resolve("pc")), 2)
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["sanity"], 10)  # fog → dim
        self.assertFalse(any(r.get("kind") == "omen" for r in eng._results))

    def test_darkness_drains_two_per_round(self):
        _, eng, _ = dock()
        warp(eng, "the-crypt")
        # The sheet starts at 10. Drop it so two darkness rounds still show the floor.
        eng._resolve("pc").data["sanity"] = 3
        eng.roller = FakeRoller(faces=[1, 1, 1, 1])
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["sanity"], 1)
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["sanity"], 0)  # floored

    def test_a_candle_lifts_darkness_to_fog(self):
        _, eng, _ = dock()
        warp(eng, "the-inn")
        eng._reveal_adjacent(eng._resolve("pc"), "the-inn")
        eng.glance("pc")
        eng.take("pc", "candle")  # empty hands → auto-equipped
        warp(eng, "the-crypt")
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        # The candle turns the crypt's darkness into fog: one round costs 1, not 2.
        self.assertEqual(eng._resolve("pc").data["sanity"], 9)

    def test_a_lantern_lifts_darkness_to_dim(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")  # pack alone does not count; the hand does
        warp(eng, "the-crypt")
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["sanity"], 10)  # dim: no drain

    def test_a_lantern_in_the_pack_does_not_cancel_fog(self):
        _, eng, _ = dock(armed=True)  # lantern taken into inventory, not in a hand
        warp(eng, "the-causeway")
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["sanity"], 9)  # fog toll returns
        eng.equip("pc", "lantern")
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["sanity"], 9)  # hand light → dim

    def test_stowing_the_dock_lantern_loses_its_light(self):
        _, eng, _ = dock()
        eng.glance("pc")
        eng.take("pc", "lantern")  # empty hands → stays lit in grip
        self.assertEqual(eng._actor_light_tier(eng._resolve("pc")), 2)
        eng.unequip("pc", "lantern")  # stowed to pack — light goes out
        self.assertEqual(eng._actor_light_tier(eng._resolve("pc")), 0)
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        # Dock still authored lit until the round-4 fog beat; no sanity toll yet.
        self.assertEqual(eng._resolve("pc").data["sanity"], 10)

    def test_leaving_a_ground_lantern_behind_loses_its_light(self):
        _, eng, _ = dock()
        self.assertEqual(eng._actor_light_tier(eng._resolve("pc")), 2)
        eng.set_location("the-causeway")  # lantern stays on the dock; walk tolls fog once
        self.assertEqual(eng._actor_light_tier(eng._resolve("pc")), 0)
        self.assertEqual(eng._resolve("pc").data["sanity"], 9)
        eng.roller = FakeRoller(faces=[1, 1])
        eng.roll_round("pc")
        self.assertEqual(eng._resolve("pc").data["sanity"], 8)

    def test_a_tucked_light_needs_to_be_found(self):
        _, eng, _ = dock()
        warp(eng, "the-basement")
        self.assertEqual(eng._actor_light_tier(eng._resolve("pc")), 0)
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["torch"]
        self.assertEqual(eng._actor_light_tier(eng._resolve("pc")), 2)

    def test_a_lit_room_heals_on_entry(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        warp(eng, "the-side-street")
        eng.learn_places("pc", ["the-side-street", "the-inn"])
        pc.data["sanity"] = 8  # below max_sanity 10; a heal at the cap is a no-op
        eng.set_location("the-inn")
        self.assertEqual(pc.data["sanity"], 9)
        # Leaving and returning is a new entry, and heals again, up to the cap.
        go(eng, "the-side-street", "the-inn")
        self.assertEqual(pc.data["sanity"], 10)
        go(eng, "the-side-street", "the-inn")
        self.assertEqual(pc.data["sanity"], 10)


# --------------------------------------------------------------------------- #
# The 25-point body/mind split (decision D-020)
# --------------------------------------------------------------------------- #
class TestVitals(BaseTest):
    def test_a_bad_split_changes_nothing(self):
        _, eng, _ = dock()
        before = signature(eng.campaign)
        with self.assertRaises(EngineError):
            eng.set_vitals("pc", 20, 20)  # 40, not the level-1 budget of 25
        self.assertEqual(before, signature(eng.campaign))
        self.assertEqual(eng._resolve("pc").hp, 15)
        self.assertEqual(eng._resolve("pc").data["sanity"], 10)
        self.assertFalse(eng._resolve("pc").data.get("vitals_chosen"))

    def test_a_valid_split_sets_both_tracks(self):
        _, eng, _ = dock()
        chosen = eng.set_vitals("pc", 20, 5)
        pc = eng._resolve("pc")
        self.assertEqual(chosen["hp"], 20)
        self.assertEqual(pc.hp, 20)
        self.assertEqual(pc.data["max_hp"], 20)
        self.assertEqual(pc.data["sanity"], 5)
        self.assertEqual(pc.data["max_sanity"], 5)
        self.assertTrue(pc.data["vitals_chosen"])

    def test_a_heal_stops_at_max_sanity(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        self.assertEqual(eng._apply_sanity(pc, 5, "test"), 10)
        self.assertEqual(pc.data["sanity"], 10)

    def test_level_up_adds_five_and_a_bad_split_changes_nothing(self):
        _, eng, _ = dock()
        before = signature(eng.campaign)
        with self.assertRaises(EngineError):
            eng.level_up("pc", 3, 3)  # 6, not the 5 a level grants
        self.assertEqual(before, signature(eng.campaign))
        gained = eng.level_up("pc", 3, 2)
        pc = eng._resolve("pc")
        self.assertEqual(gained["level"], 2)
        self.assertEqual(pc.data["max_hp"], 18)       # 15 + 3
        self.assertEqual(pc.hp, 18)
        self.assertEqual(pc.data["max_sanity"], 12)   # 10 + 2
        self.assertEqual(pc.data["sanity"], 12)


class TestOmen(BaseTest):
    """Losing hit points or Sanity rolls the omen table and puts the row in play."""

    def test_a_high_physical_roll_is_only_the_wound(self):
        _, eng, _ = dock()
        eng.roller = FakeRoller(faces=[18])
        eng.apply_damage("pc", 2, source="test")
        pc = eng._resolve("pc")
        self.assertEqual(pc.hp, 13)
        self.assertEqual(pc.data.get("ailments") or [], [])
        omen = next(r for r in eng._results if r.get("kind") == "omen")
        self.assertIn("nothing further", omen["line"])
        self.assertEqual(omen["die"], "red")
        self.assertEqual(omen["die_label"], "Red Die")
        self.assertEqual(omen["dice"], [18])

    def test_a_low_physical_roll_disables_a_hand_until_brawn_is_spent(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "knife")
        eng.roller = FakeRoller(faces=[2])
        eng.apply_damage("pc", 1, source="test")
        pc = eng._resolve("pc")
        card = pc.data["ailments"][0]
        self.assertEqual(card["name"], "Dislocated Elbow")
        self.assertEqual(card["item"], "knife")
        with self.assertRaises(EngineError):
            eng.use_ability("pc", "knife", "quick_slash", target="Red Townsman")
        pc.data["pool"] = {"Brawn": 2}
        eng.cure_ailment("pc", card["id"])
        self.assertEqual(pc.data.get("ailments") or [], [])
        self.assertEqual(pc.data.get("pool") or {}, {})

    def test_an_enemy_losing_hit_points_does_not_roll_the_table(self):
        _, eng, _ = dock()
        eng.roller = FakeRoller(faces=[2])
        eng.apply_damage("enemy-Red Townsman", 1, source="test")
        self.assertFalse(any(r.get("kind") == "omen" for r in eng._results))

    def test_losing_sanity_can_bring_an_enemy_here(self):
        _, eng, _ = dock()
        eng.roller = FakeRoller(faces=[3])
        eng._apply_sanity(eng._resolve("pc"), -1, "test")
        foe = eng._resolve("enemy-Red Townsman")
        self.assertEqual(foe.data.get("location"), "the-dock")
        self.assertTrue(eng._scene(eng._resolve("pc")).get("threat"))
        omen = next(r for r in eng._results if r.get("kind") == "omen")
        self.assertIn("fog", omen["line"])

    def test_a_darkened_blank_deals_hit_points_when_it_turns_up(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")  # hand light keeps the fog from charging Sanity
        pc = eng._resolve("pc")
        glass = next(d for d in pc.data["dice"] if d.get("id") == "glass")
        index = next(i for i, face in enumerate(glass["faces"]) if not normalise_face(face))
        pc.data["hurt_faces"] = [{"die": "glass", "index": index}]
        eng.roller = FakeRoller(faces=[1, index + 1, 18])
        eng.roll_round("pc")
        self.assertEqual(pc.hp, 14)  # 15, then 1 from the darkened face

    def test_a_jinx_is_spent_off_and_a_cracked_face_comes_back(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        before = dict(pc.data["proficiency"])
        eng.roller = FakeRoller(faces=[6])
        eng.apply_damage("pc", 1, source="test")
        short = pc.data["ailments"][0]
        self.assertEqual(short["name"], "Stiff Achilles")
        self.assertEqual(short["tier"], "Jinx")
        self.assertEqual(eng._omen_penalty(pc), 1)
        pc.data["pool"] = {"Finesse": 1}
        eng.cure_ailment("pc", short["id"])
        self.assertEqual(eng._omen_penalty(pc), 0)

        eng.roller = FakeRoller(faces=[10])
        eng.apply_damage("pc", 1, source="test")
        cracked = pc.data["ailments"][0]
        self.assertEqual(cracked["name"], "Fractured Shin")
        self.assertLess(pc.data["proficiency"].get("Brawn", 0), before.get("Brawn", 0))
        pc.data["pool"] = {"Brawn": 2}
        eng.cure_ailment("pc", cracked["id"])
        self.assertEqual(pc.data["proficiency"].get("Brawn"), before.get("Brawn"))
        self.assertEqual(pc.data.get("ailments") or [], [])

    def test_a_resolve_cost_is_paid_from_insight(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        eng.roller = FakeRoller(faces=[6])
        eng._apply_sanity(pc, -1, "test")
        card = pc.data["ailments"][0]
        self.assertEqual(card["name"], "Tunnel Vision")
        self.assertEqual(card["cost"], {"Resolve": 2})
        pc.data["pool"] = {"Insight": 2, "Brawn": 1}
        eng.cure_ailment("pc", card["id"])
        self.assertEqual(pc.data.get("ailments") or [], [])
        self.assertEqual(pc.data.get("pool"), {"Brawn": 1})

    def test_the_worse_roll_does_not_stack(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        # The first omen keeps the lower die, so the second loss rolls twice.
        eng.roller = FakeRoller(faces=[10, 10, 10])
        eng._apply_sanity(pc, -1, "test")
        eng._apply_sanity(pc, -1, "test")
        cards = [a for a in pc.data["ailments"] if a.get("does") == "d20-lowest"]
        self.assertEqual(len(cards), 1)
        self.assertEqual(sum(1 for r in eng._results if r.get("kind") == "omen"), 1)

    def test_a_high_sanity_roll_is_only_the_fog_and_a_spawn_leaves_no_card(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        eng.roller = FakeRoller(faces=[18])
        eng._apply_sanity(pc, -1, "test")
        self.assertEqual(pc.data.get("ailments") or [], [])
        omen = next(r for r in eng._results if r.get("kind") == "omen")
        self.assertIn("only the quiet", omen["line"])

        eng._results.clear()
        eng.roller = FakeRoller(faces=[3])
        eng._apply_sanity(pc, -1, "test")
        self.assertEqual(pc.data.get("ailments") or [], [])
        foe = eng._resolve("enemy-Red Townsman")
        self.assertEqual(foe.data.get("location"), "the-dock")


# --------------------------------------------------------------------------- #
# Face-point progression (earn / spend / Quilp third die)
# --------------------------------------------------------------------------- #
class TestProgression(BaseTest):
    def test_passing_a_look_gate_earns_a_face_point(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        self.assertEqual(int(pc.data.get("face_points", 0) or 0), 0)
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[15])  # success through the fog
        r = eng.look("pc")
        self.assertEqual(r["result"], "success")
        self.assertEqual(pc.data["face_points"], FACE_POINT_CHECK)
        # A miss earns nothing further (partial/fail both stay at the prior total).
        eng._resolve("pc").data["pool"] = {"Vision": 1}
        eng.roller = FakeRoller(faces=[3])
        before = pc.data["face_points"]
        r = eng.look("pc")
        self.assertEqual(r["result"], "fail")
        self.assertEqual(pc.data["face_points"], before)

    def test_clearing_combat_awards_face_points(self):
        _, eng, _ = dock(armed=True)
        pc = eng._resolve("pc")
        eng._scene(pc, create=True)["threat"] = True
        foe = eng._resolve("enemy-Red Townsman")
        foe.data["location"] = "the-dock"
        foe.data["hp"] = 1
        eng.apply_damage(foe.id, 1, source="test")
        self.assertFalse(foe.alive())
        self.assertFalse(eng._scene(pc).get("threat"))
        self.assertEqual(pc.data["face_points"], FACE_POINT_COMBAT)

    def test_boss_clear_awards_two(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        eng.campaign.current_location = "the-crypt"
        eng._scene(pc, create=True)["threat"] = True
        # Keep the square's procession elsewhere so this scrap is boss-only.
        eng._resolve("enemy-Red Townsman").data["location"] = "the-town-square"
        boss = eng._resolve("enemy-The Bell-Horror")
        self.assertEqual(boss.data.get("tier"), "boss")
        boss.data["location"] = "the-crypt"
        boss.data["hp"] = 1
        eng.apply_damage(boss.id, 1, source="test")
        self.assertEqual(pc.data["face_points"], FACE_POINT_BOSS)

    def test_spend_raises_a_face_and_recomputes_proficiency(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        pc.data["face_points"] = 2
        # Example Insight is two faces; a new face counts once more.
        self.assertEqual(pc.data["proficiency"].get("Insight"), 2)
        ash = next(i for i, d in enumerate(pc.data["dice"]) if d.get("id") == "ash")
        blank = next(i for i, f in enumerate(pc.data["dice"][ash]["faces"])
                     if not normalise_face(f))
        r = eng.spend_face_point("pc", ash, blank, "Resolve")
        self.assertEqual(r["face_points"], 1)
        self.assertEqual(normalise_face(pc.data["dice"][ash]["faces"][blank]),
                         {"Insight": 1})
        self.assertEqual(attribute_points(pc.data["dice"])["Insight"], 3)
        self.assertEqual(pc.data["proficiency"].get("Insight"), 3)
        # Over the face cap is rejected and leaves points unspent.
        iron = next(i for i, d in enumerate(pc.data["dice"]) if d.get("id") == "iron")
        with self.assertRaises(EngineError):
            eng.spend_face_point("pc", iron, 0, "Brawn")  # already Brawn 1 under face_cap 1
        self.assertEqual(pc.data["face_points"], 1)

    def test_third_die_is_blocked_until_quilp_bargain(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        # Book starts at four dice; Quilp unlocks a fifth.
        self.assertEqual(int(pc.data.get("dice_unlocked", 4) or 4), 4)
        self.assertEqual(len(pc.data["dice"]), 4)
        pc.data["face_points"] = 1
        with self.assertRaises(EngineError):
            eng.spend_face_point("pc", 4, 0, "Vision")
        with self.assertRaises(EngineError):
            eng.complete_quilp_bargain("pc")  # Quilp not here, no scrap

    def test_quilp_bargain_unlocks_third_die(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        # Put Charles and Quilp in the square with the scrap in hand.
        eng.campaign.current_location = "the-town-square"
        eng.campaign.entity("the-curio-shop-keeper").data["location"] = "the-town-square"
        eng.add_item("pc", "red-seal-scrap")
        self.assertTrue(eng.has_item("pc", "red-seal-scrap"))
        r = eng.complete_quilp_bargain("pc")
        self.assertEqual(r["dice_unlocked"], 5)
        self.assertEqual(len(pc.data["dice"]), 5)
        self.assertEqual(pc.data["dice"][4]["id"], "ember")
        self.assertEqual(pc.data["face_points"], QUILP_SEED_POINTS)
        self.assertFalse(eng.has_item("pc", "red-seal-scrap"))
        self.assertEqual(eng.campaign.objectives["Quilp's Bargain"]["status"], "complete")
        # Spending can fill a blank on the new die.
        eng.spend_face_point("pc", "ember", 0, "Vision")
        self.assertEqual(normalise_face(pc.data["dice"][4]["faces"][0]), {"Vision": 1})
        self.assertEqual(pc.data["face_points"], QUILP_SEED_POINTS - 1)

    def test_talking_to_quilp_teaches_the_bargain(self):
        _, eng, _ = dock()
        eng.campaign.current_location = "the-town-square"
        eng.campaign.entity("the-curio-shop-keeper").data["location"] = "the-town-square"
        r = eng.talk("pc", "ask")
        self.assertTrue(r.get("quilp"))
        fact = next(f for f in eng.campaign.facts if f.id == "quilp-bargain")
        self.assertIn("pc", fact.known_by)

    def test_progression_fields_persist_on_pc_data(self):
        _, eng, store = dock()
        pc = eng._resolve("pc")
        pc.data["face_points"] = 4
        pc.data["dice_unlocked"] = 3
        eng._save()
        loaded = store.load_campaign(eng.campaign.id)
        restored = Engine(loaded, store=store, roller=FakeRoller())
        again = restored._resolve("pc")
        self.assertEqual(again.data["face_points"], 4)
        self.assertEqual(again.data["dice_unlocked"], 3)


class TestDeath(BaseTest):
    """Body or Sanity at 0 ends the player for good."""

    def test_zero_body_kills_the_player(self):
        _, eng, _ = dock()
        eng.roller = FakeRoller(faces=[18])
        eng.apply_damage("pc", 999, source="test")
        pc = eng._resolve("pc")
        self.assertEqual(pc.hp, 0)
        self.assertIn("dead", pc.conditions)
        self.assertFalse(pc.alive())
        death = next(r for r in eng._results if r.get("kind") == "death")
        self.assertEqual(death["cause"], "hp")
        with self.assertRaises(ActorDownError) as ctx:
            eng.roll_round("pc")
        self.assertIn("dead", str(ctx.exception).lower())
        self.assertEqual(eng.heal("pc", 5), 0)

    def test_zero_sanity_kills_the_player(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        eng.roller = FakeRoller(faces=[18])
        eng._apply_sanity(pc, -999, "test")
        self.assertEqual(pc.data["sanity"], 0)
        self.assertIn("dead", pc.conditions)
        self.assertFalse(pc.alive())
        death = next(r for r in eng._results if r.get("kind") == "death")
        self.assertEqual(death["cause"], "sanity")
        with self.assertRaises(ActorDownError):
            eng.glance("pc")


class TestSquareBellAndMarketMasses(BaseTest):
    """Town Bell monument drains Sanity; fish-market crates spill two trash masses."""

    def test_examining_the_town_bell_hums_and_costs_sanity(self):
        _, eng, _ = dock()
        go(eng, "the-causeway", "the-town-square")
        eng.glance("pc")
        pc = eng._resolve("pc")
        before = pc.data["sanity"]
        r = eng.examine("pc", "bell")
        self.assertEqual(r.get("feature"), "bell")
        self.assertEqual(r.get("sanity"), -1)
        self.assertEqual(pc.data["sanity"], before - 1)
        self.assertIn("humming", (r.get("note") or "").lower())
        # Re-examine does not stack the hum.
        eng.examine("pc", "bell")
        self.assertEqual(pc.data["sanity"], before - 1)

    def test_fish_market_crates_burst_two_writhing_masses(self):
        _, eng, _ = dock()
        go(eng, "the-causeway", "the-town-square", "the-fish-market")
        eng.glance("pc")
        before = [
            e for e in eng.campaign.entities.values()
            if e.kind == "enemy" and e.data.get("encounter") == "fish-market-masses"
            and e.data.get("location") == "the-fish-market"
        ]
        self.assertEqual(before, [])
        r = eng.examine("pc", "crates")
        self.assertEqual(r.get("feature"), "market-crates")
        self.assertIn("burst", (r.get("note") or "").lower())
        masses = [
            e for e in eng.campaign.entities.values()
            if e.kind == "enemy" and e.alive()
            and e.data.get("encounter") == "fish-market-masses"
            and e.data.get("location") == "the-fish-market"
        ]
        self.assertEqual(len(masses), 2)
        self.assertTrue(all(e.name == "Writhing Mass" for e in masses))
        self.assertTrue(all(str(e.data.get("tier") or "") != "boss" for e in masses))
        self.assertTrue(eng._scene(eng._resolve("pc")).get("threat"))


class TestCaseEnding(BaseTest):
    """Find Jamerson at the grate, slay the square Abomata, escape with the key."""

    def _find_jamerson(self, eng):
        warp(eng, "the-smugglers-tunnels")
        # Warp skips arrive reveal; open features must be marked before examine.
        eng._reveal_adjacent(eng._resolve("pc"), "the-smugglers-tunnels")
        return eng.examine("pc", "dock-grate")

    def _fell_abomata(self, eng):
        # Summoning places the Abomata in the square; tests may skip the chamber walk.
        for foe in eng.campaign.entities.values():
            if foe.kind == "enemy" and foe.data.get("encounter") == "bell-horror":
                foe.data["location"] = "the-town-square"
        warp(eng, "the-town-square")
        eng.wake_encounter_here("pc")
        foe = next(
            e for e in eng.campaign.entities.values()
            if e.kind == "enemy" and e.data.get("encounter") == "bell-horror"
        )
        eng.apply_damage(foe.id, 999, source="test")
        return foe

    def test_examining_the_dock_grate_finds_jamerson(self):
        _, eng, _ = dock()
        r = self._find_jamerson(eng)
        self.assertEqual(r.get("feature"), "dock-grate")
        self.assertEqual(
            eng.campaign.objectives["Find Jamerson's Fate"]["status"], "complete")
        self.assertTrue(eng._knows_fact(eng._resolve("pc"), "jamerson-found"))
        self.assertIn("jamersons-journal", r.get("found") or [])

    def test_deciphering_the_sigil_learns_the_truth(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        # Skip the ready delay so decipher can run this round.
        eng._resolve("pc").data["hand_ready"] = {"lantern": 0}
        eng._resolve("pc").data["pool"] = {"Vision": 2}
        eng.roller = FakeRoller(faces=[20])
        eng.use_ability("pc", "lantern", "decipher")
        self.assertTrue(eng._knows_fact(eng._resolve("pc"), "sigil-true"))

    def test_killing_the_abomata_after_jamerson_starts_the_escape(self):
        _, eng, _ = dock()
        self._find_jamerson(eng)
        self._fell_abomata(eng)
        self.assertEqual(eng.campaign.objectives["Silence the Bell"]["status"], "complete")
        self.assertEqual(eng.campaign.status, "active")
        self.assertTrue(eng._knows_fact(eng._resolve("pc"), "abomata-fallen"))
        self.assertTrue(eng.has_item("pc", "escape-key"))
        self.assertTrue(eng.has_item("pc", "mayors-letter"))
        self.assertTrue(any(r.get("kind") == "rout" for r in eng._results))
        # Square → market → alley → garden → forest (escape key + abomata-fallen).
        go(eng, "the-fish-market", "the-back-alley", "the-garden", "the-forest")
        self.assertEqual(eng.campaign.status, "won")
        self.assertEqual(eng.campaign.objectives["Escape Minster"]["status"], "complete")
        self.assertTrue(any(r.get("kind") == "victory" and r.get("route") == "forest"
                            for r in eng._results))

    def test_forest_door_is_barred_before_the_abomata_falls(self):
        _, eng, _ = dock()
        go(eng, "the-causeway", "the-town-square",
           "the-fish-market", "the-back-alley", "the-garden")
        eng._resolve("pc").data.pop("moved_round", None)
        with self.assertRaises(EngineError) as ctx:
            eng.set_location("the-forest")
        self.assertIn("forest", str(ctx.exception).lower())
        self.assertEqual(eng.campaign.current_location, "the-garden")

    def test_chapel_gate_needs_the_key(self):
        _, eng, _ = dock()
        go(eng, "the-causeway", "the-town-square")
        eng._resolve("pc").data.pop("moved_round", None)
        with self.assertRaises(EngineError) as ctx:
            eng.set_location("minster-abbey")
        self.assertIn("key", str(ctx.exception).lower())
        give(eng, "chapel-gate-key")
        go(eng, "minster-abbey")
        self.assertEqual(eng.campaign.current_location, "minster-abbey")

    def test_kiosk_door_needs_key_or_force(self):
        _, eng, _ = dock()
        go(eng, "the-causeway")
        eng._resolve("pc").data.pop("moved_round", None)
        with self.assertRaises(EngineError) as ctx:
            eng.set_location("the-kiosk")
        self.assertIn("kiosk", str(ctx.exception).lower())
        give(eng, "kiosk-door-key")
        go(eng, "the-kiosk")
        self.assertEqual(eng.campaign.current_location, "the-kiosk")

    def test_kiosk_door_force_partial_opens_and_hurts(self):
        _, eng, _ = dock()
        # Stand on the causeway without spending this round's move — forcing is the step.
        warp(eng, "the-causeway")
        eng.learn_places("pc", ["the-causeway"])
        pc = eng._resolve("pc")
        before = pc.hp
        pc.data["pool"] = {"Brawn": 2}
        # Brawn proficiency is 4; natural 6 → total 10 vs DC 12 (partial band 10–11).
        eng.roller = FakeRoller(faces=[6])
        r = eng.force_exit("pc", "the-kiosk")
        self.assertTrue(r.get("opened"))
        self.assertEqual(r.get("result"), "partial")
        self.assertEqual(eng.campaign.current_location, "the-kiosk")
        self.assertEqual(pc.hp, before - 1)
        forced = (pc.data.get("scenes") or {}).get("the-causeway", {}).get("forced_exits") or []
        self.assertIn("the-kiosk", forced)
        # Coming back, the forced breach still clears the lock.
        go(eng, "the-causeway", "the-kiosk")
        self.assertEqual(eng.campaign.current_location, "the-kiosk")

    def test_kiosk_door_force_fail_keeps_lock(self):
        _, eng, _ = dock()
        warp(eng, "the-causeway")
        eng.learn_places("pc", ["the-causeway"])
        pc = eng._resolve("pc")
        before = pc.hp
        pc.data["pool"] = {"Brawn": 2}
        eng.roller = FakeRoller(faces=[5])
        r = eng.force_exit("pc", "the-kiosk")
        self.assertFalse(r.get("opened"))
        self.assertEqual(r.get("result"), "fail")
        self.assertEqual(eng.campaign.current_location, "the-causeway")
        self.assertEqual(pc.hp, before - 1)
        with self.assertRaises(EngineError):
            eng.set_location("the-kiosk")

    def test_boat_escape_needs_the_skiffman_overboard(self):
        _, eng, _ = dock()
        # He refuses the ask, then Brawn forces the knife: he goes into the
        # red water; the skiff stays.
        eng.talk("pc", "ask")  # he mentions the knife
        eng._resolve("pc").data["pool"] = {"Insight": 1, "Brawn": 1}
        eng.roller = FakeRoller(faces=[1, 20])
        eng.talk("pc", "knife", ability="Insight")
        eng.talk("pc", "knife", ability="Brawn")
        self.assertEqual(eng.captain_state("pc"), "overboard")
        self.assertFalse(eng.campaign.entity("the-captain").alive())
        self._find_jamerson(eng)
        self._fell_abomata(eng)
        go(eng, "the-causeway", "the-dock")
        eng.depart("pc")
        self.assertEqual(eng.campaign.status, "won")
        self.assertTrue(any(r.get("kind") == "victory" and r.get("route") == "boat"
                            for r in eng._results))

    def test_boat_escape_fails_if_he_cast_off_with_the_skiff(self):
        _, eng, _ = dock()
        self._find_jamerson(eng)
        self._fell_abomata(eng)
        go(eng, "the-causeway", "the-dock")
        # He cast off earlier from this slipway — skiff is gone with him.
        eng._scene(eng._resolve("pc"), create=True)["captain"] = "left"
        with self.assertRaises(EngineError) as ctx:
            eng.depart("pc")
        self.assertIn("skiff is gone", str(ctx.exception).lower())
        self.assertEqual(eng.campaign.status, "active")

    def test_killing_the_abomata_before_jamerson_is_not_victory(self):
        _, eng, _ = dock()
        self._fell_abomata(eng)
        self.assertEqual(eng.campaign.status, "active")
        self.assertNotEqual(
            eng.campaign.objectives.get("Silence the Bell", {}).get("status"),
            "complete",
        )
        self.assertFalse(eng._knows_fact(eng._resolve("pc"), "abomata-fallen"))
        self.assertFalse(eng.has_item("pc", "escape-key"))


# --------------------------------------------------------------------------- #
# Charles journal passages
# --------------------------------------------------------------------------- #
class TestCharlesJournal(BaseTest):
    def _ids(self, eng):
        return {e["id"] for e in eng.journal_for("pc")}

    def test_fresh_campaign_has_only_authored_start_entries(self):
        sc, eng, _ = dock()
        self.assertTrue(sc.journal, "journal corpus should load from journal_file")
        expected = [entry["id"] for entry in sc.journal if entry.get("unlock", {}).get("on") == "start"]
        self.assertIn("dock-arrival", expected)
        self.assertEqual(self._ids(eng), set(expected))
        unlocked = eng._resolve("pc").data.get("journal_unlocked") or []
        self.assertEqual(unlocked, expected)

    def test_enter_unlocks_location_once(self):
        _, eng, _ = dock()
        eng.campaign.current_location = "the-causeway"
        eng.learn_places("pc", ["the-causeway", "the-town-square"])
        eng.set_location("the-town-square")
        ids = self._ids(eng)
        self.assertIn("dock-arrival", ids)
        self.assertIn("square-first", ids)
        go(eng, "the-causeway", "the-town-square")
        unlocked = eng._resolve("pc").data.get("journal_unlocked") or []
        self.assertEqual(unlocked.count("square-first"), 1)

    def test_read_letter_unlocks_root(self):
        _, eng, _ = dock()
        eng.read("pc", "jamersons-letter")
        ids = self._ids(eng)
        self.assertIn("jamerson-letter", ids)

    def test_clue_expansion_appends_under_parent(self):
        _, eng, _ = dock()
        eng.read("pc", "jamersons-letter")
        # Plant and read Jamerson's journal as if found at the grate.
        eng.add_item("pc", "jamersons-journal")
        world = eng._world_item("jamersons-journal")
        if world is not None:
            world.data["held_by"] = "pc"
            world.data["at"] = None
        eng.read("pc", "jamersons-journal")
        cards = eng.journal_for("pc")
        letter = next(c for c in cards if c["id"] == "jamerson-letter")
        exp_ids = {x["id"] for x in letter.get("expansions") or []}
        self.assertIn("jamerson-journal-expand", exp_ids)
        # Expansion is not its own root card.
        self.assertNotIn("jamerson-journal-expand", {c["id"] for c in cards})

    def test_expansion_before_parent_unlocks_parent(self):
        _, eng, _ = dock()
        eng.add_item("pc", "jamersons-journal")
        world = eng._world_item("jamersons-journal")
        if world is not None:
            world.data["held_by"] = "pc"
            world.data["at"] = None
        eng.read("pc", "jamersons-journal")
        cards = eng.journal_for("pc")
        self.assertIn("jamerson-letter", {c["id"] for c in cards})
        letter = next(c for c in cards if c["id"] == "jamerson-letter")
        self.assertTrue(letter.get("expansions"))

    def test_talk_hale_stages(self):
        _, eng, _ = dock()
        eng.campaign.current_location = "the-warehouse"
        eng.learn_places("pc", ["the-warehouse"])
        eng.talk("pc", "ask")
        self.assertIn("hale-1", self._ids(eng))
        eng.talk("pc", "ask")
        self.assertIn("hale-2", self._ids(eng))
        eng.talk("pc", "ask")
        self.assertIn("hale-3", self._ids(eng))

    def test_see_enemy_hunger(self):
        _, eng, _ = dock()
        eng.campaign.current_location = "the-smugglers-tunnels"
        eng.learn_places("pc", ["the-smugglers-tunnels"])
        for foe in eng.campaign.entities.values():
            if foe.kind == "enemy" and foe.data.get("encounter") == "crawling-hunger":
                foe.data["location"] = "the-smugglers-tunnels"
        eng.wake_encounter_here("pc")
        self.assertIn("crawling-hunger", self._ids(eng))

    def test_locked_passages_never_in_journal_for(self):
        _, eng, _ = dock()
        ids = self._ids(eng)
        self.assertNotIn("abomata-sight", ids)
        self.assertNotIn("forest-edge", ids)
        self.assertNotIn("ainsley-3", ids)


if __name__ == "__main__":
    unittest.main()
