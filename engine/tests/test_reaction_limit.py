"""One counter action per round (decision D-038).

The rule, verbatim: "The player can only choose one counter action per round; if
they try to dodge/block/etc and fail, they take the hit automatically."

Pinned here: the limit is a ruleset value (``reactions_per_round``, Dicebound 1), a
failed counter is final (the hit lands, no retry), a spent round refuses every
further counter without cost, the allowance returns next round, the state is saved,
and a ruleset that sets the value to 2 gets two.
"""
import copy
import unittest
from unittest import mock

from dmcore import rulings
from dmcore.engine import (Engine, NoPendingAttackError, ReactionError,
                           ReactionSpentError, UnaffordableError)
from dmcore.state import Entity

from ._util import BaseTest, FakeRoller, signature
from .test_dicebound import dock, townsman_here


def _allowance(profile):
    """The number the pool step writes onto the reaction resource."""
    for proc in profile["procedures"]["procedures"]:
        if proc.get("id") != "open_pool":
            continue
        for step in proc.get("steps") or []:
            if step.get("op") == "adjust" and step.get("resource") == "reaction":
                if "ref" in step["set"]:
                    assert step["set"] == {"ref": "value.reactions_per_round"}
                    return next(row["initial"] for row in profile["procedures"]["values"]
                                if row["id"] == "reactions_per_round")
                return step["set"]["lit"]
    raise AssertionError("open_pool has no reaction allowance")


def _limit(eng, value, resolves=None):
    """Run ``eng`` under a ruleset whose ``reactions_per_round`` is ``value``.

    ``resolves`` sets ``failed_counter_resolves`` (None leaves the ruleset's own value).
    """
    from dmcore import systems
    real = systems.profile_for

    def patched(ruleset, *args, **kwargs):
        profile = real(ruleset, *args, **kwargs)
        rules = dict(profile.get("rules") or {})
        if value is None:
            rules.pop("reactions_per_round", None)
        else:
            rules["reactions_per_round"] = value
        if resolves is not None:
            rules["failed_counter_resolves"] = bool(resolves)
        return {**profile, "rules": rules}

    return mock.patch.object(systems, "profile_for", patched)


def _manual(eng):
    """The two-step flow: a failed counter stages the blow, "take the blow" lands it."""
    return _limit(eng, 1, resolves=False)


def _stage(eng, foe_d20, pool):
    """Open a fight and stage one pending blow from the Red Townsman."""
    loc = eng.campaign.entities.get(eng.campaign.current_location)
    if loc is not None:
        loc.data["environment"] = "lit"
    townsman_here(eng)
    eng._ensure_fight(eng._resolve("pc"))
    eng._resolve("pc").data["pool"] = dict(pool)
    eng.roller = FakeRoller(faces=[foe_d20])
    return eng.begin_pending_attack(eng._resolve("pc"), "red townsman")


def _second_foe(eng):
    """A second living foe in the place, so one round can carry two blows."""
    first = townsman_here(eng)
    twin = Entity(id="enemy-Second Townsman", kind="enemy", name="Second Townsman",
                  data=copy.deepcopy(first.data))
    twin.data["location"] = eng.campaign.current_location
    eng.campaign.entities[twin.id] = twin
    return twin


