"""Requirement 15. Windows, reactions and interrupts, one live case per clause."""

import unittest

from dmcore import core_bridge
from tests._m2_projects import (
    action, adjust, book, branch, calc, lit, published, ref, resource, roll, seed_for, total,
)
from dmcore.procedures import construct


def window(kind, procedure, prompt="Respond?", optional=True):
    return {"op": "wait", "kind": kind, "procedure": procedure, "optional": optional, "prompt": prompt}


def reaction(name, steps, cost="guard"):
    return construct(name, name.capitalize(), steps, cost=[{"resource": cost, "amount": 1}])


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class Requirement15(unittest.TestCase):
    def test_requirement_15_before_and_after_execution_windows(self):
        for kind, harm_seen in (("before", 0), ("after", 3)):
            hit, wait = adjust("harm", 3), window(kind, "brace")
            authored = book("gate", [
                action("ram", [wait, hit] if kind == "before" else [hit, wait]),
                reaction("brace", [adjust("harm", -1), adjust("braced", 1)]),
            ], resources=[resource("harm", 0), resource("guard", 1), resource("braced", 0)])
            with self.subTest(window=kind), published(authored) as table:
                table.play("ram")
                self.assertEqual(table.balance("harm"), harm_seen)
                table.reload()
                table.answer("Play")
                # Before the blow there is no harm to remove. After it, one is taken back.
                self.assertEqual(table.balance("harm"), 3 if kind == "before" else 2)
                self.assertEqual((table.balance("guard"), table.balance("braced")), (0, 1))
                table.proof()

    def test_requirement_15_simultaneous_decisions(self):
        authored = book("vote", [action("call-vote", [
            {"op": "choice", "participants": ["ada", "bo"], "as": "votes", "prompt": "Vote.",
             "options": [{"id": "yes", "label": "Yes"}, {"id": "no", "label": "No"}]},
            {"op": "advance", "track": "motion", "amount": lit(1)},
        ])], tracks=[{"id": "motion", "label": "Motion", "min": 0, "max": 3, "initial": 0}])
        for order in (("ada", "bo"), ("bo", "ada")):
            with self.subTest(order=order), published(authored) as table:
                table.play("call-vote")
                first, second = order
                table.answer("Yes", first)
                self.assertEqual(table.state()["values"]['["track", "motion"]'], 0)
                # The other seat cannot see that vote, and the first seat cannot vote again.
                self.assertNotIn("yes", str(table.view(second).get("procedures", {}).get("pending")))
                self.assertEqual(table.answers(first), {})
                table.reload()
                table.answer("No", second)
                self.assertEqual(table.state()["values"]['["track", "motion"]'], 1)
                table.proof()

    def test_requirement_15_reaction_allowances(self):
        for allowance in (2, 1):
            authored = book("duel", [
                action("press", [adjust("harm", 2), window("reaction", "parry"), adjust("round", 1)]),
                reaction("parry", [adjust("harm", -2)]),
            ], resources=[resource("harm", 0), resource("round", 0), resource("guard", allowance)])
            with self.subTest(allowance=allowance), published(authored) as table:
                table.play("press")
                table.answer("Parry")
                table.play("press")
                self.assertEqual("Parry" in table.answers(), allowance == 2)
                table.answer("Parry" if allowance == 2 else "Pass")
                self.assertEqual(table.balance("harm"), 0 if allowance == 2 else 2)
                self.assertEqual(table.balance("round"), 2)
                table.proof()

    def test_requirement_15_priority_resolution(self):
        def ward(name, priority, **change):
            return {"op": "effect", "id": name, "listen": "adjust", "resource": "harm",
                    "priority": priority, **change}

        for shield, hex_, harm in ((1, 2, 3), (2, 1, 1)):
            authored = book("ward", [
                action("prepare", [ward("shield", shield, replace=1), ward("hex", hex_, add=2)]),
                action("suffer", [adjust("harm", 5)]),
            ], resources=[resource("harm", 0)])
            with self.subTest(shield=shield, hex=hex_), published(authored) as table:
                table.play("prepare")
                table.reload()
                table.play("suffer")
                self.assertEqual(table.balance("harm"), harm)
                table.proof()

    def test_requirement_15_protected_execution_steps(self):
        authored = book("rite", [action("bind", [
            adjust("salt", -1), {"op": "commit"}, adjust("circle", 1),
            window("reaction", "break-off"),
            roll(against=lit(4)),
            branch(calc("lt", total("die", "margin"), 0), [
                {"op": "cancel", "refund": ["staged"], "stop": True}]),
            adjust("bound", 1),
        ]), action("wander", [adjust("circle", 1)]), reaction("break-off", [adjust("bound", 0)])],
            resources=[resource("salt", 2), resource("circle", 0), resource("bound", 0), resource("guard", 1)])
        with published(authored, seed=seed_for(1)) as table:
            table.play("bind")
            # The open step cannot be entered by another action from either seat.
            for seat in ("ada", "bo"):
                table.refuse("wander", seat)
            table.answer("Pass")
            self.assertEqual([table.balance(n) for n in ("circle", "bound")], [0, 0])
            table.proof()

    def test_requirement_15_nested_interruptions(self):
        authored = book("fence", [
            action("lunge", [adjust("harm", 3), window("reaction", "parry"), adjust("beats", 1)]),
            reaction("parry", [adjust("harm", -3), window("reaction", "feint"), adjust("beats", 1)]),
            reaction("feint", [adjust("harm", 1)], cost="wit"),
        ], resources=[resource("harm", 0), resource("beats", 0), resource("guard", 1), resource("wit", 1)])
        with published(authored) as table:
            table.play("lunge")
            table.answer("Parry")
            self.assertEqual((table.balance("harm"), table.balance("beats")), (0, 0))
            table.reload()
            table.answer("Feint")
            self.assertEqual((table.balance("harm"), table.balance("beats")), (1, 2))
            self.assertEqual((table.balance("guard"), table.balance("wit")), (0, 0))
            table.proof()

    def test_requirement_15_pass_and_decline_handling(self):
        def bout(optional):
            return book("bout", [
                action("swing", [window("reaction", "duck", optional=optional), adjust("harm", 2)]),
                reaction("duck", [adjust("poise", 1)]),
            ], resources=[resource("harm", 0), resource("poise", 0), resource("guard", 1)])

        with published(bout(True)) as table:
            table.play("swing")
            table.answer("Pass")
            self.assertEqual([table.balance(n) for n in ("harm", "poise", "guard")], [2, 0, 1])
            self.assertIn("swing", table.offers())
            table.proof()
        with published(bout(False)) as table:
            table.play("swing")
            self.assertEqual(set(table.answers()), {"Duck"})

    def test_requirement_15_suspended_execution_across_restarts(self):
        authored = book("siege", [
            action("assault", [roll(), adjust("harm", total("die")), window("reaction", "shelter"),
                               roll("second"), adjust("harm", total("second"))]),
            reaction("shelter", [adjust("harm", -1)]),
        ], resources=[resource("harm", 0, maximum=20), resource("guard", 1)])
        with published(authored, seed=seed_for(4, 2)) as table:
            table.play("assault")
            self.assertEqual((table.balance("harm"), table.rolls()), (4, [4]))
            before = table.view()
            table.reload().reload()
            self.assertEqual(table.view(), before)
            table.answer("Shelter")
            # The first die was not drawn again, and the second follows it in the stream.
            self.assertEqual((table.balance("harm"), table.rolls()), (5, [4, 2]))
            table.proof()


if __name__ == "__main__":
    unittest.main()
