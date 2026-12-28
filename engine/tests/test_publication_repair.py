"""M1-3. Schema-derived executable coverage, and a broken link that names its repair.

Executable rules collections come from the published authoring schema. Each one
names a rehearsal reader, changes a later play, leaves an unrelated play in
place, and survives save and reopen. Presentation fields do not change that
result. A call or binding to a step that is not there refuses publication and
identifies the field to repair. The repair is not applied.
"""

import json
import re
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path

import enedi_core

from dmcore import book_plan
from dmcore.authoring_rehearsal import answer_rehearsal, reopen_rehearsal, save_rehearsal
from dmcore.core_bridge import compile_authoring
from tests.test_executable_play import (
    act,
    blank,
    command,
    harm_for,
    play,
    scenarios,
    signature,
    with_choice,
)

# The rehearsal function that reads each rules collection during play.
READERS = {
    "owners": "execute",
    "fields": "base",
    "facts": "fact_known",
    "tracks": "adjust",
    "resources": "adjust",
    "dice": "roll",
    "cards": "card_icon",
    "zones": "hold_card",
    "decks": "hold_card",
    "object_types": "object_fields",
    "templates": "object_fields",
    "places": "advance",
    "connections": "advance",
    "climates": "execute_plan",
    "conditions": "amount",
    "clocks": "advance",
    "tables": "advance",
    "values": "base",
    "procedures": "procedure",
    "actions": "execute",
    "seats": "read_book",
    "book_entries": "read_book",
    "book_links": "read_book",
}

REHEARSAL = Path(__file__).resolve().parents[2] / "core" / "src" / "rehearsal.rs"


def schema():
    return json.loads(enedi_core.authoring_schema())


def executable_fields():
    rules = schema()["$defs"]["Rules"]["properties"]
    return tuple(
        name for name, prop in rules.items() if prop.get("x-enedi-role") == "executable"
    )


def presentation_fields():
    presentation = schema()["$defs"]["Presentation"]["properties"]
    return tuple(
        name for name, prop in presentation.items() if prop.get("x-enedi-role") == "presentation"
    )


def function_body(source: str, name: str) -> str:
    marker = f"fn {name}("
    start = source.find(marker)
    if start < 0:
        raise AssertionError(f"rehearsal has no fn {name}")
    rest = source[start:]
    match = re.search(r"\n(?:    fn |pub fn )", rest[len(marker):])
    if match is None:
        return rest
    return rest[: len(marker) + match.start()]


def reopen(path, doc, case, direct):
    if not direct["accepted"]:
        opened = save_rehearsal(path, doc, case)
        if reopen_rehearsal(path, opened["id"]) != opened:
            raise AssertionError(f"reopen changed {path.name}")
        if opened["receipt"]["accepted"]:
            raise AssertionError(f"a refusal became a play in {path.name}")
        return opened["receipt"]
    stored = with_choice(doc, case)
    opened = save_rehearsal(path, stored, case)
    if reopen_rehearsal(path, opened["id"]) != opened:
        raise AssertionError(f"reopen changed {path.name}")
    seat = case["commands"][0]["seat"]
    answered = answer_rehearsal(path, opened["id"], seat=seat, ticket=1, option="yes")
    return answered["receipt"]


def with_keep(doc):
    body = deepcopy(doc)
    act(
        body,
        [harm_for("bo.resource.spare")],
        owner="bo",
        ident="keep",
        seat="bo.seat.player",
    )
    return body


def _repair_for(plan, missing):
    found = [item for item in plan["diagnostics"] if (item.get("repair") or {}).get("missing") == missing]
    if len(found) != 1:
        raise AssertionError(f"expected one repair for {missing}, got {plan['diagnostics']}")
    return found[0]


