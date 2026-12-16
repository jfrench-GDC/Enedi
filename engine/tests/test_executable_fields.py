"""P1A-12. Each named executable edit has to change a later play, not only a digest.

Presentation text is classified on its own: it may be stored and must not
change the plan. A name in the inventory with no demonstration fails.
"""

import unittest

from dmcore.contract import compile_profile
from dmcore.procedures import construct, document, run, view


INVENTORY = {
    "difficulty": "executable",
    "item_cost": "executable",
    "condition": "executable",
    "reaction_allowance": "executable",
    "card_effect": "executable",
    "visibility": "executable",
    "clock_threshold": "executable",
    "engine_value": "executable",
    "advice": "presentation",
}


def _check(against):
    procedure = construct(
        "search", "Search",
        [
            {"op": "roll", "as": "check", "count": {"lit": 1}, "sides": 6, "against": {"lit": against}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"read": "check", "reading": "margin"}, {"lit": 0}],
            }},
        ],
        outputs=[{"name": "success", "type": "boolean"}],
    )
    procedure["automation_level"] = "automated"
    return document([procedure], revision="fields")


def _value(result, ident):
    for key, amount in (result.get("values") or {}).items():
        if key.endswith(f'"{ident}"]'):
            return amount
    raise AssertionError(ident)