class TestOneReactionPerRound(BaseTest):

    def test_the_rule_is_a_ruleset_value_not_a_constant(self):
        self.assertEqual(rulings.merge_rules("dice", None)["reactions_per_round"], 1)
        self.assertIs(rulings.merge_rules("dice", None)["failed_counter_resolves"], True)
        _, eng, _ = dock()
        self.assertTrue(eng.failed_counter_resolves())
        self.assertEqual(eng._rules()["reactions_per_round"], 1)
        self.assertEqual(eng.reaction_limit(), 1)

    def test_a_held_counter_spends_the_round(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=10, pool={"Brawn": 1, "Finesse": 1, "Vision": 1})
        eng.roller = FakeRoller(faces=[19])
        held = eng.react("pc", "block")
        self.assertTrue(held["last_counter"]["success"])
        self.assertEqual(held["effective_ac"], 12)
        state = eng.phase("pc")["reaction"]
        self.assertFalse(state["allowed"])
        self.assertEqual((state["code"], state["used"], state["limit"], state["remaining"]),
                         ("spent", 1, 1, 0))
        self.assertTrue(state["spent"])
        self.assertEqual(state["reason"], "You have already reacted this round.")
        self.assertEqual(state["last"]["reaction"], "block")
        self.assertTrue(state["last"]["success"])

    def test_a_second_counter_is_refused_for_nothing(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=10, pool={"Brawn": 1, "Finesse": 1, "Vision": 1})
        eng.roller = FakeRoller(faces=[19])
        eng.react("pc", "block")
        before = signature(eng.campaign)
        rolls = len(eng.campaign.roll_log)
        for rid in ("dodge", "cover", "block", "nonsense"):
            with self.assertRaises(ReactionSpentError) as raised:
                eng.react("pc", rid)
            self.assertEqual(raised.exception.kind, "spent")
            self.assertEqual(raised.exception.player_message,
                             "You have already reacted this round.")
            self.assertIsInstance(raised.exception, ReactionError)
        # Nothing was spent, rolled or recorded.
        self.assertEqual(signature(eng.campaign), before)
        self.assertEqual(len(eng.campaign.roll_log), rolls)
        self.assertEqual(eng._resolve("pc").data["pool"], {"Finesse": 1, "Vision": 1})

    def test_taking_what_comes_is_no_reaction(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=10, pool={"Brawn": 1})
        res = eng.resolve_pending("pc")
        self.assertTrue(res["hit"])
        self.assertEqual(eng._resolve("pc").data.get("reactions_used", 0), 0)

    def test_a_refusal_before_any_try_costs_nothing_and_is_not_counted(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=10, pool={"Finesse": 1})
        before = signature(eng.campaign)
        with self.assertRaises(UnaffordableError):          # Block wants Brawn
            eng.react("pc", "block")
        with self.assertRaises(ReactionError):              # no such counter
            eng.react("pc", "teleport")
        self.assertEqual(signature(eng.campaign), before)
        state = eng.reaction_state("pc")
        self.assertTrue(state["allowed"])
        self.assertEqual(state["used"], 0)
        self.assertEqual([o["id"] for o in state["options"]], ["block", "dodge", "cover"])
        self.assertEqual([o["affordable"] for o in state["options"]], [False, True, False])

    def test_no_blow_no_counter(self):
        _, eng, _ = dock()
        with self.assertRaises(NoPendingAttackError):
            eng.react("pc", "block")
        state = eng.phase("pc")["reaction"]
        self.assertFalse(state["allowed"])
        self.assertEqual(state["code"], "none_incoming")
        self.assertEqual(state["reason"], "You have no incoming attack.")
        self.assertEqual(state["used"], 0)


