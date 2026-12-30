"""Rules written as numbers become the same procedure document in Rust as in Python."""

import copy
import json
import unittest
from pathlib import Path

import enedi_core
import yaml

from dmcore import procedure_sets
from dmcore.scenario import load_scenario

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "tests" / "python_games" / "scenarios" / "fixtures" / "lantern_struggle.yaml"
BOOK = json.loads((ROOT / "tests" / "python_games" / "rulesets" / "lantern-struggle.json").read_text(encoding="utf-8"))


def _plain(document):
    """Python also files each procedure under a heading for the Engine page."""
    document = copy.deepcopy(document)
    for procedure in document.get("procedures") or []:
        procedure.pop("group", None)
    return document


def _books():
    yield "shipped", BOOK
    changed = copy.deepcopy(BOOK)
    spec = changed["kernels"]
    spec["actions"][1]["roll"] = {"sides": 12, "threshold": 7}
    spec["actions"][1]["miss"] = {"kind": "adjust_track", "track": "alarm", "amount": 1}
    spec["actions"][2]["target"] = "actor"
    del spec["card_struggle"]["opposition_hand"]
    spec["card_struggle"]["cards"][0]["plays"][0]["tie"] = {
        "kind": "adjust", "resource": "guard", "amount": -1}
    yield "every ending", changed
    cardless = copy.deepcopy(BOOK)
    del cardless["kernels"]["card_struggle"]
    cardless["kernels"]["tracks"] = []
    cardless["kernels"]["actions"] = [
        {"id": "rest", "label": "Rest", "target": "self", "cost": {}, "hit": {"kind": "none"}}]
    yield "no cards", cardless


class KernelDocumentParity(unittest.TestCase):
    def test_a_book_of_numbers_becomes_the_same_document(self):
        scenario = load_scenario(str(FIXTURE))
        people = scenario.build_campaign("people", seed=1).entities.values()
        raw = json.dumps(yaml.safe_load(FIXTURE.read_text(encoding="utf-8")))
        for name, book in _books():
            with self.subTest(name):
                wanted = procedure_sets.fill_kernel_starts(
                    procedure_sets.kernel_set(book), book["kernels"], people)
                made = json.loads(enedi_core.compile_kernels(json.dumps(book), raw))
                self.assertEqual(made, _plain(wanted))

    def test_a_shipped_table_starts_with_that_document(self):
        runtime = load_scenario(str(FIXTURE)).build_campaign("shipped", seed=1).runtime
        raw = json.dumps(yaml.safe_load(FIXTURE.read_text(encoding="utf-8")))
        made = json.loads(enedi_core.compile_kernels(json.dumps(BOOK), raw))
        self.assertEqual(made, _plain(runtime["document"]))


if __name__ == "__main__":
    unittest.main()