class TestExecutableFields(unittest.TestCase):
    def test_the_inventory_is_closed_and_each_edit_changes_play(self):
        shown = {}
        shown["difficulty"] = self._difficulty()
        shown["item_cost"] = self._item_cost()
        shown["condition"] = self._condition()
        shown["reaction_allowance"] = self._reaction()
        shown["card_effect"] = self._card()
        shown["visibility"] = self._visibility()
        shown["clock_threshold"] = self._clock()
        shown["engine_value"] = self._engine_value()
        shown["advice"] = self._advice()
        self.assertEqual(set(shown), set(INVENTORY))
        for name, kind in INVENTORY.items():
            before, after = shown[name]
            if kind == "presentation":
                self.assertEqual(before, after, name)
            else:
                self.assertNotEqual(before, after, name)

    def _difficulty(self):
        easy = run(_check(4), "search", force={"check": [4]})
        hard = run(_check(5), "search", force={"check": [4]})
        self.assertEqual(easy["outputs"]["success"], True)
        self.assertEqual(hard["outputs"]["success"], False)
        return easy["outputs"]["success"], hard["outputs"]["success"]

    def _play(self, cost, effect):
        compiled = compile_profile({
            "id": "kit-play",
            "family": "blank",
            "sheet": "written",
            "procedures": {
                "version": 1,
                "revision": "play",
                "resources": [{
                    "id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": 2, "owner": "shared",
                }],
                "procedures": [{
                    "id": "search", "label": "Search",
                    "steps": [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
                }],
            },
            "kit": {"cards": {"gift": {
                "id": "gift", "name": "Gift",
                "plays": [{
                    "name": "Send",
                    "cost": {"resource": "oil", "amount": cost},
                    "effect": {
                        "operation": "adjust", "target": "pool",
                        "amount": effect, "parameters": {},
                    },
                }],
            }}},
        })
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        return run(compiled["plan"]["document"], "cards-gift-send")

    def _item_cost(self):
        paid = self._play(1, 1)
        refused = self._play(3, 1)
        self.assertEqual(paid["status"], "completed")
        self.assertEqual(_value(paid, "oil"), 1)
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(_value(refused, "oil"), 2)
        return (_value(paid, "oil"), paid["status"]), (_value(refused, "oil"), refused["status"])

    def _condition(self):
        def played(delta):
            procedure = construct(
                "search", "Search",
                [
                    {"op": "condition", "id": "wet"},
                    {"op": "roll", "as": "check", "count": {"lit": 1}, "sides": 6, "against": {"lit": 4}},
                    {"op": "set", "name": "success", "type": "boolean", "value": {
                        "calc": "gte", "of": [{"read": "check", "reading": "margin"}, {"lit": 0}],
                    }},
                ],
                outputs=[{"name": "success", "type": "boolean"}],
            )
            procedure["automation_level"] = "automated"
            document_body = document(
                [procedure], revision="wet",
                conditions=[{"id": "wet", "label": "Wet", "modifiers": [
                    {"target": "search", "delta": delta},
                ]}],
            )
            return run(document_body, "search", force={"check": [3]})

        plain = played(0)
        helped = played(1)
        self.assertEqual(plain["outputs"]["success"], False)
        self.assertEqual(helped["outputs"]["success"], True)
        return plain["outputs"]["success"], helped["outputs"]["success"]

    def _reaction(self):
        def played(allowance):
            procedure = construct(
                "answer", "Answer",
                [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
                outputs=[{"name": "n", "type": "number"}],
                available={"calc": "gte", "of": [
                    {"ref": "resource.reactions_per_round"}, {"lit": 1},
                ]},
            )
            procedure["automation_level"] = "automated"
            procedure["player_action"] = True
            body = document(
                [procedure], revision="react",
                resources=[{
                    "id": "reactions_per_round", "label": "Reactions",
                    "min": 0, "max": 3, "initial": allowance, "owner": "shared",
                }],
            )
            return run(body, "answer")

        blocked = played(0)
        offered = played(1)
        self.assertEqual(blocked["status"], "refused")
        self.assertEqual(offered["status"], "completed")
        return blocked["status"], offered["status"]

    def _card(self):
        small = self._play(1, 1)
        large = self._play(1, 3)
        self.assertEqual(_value(small, "cards-gift-send-mark"), 1)
        self.assertEqual(_value(large, "cards-gift-send-mark"), 3)
        return _value(small, "cards-gift-send-mark"), _value(large, "cards-gift-send-mark")

    def _visibility(self):
        def played(visibility):
            procedure = construct(
                "look", "Look",
                [{"op": "set", "name": "note", "type": "number", "value": {"lit": 4}, "visibility": visibility}],
                outputs=[{"name": "note", "type": "number"}],
            )
            procedure["automation_level"] = "automated"
            return view(run(document([procedure], revision="seat"), "look", actor="ada"), "bo")

        hidden = played("owner")
        shown = played("public")
        self.assertNotIn("note", hidden["outputs"])
        self.assertEqual(shown["outputs"].get("note"), 4)
        return hidden["outputs"].get("note"), shown["outputs"].get("note")

    def _clock(self):
        def played(threshold):
            procedure = construct(
                "wait", "Wait",
                [{"op": "adjust", "track": "tide", "amount": {"lit": 2}}],
            )
            procedure["automation_level"] = "automated"
            body = document(
                [procedure], revision="tide",
                tracks=[{"id": "tide", "label": "Tide", "min": 0, "max": 6, "initial": 0}],
                events=[{"id": "high-tide", "for": "narrative", "when": {"track": "tide", "at": threshold}}],
            )
            return run(body, "wait")

        early = played(2)
        late = played(3)
        self.assertIn("high-tide", [event.get("id") for event in early["events"]])
        self.assertNotIn("high-tide", [event.get("id") for event in late["events"]])
        return [event.get("id") for event in early["events"]], [event.get("id") for event in late["events"]]

    def _engine_value(self):
        def played(target):
            compiled = compile_profile({
                "id": "values",
                "family": "blank",
                "sheet": "written",
                "rules": {"target": target},
                "procedures": {
                    "version": 1,
                    "revision": "values",
                    "procedures": [
                        self._against("search"),
                        self._against("glance"),
                    ],
                },
            })
            self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
            body = compiled["plan"]["document"]
            return (
                run(body, "search", force={"check": [4]})["outputs"]["success"],
                run(body, "glance", force={"check": [4]})["outputs"]["success"],
            )

        low = played(4)
        high = played(5)
        self.assertEqual(low, (True, True))
        self.assertEqual(high, (False, False))
        return low, high

    def _against(self, ident):
        procedure = construct(
            ident, ident.title(),
            [
                {"op": "roll", "as": "check", "count": {"lit": 1}, "sides": 6,
                 "against": {"ref": "value.target"}},
                {"op": "set", "name": "success", "type": "boolean", "value": {
                    "calc": "gte", "of": [{"read": "check", "reading": "margin"}, {"lit": 0}],
                }},
            ],
            outputs=[{"name": "success", "type": "boolean"}],
        )
        procedure["automation_level"] = "automated"
        return procedure

    def _advice(self):
        def compiled(line):
            return compile_profile({
                "id": "advice",
                "family": "blank",
                "sheet": "written",
                "book": {"advice": [line]},
                "procedures": {
                    "version": 1,
                    "revision": "advice",
                    "procedures": [{
                        "id": "search", "label": "Search",
                        "steps": [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
                    }],
                },
            })

        first = compiled("Look under the pier.")
        second = compiled("Look in the hall.")
        self.assertTrue(first["ok"], first.get("diagnostics"))
        self.assertTrue(second["ok"], second.get("diagnostics"))
        return first["digest"], second["digest"]
