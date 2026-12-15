"""Section 04. The workbench edits catalogue steps and tries them on the table host."""

import tempfile
import unittest
from pathlib import Path

from dmcore.procedures import ProcedureError, construct, dispatch
from dmcore.runtime import Archive
from dmcore.workbench import Workbench


def _play():
    return construct("play", "Play", [
        {"op": "set", "name": "a", "type": "number", "value": {"lit": 1}, "source": "one"},
        {"op": "set", "name": "b", "type": "number", "value": {"lit": 2}, "source": "two"},
        {"op": "set", "name": "c", "type": "number", "value": {"lit": 3}, "source": "three"},
        {"op": "set", "name": "d", "type": "number", "value": {"lit": 4}, "source": "held"},
    ])


class TestOutline(unittest.TestCase):
    def test_the_fourth_step_keeps_its_source_through_undo_and_reopen(self):
        bench = Workbench([_play()])
        bench.select("play", 3)
        bench.set_field("source", "bag")
        self.assertEqual(bench.outline()[3]["step"], 3)
        self.assertEqual(bench.procedures[0]["steps"][3]["source"], "bag")
        self.assertEqual(bench.focus, {"procedure": "play", "step": 3})
        bench.undo()
        self.assertEqual(bench.procedures[0]["steps"][3]["source"], "held")
        self.assertEqual(bench.focus["step"], 3)
        reopened = Workbench.from_dict(bench.to_dict())
        self.assertEqual(reopened.focus, {"procedure": "play", "step": 3})
        self.assertEqual(reopened.procedures[0]["steps"][3]["source"], "held")

    def test_insert_duplicate_move_wrap_and_extract_stay_catalogue_steps(self):
        bench = Workbench([_play()])
        with self.assertRaises(ProcedureError):
            bench.insert("script")
        with self.assertRaises(ProcedureError):
            bench.set_field("nope", True)
        added = bench.insert("roll", index=0)
        self.assertEqual(added["op"], "roll")
        self.assertEqual(bench.focus["step"], 0)
        bench.duplicate()
        self.assertEqual(bench.procedures[0]["steps"][1]["op"], "roll")
        bench.wrap_branch(0)
        self.assertEqual(bench.procedures[0]["steps"][0]["op"], "branch")
        self.assertEqual(bench.procedures[0]["steps"][0]["then"][0]["op"], "roll")
        bench.undo()
        bench.extract(5, 6, "part", "Part")
        call = next(step for step in bench.procedures[0]["steps"] if step["op"] == "call")
        self.assertEqual(call["procedure"], "part")
        self.assertEqual(bench.procedures[1]["id"], "part")
        self.assertEqual(bench.procedures[1]["steps"][0]["name"], "d")

    def test_rename_keeps_the_call_and_a_broken_move_stays_a_draft(self):
        caller = construct("play", "Play", [
            {"op": "set", "name": "n", "type": "number", "value": {"lit": 1}},
            {"op": "call", "procedure": "next", "max_depth": 4},
        ])
        callee = construct("next", "Next", [
            {"op": "set", "name": "done", "type": "boolean", "value": {"lit": True, "type": "boolean"}},
        ])
        bench = Workbench([caller, callee])
        bench.rename("next", "The next step")
        self.assertEqual(bench.procedures[0]["steps"][1]["procedure"], "next")
        self.assertEqual(bench.procedures[1]["label"], "The next step")

        ordered = Workbench([construct("play", "Play", [
            {"op": "set", "name": "a", "type": "number", "value": {"lit": 1}},
            {"op": "set", "name": "b", "type": "number", "value": {"ref": "a"}},
        ])])
        ordered.move(0, 1)
        self.assertEqual(ordered.procedures[0]["steps"][0]["name"], "b")
        codes = {row["code"] for row in ordered.issues()}
        self.assertIn("MISSING_REFERENCE", codes)
        self.assertEqual(ordered.procedures[0]["steps"][0]["value"], {"ref": "a"})

    def test_a_repair_is_offered_and_applied_only_when_asked(self):
        bench = Workbench([construct("play", "Play", [
            {"op": "set", "name": "b", "type": "number", "value": {"ref": "missing"}},
        ])])
        before = bench.to_dict()
        issues = bench.issues()
        self.assertEqual(bench.to_dict()["procedures"], before["procedures"])
        repair = next(row["repair"] for row in issues if row["repair"])
        self.assertEqual(repair["key"], "value")
        bench.apply_repair(next(row for row in issues if row["repair"]))
        self.assertEqual(bench.procedures[0]["steps"][0]["value"], {"lit": 0})
        self.assertFalse(any(row["code"] == "MISSING_REFERENCE" for row in bench.issues()))


class TestTryIt(unittest.TestCase):
    def test_an_unfinished_procedure_does_not_block_a_finished_one(self):
        ready = construct("play", "Play", [
            {"op": "set", "name": "total", "type": "number", "value": {"lit": 5}},
        ], outputs=[{"name": "total", "type": "number"}])
        unfinished = construct("later", "Later", [])
        bench = Workbench([ready, unfinished])
        self.assertTrue(bench.can_try("play"))
        self.assertFalse(bench.can_try("later"))
        directory = tempfile.TemporaryDirectory()
        archive = Archive(str(Path(directory.name) / "try.sqlite"))
        tried = bench.try_it(archive, {
            "command_id": "try-play",
            "kind": "start",
            "procedure": "play",
            "seat": "ada",
        })
        self.assertTrue(tried["ok"])
        self.assertEqual(tried["result"]["outputs"]["total"], 5)
        self.assertEqual(len(tried["digest"]), 64)
        again = tried["host"].command({
            "command_id": "try-play",
            "kind": "start",
            "procedure": "play",
            "seat": "ada",
        })
        self.assertEqual(again, tried["result"])
        directory.cleanup()

    def test_the_sample_command_uses_the_host_and_skips_an_unfinished_sibling(self):
        ready = construct("play", "Play", [
            {"op": "set", "name": "total", "type": "number", "value": {"lit": 5}},
        ], outputs=[{"name": "total", "type": "number"}])
        body = dispatch({
            "command": "sample",
            "ruleset": "try",
            "procedure": "play",
            "document": {
                "version": 1,
                "revision": "desk",
                "procedures": [ready, construct("later", "Later", [])],
            },
        })
        self.assertEqual(body["diagnostics"], [])
        self.assertEqual(body["result"]["outputs"]["total"], 5)
        self.assertEqual(body["result"]["status"], "completed")
        self.assertEqual(len(body["digest"]), 64)
        self.assertEqual(dispatch({"command": "nope"}), {"error": "unknown command"})


if __name__ == "__main__":
    unittest.main()
