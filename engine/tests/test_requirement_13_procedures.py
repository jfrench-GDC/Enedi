"""Requirement 13. Procedures and expressions, one live case per clause.

Each book is original, published, installed and played by two seats with Python
gameplay off. ``proof`` then reloads, retries and replays it.
"""

import unittest

from dmcore import core_bridge
from tests._m2_projects import (
    action, adjust, book, branch, calc, lit, published, ref, refused_publication, resource, roll, seed_for, total,
)
from dmcore.procedures import construct


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class Requirement13(unittest.TestCase):
    def test_requirement_13_typed_inputs_and_outputs(self):
        helper = construct("price", "Price", [
            {"op": "set", "name": "due", "type": "number", "value": calc("mul", ref("input.goods"), 2)},
        ], inputs=[{"name": "goods", "type": "number"}], outputs=[{"name": "due", "type": "number"}])

        def stall(goods):
            return book("stall", [action("buy", [
                {"op": "call", "procedure": "price", "as": "bill", "inputs": {"goods": goods}},
                adjust("coin", calc("sub", 0, ref("due"))),
            ]), helper], resources=[resource("coin", 9)])

        with published(stall(lit(3))) as table:
            table.play("buy")
            self.assertEqual(table.balance("coin"), 3)
            self.assertEqual(table.balance("coin", "bo"), 9)
            table.proof()
        missing = stall(lit(3))
        missing["procedures"]["procedures"][0]["steps"][0]["inputs"] = {}
        self.assertTrue(any("map the input goods" in row for row in refused_publication(missing)))
        self.assertTrue(refused_publication(stall({"lit": "three", "type": "teapot"})))

    def test_requirement_13_arithmetic_and_derived_values(self):
        for bonus, rounding, expected in ((1, "floor", 2), (1, "ceil", 3), (4, "floor", 4)):
            derived = {"calc": "div", "round": rounding, "of": [
                calc("add", ref("resource.might"), ref("value.bonus")), lit(2)]}
            authored = book("forge", [action("shape", [
                {"op": "set", "name": "force", "type": "number", "value": derived},
                adjust("work", calc("min", ref("force"), 6)),
            ])], resources=[resource("might", 4), resource("work", 0)],
                values=[{"id": "bonus", "label": "Bonus", "type": "number", "initial": bonus}])
            with self.subTest(bonus=bonus, rounding=rounding), published(authored) as table:
                table.play("shape")
                self.assertEqual(table.balance("work"), expected)
                table.proof()

    def test_requirement_13_comparisons_and_logical_conditions(self):
        warm, fed = calc("gte", ref("resource.heat"), 2), calc("gt", ref("resource.food"), 0)
        authored = book("camp", [
            action("rest", [adjust("vigour", 1)], available={"all": [warm, fed]}),
            action("wake", [adjust("vigour", 1)], available={"any": [warm, fed]}),
            action("stoke", [adjust("heat", 1)]),
        ], resources=[resource("heat", 1), resource("food", 1), resource("vigour", 0)])
        with published(authored) as table:
            self.assertEqual(table.offers(), {"wake", "stoke"})
            table.refuse("rest")
            table.play("stoke")
            self.assertEqual(table.offers(), {"rest", "wake", "stoke"})
            self.assertEqual(table.offers("bo"), {"wake", "stoke"})
            table.play("rest")
            self.assertEqual(table.balance("vigour"), 1)
            table.proof()

    def test_requirement_13_target_selection(self):
        authored = book("ferry", [action("pass-rope", [
            adjust("rope", -1), adjust("rope", 1, target="other"),
        ], available=calc("gte", ref("resource.rope"), 1))],
            resources=[resource("rope", 1, other_write=True)])
        with published(authored) as table:
            offer = next(row for row in table.view()["actions"] if row["id"] == "pass-rope")
            self.assertEqual([row["id"] for row in offer["targets"]], ["bo"])
            for wrong in ({}, {"target": "ada"}, {"target": "nobody"}):
                table.refuse("pass-rope", **wrong)
            table.play("pass-rope", target="bo")
            self.assertEqual((table.balance("rope"), table.balance("rope", "bo")), (0, 2))
            table.proof()

    def test_requirement_13_result_bands_and_degrees_of_success(self):
        for face, marks in ((1, 0), (3, 1), (6, 2)):
            authored = book("lock", [action("pick", [
                roll(against=lit(3)),
                {"op": "compare", "as": "degree", "left": total("die"), "right": lit(3)},
                branch(calc("gte", ref("degree"), 3), [adjust("marks", 2)],
                       [branch(calc("gte", ref("degree"), 0), [adjust("marks", 1)])]),
            ])], resources=[resource("marks", 0)])
            with self.subTest(face=face), published(authored, seed=seed_for(face)) as table:
                table.play("pick")
                self.assertEqual(table.rolls(), [face])
                self.assertEqual(table.balance("marks"), marks)
                table.proof()

    def test_requirement_13_branches_and_nested_effects(self):
        authored = book("mill", [action("grind", [
            branch(calc("gt", ref("resource.grain"), 0), [
                adjust("grain", -1),
                branch(calc("gte", ref("resource.wind"), 2), [adjust("flour", 2)], [adjust("flour", 1)]),
            ], [adjust("dust", 1)]),
        ])], resources=[resource("grain", 1), resource("wind", 1), resource("flour", 0), resource("dust", 0)])
        with published(authored) as table:
            table.play("grind")
            self.assertEqual([table.balance(name) for name in ("grain", "flour", "dust")], [0, 1, 0])
            table.play("grind")
            self.assertEqual([table.balance(name) for name in ("grain", "flour", "dust")], [0, 1, 1])
            table.proof()

    def test_requirement_13_bounded_loops(self):
        def climb(bound):
            return book("climb", [action("climb", [{"op": "repeat", "max": bound, "steps": [
                adjust("height", 1), adjust("breath", -1),
            ], "stop_when": calc("lte", ref("resource.breath"), 0)}])],
                resources=[resource("height", 0), resource("breath", 3)])

        for bound, height in ((8, 3), (2, 2)):
            with self.subTest(bound=bound), published(climb(bound)) as table:
                table.play("climb")
                self.assertEqual(table.balance("height"), height)
                table.proof()
        self.assertTrue(any("bound from 1 to 32" in row for row in refused_publication(climb(33))))

    def test_requirement_13_reusable_helper_procedures(self):
        mend = construct("mend", "Mend", [adjust("cloth", ref("input.by"))],
                         inputs=[{"name": "by", "type": "number"}])

        def call(by):
            return {"op": "call", "procedure": "mend", "inputs": {"by": lit(by)}}

        authored = book("loom", [action("patch", [call(1)]), action("weave", [call(2), call(1)]), mend],
                        resources=[resource("cloth", 0)])
        with published(authored) as table:
            table.play("patch")
            self.assertEqual(table.balance("cloth"), 1)
            table.play("weave")
            self.assertEqual(table.balance("cloth"), 4)
            self.assertNotIn("mend", {row["id"] for row in table.view()["actions"]})
            table.proof()

    def test_requirement_13_explicit_return_values(self):
        judge = construct("judge", "Judge", [
            {"op": "set", "name": "hidden", "type": "number", "value": lit(7)},
            {"op": "set", "name": "worth", "type": "number", "value": calc("sub", ref("hidden"), 4)},
        ], outputs=[{"name": "worth", "type": "number"}])
        steps = [{"op": "call", "procedure": "judge"}, adjust("credit", ref("worth"))]
        with published(book("court", [action("plead", steps), judge],
                            resources=[resource("credit", 0)])) as table:
            table.play("plead")
            self.assertEqual(table.balance("credit"), 3)
            table.proof()
        steps[1] = adjust("credit", ref("hidden"))
        self.assertTrue(any("missing reference hidden" in row for row in refused_publication(
            book("court", [action("plead", steps), judge], resources=[resource("credit", 0)]))))

    def test_requirement_13_circular_dependency_detection(self):
        def ring(last):
            return book("ring", [
                action("one", [{"op": "call", "procedure": "two"}]),
                construct("two", "Two", [{"op": "call", "procedure": last}]),
                construct("three", "Three", [adjust("turns", 1)]),
            ], resources=[resource("turns", 0)])

        found = refused_publication(ring("two"))
        self.assertTrue(any("calls two with no depth bound" in row for row in found), found)
        with published(ring("three")) as table:
            table.play("one")
            self.assertEqual(table.balance("turns"), 1)
            table.proof()


if __name__ == "__main__":
    unittest.main()