class TestFailureIsFinal(BaseTest):

    def _hard(self, pending):
        for reaction in pending["reactions"]:       # a hard counter: DC 18 against the die
            reaction["check"] = {"ability": "Brawn", "dc": 18}

    def test_a_failed_counter_lands_the_blow_in_the_same_call(self):
        _, eng, _ = dock()
        # The foe rolled a 2: that would miss AC 10. A failed counter lands it anyway.
        _stage(eng, foe_d20=2, pool={"Brawn": 1, "Finesse": 1})
        pending = eng._resolve("pc").data["pending_attack"]
        self.assertFalse(pending["would_hit"])
        self._hard(pending)
        hp = eng._resolve("pc").hp
        eng.roller = FakeRoller(faces=[1, 3])        # the player's die, then the damage die
        out = eng.react("pc", "block")
        counter = out["last_counter"]
        self.assertFalse(counter["success"])
        self.assertTrue(counter["blow_lands"])
        self.assertEqual(counter["text"], "You failed to block — the blow lands.")
        self.assertEqual(counter["note"], counter["text"])
        # The resolution rides in the same result.
        self.assertTrue(out["resolved"])
        self.assertTrue(out["auto_resolved"])
        self.assertTrue(out["hit"])
        self.assertTrue(out["hit_lands"])
        self.assertGreater(out["damage"], 0)
        self.assertEqual(out["damage_dice"], [3])
        self.assertEqual(out["defence"], 0)
        self.assertEqual(eng._resolve("pc").hp, hp - out["damage"])
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))
        kinds = [r["kind"] for r in eng._results[-6:] if r.get("kind") in ("react", "enemy_attack")]
        self.assertEqual(kinds, ["react", "enemy_attack"])
        state = eng.phase("pc")["reaction"]
        self.assertFalse(state["allowed"])
        self.assertEqual(state["code"], "none_incoming")
        self.assertEqual(state["used"], 1)
        self.assertFalse(state["last"]["success"])
        self.assertEqual(state["last"]["text"], "You failed to block — the blow lands.")

    def test_the_failed_blow_rolls_one_damage_die_and_applies_it_once(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=14, pool={"Finesse": 1})
        before = len(eng.campaign.roll_log)
        hp = eng._resolve("pc").hp
        eng.roller = FakeRoller(faces=[2, 4])
        out = eng.react("pc", "dodge")
        self.assertEqual(out["last_counter"]["text"], "You failed to dodge — the blow lands.")
        fresh = eng.campaign.roll_log[before:]
        self.assertEqual([r.actor for r in fresh][:2], ["pc", "enemy-Red Townsman"])  # then any omen
        self.assertEqual(eng._resolve("pc").hp, hp - out["damage"])
        # Nothing is left to take or to counter.
        with self.assertRaises(NoPendingAttackError):
            eng.resolve_pending("pc")
        with self.assertRaises(NoPendingAttackError):
            eng.react("pc", "block")

    def test_a_held_counter_is_unchanged_and_leaves_the_blow_to_take(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=10, pool={"Brawn": 1})
        eng.roller = FakeRoller(faces=[19])
        pending = eng.react("pc", "block")
        self.assertNotIn("resolved", pending)
        self.assertFalse(pending["would_hit"])
        self.assertNotIn("hit_lands", pending)
        self.assertFalse(pending["last_counter"]["blow_lands"])
        self.assertIsNotNone(eng._resolve("pc").data.get("pending_attack"))
        res = eng.resolve_pending("pc")
        self.assertFalse(res["hit"])
        self.assertEqual(res["damage"], 0)

    def test_taking_what_comes_still_uses_resolve_pending(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=14, pool={"Brawn": 1})
        res = eng.resolve_pending("pc")
        self.assertTrue(res["hit"])
        self.assertNotIn("auto_resolved", res)

    def test_a_failed_first_blow_does_not_open_a_counter_on_the_second(self):
        _, eng, _ = dock()
        _second_foe(eng)
        _stage(eng, foe_d20=14, pool={"Brawn": 2, "Finesse": 2})
        eng._resolve("pc").data["pending_attack_queue"] = ["enemy-Second Townsman"]
        eng.roller = FakeRoller(faces=[2, 3])
        out = eng.react("pc", "block")
        self.assertTrue(out["resolved"])
        nxt = out["next_pending"]
        self.assertEqual(nxt["attacker"], "enemy-Second Townsman")
        self.assertIs(eng._resolve("pc").data["pending_attack"]["id"] == nxt["id"], True)
        state = eng.phase("pc")["reaction"]
        self.assertEqual((state["allowed"], state["code"]), (False, "spent"))
        with self.assertRaises(ReactionSpentError):
            eng.react("pc", "dodge")

    def test_switched_off_a_failed_counter_stages_a_landing_blow(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=2, pool={"Brawn": 1, "Finesse": 1})
        self._hard(eng._resolve("pc").data["pending_attack"])
        with _manual(eng):
            self.assertFalse(eng.failed_counter_resolves())
            eng.roller = FakeRoller(faces=[1])
            pending = eng.react("pc", "block")
            self.assertNotIn("resolved", pending)
            self.assertTrue(pending["would_hit"])
            self.assertTrue(pending["hit_lands"])
            hp = eng._resolve("pc").hp
            eng.roller = FakeRoller(faces=[3])
            res = eng.resolve_pending("pc")
        self.assertTrue(res["hit"])
        self.assertEqual(eng._resolve("pc").hp, hp - res["damage"])

    def test_switched_off_no_retry_and_no_substitute(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=14, pool={"Brawn": 1, "Finesse": 1, "Vision": 1})
        with _manual(eng):
            eng.roller = FakeRoller(faces=[2])
            eng.react("pc", "dodge")
            state = eng.phase("pc")["reaction"]
            self.assertFalse(state["allowed"])
            self.assertEqual(state["code"], "failed")
            self.assertEqual(state["reason"], "You failed to dodge — the blow lands.")
            self.assertEqual(state["options"], [])
            before = signature(eng.campaign)
            for rid in ("dodge", "block", "cover"):
                with self.assertRaises(ReactionSpentError) as raised:
                    eng.react("pc", rid)
                self.assertEqual(raised.exception.kind, "failed")
            self.assertEqual(signature(eng.campaign), before)
        # Even with a second try left in the round, this blow is already landing.
        with _limit(eng, 2, resolves=False):
            self.assertEqual(eng.reaction_limit(), 2)
            with self.assertRaises(ReactionSpentError) as raised:
                eng.react("pc", "block")
            self.assertEqual(raised.exception.kind, "failed")

    def test_the_failed_line_is_the_rulesets_wording(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=14, pool={"Finesse": 1})
        base = eng._rules()
        words = dict(base["labels"], reaction_failed="Too slow to {action}.")
        with mock.patch.object(Engine, "_rules", lambda self: {**base, "labels": words}):
            eng.roller = FakeRoller(faces=[2])
            out = eng.react("pc", "dodge")
        self.assertEqual(out["last_counter"]["text"], "Too slow to dodge.")


