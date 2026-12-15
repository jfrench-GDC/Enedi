"""An authored procedure is the operand the host runs.

Bound difficulty, a repeated start, a closed entry, and a pending amendment
each change the result. A field the call does not read is refused.
"""

import copy
import unittest

from dmcore.contract import catalogue_digest, compile_document, publish, sample_v1
from dmcore.procedure_sets import dicebound_set
from dmcore.procedures import (
    ProcedureError,
    construct,
    diagnose,
    document,
    run,
    run_chain,
)
from dmcore.runtime import Host

from .test_runtime import _host


_GATE = {
    "dc": 12,
    "proficiency": 2,
    "partial": 3,
    "ability": "Vision",
    "environment": 0,
    "resist": 0,
    "choice": 0,
    "per_point": 0,
    "spent": 0,
    "excess": 0,
    "omen": 0,
}


def _branched(against=None):
    doc = dicebound_set({})
    gate = next(proc for proc in doc["procedures"] if proc["id"] == "gate")
    if against is not None:
        gate["steps"][0]["against"] = against
    gate["steps"].append({
        "op": "branch",
        "when": {"ref": "success"},
        "then": [{"op": "set", "name": "path", "type": "entity",
                  "value": {"lit": "full", "type": "entity"}}],
        "else": [{"op": "set", "name": "path", "type": "entity",
                  "value": {"lit": "other", "type": "entity"}}],
    })
    gate["outputs"].append({"name": "path", "type": "entity"})
    return doc


def _points():
    return document([construct(
        "spend", "Spend",
        [{"op": "commit"}],
        cost=[{"resource": "point", "amount": 1}],
    )], revision="point", resources=[{
        "id": "point", "label": "Point", "min": 0, "max": 1, "initial": 1, "owner": "personal",
    }])


def _v2(procedures, actions):
    return {
        "version": 2,
        "id": "sample",
        "revision": "sample-1",
        "catalogue": catalogue_digest(),
        "capabilities": ["roll", "set", "call"],
        "runtime": "procedure",
        "definitions": {},
        "behaviour": {"procedures": procedures},
        "entry": {"start": "bridge", "actions": actions, "resume": "continue"},
    }


class TestBoundDifficulty(unittest.TestCase):
    def test_a_bound_difficulty_changes_the_gate_and_the_branch(self):
        plain = run(dicebound_set({}), "gate", _GATE, force={"die": [10]})
        self.assertEqual(plain["outputs"]["margin"], 0)
        self.assertTrue(plain["outputs"]["success"])
        self.assertEqual(plain["captures"]["die"]["level"], "success")

        shifted = run(dicebound_set({}), "gate", {**_GATE, "dc": 15}, force={"die": [10]})
        self.assertEqual(shifted["outputs"]["margin"], -3)
        self.assertEqual(shifted["captures"]["die"]["level"], "partial")
        self.assertFalse(shifted["outputs"]["success"])

        miss = run(dicebound_set({}), "gate", {**_GATE, "dc": 15}, force={"die": [1]})
        self.assertEqual(miss["captures"]["die"]["level"], "fail")
        self.assertFalse(miss["outputs"]["success"])

        opened = _branched()
        bound = _branched({"lit": 15})
        self.assertNotEqual(
            publish(opened, ruleset_id="gate")["digest"],
            publish(bound, ruleset_id="gate")["digest"],
        )
        full = run(opened, "gate", _GATE, force={"die": [10]})
        edited = run(bound, "gate", _GATE, force={"die": [10]})
        self.assertEqual(full["outputs"]["path"], "full")
        self.assertTrue(full["outputs"]["success"])
        self.assertEqual(edited["outputs"]["margin"], -3)
        self.assertEqual(edited["captures"]["die"]["level"], "partial")
        self.assertFalse(edited["outputs"]["success"])
        self.assertEqual(edited["outputs"]["path"], "other")
        self.assertEqual(edited["outputs"]["margin"], shifted["outputs"]["margin"])

        host = _host(bound, "bound")
        played = host.command({
            "command_id": "gate",
            "kind": "start",
            "procedure": "gate",
            "seat": "ada",
            "inputs": _GATE,
            "force": {"die": [10]},
        })
        self.assertEqual(played["outputs"]["margin"], -3)
        self.assertFalse(played["outputs"]["success"])
        self.assertEqual(played["outputs"]["path"], "other")

    def test_an_ignored_argument_is_refused(self):
        noisy = dicebound_set({})
        gate = next(proc for proc in noisy["procedures"] if proc["id"] == "gate")
        gate["steps"][0]["modifiers"] = [{"label": "nudge", "value": {"lit": 1}}]
        self.assertTrue(any(
            row["message"] == "ignored argument modifiers" for row in diagnose(noisy)
        ))

        orphan = construct("play", "Play", [{
            "op": "roll", "as": "die", "count": {"lit": 0}, "sides": 10, "mode": "sum",
            "instrument": "family", "family": "storyteller", "call": "pool",
            "with": {"attribute": {"lit": 1}, "ability": {"lit": 1}},
            "against": {"lit": 4},
        }])
        found = diagnose(document([orphan], revision="orphan"))
        self.assertTrue(any(row["message"] == "ignored argument against" for row in found))
        with self.assertRaises(ProcedureError):
            run(document([orphan], revision="orphan"), "play", {})


