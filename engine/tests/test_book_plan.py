"""A book compiles into a version-1 procedure document. Prose does not run."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from dmcore import book, book_plan, systems
from dmcore.procedures import VERSION, diagnose


def _stat(name="might", *, readers=None, minimum=0, maximum=5, default=1):
    field = {
        "name": name,
        "type": "number",
        "owner": "personal",
        "default": default,
        "min": minimum,
        "max": maximum,
    }
    if readers is not None:
        field["readers"] = list(readers)
    return {
        "id": "body" if name != "might" else "might",
        "kind": "stats",
        "title": name.title(),
        "fields": [field],
    }


def _hold():
    return {
        "id": "hold",
        "kind": "rule",
        "title": "Hold",
        "text": "Keep the result.",
        "procedure": {
            "steps": [{
                "op": "set",
                "name": "held",
                "type": "boolean",
                "value": {"lit": True, "type": "boolean"},
            }],
            "outputs": [{"name": "held", "type": "boolean"}],
        },
    }


def _check(*, consumer="hold", rating="might", high=25):
    return {
        "id": "check",
        "kind": "resolution",
        "title": "Check",
        "shape": "over",
        "dice": {"die": 20, "count": 1, "rating": rating},
        "target": 10,
        "bands": [{"name": "hit", "min": 1, "max": high, "consumer": consumer}],
        "runs": True,
    }


def _by_id(plan):
    return {entry["id"]: entry for entry in plan["entries"]}


class BookPlanTest(unittest.TestCase):
    def test_a_blank_book_compiles_without_a_family_or_a_starter(self):
        plan = book_plan.compile({})
        self.assertEqual(plan["document"]["version"], VERSION)
        self.assertEqual(plan["document"]["version"], 1)
        self.assertEqual(plan["document"]["procedures"], [])
        self.assertFalse(plan["complete"])
        self.assertFalse(plan["runs"])

        blank = book.compose("blank", "written", False)
        compiled = book_plan.compile(blank)
        self.assertEqual(compiled["document"]["version"], 1)
        self.assertEqual(compiled["document"]["procedures"], [])
        self.assertFalse(compiled["complete"])
        self.assertTrue(compiled["entries"], "play and run guidance is still in the plan")
        self.assertTrue(all(entry["role"] == "guidance" for entry in compiled["entries"]))
        self.assertTrue(all(not entry["grants_action"] and not entry["runs"] for entry in compiled["entries"]))

    def test_legacy_family_books_do_not_become_a_runnable_plan(self):
        for family in book.FAMILIES:
            composed = book.compose(family["id"], family["sheet"], False)
            plan = book_plan.compile(composed)
            self.assertEqual(plan["document"]["version"], 1, family["id"])
            self.assertFalse(plan["complete"], family["id"])
            self.assertFalse(plan["runs"], family["id"])

    def test_advice_does_not_grant_an_action(self):
        sentence = "You may strike the moon with a teaspoon."
        plan = book_plan.compile({"reading": [{
            "id": "advice",
            "kind": "rule",
            "title": "Advice",
            "text": sentence,
            "runs": True,
        }]})
        advice = _by_id(plan)["advice"]
        self.assertEqual(advice["role"], "guidance")
        self.assertFalse(advice["runs"])
        self.assertFalse(advice["grants_action"])
        self.assertNotIn(sentence, json.dumps(plan["document"]))
        self.assertEqual(plan["document"]["procedures"], [])
        self.assertFalse(plan["complete"])

    def test_ambiguous_dice_is_kept_and_not_defaulted(self):
        plan = book_plan.compile({"resolution": [{
            "id": "push",
            "kind": "resolution",
            "title": "Push",
            "shape": "over",
            "dice": "2d6",
            "text": "",
            "runs": True,
        }]})
        push = _by_id(plan)["push"]
        self.assertEqual(push["dice"], "2d6")
        self.assertFalse(push["runs"])
        self.assertTrue(any("ambiguous dice string kept" in item["message"] and "2d6" in item["message"]
                            for item in push["diagnostics"]))
        self.assertEqual(plan["document"]["procedures"], [])

    def test_a_definition_does_not_run_until_a_consumer_exists(self):
        alone = book_plan.compile({"sheet": [_stat(readers=[])]})
        self.assertFalse(_by_id(alone)["might"]["runs"])
        self.assertFalse(alone["complete"])
        self.assertEqual(alone["document"]["version"], 1)
        self.assertEqual(diagnose(alone["document"]) if alone["document"]["procedures"] else [], [])

        waiting = book_plan.compile({
            "sheet": [_stat(readers=["check"])],
            "resolution": [_check(consumer="hold")],
        })
        self.assertFalse(_by_id(waiting)["might"]["runs"])
        self.assertFalse(_by_id(waiting)["check"]["runs"])
        self.assertTrue(any("missing step hold" in item["message"] for item in waiting["diagnostics"]))
        self.assertFalse(waiting["complete"])

        # This outcome is also independently available to players.
        hold = _hold()
        hold["procedure"]["player_action"] = True
        ready = book_plan.compile({
            "sheet": [_stat(readers=["check"], minimum=0, maximum=5)],
            "resolution": [_check(high=25)],
            "reading": [
                hold,
                {
                    "id": "advice",
                    "kind": "rule",
                    "title": "Advice",
                    "text": "You may strike the moon with a teaspoon.",
                    "runs": True,
                },
                {
                    "id": "judge",
                    "kind": "rule",
                    "title": "Judge",
                    "adjudication": {"resolution": "check", "action": "check"},
                },
            ],
        })
        entries = _by_id(ready)
        self.assertEqual(diagnose(ready["document"]), [], ready["diagnostics"][:4])
        self.assertTrue(ready["complete"])
        self.assertTrue(ready["runs"])
        self.assertTrue(entries["might"]["runs"])
        self.assertTrue(entries["check"]["runs"])
        self.assertTrue(entries["hold"]["runs"])
        self.assertTrue(entries["hold"]["grants_action"])
        self.assertTrue(entries["judge"]["grants_action"])
        self.assertFalse(entries["advice"]["runs"])
        self.assertFalse(entries["advice"]["grants_action"])
        self.assertNotIn("teaspoon", json.dumps(ready["document"]))
        self.assertEqual(ready["document"]["version"], 1)
        stored = entries["might"]["fields"][0]
        self.assertEqual(stored["owner"], "personal")
        self.assertEqual(stored["default"], 1)
        self.assertEqual([stored["min"], stored["max"]], [0, 5])
        self.assertIn("check", stored["readers"])

    def test_track_clock_and_card_compile_with_their_consumers(self):
        mark = {
            "id": "mark",
            "kind": "rule",
            "title": "Mark",
            "procedure": {
                "steps": [{
                    "op": "set",
                    "name": "marked",
                    "type": "boolean",
                    "value": {"lit": True, "type": "boolean"},
                }],
                "outputs": [{"name": "marked", "type": "boolean"}],
            },
        }
        bare = book_plan.compile({"price": [{
            "id": "stress",
            "kind": "track",
            "title": "Stress",
            "min": 0,
            "max": 6,
            "initial": 0,
            "size": 6,
            "changes": ["mark"],
            "threshold": {"at": 6, "subscribe": "mark"},
        }]})
        self.assertFalse(_by_id(bare)["stress"]["runs"])
        self.assertTrue(any("missing step mark" in item["message"] for item in bare["diagnostics"]))

        tracked = book_plan.compile({"price": [{
            "id": "stress",
            "kind": "track",
            "title": "Stress",
            "min": 0,
            "max": 6,
            "initial": 0,
            "size": 6,
            "changes": ["mark"],
            "threshold": {"at": 6, "subscribe": "mark"},
        }], "reading": [mark]})
        self.assertEqual(diagnose(tracked["document"]), [])
        self.assertTrue(_by_id(tracked)["stress"]["runs"])
        self.assertTrue(tracked["complete"])

        clock = book_plan.compile({
            "clocks": [{
                "id": "doom",
                "kind": "clock",
                "title": "Doom",
                "segments": 4,
                "tick": "mark",
                "scope": "session",
                "completion": "doom-falls",
            }],
            "reading": [mark],
        })
        self.assertEqual(diagnose(clock["document"]), [], clock["diagnostics"][:4])
        doom = _by_id(clock)["doom"]
        self.assertTrue(doom["runs"])
        self.assertEqual(clock["document"]["version"], 1)
        unfinished = book_plan.compile({"clocks": [{
            "id": "doom",
            "kind": "clock",
            "title": "Doom",
            "size": 4,
            "text": "It ticks.",
            "do": "note",
        }]})
        self.assertFalse(_by_id(unfinished)["doom"]["runs"])

        body = {
            "id": "body",
            "kind": "stats",
            "title": "Body",
            "fields": [
                {"name": "might", "type": "number", "owner": "personal", "default": 2, "min": 0, "max": 5, "readers": ["knife-slash"]},
                {"name": "harm", "type": "number", "owner": "personal", "default": 0, "min": 0, "max": 10, "readers": ["knife-slash"]},
            ],
        }
        knife = {
            "id": "knife",
            "kind": "card",
            "title": "Knife",
            "type": "Weapon",
            "text": "",
            "plays": [{
                "name": "Slash",
                "timing": "action",
                "cost": {"resource": "might", "amount": 1},
                "target": "opponent",
                "effect": {
                    "operation": "adjust",
                    "target": "harm",
                    "amount": 2,
                    "parameters": {"source": "edge"},
                },
            }],
        }
        cards = book_plan.compile({"sheet": [body, knife]})
        self.assertEqual(diagnose(cards["document"]), [], cards["diagnostics"][:6])
        slash = _by_id(cards)["knife"]["abilities"][0]
        self.assertEqual(slash["effect"], {
            "operation": "adjust",
            "target": "harm",
            "amount": 2,
            "parameters": {"source": "edge"},
        })
        self.assertNotIsInstance(slash["effect"], str)
        self.assertEqual(slash["timing"], "action")
        self.assertEqual(slash["cost"], {"resource": "might", "amount": 1})
        self.assertEqual(slash["target"], "opponent")
        self.assertTrue(_by_id(cards)["knife"]["runs"])
        self.assertTrue(_by_id(cards)["body"]["runs"])
        steps = json.dumps(cards["document"]["procedures"])
        self.assertIn('"op": "adjust"', steps)
        self.assertNotIn("2 damage", steps)

        prose = book_plan.compile({"sheet": [{
            "id": "knife",
            "kind": "card",
            "title": "Knife",
            "type": "Weapon",
            "plays": [{"name": "Slash", "timing": "action", "cost": "1 Finesse", "target": "opponent", "effect": "2 damage"}],
        }]})
        self.assertFalse(_by_id(prose)["knife"]["runs"])
        self.assertTrue(any("prose" in item["message"] for item in _by_id(prose)["knife"]["diagnostics"]))
        self.assertNotIn("2 damage", json.dumps(prose["document"]))

        ailment = book_plan.compile({"sheet": [{
            "id": "body",
            "kind": "stats",
            "title": "Body",
            "fields": [
                {"name": "might", "type": "number", "owner": "personal", "default": 2, "min": 0, "max": 5, "readers": ["shoulder-ache"]},
                {"name": "harm", "type": "number", "owner": "personal", "default": 0, "min": 0, "max": 10, "readers": ["shoulder-ache"]},
            ],
        }, {
            "id": "shoulder",
            "kind": "card",
            "title": "Shoulder",
            "type": "Ailment",
            "cure": "Spend 2 Brawn.",
            "plays": [{
                "name": "Ache",
                "timing": "wound",
                "cost": {"resource": "might", "amount": 1},
                "target": "self",
                "effect": {"operation": "adjust", "target": "harm", "amount": 1, "parameters": {}},
            }],
        }]})
        shoulder = _by_id(ailment)["shoulder"]
        self.assertEqual(shoulder["role"], "ailment")
        self.assertEqual(shoulder["cure"], "Spend 2 Brawn.")
        self.assertEqual(shoulder["abilities"][0]["effect"]["operation"], "adjust")
        self.assertIsInstance(shoulder["abilities"][0]["effect"], dict)
        self.assertEqual(diagnose(ailment["document"]), [])

    def test_table_coverage_rejects_overlap_gaps_and_reversed_rows(self):
        def table(rows):
            return book_plan.compile({"price": [
                {"id": "bruise", "kind": "card", "title": "Bruise", "type": "Ailment", "text": "", "cure": "Rest."},
                {"id": "break", "kind": "card", "title": "Break", "type": "Ailment", "text": "", "cure": "Rest."},
                {
                    "id": "omen",
                    "kind": "table",
                    "title": "Omen",
                    "lookup": "omen",
                    "input": {"type": "number", "min": 1, "max": 6},
                    "rows": rows,
                },
            ]})

        overlap = table([
            {"result": "low", "min": 1, "max": 4, "output": "bruise"},
            {"result": "high", "min": 3, "max": 6, "output": "break"},
        ])
        omen = _by_id(overlap)["omen"]
        self.assertTrue(any("overlapping coverage" in item["message"] for item in omen["diagnostics"]))
        self.assertFalse(omen["runs"])
        self.assertFalse(overlap["complete"])
        self.assertNotIn("omen", [proc["id"] for proc in overlap["document"]["procedures"]])

        gap = table([
            {"result": "low", "min": 1, "max": 2, "output": "bruise"},
            {"result": "high", "min": 4, "max": 6, "output": "break"},
        ])
        self.assertTrue(any("missing coverage" in item["message"] for item in _by_id(gap)["omen"]["diagnostics"]))
        self.assertFalse(_by_id(gap)["omen"]["runs"])

        reversed_rows = table([
            {"result": "low", "min": 4, "max": 1, "output": "bruise"},
            {"result": "high", "min": 5, "max": 6, "output": "break"},
        ])
        self.assertTrue(any("reversed coverage" in item["message"] for item in _by_id(reversed_rows)["omen"]["diagnostics"]))
        self.assertFalse(_by_id(reversed_rows)["omen"]["runs"])

        covered = table([
            {"result": "low", "min": 1, "max": 3, "output": "bruise"},
            {"result": "high", "min": 4, "max": 6, "output": "break"},
        ])
        self.assertEqual(diagnose(covered["document"]), [], covered["diagnostics"][:4])
        self.assertTrue(_by_id(covered)["omen"]["runs"])
        self.assertTrue(_by_id(covered)["bruise"]["runs"])
        self.assertTrue(covered["complete"])
        self.assertEqual(covered["document"]["version"], 1)

    def test_a_bound_view_does_not_create_a_second_writer(self):
        plan = book_plan.compile({"sheet": [
            _stat(),
            {"id": "might", "kind": "bound", "section": "might"},
            {"id": "words", "kind": "bound", "section": "words"},
            {"id": "alias", "kind": "bound", "section": "hope"},
            {"id": "ghost", "kind": "bound", "section": "ghost"},
        ]})
        resources = [row["id"] for row in plan["document"].get("resources") or []]
        self.assertEqual(resources.count("might"), 1)
        self.assertNotIn("words", resources)
        self.assertNotIn("alias", resources)
        self.assertNotIn("ghost", resources)
        views = [entry for entry in plan["entries"] if entry["role"] == "view"]
        words = next(entry for entry in views if entry["id"] == "words")
        self.assertEqual(words["section"], "words")
        self.assertFalse(words["runs"])
        self.assertTrue(any("owner's id" in item["message"] for item in plan["diagnostics"] if "alias" in item["path"] or "alias" in item["message"]))
        self.assertTrue(any("missing step ghost" in item["message"] for item in plan["diagnostics"]))
        self.assertEqual(plan["document"].get("procedures") or [], [])


class BookPlanSaveTest(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        patch = mock.patch.object(systems, "OVERLAY_DIR", Path(self._tmp.name))
        patch.start()
        self.addCleanup(patch.stop)

    def test_saving_prose_does_not_publish_a_runtime(self):
        made = systems.save_profile({"name": "Prose Only", "family": "blank"})
        made["book"]["sheet"] = [{
            "id": "advice",
            "kind": "rule",
            "title": "Advice",
            "text": "You may strike the moon with a teaspoon.",
            "runs": True,
        }]
        saved = systems.save_profile(made)
        self.assertEqual(saved["runtime_status"], "book_only")
        self.assertFalse(saved["engine"])
        self.assertNotIn("teaspoon", json.dumps(saved.get("procedures") or {}))
        stored = json.loads((Path(self._tmp.name) / f"{saved['id']}.json").read_text(encoding="utf-8"))
        self.assertNotIn("procedures", stored)
        advice = _by_id(saved["book_plan"])["advice"]
        self.assertEqual(advice["role"], "guidance")
        self.assertFalse(advice["runs"])
        self.assertFalse(advice["grants_action"])
        self.assertEqual(saved["book_plan"]["document"]["version"], 1)
        self.assertFalse(saved["book_plan"]["complete"])

    def test_a_complete_plan_publishes_procedures_without_a_family_starter(self):
        made = systems.save_profile({"name": "Reached", "family": "blank"})
        made["book"]["sheet"] = [_stat(readers=["check"], maximum=5)]
        made["book"]["resolution"] = [_check(high=25)]
        made["book"]["reading"] = [_hold(), {
            "id": "advice",
            "kind": "rule",
            "title": "Advice",
            "text": "You may strike the moon with a teaspoon.",
            "runs": True,
        }]
        saved = systems.save_profile(made)
        self.assertEqual(saved["runtime_status"], "book_only")
        self.assertFalse(saved.get("procedures"))
        self.assertTrue(saved["book_plan"]["complete"])
        stored = json.loads((Path(self._tmp.name) / f"{saved['id']}.json").read_text(encoding="utf-8"))
        self.assertNotIn("procedures", stored)
        document = saved["book_plan"]["document"]
        self.assertIn("check", [proc["id"] for proc in document["procedures"]])
        self.assertNotIn("teaspoon", json.dumps(document))
        self.assertNotIn("advice", [proc["id"] for proc in document["procedures"]])
        self.assertEqual(diagnose(document), [])
        pinned = systems.save_profile({
            "id": saved["id"],
            "name": saved["name"],
            "procedures_intent": "replace",
            "procedures": document,
        })
        self.assertEqual(pinned["runtime_status"], "procedures")
        self.assertEqual(systems.resolve_runtime(saved["id"])["kind"], "procedures")
        book = pinned["book"]
        book["reading"][-1]["text"] = "A different teaspoon."
        kept = systems.save_profile({"id": saved["id"], "name": saved["name"], "book": book})
        self.assertEqual(kept["procedures"], pinned["procedures"])
        self.assertNotIn("different teaspoon", json.dumps(kept["procedures"]))
        again = systems.save_profile(kept)
        self.assertEqual(again["runtime_status"], "procedures")
        self.assertEqual(again["procedures"]["version"], 1)

    def test_an_authored_family_keeps_its_own_engine(self):
        made = systems.save_profile({"name": "Crew", "family": "fitd"})
        self.assertEqual(made["runtime_status"], "authored")
        self.assertTrue(made["procedures"]["procedures"])
        stored = json.loads((Path(self._tmp.name) / f"{made['id']}.json").read_text(encoding="utf-8"))
        self.assertNotIn("procedures", stored)
        self.assertNotEqual(made["procedures"].get("revision"), "book-plan")


class OutcomeRouting(unittest.TestCase):
    def test_modified_total_routes_internal_consumer(self):
        from dmcore import procedures
        hit, miss = _hold(), _hold()
        miss.update(id="miss", title="Miss")
        check = _check()
        check["bands"] = [{"name": "low", "min": 1, "max": 9, "consumer": "miss"},
                          {"name": "high", "min": 10, "max": 25, "consumer": "hold"}]
        doc = book_plan.compile({"sheet": [_stat(readers=["check"])], "resolution": [check],
                                 "reading": [hit, miss]})["document"]
        self.assertEqual([p["id"] for p in doc["procedures"] if p.get("player_action")], ["check"])
        for face, success, call in [(9, True, "hold"), (8, False, "miss")]:
            result = procedures.run(doc, "check", force={"check": [face]})
            self.assertEqual(result["outputs"]["success"], success)
            self.assertIn(call, result["session"]["done_procs"])


if __name__ == "__main__":
    unittest.main()