class TestRoundsAndFoes(BaseTest):

    def test_the_allowance_returns_next_round(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=10, pool={"Brawn": 1})
        eng.roller = FakeRoller(faces=[19])
        eng.react("pc", "block")
        eng.resolve_pending("pc")
        self.assertEqual(eng._resolve("pc").data["reactions_used"], 1)
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 10, 1])     # pool, then the Townsman's open
        eng.roll_round("pc", tick_clock=False)
        pending = eng._resolve("pc").data.get("pending_attack")
        self.assertIsNotNone(pending, "a fighting round opens a blow")
        state = eng.phase("pc")["reaction"]
        self.assertTrue(state["allowed"], state)
        self.assertEqual((state["used"], state["remaining"]), (0, 1))
        self.assertIsNone(state["last"])
        eng.roller = FakeRoller(faces=[19])
        eng.react("pc", "block")
        self.assertFalse(eng.phase("pc")["reaction"]["allowed"])

    def test_a_second_blow_in_the_same_round_gets_no_counter(self):
        """Two foes means two blows in one round, but one counter action in all."""
        _, eng, _ = dock()
        _second_foe(eng)
        pc = eng._resolve("pc")
        _stage(eng, foe_d20=14, pool={"Brawn": 2, "Finesse": 2})
        pc.data["pending_attack_queue"] = ["enemy-Second Townsman"]
        eng.roller = FakeRoller(faces=[19])
        eng.react("pc", "block")
        eng.roller = FakeRoller(faces=[3])
        first = eng.resolve_pending("pc")
        second = first["next_pending"]
        self.assertEqual(second["attacker"], "enemy-Second Townsman")
        state = eng.phase("pc")["reaction"]
        self.assertFalse(state["allowed"])
        self.assertEqual(state["code"], "spent")
        before = signature(eng.campaign)
        with self.assertRaises(ReactionSpentError):
            eng.react("pc", "dodge")
        self.assertEqual(signature(eng.campaign), before)
        # The blow can still be taken, and the pool kept what the refusal did not touch.
        self.assertEqual(eng._resolve("pc").data["pool"], {"Brawn": 1, "Finesse": 2})
        eng.roller = FakeRoller(faces=[2])
        self.assertTrue(eng.resolve_pending("pc")["resolved"])

    def test_two_a_round_covers_both_blows(self):
        _, eng, _ = dock()
        _second_foe(eng)
        pc = eng._resolve("pc")
        with _limit(eng, 2):
            _stage(eng, foe_d20=14, pool={"Brawn": 2, "Finesse": 2})
            pc.data["pending_attack_queue"] = ["enemy-Second Townsman"]
            eng.roller = FakeRoller(faces=[19])
            eng.react("pc", "block")
            self.assertEqual(eng.phase("pc")["reaction"]["remaining"], 1)
            eng.roller = FakeRoller(faces=[3])
            first = eng.resolve_pending("pc")
            self.assertTrue(first["next_pending"])
            self.assertTrue(eng.phase("pc")["reaction"]["allowed"])
            eng.roller = FakeRoller(faces=[19])
            eng.react("pc", "dodge")
            self.assertFalse(eng.phase("pc")["reaction"]["allowed"])
            self.assertEqual(eng.phase("pc")["reaction"]["code"], "spent")
            with self.assertRaises(ReactionSpentError):
                eng.react("pc", "cover")

    def test_one_foe_swings_once_a_round(self):
        """The Townsman opens one blow per round, so one counter covers him."""
        _, eng, _ = dock()
        townsman_here(eng)
        eng._ensure_fight(eng._resolve("pc"))
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 10, 1])
        eng.roll_round("pc", tick_clock=False)
        pending = eng._resolve("pc").data["pending_attack"]
        self.assertEqual(pending["attacker"], "enemy-Red Townsman")
        eng.roller = FakeRoller(faces=[19])
        eng.react("pc", "block")
        eng.roller = FakeRoller(faces=[1])
        eng.resolve_pending("pc")
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack_queue"))
        self.assertIsNone(eng._resolve("pc").data.get("pending_attack"))

    def test_independent_balance_and_reset_edits_survive_a_profile_save(self):
        import tempfile
        from pathlib import Path

        from dmcore import systems

        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(systems, "OVERLAY_DIR", Path(tmp)):
            for key in ("reaction", "brawn"):
                with self.subTest(resource=key):
                    opened = systems.save_profile({"name": f"Bell {key}", "family": "dicebound"})
                    rows = opened["procedures"]["resources"]
                    balance = next(r for r in rows if r["id"] == key)
                    balance.update(max=8, initial=3)
                    pool = next(r for r in opened["procedures"]["procedures"] if r["id"] == "open_pool")
                    change = next(step for step in pool["steps"] if step.get("resource") == key)
                    change["set"] = {"lit": 5}
                    systems.save_profile(opened)
                    reopened = systems.profile_for(opened["id"])
                    self.assertEqual(reopened["procedures"], opened["procedures"])
                    self.assertEqual(reopened["rules"]["reactions_per_round"], 1)
                    reopened["name"] = "Revised " + key
                    systems.save_profile(reopened)
                    self.assertEqual(systems.profile_for(opened["id"])["procedures"], opened["procedures"])

    def test_a_reopened_copy_at_two_allows_a_second_response(self):
        """The limit, the pool step, and a second response survive reopening the copy."""
        import tempfile
        from pathlib import Path

        from dmcore import systems
        from dmcore.systems import save_profile

        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(systems, "OVERLAY_DIR", Path(tmp)):
            made = save_profile({"name": "Bell copy", "family": "dicebound"})
            opened = copy.deepcopy(made)
            opened["rules"]["reactions_per_round"] = 2
            save_profile(opened)
            reopened = systems.profile_for(made["id"])
            self.assertEqual(reopened["rules"]["reactions_per_round"], 2)
            self.assertEqual(_allowance(reopened), 2)
            self.assertNotIn('"procedures"', Path(tmp, f"{made['id']}.json").read_text())
            builtin = systems.profile_for("dicebound")
            self.assertEqual(builtin["rules"]["reactions_per_round"], 1)
            self.assertEqual(_allowance(builtin), 1)
            self.assertFalse(Path(tmp, "dicebound.json").exists())
            rules = copy.deepcopy(reopened["rules"])

        # Combat stays on the Dicebound ruleset. The allowance is the reopened copy.
        _, eng, _ = dock()
        eng._rules = lambda: dict(rules)
        self.assertEqual(eng.reaction_limit(), 2)
        self.assertEqual(systems.profile_for("dicebound")["rules"]["reactions_per_round"], 1)
        _stage(eng, foe_d20=10, pool={"Brawn": 1, "Finesse": 1, "Vision": 1})
        eng.roller = FakeRoller(faces=[19])
        eng.react("pc", "block")
        state = eng.phase("pc")["reaction"]
        self.assertEqual((state["used"], state["limit"], state["remaining"]), (1, 2, 1))
        eng.roller = FakeRoller(faces=[19])
        eng.react("pc", "dodge")
        self.assertFalse(eng.phase("pc")["reaction"]["allowed"])
        self.assertEqual(eng.phase("pc")["reaction"]["code"], "spent")
        with self.assertRaises(ReactionSpentError):
            eng.react("pc", "cover")
        self.assertEqual(systems.profile_for("dicebound")["rules"]["reactions_per_round"], 1)

    def test_a_ruleset_value_of_two_changes_the_limit(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=10, pool={"Brawn": 1, "Finesse": 1, "Vision": 1})
        with _limit(eng, 2):
            eng.roller = FakeRoller(faces=[19])
            eng.react("pc", "block")
            state = eng.phase("pc")["reaction"]
            self.assertTrue(state["allowed"])
            self.assertEqual((state["used"], state["limit"], state["remaining"]), (1, 2, 1))
            self.assertEqual([o["id"] for o in state["options"]], ["dodge", "cover"])
            eng.roller = FakeRoller(faces=[19])
            eng.react("pc", "dodge")
            state = eng.phase("pc")["reaction"]
            self.assertFalse(state["allowed"])
            self.assertEqual(state["code"], "spent")
            with self.assertRaises(ReactionSpentError) as raised:
                eng.react("pc", "cover")
            self.assertIn("already reacted", raised.exception.player_message)
            # Defences stacked: Armour 10 + 2 + 2.
            self.assertEqual(eng._resolve("pc").data["pending_attack"]["effective_ac"], 14)

    def test_a_ruleset_with_no_value_is_uncapped(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=10, pool={"Brawn": 1, "Finesse": 1, "Vision": 1})
        with _limit(eng, None):
            self.assertIsNone(eng.reaction_limit())
            eng.roller = FakeRoller(faces=[19])
            eng.react("pc", "block")
            state = eng.phase("pc")["reaction"]
            self.assertTrue(state["allowed"])
            self.assertIsNone(state["limit"])
            self.assertIsNone(state["remaining"])
            self.assertFalse(state["spent"])
            eng.react("pc", "dodge")


