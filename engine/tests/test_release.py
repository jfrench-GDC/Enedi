"""Release checks for the compiler, the host, and the campaign schema."""

import tempfile
import unittest
from pathlib import Path

from dmcore.contract import catalogue, catalogue_digest, compile_document, sample_v1
from dmcore.examples import ArchiveTable, restore_document
from dmcore.instruments import exchange
from dmcore.procedures import ProcedureError, construct, document, resume, run, view
from dmcore.release import BUDGETS, DEFERRED, Shelf, campaign_schema
from dmcore.runtime import LIMITS, Archive, Group, Host
from dmcore.state import SCHEMA_VERSION
from dmcore.workbench import Workbench


def _v2(procedures, **extra):
    body = {
        "version": 2,
        "id": "sample",
        "revision": "sample-1",
        "catalogue": catalogue_digest(),
        "capabilities": ["roll", "set"],
        "runtime": "procedure",
        "definitions": {},
        "behaviour": {"procedures": procedures},
        "entry": {"start": procedures[0]["id"], "resume": "continue"},
    }
    body.update(extra)
    return body


class CompilerTests(unittest.TestCase):
    def test_a_failed_compile_keeps_the_plan_the_table_is_pinned_to(self):
        self.assertEqual(campaign_schema(), 4)
        self.assertEqual(SCHEMA_VERSION, 4)
        shelf = Shelf()
        first = shelf.publish(sample_v1(), "sample")
        self.assertTrue(first["ok"])
        pin = shelf.pin("camp")
        broken = _v2(sample_v1()["procedures"], capabilities=["roll", "set", "contribute"])
        refused = shelf.publish(broken, "sample")
        self.assertFalse(refused["ok"])
        self.assertEqual(refused["kept"], first["digest"])
        self.assertEqual(pin["digest"], first["digest"])
        pair = shelf.resolve(pin, "pair", {}, force={"dice": [8, 15]})
        self.assertEqual(pair["outputs"], {"high": 15, "sum": 23})
        draft = _v2(sample_v1()["procedures"], presentation={"labels": {"pair": "Other"}})
        attached = shelf.attach(pin, draft)
        self.assertEqual(attached["digest"], pin["digest"])
        self.assertIn("GM-01", DEFERRED)

    def test_every_published_operation_can_be_saved_and_reopened(self):
        bench = Workbench([construct("play", "Play", [])])
        for row in catalogue():
            bench.insert(row["op"], index=len(bench.procedures[0]["steps"]))
        bench.duplicate(0)
        self.assertEqual(bench.procedures[0]["steps"][0]["op"], bench.procedures[0]["steps"][1]["op"])
        opened = Workbench.from_dict(bench.to_dict())
        self.assertEqual(
            [step["op"] for step in opened.procedures[0]["steps"]],
            [step["op"] for step in bench.procedures[0]["steps"]],
        )
        bench.rename("play", "The play")
        self.assertEqual(bench.procedures[0]["id"], "play")
        paths = [row["path"] for row in compile_document(bench.document()).get("plan", {}).get("source", [])]
        if not paths:
            compiled = compile_document(bench.document())
            self.assertFalse(compiled["ok"])
            self.assertTrue(all(row.get("path") for row in compiled["diagnostics"]))
        else:
            self.assertTrue(any(path.startswith("procedures.play.steps.") for path in paths))

    def test_unknown_fields_missing_targets_and_a_loop_are_refused(self):
        extra = _v2(sample_v1()["procedures"], script="print(1)")
        self.assertTrue(any(row["code"] == "UNKNOWN_FIELD" for row in compile_document(extra)["diagnostics"]))
        lost = _v2(sample_v1()["procedures"], entry={"start": "missing", "resume": "continue"})
        self.assertTrue(any(row["code"] == "MISSING_REFERENCE" for row in compile_document(lost)["diagnostics"]))
        loop = construct("again", "Again", [{"op": "call", "procedure": "again"}])
        compiled = compile_document(document([loop], revision="loop"))
        self.assertFalse(compiled["ok"])
        self.assertTrue(compiled["diagnostics"])
        costly = document([construct(
            "pay", "Pay",
            [{"op": "set", "name": "ok", "type": "boolean", "value": {"lit": True, "type": "boolean"}}],
            cost=[{"resource": "token", "amount": 5}],
        )], revision="cost", resources=[{"id": "token", "min": 0, "max": 3, "initial": 0, "owner": "shared"}])
        self.assertFalse(compile_document(costly)["ok"])


