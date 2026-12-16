"""The same authored numbers through the Python runner, the Rust executor, and rehearsal.

Rehearsal walks an authoring ruleset. Live play walks a procedure document.
The comparison is the outcome: success, margin, a refused payment, and the
balance left behind. A missing wheel skips the Rust half and still runs Python.
"""

import unittest

from dmcore.procedures import construct, document, run


def _live(against, *, bonus=0, cost=0, oil=2):
    steps = []
    conditions = None
    if bonus:
        steps.append({"op": "condition", "id": "wet"})
        conditions = [{"id": "wet", "label": "Wet", "modifiers": [
            {"target": "search", "delta": bonus},
        ]}]
    steps.extend([
        {"op": "roll", "as": "check", "count": {"lit": 1}, "sides": 6, "against": {"lit": against}},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "calc": "gte", "of": [{"read": "check", "reading": "margin"}, {"lit": 0}],
        }},
    ])
    procedure = construct(
        "search", "Search", steps,
        outputs=[{"name": "success", "type": "boolean"}],
        cost=[{"resource": "oil", "amount": cost}] if cost else None,
    )
    procedure["automation_level"] = "automated"
    resources = [{
        "id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": oil, "owner": "shared",
    }]
    return document([procedure], revision="parity", resources=resources, conditions=conditions)


def _ruleset(against, *, shift=0, cost=0, oil=2):
    """A rehearsal of the same check. A climate shifts the difficulty the roll is read against."""
    climates = []
    case_climates = []
    if shift:
        climates.append({
            "id": "fog", "owner": "table",
            "modifiers": [{"target": "table.field.mark", "delta": {"literal": shift}}],
        })
        case_climates.append("table.climate.fog")
    mark = against
    return {
        "format": "authoring_v2",
        "presentation": {"title": "Parity", "labels": {}, "advice": [], "panels": []},
        "rules": {
            "owners": [{"id": "table", "scope": "global"}],
            "fields": [{"id": "mark", "owner": "table", "initial": {"number": mark}}],
            "facts": [], "tracks": [],
            "resources": [{
                "id": "oil", "owner": "table", "min": 0, "max": 9, "initial": oil,
            }],
            "dice": [{"id": "d6", "owner": "table", "faces": [
                {"value": {"number": face}, "weight": 1} for face in range(1, 7)
            ]}],
            "zones": [], "decks": [], "object_types": [], "templates": [],
            "places": [], "connections": [], "climates": climates,
            "conditions": [], "clocks": [], "tables": [], "values": [],
                "procedures": [{
                "id": "search", "owner": "table", "access": "player",
                "automation_level": "automated",
                "costs": [{"account": "table.resource.oil", "amount": {"literal": cost}}] if cost else [],
                "steps": [{
                    "op": "check", "die": "table.die.d6",
                    "against": {"read": "table.field.mark"},
                    "capture": "roll", "output": "ok",
                }],
            }],
            "actions": [{
                "id": "search", "owner": "table", "procedure": "table.procedure.search",
                "seat": "table.seat.player",
            }],
            "seats": [{"id": "player", "owner": "table", "role": "player"}],
            "book_entries": [], "book_links": [],
        },
    }, {
        "seed": 1,
        "climates": case_climates,
        "commands": [{
            "kind": "play", "seat": "table.seat.player", "action": "table.action.search",
            "positions": [4],
        }],
    }


def _margin(result):
    return result["captures"]["check"]["readings"]["margin"]