class TestTwoStarts(unittest.TestCase):
    def test_a_repeat_returns_its_receipt_and_the_next_seat_sees_zero(self):
        doc = _points()
        chained = run_chain(doc, [("spend", {}), ("spend", {})], actor="ada")
        self.assertEqual(chained["status"], "refused")
        self.assertEqual(chained["values"]['["ada", "point"]'], 0)

        host = _host(doc, "points")
        first = host.command({
            "command_id": "A",
            "kind": "start",
            "procedure": "spend",
            "seat": "ada",
            "inputs": {"actor": "eve"},
        })
        self.assertEqual(first["status"], "completed")
        self.assertEqual(first["receipt"], "A")
        saved = host.archive.session("points")
        self.assertEqual(saved["sequence"], 1)
        self.assertEqual(saved["session"]["values"]['["ada", "point"]'], 0)
        self.assertNotIn('["eve", "point"]', saved["session"]["values"])
        self.assertNotIn('["table", "point"]', saved["session"]["values"])

        again = host.command({
            "command_id": "A",
            "kind": "start",
            "procedure": "spend",
            "seat": "ada",
            "inputs": {"actor": "eve"},
        })
        self.assertEqual(again["receipt"], first["receipt"])
        self.assertEqual(again, first)
        self.assertEqual(host.archive.session("points")["sequence"], 1)
        self.assertEqual(host.archive.counts()["commands"], 1)

        second = host.command({
            "command_id": "B",
            "kind": "start",
            "procedure": "spend",
            "seat": "ada",
        })
        self.assertEqual(second["status"], "refused")
        self.assertEqual(host.archive.session("points")["session"]["values"]['["ada", "point"]'], 0)

        reopened = Host(host.archive, host.published, campaign_id="points")
        third = reopened.command({
            "command_id": "C",
            "kind": "start",
            "procedure": "spend",
            "seat": "ada",
        })
        self.assertEqual(third["status"], "refused")
        self.assertEqual(
            reopened.archive.session("points")["session"]["values"]['["ada", "point"]'], 0,
        )


