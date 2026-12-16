"""Blank-book authoring: one compiler, one host, four games."""

from __future__ import annotations

import copy
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from dmcore import book_plan, systems
from dmcore.blank_play import (
    NATIVE_STILL,
    DockTable,
    LookTable,
    deck_book,
    dicebound_book,
    look_document,
    procedure_bytes,
    procedure_pin,
    restore_book,
    search_book,
    try_sample,
)
from dmcore.contract import publish
from dmcore.examples import ArchiveTable, restore_document
from dmcore.paper_rule import search_document
from dmcore.procedures import ProcedureError


class CP01Tests(unittest.TestCase):
    def test_dc_12_reveals_both_and_dc_15_reveals_one(self):
        full = LookTable(12)
        opened = full.look()
        self.assertEqual(opened["outputs"]["total"], 12)
        self.assertEqual(opened["outputs"]["margin"], 0)
        self.assertEqual(opened["outputs"]["band"], 2)
        self.assertEqual(full.seen, ["F1", "F2"])
        self.assertEqual(full.face_points, 1)
        self.assertEqual(full.vision(), 0)
        self.assertIn("inspect", full.offered())
        self.assertEqual(full.inspect("F2")["seen"], True)
        again = full.look()
        self.assertEqual(again["receipt"], opened["receipt"])
        self.assertEqual(full.vision(), 0)
        self.assertEqual(full.face_points, 1)

        partial = LookTable(15)
        done = partial.look("partial")
        self.assertEqual(done["outputs"]["margin"], -3)
        self.assertEqual(done["outputs"]["band"], 1)
        self.assertEqual(partial.seen, ["F1"])
        self.assertEqual(partial.face_points, 0)
        self.assertNotIn("inspect", partial.offered())
        with self.assertRaises(ProcedureError) as refused:
            partial.inspect("F2")
        self.assertNotIn("F2", str(refused.exception))
        self.assertEqual(partial.vision(), 0)

    def test_a_second_caller_stays_at_dc_12(self):
        base = look_document(12)
        fork = look_document(15)
        self.assertNotEqual(publish(base, ruleset_id="look")["digest"], publish(fork, ruleset_id="look")["digest"])
        self.assertEqual(procedure_bytes(base, "notice"), procedure_bytes(fork, "notice"))
        table = LookTable(15)
        noticed = table.notice()
        self.assertEqual(noticed["outputs"]["dc"], 12)
        self.assertEqual(table.pin["digest"], publish(fork, ruleset_id="look")["digest"])


class PlayTests(unittest.TestCase):
    def test_try_it_and_the_table_share_the_plan_and_a_reload_does_not_pay_again(self):
        body = look_document(12)
        sample = try_sample(body, "look", {"proficiency": 2}, {"die": [10]})
        table = LookTable(12)
        played = table.look()
        self.assertEqual(sample["outputs"]["band"], played["outputs"]["band"])
        self.assertEqual(table.pin["digest"], publish(body, ruleset_id="look")["digest"])
        reloaded = table.host.archive
        from dmcore.runtime import Host
        again = Host(reloaded, table.host.published, campaign_id="cp01")
        replay = again.command({
            "command_id": "look",
            "kind": "start",
            "procedure": "look",
            "seat": "charles",
            "inputs": {"proficiency": 2},
            "force": {"die": [10]},
        })
        self.assertEqual(replay["receipt"], played["receipt"])
        self.assertEqual(table.vision(), 0)

    def test_a_half_built_book_is_not_published(self):
        plan = book_plan.compile({"play": [{
            "id": "note", "kind": "rule", "title": "Note", "text": "Think twice.",
        }]})
        self.assertFalse(plan["complete"])
        self.assertFalse(plan["runs"])


