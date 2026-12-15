"""The book is a reading of the plan. Advice is kept, and a changed rule marks it stale."""

import unittest

from dmcore import book_plan
from dmcore.blank_play import deck_book
from dmcore.book_plan import reading
from dmcore.contract import compile_profile


def _profile(advice=None):
    book = {"advice": advice or []}
    return {
        "id": "field-book",
        "runtime_status": "procedures",
        "procedures": {
            "version": 1,
            "revision": "read-1",
            "procedures": [{
                "id": "search",
                "label": "Search",
                "outputs": [{"name": "total", "type": "number"}],
                "steps": [{
                    "op": "set", "name": "total", "type": "number",
                    "value": {"ref": "resource.ada"},
                }],
            }],
        },
        "characters": [{"id": "ada", "name": "Ada", "traits": ["keen"]}],
        "kit": {"items": {"lamp": {"id": "lamp", "name": "Lamp", "light": 2}}},
        "world": {"climates": {"fog": {"label": "Fog", "severity": 1}}},
        "rules": {"target": 4},
        "book": book,
    }


def _section(compiled, ident):
    return next(row for row in compiled["reading"]["reading"] if row["id"] == ident)


class TestBookReading(unittest.TestCase):
    def test_each_section_names_its_owner_and_advice_is_not_compiled(self):
        plain = compile_profile(_profile())
        self.assertTrue(plain["ok"], plain.get("diagnostics"))
        search = _section(plain, "search")
        self.assertIn("Search", search["text"])
        self.assertEqual(search["owner"], "procedures.search")
        self.assertEqual(search["link"], "procedures.search")
        self.assertEqual(_section(plain, "ada")["owner"], "characters.ada.traits")
        self.assertEqual(_section(plain, "lamp")["owner"], "kit.items.lamp.light")
        self.assertEqual(_section(plain, "fog")["owner"], "world.climates.fog.severity")
        self.assertEqual(_section(plain, "target")["owner"], "rules.target")
        self.assertIn("4", _section(plain, "target")["text"])

        noted = compile_profile(_profile([{
            "id": "search",
            "text": "Bring a lamp.",
            "rule": "old",
        }]))
        self.assertEqual(noted["digest"], plain["digest"])
        kept = _section(noted, "search")
        self.assertEqual(kept["text"], "Bring a lamp.")
        self.assertIn("Search", kept["generated"])
        self.assertTrue(kept["stale"])
        self.assertNotIn(
            "advice",
            [row["id"] for row in noted["document"]["behaviour"]["procedures"]],
        )
        prose = reading(plain)
        self.assertIn("Search", prose["reading"][0]["text"])

    def test_a_changed_rule_marks_the_sentence_stale_and_keeps_it(self):
        first = book_plan.compile(deck_book(cost=2))
        priced = book_plan.compile(deck_book(cost=3))
        sentence = first["entries"][1]["text"]
        priced["entries"][1]["text"] = sentence
        self.assertEqual(book_plan.freshness(first, priced), ["buy"])
        self.assertEqual(priced["entries"][1]["text"], sentence)
        self.assertTrue(priced["entries"][1]["stale"])