class HostReleaseTests(unittest.TestCase):
    def test_a_restart_at_the_choice_matches_the_uninterrupted_restore(self):
        doc = restore_document()
        inputs = {"attention": 2, "noise": 6, "symbols": 3, "tokens": 0}
        straight = run(doc, "restore", inputs, choices=[{"option": "focus"}])
        paused = run(doc, "restore", inputs)
        self.assertEqual(paused["status"], "waiting_choice")
        resumed = resume(paused, {"option": "focus"})
        self.assertEqual(resumed["outputs"], straight["outputs"])
        self.assertEqual(resumed["outputs"]["total"], 6)
        repeated = resume(paused, {"option": "focus"})
        self.assertEqual(repeated["outputs"]["total"], straight["outputs"]["total"])

    def test_an_unrelated_note_during_a_pause_does_not_move_the_plan(self):
        table = ArchiveTable()
        table.accept(["N1"], ["C1"], ["H1", "R1"])
        phase = table.host.archive.session("listening")["phase"]
        digest = table.digest
        table.room["notes"] = "the ink is dry"
        self.assertEqual(table.host.archive.session("listening")["phase"], phase)
        self.assertEqual(table.digest, digest)
        ivo_first = Group("offer", ["mara", "ivo"], {"noise": 6})
        ivo_first.answer("ivo", "C1")
        mara_first = Group("offer", ["mara", "ivo"], {"noise": 6})
        mara_first.answer("mara", "N1")
        self.assertEqual(ivo_first.answer("mara", "N1")["answers"], mara_first.answer("ivo", "C1")["answers"])

    def test_cards_survive_a_round_trip_of_exchanges(self):
        zones = {"hand": {"members": ["N1", "C1"]}, "play": {"members": ["P1"]}}
        original = sorted(zones["hand"]["members"] + zones["play"]["members"])
        exchange(zones, "N1", "P1")
        exchange(zones, "P1", "N1")
        self.assertEqual(sorted(zones["hand"]["members"] + zones["play"]["members"]), original)
        self.assertEqual(len(set(zones["hand"]["members"] + zones["play"]["members"])), 3)

    def test_a_hidden_choice_is_absent_for_the_other_seat(self):
        doc = document([construct(
            "bid", "Bid",
            [{"op": "choice", "as": "secret", "participant": "mara", "visibility": "owner",
              "type": "number", "options": [{"id": "one", "value": 1}, {"id": "two", "value": 2}]},
             {"op": "set", "name": "told", "type": "number", "value": {"lit": 0}}],
        )], revision="bid")
        paused = run(doc, "bid", {}, actor="mara")
        mara = view(paused, "mara")
        ivo = view(paused, "ivo")
        self.assertNotIn("secret", ivo["values"])
        self.assertEqual(mara["status"], ivo["status"])

    def test_a_missing_procedure_writes_nothing_and_a_command_replays(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = Archive(str(Path(directory) / "release.sqlite"))
            host = Host(archive, compile_ok(), campaign_id="camp")
            with self.assertRaises(ProcedureError):
                host.command({"command_id": "miss", "kind": "start", "procedure": "nope", "seat": "mara"})
            self.assertEqual(archive.counts()["commands"], 0)
            self.assertIsNone(archive.session("camp"))
            done = host.command({
                "command_id": "pair",
                "kind": "start",
                "procedure": "pair",
                "seat": "mara",
                "force": {"dice": [8, 15]},
            })
            again = host.command({
                "command_id": "pair",
                "kind": "start",
                "procedure": "pair",
                "seat": "mara",
                "force": {"dice": [8, 15]},
            })
            self.assertEqual(again, done)
            self.assertEqual(done["outputs"]["high"], 15)
            self.assertEqual(archive.counts()["commands"], 1)
            event_id = archive.conn.execute("SELECT event_id FROM procedure_outbox").fetchone()
            if event_id is not None:
                self.assertEqual(archive.acknowledge(event_id["event_id"]), "acked")
                self.assertEqual(archive.acknowledge(event_id["event_id"]), "acked")
        self.assertGreater(LIMITS["instructions"], 0)
        self.assertFalse(BUDGETS["measured"])
        self.assertIsNone(BUDGETS["command_ms"])


def compile_ok():
    from dmcore.contract import publish
    return publish(sample_v1(), ruleset_id="sample")


if __name__ == "__main__":
    unittest.main()