class BookGamesTests(unittest.TestCase):
    def test_the_search_compiles_from_a_blank_book(self):
        plan = book_plan.compile(search_book())
        self.assertTrue(plan["complete"], plan["diagnostics"])
        played = try_sample(
            plan["document"], "search", {"insight": 1}, {"die": [3]},
        )
        direct = try_sample(search_document(), "search", {"insight": 1}, {"die": [3]})
        self.assertEqual(played["status"], direct["status"])
        self.assertEqual(played["spent"], 1)

    def test_restore_bytes_survive_a_second_room(self):
        compiled = book_plan.compile(restore_book())
        self.assertTrue(compiled["complete"], compiled["diagnostics"])
        original = procedure_bytes(restore_document(), "restore")
        self.assertEqual(procedure_bytes(compiled["document"], "restore"), original)
        quiet = ArchiveTable(noise=6)
        loud = ArchiveTable(noise=9)
        self.assertEqual(quiet.digest, loud.digest)
        self.assertEqual(procedure_bytes(quiet.doc, "restore"), original)

    def test_dicebound_procedures_compile_without_a_catalog_fork(self):
        plan = book_plan.compile(dicebound_book())
        self.assertTrue(plan["complete"], plan["diagnostics"])
        ids = [row["id"] for row in plan["document"]["procedures"]]
        self.assertEqual(ids, [
            "open_pool", "check", "gate", "attack", "boss_attack", "counter", "sanity_toll",
        ])
        opened = try_sample(plan["document"], "open_pool", {"allowance": 2})
        self.assertEqual(opened["outputs"]["allowance"], 2)
        full = try_sample(plan["document"], "gate", {"proficiency": 2, "dc": 12}, {"die": [10]})
        partial = try_sample(plan["document"], "gate", {"proficiency": 2, "dc": 15}, {"die": [10]})
        self.assertEqual(full["outputs"]["band"], 2)
        self.assertEqual(partial["outputs"]["band"], 1)
        self.assertNotEqual(full["outputs"]["band"], partial["outputs"]["band"])
        self.assertIn("catalog dicebound resolves as a built-in engine", NATIVE_STILL)

    def test_a_changed_price_changes_the_next_purchase(self):
        cheap = book_plan.compile(deck_book(cost=2))
        dear = book_plan.compile(deck_book(cost=3))
        self.assertTrue(cheap["complete"], cheap["diagnostics"])
        self.assertTrue(dear["complete"], dear["diagnostics"])
        bought = try_sample(cheap["document"], "buy")
        self.assertEqual(bought["status"], "completed")
        self.assertEqual(bought["outputs"]["bought"], 1)
        refused = try_sample(dear["document"], "buy")
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(refused["outputs"], {})

    def test_rewording_keeps_the_digest_and_a_new_cost_is_stale(self):
        first = book_plan.compile(deck_book(cost=2))
        edited = copy.deepcopy(deck_book(cost=2))
        edited["play"][0]["text"] = "Pay two and take the card."
        words = book_plan.compile(edited)
        self.assertEqual(
            procedure_bytes(first["document"], "buy"),
            procedure_bytes(words["document"], "buy"),
        )
        self.assertEqual(book_plan.freshness(first, words), [])
        priced = book_plan.compile(deck_book(cost=3))
        priced["entries"][1]["text"] = "Pay three."
        self.assertEqual(book_plan.freshness(words, priced), ["buy"])
        self.assertEqual(priced["entries"][1]["text"], "Pay three.")


class SlipwayTests(unittest.TestCase):
    def test_the_host_refuses_an_ungranted_reveal_and_an_illegal_heat(self):
        bare = DockTable(wedge=False)
        with self.assertRaises(ProcedureError) as missing:
            bare.pry()
        self.assertNotIn("wedge", str(missing.exception))
        dock = DockTable(wedge=True, lantern=True, heat=True)
        with self.assertRaises(ProcedureError):
            dock.heat(15)
        self.assertTrue(dock.sealed)
        self.assertEqual(len(dock.paid), 0)
        with self.assertRaises(ProcedureError) as hidden:
            dock.reveal_chart()
        self.assertNotIn("chart", str(hidden.exception))
        opened = dock.pry()
        self.assertEqual(opened["outputs"]["band"], 2)
        self.assertFalse(dock.sealed)
        replay = dock.pry()
        self.assertEqual(replay["receipt"], opened["receipt"])
        self.assertEqual(len(dock.paid), 1)

    def test_heat_from_the_published_route_opens_the_lid(self):
        dock = DockTable(lantern=True, heat=True)
        done = dock.heat(12)
        self.assertEqual(done["outputs"]["band"], 2)
        self.assertFalse(dock.sealed)


class IntentTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        patch = mock.patch.object(systems, "OVERLAY_DIR", Path(self._tmp.name))
        patch.start()
        self.addCleanup(patch.stop)

    def test_keep_replace_and_clear(self):
        book = search_book()
        saved = systems.save_profile({
            "id": "paper",
            "name": "Paper",
            "family": "blank",
            "sheet": "written",
            "book": book,
        })
        self.assertEqual(saved["runtime_status"], "book_only")
        self.assertIsNone(procedure_pin("paper"))
        self.assertTrue(saved["book_plan"]["complete"])
        pinned = systems.save_profile({
            "id": "paper",
            "name": "Paper",
            "procedures_intent": "replace",
            "procedures": saved["book_plan"]["document"],
        })
        self.assertEqual(pinned["runtime_status"], "procedures")
        pin = procedure_pin("paper")
        self.assertEqual(pin["kind"], "procedures")
        edited = copy.deepcopy(pinned["book"])
        edited["play"][0]["text"] = "Bring a teaspoon."
        kept_prose = systems.save_profile({"id": "paper", "name": "Paper", "book": edited})
        self.assertEqual(kept_prose["procedures"], pinned["procedures"])
        self.assertNotIn("teaspoon", json.dumps(kept_prose["procedures"]))
        self.assertEqual(procedure_pin("paper")["digest"], pin["digest"])
        stored = pinned["procedures"]
        kept = systems.save_profile({"id": "paper", "name": "Paper"})
        self.assertEqual(kept["procedures"], stored)
        replaced = systems.save_profile({
            "id": "paper",
            "name": "Paper",
            "procedures_intent": "replace",
            "procedures": stored,
        })
        self.assertEqual(replaced["procedures"]["revision"], stored["revision"])
        cleared = systems.save_profile({
            "id": "paper",
            "name": "Paper",
            "procedures_intent": "clear",
        })
        self.assertTrue(cleared.get("procedures_history"))
        self.assertEqual(cleared["procedures_history"][-1]["document"]["revision"], stored["revision"])
        later = dict(stored)
        later["revision"] = "book-plan-next"
        systems.save_profile({
            "id": "paper",
            "name": "Paper renamed",
            "procedures_intent": "keep",
        })
        profile = systems.profile_for("paper", book=True)
        self.assertNotEqual(profile.get("name"), "")


class SignoffTests(unittest.TestCase):
    def test_the_five_authoring_proofs_share_one_host(self):
        cold = book_plan.compile(search_book())
        self.assertTrue(cold["complete"])
        self.assertEqual(try_sample(cold["document"], "search", {"insight": 1}, {"die": [3]})["spent"], 1)
        quiet = ArchiveTable()
        quiet.accept(["N1"], ["C1"], ["H1", "R1"])
        done = quiet.answer("focus")
        self.assertTrue(done["outputs"]["passed"])
        self.assertEqual(quiet.mara["actions"], 1)
        self.assertEqual(quiet.ivo["actions"], 2)
        self.assertEqual(systems.resolve_runtime("dicebound")["kind"], "builtin")
        dock = DockTable(lantern=True, heat=True)
        self.assertFalse(dock.heat(12)["outputs"]["band"] != 2)
        base = look_document(12)
        changed = look_document(15)
        self.assertEqual(procedure_bytes(base, "notice"), procedure_bytes(changed, "notice"))
        self.assertNotEqual(procedure_bytes(base, "look"), procedure_bytes(changed, "look"))
