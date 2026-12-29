"""Requirement 14. Costs and bounds, one live case per clause.

Object-owned, location-owned and independent-instance balances are proved with
the kit and travel journeys, which own those routes.
"""

import unittest
from copy import deepcopy

from dmcore import core_bridge
from tests._m2_clauses import Clauses, change as _change
from tests._m2_projects import (
    action, adjust, book, branch, calc, lit, published, ref, resource, roll, seed_for, total,
)
from tests.test_m2_journeys import WORLD, _document


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class Requirement14(unittest.TestCase):
    def test_requirement_14_personal_resources(self):
        authored = book("kiln", [action("fire", [adjust("ware", 1)],
                                        cost=[{"resource": "fuel", "amount": 1}])],
                        resources=[resource("fuel", 1), resource("ware", 0)])
        with published(authored) as table:
            table.play("fire")
            self.assertEqual((table.balance("fuel"), table.balance("ware")), (0, 1))
            self.assertEqual((table.balance("fuel", "bo"), table.balance("ware", "bo")), (1, 0))
            self.assertEqual((table.offers(), table.offers("bo")), (set(), {"fire"}))
            table.refuse("fire")
            table.proof()

    def test_requirement_14_shared_resources(self):
        authored = book("well", [action("draw-water", [adjust("cup", 1)],
                                        cost=[{"resource": "water", "amount": 2}])],
                        resources=[resource("water", 3, owner="shared"), resource("cup", 0)])
        with published(authored) as table:
            table.play("draw-water")
            self.assertEqual((table.balance("water"), table.balance("water", "bo")), (1, 1))
            self.assertEqual((table.balance("cup"), table.balance("cup", "bo")), (1, 0))
            self.assertEqual((table.offers(), table.offers("bo")), (set(), set()))
            table.refuse("draw-water", "bo")
            table.proof()

    def test_requirement_14_multiple_simultaneous_costs(self):
        costs = [{"resource": "ink", "amount": 1}, {"resource": "page", "amount": 2}]
        for pages, offered in ((2, True), (1, False)):
            authored = book("press", [action("print", [adjust("proof", 1)], cost=costs)],
                            resources=[resource("ink", 1), resource("page", pages), resource("proof", 0)])
            with self.subTest(pages=pages), published(authored) as table:
                self.assertEqual("print" in table.offers(), offered)
                if offered:
                    table.play("print")
                    self.assertEqual([table.balance(n) for n in ("ink", "page", "proof")], [0, 0, 1])
                    table.proof()
                else:
                    # The ink it could afford is not taken when the pages fall short.
                    table.refuse("print")
                    self.assertEqual([table.balance(n) for n in ("ink", "page", "proof")], [1, 1, 0])

    def test_requirement_14_conditional_payments(self):
        authored = book("toll", [action("cross", [
            roll(against=lit(4)),
            branch(calc("lt", total("die", "margin"), 0), [adjust("coin", -2)]),
            adjust("miles", 1),
        ])], resources=[resource("coin", 5), resource("miles", 0)])
        for face, coin in ((2, 3), (5, 5)):
            with self.subTest(face=face), published(authored, seed=seed_for(face)) as table:
                table.play("cross")
                self.assertEqual((table.balance("coin"), table.balance("miles")), (coin, 1))
                table.proof()

    def test_requirement_14_refunds_and_refusal_handling(self):
        authored = book("barter", [action("offer-goods", [
            adjust("favour", 1),
            roll(against=lit(4)),
            branch(calc("lt", total("die", "margin"), 0), [
                {"op": "cancel", "refund": ["cost", "staged"], "stop": True},
            ]),
            adjust("trade", 1),
        ], cost=[{"resource": "goods", "amount": 2}])],
            resources=[resource("goods", 3), resource("favour", 0), resource("trade", 0)])
        for face, left in ((1, [3, 0, 0]), (6, [1, 1, 1])):
            with self.subTest(face=face), published(authored, seed=seed_for(face)) as table:
                table.play("offer-goods")
                self.assertEqual([table.balance(n) for n in ("goods", "favour", "trade")], left)
                self.assertEqual("offer-goods" in table.offers(), face == 1)
                if face == 6:
                    table.refuse("offer-goods")
                table.proof()

    def test_requirement_14_minimum_and_maximum_bounds(self):
        authored = book("boiler", [
            action("stoke", [adjust("steam", 3)]),
            action("vent", [adjust("steam", -9)]),
            action("bank", [adjust("coal", 0)], cost=[{"resource": "coal", "amount": 1}]),
        ], resources=[resource("steam", 4, maximum=6, min=2), resource("coal", 3, min=3)])
        with published(authored) as table:
            table.play("stoke")
            self.assertEqual(table.balance("steam"), 6)
            table.play("vent")
            self.assertEqual(table.balance("steam"), 2)
            # A cost may not take a balance below its floor, though it holds three.
            self.assertNotIn("bank", table.offers())
            table.refuse("bank")
            self.assertEqual(table.balance("coal"), 3)
            table.proof()


class Requirement14Places(Clauses):
    def oil(self, tower=4):
        world = deepcopy(WORLD)
        world["places"]["quay"]["connections"] = [{"to": "tower"}]
        world["places"]["tower"]["holds"] = {"oil": tower}
        document = {"travel": {"start": "quay"},
                    "rewards": [{"id": "fill", "label": "Fill the lamp",
                                 "cost": [{"resource": "oil", "amount": 2}],
                                 "gives": [_change("grit", 1)]}]}
        resources = _document({})["resources"] + [
            {"id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": 1, "owner": "location"}]
        return document, {"world": world, "resources": resources}

    def test_requirement_14_location_owned_resources(self):
        document, more = self.oil()
        table = self.table(document, **more)
        self.assertEqual((table.value("ada", "oil"), table.value("bo", "oil")), (1, 1))
        with self.refused(table):
            table.play("ada", "reward-fill")
        table.play("ada", "travel-quay-tower")
        self.assertEqual((table.value("ada", "oil"), table.value("bo", "oil")), (4, 1))
        table.play("ada", "reward-fill")
        self.assertEqual((table.value("ada", "oil"), table.value("bo", "oil")), (2, 1))
        # Whoever stands there finds what is left. Nobody carries it away.
        table.play("bo", "travel-quay-tower")
        self.assertEqual(table.value("bo", "oil"), 2)
        table.play("ada", "travel-tower-quay")
        self.assertEqual((table.value("ada", "oil"), table.value("ada", "coin")), (1, 3))
        self.replayed(table)
        self.reloaded(table)

    def test_requirement_14_object_owned_resources_and_independent_instances(self):
        table = self.table({"items": [{
            "id": "lamp", "label": "Lamp", "charges": 2, "starts": [{"who": "ada", "count": 2}, {"who": "bo"}],
            "used": {"label": "Burn oil", "gives": [{"do": "clock", "track": "tide", "by": 1}]}}]})

        def left(actor):
            return [row["charges"] for row in table.panel(actor)["journey"]["items"]]

        table.play("ada", "use-lamp")
        self.assertEqual((left("ada"), left("bo")), ([1, 2], [2]))
        table.play("bo", "use-lamp")
        table.play("bo", "use-lamp")
        self.assertEqual((left("ada"), left("bo")), ([1, 2], [0]))
        with self.refused(table):
            table.play("bo", "use-lamp")
        self.assertEqual(table.clock(), 3)
        self.reloaded(table)


del Clauses


if __name__ == "__main__":
    unittest.main()