class TestSavedAndReplayed(BaseTest):

    def test_the_landed_blow_and_the_spent_round_survive_save_and_reload(self):
        _, eng, store = dock()
        _stage(eng, foe_d20=14, pool={"Brawn": 1, "Finesse": 1})
        hp = eng._resolve("pc").hp
        eng.roller = FakeRoller(faces=[2, 3])
        out = eng.react("pc", "block")
        reloaded = store.load_campaign("test-camp")
        pc = reloaded.entity("pc")
        self.assertEqual(pc.data["reactions_used"], 1)
        self.assertEqual(pc.hp, hp - out["damage"])
        self.assertNotIn("pending_attack", pc.data)
        self.assertFalse(pc.data["reaction_last"]["success"])
        fresh = Engine(reloaded, store)
        state = fresh.phase("pc")["reaction"]
        self.assertFalse(state["allowed"])
        self.assertEqual(state["used"], 1)
        self.assertEqual(state["last"]["text"], "You failed to block — the blow lands.")
        with self.assertRaises(NoPendingAttackError):
            fresh.react("pc", "dodge")

    def test_a_spent_round_after_a_held_counter_survives_reload(self):
        _, eng, store = dock()
        _stage(eng, foe_d20=10, pool={"Brawn": 1, "Finesse": 1})
        eng.roller = FakeRoller(faces=[19])
        eng.react("pc", "block")
        fresh = Engine(store.load_campaign("test-camp"), store)
        state = fresh.phase("pc")["reaction"]
        self.assertEqual((state["allowed"], state["code"], state["used"]), (False, "spent", 1))
        with self.assertRaises(ReactionSpentError):
            fresh.react("pc", "dodge")

    def test_the_switched_off_staged_blow_survives_reload(self):
        _, eng, store = dock()
        _stage(eng, foe_d20=14, pool={"Brawn": 1, "Finesse": 1})
        with _manual(eng):
            eng.roller = FakeRoller(faces=[2])
            eng.react("pc", "block")
        reloaded = store.load_campaign("test-camp")
        self.assertTrue(reloaded.entity("pc").data["pending_attack"]["hit_lands"])
        fresh = Engine(reloaded, store)
        self.assertEqual(fresh.phase("pc")["reaction"]["code"], "failed")
        fresh.roller = FakeRoller(faces=[3])
        self.assertTrue(fresh.resolve_pending("pc")["hit"])

    def test_the_same_moves_replay_to_the_same_state(self):
        def play():
            _, eng, _ = dock()
            _stage(eng, foe_d20=14, pool={"Brawn": 1, "Finesse": 1})
            eng.roller = FakeRoller(faces=[2, 3])
            eng.react("pc", "block")
            try:
                eng.react("pc", "dodge")
            except NoPendingAttackError:
                pass
            pc = eng._resolve("pc")
            return (pc.hp, dict(pc.data["pool"]), pc.data["reactions_used"],
                    eng.phase("pc")["reaction"]["code"], "pending_attack" in pc.data)

        self.assertEqual(play(), play())

    def test_a_finished_fight_gives_the_round_back(self):
        _, eng, _ = dock()
        _stage(eng, foe_d20=10, pool={"Brawn": 1})
        eng.roller = FakeRoller(faces=[19])
        eng.react("pc", "block")
        eng.resolve_pending("pc")
        self.assertEqual(eng._resolve("pc").data["reactions_used"], 1)
        foe = townsman_here(eng, hp=1)
        eng.apply_damage(foe.id, 5, source="test")
        self.assertEqual(eng._resolve("pc").data["reactions_used"], 0)


