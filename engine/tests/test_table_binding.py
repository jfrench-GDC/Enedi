"""A table component is bound to a plan entry. Hiding the only prompt keeps an answer."""

import unittest

from dmcore.contract import compile_profile
from dmcore.procedures import run


def _ruleset(layout):
    return {
        "id": "table-book",
        "layout": layout,
        "procedures": {
            "version": 1,
            "revision": "table-1",
            "procedures": [
                {
                    "id": "search",
                    "label": "Search",
                    "outputs": [{"name": "took", "type": "boolean"}],
                    "steps": [
                        {
                            "op": "choice",
                            "as": "kept",
                            "type": "boolean",
                            "prompt": "Keep it?",
                            "options": [
                                {"id": "yes", "value": True},
                                {"id": "no", "value": False},
                            ],
                        },
                        {"op": "set", "name": "took", "type": "boolean", "value": {"ref": "kept"}},
                    ],
                },
                {
                    "id": "helper",
                    "label": "Helper",
                    "available": {"after": "search"},
                    "outputs": [{"name": "found", "type": "number"}],
                    "steps": [{"op": "set", "name": "found", "type": "number", "value": {"lit": 1}}],
                },
            ],
        },
    }


_SHOWN = {
    "player": {"play": ["scene", "actions", "reactions"], "off": []},
    "gm": {"scene": ["advance"], "off": []},
}

_HIDDEN = {
    "player": {"play": ["scene", "reactions"], "off": ["actions"]},
    "gm": {"scene": ["advance"], "off": []},
}


def _component(binding, face, ident):
    return next(row for row in binding[face]["components"] if row["id"] == ident)


class TestTableBinding(unittest.TestCase):
    def test_actions_come_from_the_plan_and_a_hidden_prompt_keeps_an_answer(self):
        shown = compile_profile(_ruleset(_SHOWN))
        self.assertTrue(shown["ok"], shown.get("diagnostics"))
        binding = shown["binding"]
        self.assertEqual(binding["player"]["actions"], ["search"])
        self.assertEqual(_component(binding, "player", "actions")["binds"], ["search"])
        self.assertEqual(_component(binding, "player", "actions")["zone"], "play")
        self.assertEqual(_component(binding, "player", "reactions")["binds"], ["helper"])
        self.assertEqual(binding["player"]["fallback"], [])

        hidden = compile_profile(_ruleset(_HIDDEN))
        self.assertTrue(hidden["ok"], hidden.get("diagnostics"))
        bound = hidden["binding"]
        self.assertEqual(bound["player"]["actions"], ["search"])
        self.assertEqual(_component(bound, "player", "actions")["zone"], "off")
        self.assertEqual(bound["gm"]["components"], binding["gm"]["components"])
        self.assertEqual(bound["player"]["fallback"], [{
            "id": "answer",
            "procedure": "search",
            "kind": "choice",
            "prompt": "Keep it?",
            "binds": ["search"],
        }])

        plan = hidden["plan"]["document"]
        paused = run(plan, "search", {})
        self.assertEqual(paused["status"], "waiting_choice")
        answered = run(plan, "search", {}, choices=[{"option": "yes"}])
        self.assertTrue(answered["outputs"]["took"])