class TestLiveParity(unittest.TestCase):
    def test_difficulty_cost_and_condition_agree(self):
        rust = self._rust()
        for against in (4, 5):
            python = run(_live(against), "search", force={"check": [4]})
            self.assertEqual(python["outputs"]["success"], against == 4)
            self.assertEqual(_margin(python), 4 - against)
            if rust is not None:
                played = rust(_live(against), "search", force={"check": [4]})
                self.assertEqual(played["outputs"]["success"], python["outputs"]["success"])
                self.assertEqual(_margin(played), _margin(python))
                self.assertEqual(played["status"], python["status"])

        plain = run(_live(4, bonus=0), "search", force={"check": [3]})
        helped = run(_live(4, bonus=1), "search", force={"check": [3]})
        self.assertEqual(plain["outputs"]["success"], False)
        self.assertEqual(helped["outputs"]["success"], True)
        self.assertEqual(_margin(plain), -1)
        self.assertEqual(_margin(helped), 0)
        if rust is not None:
            rust_plain = rust(_live(4, bonus=0), "search", force={"check": [3]})
            rust_helped = rust(_live(4, bonus=1), "search", force={"check": [3]})
            self.assertEqual(rust_plain["outputs"]["success"], False)
            self.assertEqual(rust_helped["outputs"]["success"], True)
            self.assertEqual(_margin(rust_plain), _margin(plain))
            self.assertEqual(_margin(rust_helped), _margin(helped))

        paid = run(_live(4, cost=1), "search", force={"check": [4]})
        refused = run(_live(4, cost=3), "search", force={"check": [4]})
        self.assertEqual(paid["status"], "completed")
        self.assertEqual(self._oil(paid), 1)
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(self._oil(refused), 2)
        if rust is not None:
            rust_paid = rust(_live(4, cost=1), "search", force={"check": [4]})
            rust_refused = rust(_live(4, cost=3), "search", force={"check": [4]})
            self.assertEqual(rust_paid["status"], "completed")
            self.assertEqual(self._oil(rust_paid), 1)
            self.assertEqual(rust_refused["status"], "refused")
            self.assertEqual(self._oil(rust_refused), 2)

    def test_rehearsal_matches_the_live_margin_and_the_refused_payment(self):
        rust = self._rust_module()
        if rust is None:
            self.skipTest("the Rust core is not installed")
        from dmcore.core_bridge import rehearse_authoring

        for against in (4, 5):
            live = run(_live(against), "search", force={"check": [4]})
            document_body, case = _ruleset(against)
            case["commands"][0]["positions"] = [against and 4]
            played = rehearse_authoring(document_body, case)
            receipt = played["receipts"][0]
            self.assertTrue(receipt["accepted"], receipt.get("reason"))
            self.assertEqual(receipt["outputs"]["ok"], live["outputs"]["success"])
            self.assertEqual(receipt["captures"]["roll"]["readings"]["margin"], _margin(live))

        # A climate of -1 on a difficulty of 4 is the same margin as a +1 roll bonus.
        live = run(_live(4, bonus=1), "search", force={"check": [3]})
        document_body, case = _ruleset(4, shift=-1)
        case["commands"][0]["positions"] = [3]
        played = rehearse_authoring(document_body, case)
        receipt = played["receipts"][0]
        self.assertTrue(receipt["accepted"], receipt.get("reason"))
        self.assertEqual(receipt["outputs"]["ok"], True)
        self.assertEqual(receipt["captures"]["roll"]["readings"]["margin"], 0)
        self.assertEqual(_margin(live), 0)

        paid_doc, paid_case = _ruleset(4, cost=1)
        paid_case["commands"][0]["positions"] = [4]
        paid = rehearse_authoring(paid_doc, paid_case)
        self.assertTrue(paid["receipts"][0]["accepted"], paid["receipts"][0].get("reason"))
        self.assertEqual(paid["receipts"][0]["state"]["balances"]["table.resource.oil"], 1)

        refused_doc, refused_case = _ruleset(4, cost=3)
        refused_case["commands"][0]["positions"] = [4]
        refused = rehearse_authoring(refused_doc, refused_case)
        self.assertFalse(refused["receipts"][0]["accepted"])
        self.assertEqual(refused["receipts"][0]["state"]["balances"]["table.resource.oil"], 2)

    def _oil(self, result):
        for key, amount in result["values"].items():
            if key.endswith('"oil"]'):
                return amount
        raise AssertionError("oil")

    def _rust(self):
        if self._rust_module() is None:
            return None
        from dmcore import core_bridge

        def play(body, procedure, **kwargs):
            return core_bridge.run(core_bridge.RUST, body, procedure, **kwargs)

        return play

    def _rust_module(self):
        try:
            import enedi_core
        except ImportError:
            return None
        return enedi_core