class TestRulesValue(BaseTest):

    def test_the_value_is_typed_and_clamped(self):
        self.assertEqual(rulings.merge_rules("dice", {"reactions_per_round": 2})
                         ["reactions_per_round"], 2)
        self.assertEqual(rulings.merge_rules("dice", {"reactions_per_round": 0})
                         ["reactions_per_round"], 1)
        self.assertEqual(rulings.merge_rules("dice", {"reactions_per_round": 99})
                         ["reactions_per_round"], rulings.REACTIONS_PER_ROUND_MAX)
        self.assertEqual(rulings.merge_rules("dice", {"reactions_per_round": "x"})
                         ["reactions_per_round"], 1)

    def test_the_engine_page_lists_it_as_a_number(self):
        rows = rulings.catalog_for("dice")
        section = next(row for row in rows if row["id"] == "reaction_limit")
        field = section["fields"][0]
        self.assertEqual((field["key"], field["kind"]), ("reactions_per_round", "int"))
        flag = section["fields"][1]
        self.assertEqual((flag["key"], flag["kind"]), ("failed_counter_resolves", "bool"))
        self.assertFalse([r for r in rulings.catalog_for("d20") if r["id"] == "reaction_limit"])
        self.assertIn("{reactions_per_round}", section["sentence"])
        self.assertIn("the hit lands", section["sentence"])
        # Other families never see it.
        self.assertFalse([r for r in rulings.catalog_for("d20") if r["id"] == "reaction_limit"])
        self.assertNotIn("reactions_per_round", rulings.merge_rules("d20", None))

    def test_the_wording_is_in_the_rulesets_labels(self):
        labels = rulings.merge_rules("dice", None)["labels"]
        self.assertIn("{action}", labels["reaction_failed"])
        self.assertTrue(labels["reaction_spent"])


if __name__ == "__main__":
    unittest.main()