class TestSchemaCoverage(unittest.TestCase):
    def test_each_executable_field_has_a_reader_an_outcome_and_a_reload(self):
        """M1-3. Coverage is the schema's executable collections, not a handwritten list."""
        fields = executable_fields()
        self.assertEqual(set(READERS), set(fields))
        self.assertTrue(fields)
        self.assertTrue(set(presentation_fields()).isdisjoint(fields))

        source = REHEARSAL.read_text(encoding="utf-8")
        for name in fields:
            body = function_body(source, READERS[name])
            self.assertRegex(body, rf"\.{name}\b", name)

        played = {name: row for name, *row in scenarios()}
        self.assertEqual(set(played), set(fields))
        missing = [name for name in fields if name not in played]
        self.assertEqual(missing, [])

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        keep = command(seat="bo.seat.player", action="bo.action.keep")
        for name in fields:
            left_doc, left_case, right_doc, right_case = played[name]
            left = play(left_doc, left_case)
            right = play(right_doc, right_case)
            self.assertNotEqual(signature(left), signature(right), name)

            kept_left = play(with_keep(left_doc), keep)
            kept_right = play(with_keep(right_doc), keep)
            self.assertTrue(kept_left["accepted"], name)
            self.assertTrue(kept_right["accepted"], name)
            self.assertEqual(kept_left.get("reason"), kept_right.get("reason"), name)
            self.assertEqual(kept_left.get("outputs") or {}, kept_right.get("outputs") or {}, name)
            self.assertEqual(
                kept_left["state"].get("locations") or {},
                kept_right["state"].get("locations") or {},
                name,
            )
            self.assertEqual(kept_left["state"]["balances"]["bo.resource.spare"], 1, name)
            self.assertEqual(kept_right["state"]["balances"]["bo.resource.spare"], 1, name)

            for label, doc, case, direct in (
                ("left", left_doc, left_case, left),
                ("right", right_doc, right_case, right),
            ):
                saved = reopen(root / f"{name}-{label}.sqlite", doc, case, direct)
                self.assertEqual(signature(saved), signature(direct), f"{name} {label}")

    def test_presentation_fields_do_not_change_the_executable_result(self):
        """M1-3. A presentation field is prose. It does not change play."""
        edits = {
            "title": "A different title",
            "labels": {"ada.track.harm": "Harm"},
            "advice": ["A different note."],
            "panels": [{"seat": "ada.seat.player", "bindings": ["ada.action.act"]}],
        }
        self.assertEqual(set(edits), set(presentation_fields()))
        body = blank()
        act(body, [{"op": "effect", "effect": {
            "op": "adjust", "account": "ada.track.harm", "delta": {"literal": 1},
        }}])
        case = command()
        before = signature(play(body, case))
        digest = compile_authoring(body)["digest"]
        for name, value in edits.items():
            changed = deepcopy(body)
            changed["presentation"][name] = value
            report = compile_authoring(changed)
            self.assertEqual(report["diagnostics"], [], name)
            self.assertEqual(report["digest"], digest, name)
            self.assertEqual(signature(play(changed, case)), before, name)


class TestBrokenExecutableLink(unittest.TestCase):
    def test_a_broken_executable_link_refuses_publication_and_names_the_repair(self):
        """M1-3. A missing call or binding is not published, and the repair names its field."""
        call = {
            "reading": [
                {
                    "id": "play",
                    "kind": "rule",
                    "title": "Play",
                    "procedure": {
                        "steps": [{
                            "op": "call",
                            "procedure": "gone",
                            "max_depth": 4,
                        }],
                    },
                },
                {
                    "id": "advice",
                    "kind": "rule",
                    "title": "Advice",
                    "text": "You may strike the moon with a teaspoon.",
                    "runs": True,
                },
            ],
        }
        saved_call = deepcopy(call)
        plan = book_plan.compile(call)
        self.assertEqual(call, saved_call)
        self.assertEqual(plan["document"].get("procedures") or [], [])
        self.assertFalse(plan["complete"])
        self.assertFalse(plan["runs"])
        self.assertNotIn("teaspoon", json.dumps(plan["document"]))
        advice = next(entry for entry in plan["entries"] if entry["id"] == "advice")
        self.assertEqual(advice["role"], "guidance")
        self.assertFalse(advice["runs"])
        repair = _repair_for(plan, "gone")
        self.assertEqual(repair["repair"], {
            "field": "play.procedure.steps.0.procedure",
            "missing": "gone",
        })
        self.assertIn("play.procedure.steps.0.procedure", repair["message"])
        self.assertIn("missing step gone", repair["message"])
        self.assertEqual(call["reading"][0]["procedure"]["steps"][0]["procedure"], "gone")

        binding = {"sheet": [{
            "id": "ghost",
            "kind": "bound",
            "section": "ghost",
        }]}
        saved_binding = deepcopy(binding)
        bound = book_plan.compile(binding)
        self.assertEqual(binding, saved_binding)
        self.assertEqual(bound["document"].get("procedures") or [], [])
        self.assertFalse(bound["complete"])
        ghost = _repair_for(bound, "ghost")
        self.assertEqual(ghost["repair"], {"field": "ghost.section", "missing": "ghost"})
        self.assertIn("ghost.section", ghost["message"])
        self.assertEqual(binding["sheet"][0]["section"], "ghost")

        consumer = {
            "sheet": [{
                "id": "might",
                "kind": "stats",
                "title": "Might",
                "fields": [{
                    "name": "might",
                    "type": "number",
                    "owner": "personal",
                    "default": 1,
                    "min": 0,
                    "max": 5,
                }],
            }],
            "resolution": [{
                "id": "check",
                "kind": "resolution",
                "title": "Check",
                "shape": "over",
                "dice": {"die": 20, "count": 1, "rating": "might"},
                "target": 10,
                "bands": [{"name": "hit", "min": 1, "max": 25, "consumer": "gone"}],
            }],
        }
        saved_consumer = deepcopy(consumer)
        resolved = book_plan.compile(consumer)
        self.assertEqual(consumer, saved_consumer)
        published = [proc["id"] for proc in resolved["document"].get("procedures") or []]
        self.assertNotIn("check", published)
        self.assertNotIn("gone", published)
        self.assertFalse(resolved["complete"])
        band = _repair_for(resolved, "gone")
        self.assertEqual(band["repair"], {
            "field": "check.bands.hit.consumer",
            "missing": "gone",
        })
        self.assertEqual(consumer["resolution"][0]["bands"][0]["consumer"], "gone")
