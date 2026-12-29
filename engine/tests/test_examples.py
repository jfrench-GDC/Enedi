"""The Tidal Archive, the v1 pair, and the Dicebound cases the engine already rolls."""

import copy
import itertools
import unittest

from dmcore.contract import PlanStore, executable_document, publish, sample_v1
from dmcore.dice import normalise_face
from dmcore.engine import Engine, NoPendingAttackError, ReactionSpentError, UnaffordableError
from dmcore.examples import BINDINGS, ArchiveTable, restore_document
from dmcore.gate import Gate
from dmcore.procedures import ProcedureError
from dmcore.systems import profile_for

from ._util import FakeRoller, signature
from .test_dicebound import dock
from .test_reaction_limit import _limit, _stage


class TidalTests(unittest.TestCase):
    def test_restore_meets_the_noise_once_and_a_replay_does_not_pay_again(self):
        table = ArchiveTable()
        opened = table.accept(["N1"], ["C1"], ["H1", "R1"])
        self.assertEqual(opened["status"], "waiting_choice")
        self.assertEqual(table.mara["actions"], 1)
        self.assertEqual(table.ivo["actions"], 2)
        self.assertEqual(table.draws, 2)
        self.assertEqual(sorted(table.bag), ["G1", "Z1"])
        self.assertEqual(table.view("mara")["exclusions"], [])
        self.assertEqual(table.view("ivo")["exclusions"], [{"card": "M1", "reason": "no matching icon"}])
        self.assertNotIn("order", table.view("mara"))
        self.assertEqual(table.view("gm")["order"], ["Z1", "G1"])
        done = table.answer("focus")
        self.assertEqual(done["outputs"]["total"], 6)
        self.assertEqual(done["outputs"]["margin"], 0)
        self.assertTrue(done["outputs"]["passed"])
        self.assertEqual(table.room["fragments"], 1)
        self.assertEqual(table.mara["fragments"], 1)
        self.assertEqual(table.mara["discard"], ["N1"])
        self.assertEqual(table.ivo["discard"], ["C1"])
        self.assertEqual(table.ivo["hand"], ["M1"])
        self.assertEqual(sorted(table.bag), ["G1", "H1", "R1", "Z1"])
        self.assertFalse(table.prism["ready"])
        self.assertEqual(table.staged, [])
        again = table.answer("focus")
        self.assertEqual(again["receipt"], done["receipt"])
        self.assertEqual(table.mara["fragments"], 1)
        self.assertEqual(table.room["fragments"], 1)

    def test_passing_the_prism_misses_and_still_cleans_up(self):
        table = ArchiveTable()
        table.accept(["N1"], ["C1"], ["H1", "R1"])
        done = table.answer("pass")
        self.assertEqual(done["outputs"]["total"], 5)
        self.assertEqual(done["outputs"]["margin"], -1)
        self.assertFalse(done["outputs"]["passed"])
        self.assertEqual(table.room["fragments"], 2)
        self.assertEqual(table.mara["fragments"], 0)
        self.assertEqual(table.mara["actions"], 1)
        self.assertTrue(table.prism["ready"])
        self.assertEqual(sorted(table.bag), ["G1", "H1", "R1", "Z1"])
        self.assertEqual(table.mara["discard"], ["N1"])

    def test_an_archivist_in_another_room_is_not_offered_the_card(self):
        table = ArchiveTable(ivo_here=False)
        before = list(table.ivo["hand"])
        with self.assertRaises(ProcedureError):
            table.accept(["N1"], ["C1"], ["H1", "R1"])
        self.assertEqual(table.ivo["hand"], before)
        self.assertEqual(table.mara["actions"], 2)
        opened = table.accept(["N1"], [], ["H1", "R1"])
        self.assertEqual(opened["status"], "waiting_choice")
        done = table.answer("focus")
        self.assertEqual(done["outputs"]["total"], 4)
        self.assertEqual(done["outputs"]["margin"], -2)
        self.assertEqual(table.ivo["hand"], ["C1", "M1"])
        self.assertEqual(table.mara["fragments"], 0)

    def test_a_different_hush_binding_does_not_change_restore(self):
        original = executable_document(restore_document())
        quiet = copy.deepcopy(BINDINGS)
        quiet["hush"] = {"value": 0, "again": False}
        table = ArchiveTable(bindings=quiet)
        self.assertEqual(executable_document(table.doc), original)
        self.assertNotEqual(table.scenario["digest"], ArchiveTable().scenario["digest"])
        table.accept(["N1"], ["C1"], ["H1", "R1"])
        self.assertEqual(table.draws, 1)
        self.assertEqual(table.held, ["H1"])
        done = table.answer("focus")
        self.assertEqual(done["outputs"]["total"], 6)
        self.assertEqual(executable_document(table.doc), original)
        other = ArchiveTable(noise=9)
        self.assertEqual(executable_document(other.doc), original)
        self.assertEqual(other.digest, table.digest)
        other.accept(["N1"], ["C1"], ["H1", "R1"])
        missed = other.answer("focus")
        self.assertEqual(missed["outputs"]["total"], 6)
        self.assertEqual(missed["outputs"]["margin"], -3)

    def test_a_card_with_no_matching_icon_is_refused_before_anything_moves(self):
        table = ArchiveTable()
        before = (list(table.mara["hand"]), list(table.ivo["hand"]), table.mara["actions"], list(table.bag))
        with self.assertRaises(ProcedureError):
            table.accept(["N1"], ["M1"], ["H1"])
        self.assertEqual((list(table.mara["hand"]), list(table.ivo["hand"]), table.mara["actions"], list(table.bag)), before)

    def test_the_prism_is_not_offered_when_it_is_not_equipped(self):
        table = ArchiveTable(prism=False)
        table.accept(["N1"], ["C1"], ["H1", "R1"])
        with self.assertRaises(ProcedureError):
            table.answer("focus")
        done = table.answer("pass", command_id="no-prism")
        self.assertEqual(done["outputs"]["total"], 5)
        self.assertTrue(table.prism["equipped"] is False)


