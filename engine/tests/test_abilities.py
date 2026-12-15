"""Page 24. An ability binds a procedure to a source and a point in play."""

import unittest

from dmcore.abilities import AbilityError, attach, detach, eligible, resolve_import

PRISM = {
    "id": "ability.prism",
    "label": "Focus",
    "source_type": "card.lens",
    "active_in": ["equipped"],
    "kind": "optional",
    "event": "test.proposed",
    "window": "before",
    "controller": "source.controller",
    "priority": 10,
    "limit": {"count": 1, "scope": "test", "key": "source.instance"},
    "requires": {"field": "source.ready", "equals": True},
    "invoke": {"procedure": "focus", "inputs": {"test": {"ref": "pending"}}},
}


class TestAbilities(unittest.TestCase):
    def test_the_prism_fires_only_while_equipped_and_calls_focus(self):
        objects = {}
        bound = attach(objects, PRISM)
        self.assertEqual(bound["invoke"]["procedure"], "focus")
        self.assertTrue(eligible(bound, "equipped"))
        self.assertFalse(eligible(bound, "hand"))
        self.assertEqual(objects["card.lens"]["abilities"], [bound])

    def test_detach_keeps_the_original_and_names_a_new_definition(self):
        objects = {}
        attach(objects, PRISM)
        made = detach(objects, "ability.prism", "ability.prism.local")
        self.assertEqual(made["remaining"], 1)
        self.assertEqual(made["definition"]["id"], "ability.prism.local")
        self.assertEqual(made["definition"]["invoke"]["procedure"], "focus")
        ids = [item["id"] for item in objects["card.lens"]["abilities"]]
        self.assertEqual(ids, ["ability.prism", "ability.prism.local"])

    def test_a_shared_label_does_not_merge_two_abilities(self):
        other = {**PRISM, "id": "ability.other", "label": "Focus", "invoke": {"procedure": "other"}}
        with self.assertRaisesRegex(AbilityError, "not merged"):
            resolve_import(PRISM, other)
        self.assertEqual(resolve_import(PRISM, other, "cancel")["id"], "ability.prism")
        copied = resolve_import(PRISM, other, "copy")
        self.assertEqual(copied["id"], "ability.other-copy")
        self.assertEqual(copied["invoke"]["procedure"], "other")
        replaced = resolve_import(PRISM, {**PRISM, "priority": 4}, "update")
        self.assertEqual(replaced["id"], "ability.prism")
        self.assertEqual(replaced["priority"], 4)