class TestEntrySelection(unittest.TestCase):
    def test_removing_a_public_entry_changes_the_plan_and_blocks_an_external_start(self):
        base = sample_v1()
        bridge = construct(
            "bridge", "Bridge",
            [{"op": "call", "procedure": "gap",
              "inputs": {"left": {"lit": 23}, "right": {"lit": 15}}}],
            outputs=[{"name": "difference", "type": "number"}],
        )
        procedures = list(base["procedures"]) + [bridge]
        opened = _v2(procedures, ["pair", "bridge", "gap"])
        closed = _v2(procedures, ["pair", "bridge"])
        self.assertTrue(any(proc["id"] == "gap" for proc in closed["behaviour"]["procedures"]))
        self.assertNotEqual(compile_document(opened)["digest"], compile_document(closed)["digest"])

        sample = {
            "version": 2,
            "id": "sample",
            "revision": "sample-1",
            "catalogue": catalogue_digest(),
            "capabilities": ["roll", "set"],
            "runtime": "procedure",
            "definitions": {},
            "behaviour": {"procedures": base["procedures"]},
            "entry": {"start": "pair", "actions": ["pair"], "resume": "continue"},
            "presentation": {"labels": {"pair": "Spelled differently"}},
        }
        kept = copy.deepcopy(sample)
        kept["entry"] = {"start": "pair", "actions": ["pair", "gap"], "resume": "continue"}
        self.assertNotEqual(compile_document(sample)["digest"], compile_document(kept)["digest"])

        host = _host(closed, "sample")
        with self.assertRaises(ProcedureError) as raised:
            host.command({
                "command_id": "gap",
                "kind": "start",
                "procedure": "gap",
                "seat": "ada",
                "inputs": {"left": 23, "right": 15},
            })
        self.assertEqual(str(raised.exception), "not a public entry")
        self.assertEqual(host.archive.counts()["commands"], 0)
        self.assertIsNone(host.archive.session("sample"))

        called = host.command({
            "command_id": "bridge",
            "kind": "start",
            "procedure": "bridge",
            "seat": "ada",
        })
        self.assertEqual(called["status"], "completed")
        self.assertEqual(called["outputs"]["difference"], 8)


class TestAmendBeforeDeciding(unittest.TestCase):
    def test_a_before_listener_amends_the_value_the_branch_reads(self):
        doc = document([construct(
            "judge", "Judge",
            [
                {"op": "set", "name": "total", "type": "number", "value": {"lit": 5}},
                {"op": "set", "name": "passed", "type": "boolean",
                 "value": {"calc": "gte", "of": [{"ref": "total"}, {"lit": 6}]}},
                {"op": "branch", "when": {"ref": "passed"}, "then": [
                    {"op": "effect", "id": "pass", "listen": "adjust", "add": 1, "resource": "mark"},
                    {"op": "set", "name": "seen", "type": "number", "value": {"ref": "total"}},
                ], "else": [
                    {"op": "effect", "id": "miss", "listen": "adjust", "add": 1, "resource": "mark"},
                    {"op": "set", "name": "seen", "type": "number", "value": {"lit": 0}},
                ]},
            ],
            outputs=[
                {"name": "total", "type": "number"},
                {"name": "passed", "type": "boolean"},
                {"name": "seen", "type": "number"},
            ],
        )], revision="amend")
        host = _host(doc, "amend", listeners=[
            {"id": "ward", "source": "prism", "stage": "before", "priority": 1, "add": 2},
        ])
        done = host.command({
            "command_id": "c1", "kind": "start", "procedure": "judge", "seat": "ada",
        })
        self.assertEqual(done["outputs"]["total"], 5)
        self.assertEqual(done["originals"]["total"], 5)
        self.assertTrue(done["outputs"]["passed"])
        self.assertEqual(done["outputs"]["seen"], 7)
        self.assertEqual(done["settled"]["proposed"], 5)
        self.assertEqual(done["settled"]["value"], 7)
        before = [row for row in done["settled"]["trace"] if row["stage"] == "before"]
        self.assertEqual(before, [{"stage": "before", "id": "ward", "delta": 7}])
        effects = host.archive.session("amend")["session"]["effects"]
        self.assertEqual([row["id"] for row in effects], ["pass"])