class PairTests(unittest.TestCase):
    def test_the_pair_and_the_gap_run_from_the_pinned_plan(self):
        published = publish(sample_v1(), ruleset_id="sample")
        store = PlanStore()
        pin = store.pin(published, campaign_id="sample")
        pair = store.resolve(pin, "pair", {}, force={"dice": [8, 15]})
        self.assertEqual(pair["outputs"]["high"], 15)
        self.assertEqual(pair["outputs"]["sum"], 23)
        gap = store.resolve(pin, "gap", {"left": 23, "right": 15})
        self.assertEqual(gap["outputs"]["difference"], 8)
        self.assertFalse(any(row.get("op") == "roll" for row in gap["trace"]))


class DiceboundExamples(unittest.TestCase):
    def test_charles_opening_faces_keep_their_identity(self):
        _, eng, _ = dock(armed=True)
        pc = eng._resolve("pc")
        dice = copy.deepcopy(pc.data["dice"])
        self.assertEqual([die["id"] for die in dice], ["iron", "glass", "bone", "ash"])
        eng.roller = FakeRoller(faces=[1, 2, 1, 4])
        pool = eng.roll_round("pc", tick_clock=False)
        self.assertEqual(pool, {"Brawn": 1, "Vision": 1, "Insight": 1})
        self.assertNotIn("Finesse", pool)
        proficiency = dict(pc.data["proficiency"])
        self.assertEqual(proficiency["Brawn"], 4)
        shown = next(row for row in reversed(eng._results) if row.get("kind") == "roll_round")
        self.assertEqual(
            [(face["die"], face["value"], not face["face"]) for face in shown["shown"]],
            [("iron", 1, False), ("glass", 2, False), ("bone", 1, False), ("ash", 4, True)],
        )
        eng.use_ability("pc", "crowbar", "pry")
        self.assertNotIn("Brawn", pc.data["pool"])
        self.assertEqual(pc.data["proficiency"], proficiency)
        self.assertEqual(pc.data["dice"], dice)
        # Sixteen rounds in which every two dice show every pair of their faces.
        rounds = [(a, b, a ^ b, (0, 2, 3, 1)[a] ^ b) for a, b in itertools.product(range(4), repeat=2)]
        for one, two in itertools.combinations(range(4), 2):
            self.assertEqual(len({(faces[one], faces[two]) for faces in rounds}), 16)
        for faces in ([face + 1 for face in row] for row in rounds):
            eng.roller = FakeRoller(faces=list(faces))
            got = eng.roll_round("pc", tick_clock=False)
            expected = {}
            for die, index in zip(dice, faces):
                for attr, points in normalise_face(die["faces"][index - 1]).items():
                    expected[attr] = expected.get(attr, 0) + int(points)
            self.assertEqual(got, expected)
        self.assertEqual(pc.data["dice"], dice)

    def test_every_action_die_at_vision_two_against_twelve(self):
        gate = Gate(base=12, ability="Vision", proficiency=2, partial=3)
        for face in range(1, 21):
            outcome = gate.resolve(face).outcome
            if face <= 6:
                self.assertEqual(outcome, "fail", face)
            elif face <= 9:
                self.assertEqual(outcome, "partial", face)
            elif face <= 17:
                self.assertEqual(outcome, "success", face)
            else:
                self.assertEqual(outcome, "crit", face)

    def test_every_boss_pair_keeps_a_face_a_sum_and_one_band(self):
        sc, _, _ = dock()
        table = []

        def walk(node):
            if isinstance(node, dict):
                if isinstance(node.get("attack_table"), list) and node["attack_table"]:
                    table.extend(node["attack_table"])
                    return
                for value in node.values():
                    walk(value)
            elif isinstance(node, list):
                for value in node:
                    walk(value)

        walk(sc.raw)
        self.assertTrue(table)
        names = {}
        for left, right in itertools.product(range(1, 21), repeat=2):
            kept = max(left, right)
            total = left + right
            hits = [row for row in table if Engine._band_holds(row.get("band"), total)]
            self.assertEqual(len(hits), 1, (left, right))
            names[total] = hits[0]["name"]
            self.assertEqual(kept, max(left, right))
        self.assertEqual(names[2], names[12])
        self.assertNotEqual(names[12], names[13])
        self.assertEqual(names[40], names[33])

    def test_a_miss_stays_a_miss_until_a_failed_dodge_forces_it(self):
        _, eng, _ = dock()
        pending = _stage(eng, 9, {})
        self.assertFalse(pending["would_hit"])
        missed = eng.resolve_pending("pc")
        self.assertFalse(missed["hit"])
        self.assertEqual(missed.get("damage") or 0, 0)

        _, eng, _ = dock()
        _stage(eng, 9, {"Finesse": 1})
        eng.roller = FakeRoller(faces=[1, 1])
        landed = eng.react("pc", "dodge")
        self.assertEqual(landed["last_counter"]["d20"], 1)
        self.assertEqual(landed["last_counter"]["proficiency"], 2)
        self.assertEqual(landed["last_counter"]["total"], 3)
        self.assertFalse(landed["last_counter"]["success"])
        self.assertTrue(landed.get("auto_resolved"))
        self.assertTrue(landed["hit"])
        self.assertNotIn("Finesse", eng._resolve("pc").data.get("pool") or {})
        with self.assertRaises(NoPendingAttackError):
            eng.resolve_pending("pc")

    def test_an_unaffordable_counter_spends_nothing_and_the_allowance_returns(self):
        _, eng, _ = dock()
        _stage(eng, 10, {"Finesse": 1})
        before = signature(eng.campaign)
        with self.assertRaises(UnaffordableError):
            eng.react("pc", "block")
        self.assertEqual(signature(eng.campaign), before)

        _, eng, _ = dock()
        _stage(eng, 10, {"Finesse": 1})
        eng.roller = FakeRoller(faces=[20, 1])
        held = eng.react("pc", "dodge")
        self.assertTrue(held["last_counter"]["success"])
        self.assertEqual(eng._resolve("pc").data["reactions_used"], 1)
        with self.assertRaises(ReactionSpentError):
            eng.react("pc", "dodge")
        if eng._resolve("pc").data.get("pending_attack"):
            eng.resolve_pending("pc")
        eng.roller = FakeRoller(faces=[1, 1, 1, 1])
        eng.roll_round("pc", tick_clock=False)
        self.assertEqual(eng._resolve("pc").data.get("reactions_used") or 0, 0)

        _, manual, _ = dock()
        with _limit(manual, 1, resolves=False):
            self.assertFalse(manual.failed_counter_resolves())
            _stage(manual, 9, {"Finesse": 1})
            manual.roller = FakeRoller(faces=[1])
            pending = manual.react("pc", "dodge")
            self.assertFalse(pending["last_counter"]["success"])
            self.assertIsNotNone(manual._resolve("pc").data.get("pending_attack"))
            landed = manual.resolve_pending("pc")
            self.assertTrue(landed["hit"])
            with self.assertRaises(NoPendingAttackError):
                manual.resolve_pending("pc")

    def test_the_authored_omen_table_covers_the_red_die(self):
        book = profile_for("dicebound", book=True).get("book") or {}
        rows = []
        for entries in book.values():
            for entry in entries or []:
                if entry.get("id") == "omen-physical":
                    rows = list(entry.get("rows") or [])
        self.assertTrue(rows)
        self.assertNotEqual(len(rows), 40)
        for face in range(1, 21):
            hits = [row for row in rows if Engine._band_holds(row.get("band"), face)]
            self.assertEqual(len(hits), 1, face)
        high = next(row for row in rows if Engine._band_holds(row.get("band"), 18))
        self.assertIn("nothing further", str(high.get("line") or high.get("effect") or ""))
        _, eng, _ = dock()
        eng.roller = FakeRoller(faces=[2, 2])
        eng.apply_damage("pc", 1, source="test")
        eng.apply_damage("pc", 1, source="test")
        ailments = eng._resolve("pc").data.get("ailments") or []
        self.assertEqual(sum(1 for row in ailments if row.get("does") == "disable-hand"), 1)


if __name__ == "__main__":
    unittest.main()
