"""Section 03. A campaign runs one pinned plan, and a saved decision resumes once."""

import json
import tempfile
import unittest
from pathlib import Path

from dmcore.contract import publish
from dmcore.procedures import construct, document, replay, run, view
from dmcore.runtime import (
    LIMITS, Archive, Group, Host, Round, commit_campaign_segment, commit_total, consequences,
    dispose, expire_effect, load_effects, make_effect, pin_campaign_plan, read_derived,
    recalculate, require_acyclic, reserve, resolve_endings, settle, stack_effects, suppress,
)
from dmcore.state import SCHEMA_VERSION, Campaign, Entity, StateStore
from dmcore.procedures import ProcedureError


def _attack():
    riposte = construct(
        "riposte", "Riposte",
        reads=[{"name": "blow", "type": "roll", "scope": "parent"}],
        cost=[{"resource": "token", "amount": 1}],
        steps=[{"op": "reroll", "roll": "blow", "count": 2, "success_at": 6}],
    )
    attack = construct(
        "attack", "Attack",
        steps=[
            {"op": "roll", "as": "blow", "count": {"lit": 5}, "sides": 10, "mode": "successes",
             "success_at": {"lit": 6}},
            {"op": "wait", "kind": "reaction", "procedure": "riposte", "optional": True},
            {"op": "set", "name": "successes", "type": "number",
             "value": {"read": "blow", "reading": "successes"}},
        ],
        outputs=[{"name": "successes", "type": "number"}],
    )
    return document([attack, riposte], revision="interrupt", resources=[
        {"id": "token", "min": 0, "max": 3, "initial": 1, "owner": "personal"},
    ])


def _bid():
    return document([construct(
        "bid", "Bid",
        [{"op": "choice", "as": "bid_a", "participant": "ada", "visibility": "owner",
          "type": "number", "options": [{"id": "2", "value": 2}, {"id": "3", "value": 3}]},
         {"op": "choice", "as": "bid_b", "participant": "bo", "visibility": "owner",
          "type": "number", "options": [{"id": "2", "value": 2}, {"id": "3", "value": 3}]},
         {"op": "set", "name": "margin", "type": "number",
          "value": {"calc": "sub", "of": [{"ref": "bid_a"}, {"ref": "bid_b"}]}}],
        outputs=[{"name": "margin", "type": "number"}],
    )], revision="bid")


def _host(doc, name="camp", listeners=None):
    directory = tempfile.TemporaryDirectory()
    archive = Archive(str(Path(directory.name) / "procedures.sqlite"))
    published = publish(doc, ruleset_id=name)
    host = Host(archive, published, campaign_id=name, listeners=listeners)
    host._directory = directory
    return host


class TestWindow(unittest.TestCase):
    def test_priority_runs_before_the_write_and_after_cannot_edit_it(self):
        settled = settle(5, [
            {"id": "charm", "source": "charm", "stage": "before", "priority": 1, "mandatory": True, "add": 1},
            {"id": "ward", "source": "prism", "stage": "before", "priority": 2, "mandatory": True, "add": 1},
            {"id": "late", "source": "late", "stage": "after", "set": 0, "once": False},
            {"id": "ward", "source": "prism", "stage": "before", "priority": 2, "mandatory": True, "add": 9},
        ])
        self.assertEqual(settled["value"], 7)
        before = [row["id"] for row in settled["trace"] if row["stage"] == "before"]
        self.assertEqual(before, ["ward", "charm"])
        self.assertEqual(settled["trace"][0]["stage"], "propose")
        apply = next(row for row in settled["trace"] if row["stage"] == "apply")
        self.assertEqual(apply["delta"], 7)
        self.assertTrue(any(row.get("refused") == "committed" for row in settled["trace"]))

    def test_a_replacement_is_what_later_listeners_see(self):
        settled = settle(5, [
            {"id": "swap", "source": "veil", "stage": "replace", "replace": 1},
            {"id": "ward", "source": "prism", "stage": "before", "priority": 1, "add": 2},
        ])
        self.assertEqual(settled["value"], 3)

    def test_an_empty_window_is_a_stop_and_a_pass_keeps_its_use(self):
        settled = settle(4, [
            {"id": "opt", "source": "prism", "stage": "before", "priority": 2,
             "mandatory": False, "pass": True, "uses": 1},
            {"id": "opt", "source": "prism", "stage": "before", "priority": 1,
             "mandatory": False, "add": 1, "uses": 1},
        ])
        self.assertEqual(settled["value"], 5)
        stops = [row["stage"] for row in settled["trace"] if row.get("stop") == "empty"]
        self.assertEqual(stops, ["replace", "after", "close"])
        passed = next(row for row in settled["trace"] if row.get("passed"))
        self.assertEqual(passed["uses"], 1)
        self.assertEqual(passed["id"], "opt")


class TestPayment(unittest.TestCase):
    def test_a_short_bundle_moves_nothing_and_a_receipt_settles_once(self):
        balances = {"actions": 1, "attention": 2}
        claims = {}
        short = reserve(balances, claims, "pay-1", "mara", {"actions": 1, "attention": 3})
        self.assertFalse(short["ok"])
        self.assertEqual(balances, {"actions": 1, "attention": 2})
        self.assertEqual(claims, {})
        held = reserve(balances, claims, "pay-1", "mara", {"actions": 1, "attention": 2})
        self.assertEqual(balances, {"actions": 0, "attention": 0})
        self.assertEqual(reserve(balances, claims, "pay-1", "mara", {"actions": 1})["disposition"], "reserved")
        self.assertEqual(balances, {"actions": 0, "attention": 0})
        paid = dispose(balances, claims, "pay-1", "paid")
        self.assertEqual(paid["disposition"], "paid")
        self.assertEqual(dispose(balances, claims, "pay-1", "released")["disposition"], "paid")
        self.assertEqual(balances, {"actions": 0, "attention": 0})
        refunded = dispose(balances, claims, "pay-1", "refunded")
        self.assertEqual(refunded["disposition"], "refunded")
        self.assertEqual(balances, {"actions": 1, "attention": 2})
        self.assertEqual(dispose(balances, claims, "pay-1", "refunded")["balances"], balances)
        reserve(balances, claims, "pay-2", "mara", {"actions": 1})
        self.assertEqual(balances["actions"], 0)
        released = dispose(balances, claims, "pay-2", "released")
        self.assertEqual(released["disposition"], "released")
        self.assertEqual(balances["actions"], 1)
        self.assertEqual(dispose(balances, claims, "pay-2", "paid")["disposition"], "released")


class TestEffects(unittest.TestCase):
    def test_a_recalculation_starts_from_the_capture(self):
        fog = make_effect("fog", "weather", "table", "table", "vision", add=-2)
        fresh = recalculate(8, [fog])
        self.assertEqual(fresh["value"], 6)
        self.assertEqual(fresh["trace"][0], {"operand": "base", "value": 8})
        self.assertEqual(recalculate(8, [fog])["value"], 6)
        fog["expired"] = True
        self.assertEqual(recalculate(8, [fog])["value"], 8)
        half = make_effect("half", "rule", "book", "table", "health", stage="scale", by=0.5)
        boundary = make_effect("down", "rule", "book", "table", "health", stage="floor")
        bonus = make_effect("aid", "rule", "ally", "table", "health", stage="add", add=2)
        self.assertEqual(recalculate(7, [bonus, half, boundary])["value"], 5)
        with self.assertRaises(ProcedureError) as bounds:
            recalculate(4, [
                make_effect("low", "rule", "book", "table", "health", floor=5),
                make_effect("high", "rule", "book", "table", "health", cap=3),
            ])
        self.assertIn("contradictory", str(bounds.exception))
        flagged = recalculate(6, [make_effect("miss", "rule", "book", "table", "check", stage="outcome", outcome="failure")])
        self.assertEqual(flagged["value"], 6)
        self.assertEqual(flagged["outcome"], "failure")
        kept = suppress({"base": 8, "dice": [8, 15]}, [fog], "fog")
        self.assertEqual(kept["dice"], [8, 15])
        self.assertEqual(kept["value"], 8)

    def test_a_settled_total_is_not_appended_and_a_read_does_not_charge(self):
        fog = make_effect(
            "fog", "weather", "table", "table", "vision", add=-2,
            listen={"event": "check", "window": "before"},
        )
        sheet = {}
        commit_total(sheet, 6)
        with self.assertRaises(ProcedureError) as refused:
            commit_total(sheet, 9)
        self.assertEqual(str(refused.exception), "P4")
        state = {"charges": 1, "toll": 1, "hidden": "omen"}
        before = {"charges": 1, "toll": 1, "hidden": "omen"}
        self.assertEqual(read_derived(state, 8, [fog])["value"], 6)
        self.assertEqual(state, before)
        loaded = load_effects([fog])
        self.assertEqual(loaded["indexes"]["modifiers"]["vision"], ["fog"])
        self.assertEqual(loaded["indexes"]["listeners"][("check", "before")], ["fog"])
        events = []
        expire_effect(fog, events)
        expire_effect(fog, events)
        self.assertEqual(events, [{"id": "expired", "source": "table", "effect": "fog"}])
        with self.assertRaises(ProcedureError) as cycle:
            require_acyclic({"vision": ["light"], "light": ["vision"]})
        self.assertIn("vision -> light -> vision", str(cycle.exception))
        fired = consequences(
            {"field": "light", "amount": 1, "boundary": "now"},
            [
                {"id": "vision", "field": "light", "boundary": "now"},
                {"id": "toll", "field": "light", "boundary": "round"},
            ],
        )
        self.assertEqual(fired, ["vision"])
        self.assertEqual(consequences({"field": "light", "amount": 0, "boundary": "now"}, [
            {"id": "vision", "field": "light", "boundary": "now"},
        ]), [])

    def test_stacking_keeps_the_policy_the_author_chose(self):
        lens = make_effect("lens", "die", "lens", "ada", "vision", add=1, stack="focus")
        again = make_effect("lens-2", "die", "lens", "ada", "vision", add=4, stack="focus")
        glass = make_effect("glass", "die", "glass", "ada", "vision", add=1, stack="focus")
        with self.assertRaises(ProcedureError) as unique:
            stack_effects([lens], again, "unique")
        self.assertIn("unique", str(unique.exception))
        self.assertEqual([row["id"] for row in stack_effects([lens], glass, "unique")], ["lens", "glass"])
        highest = stack_effects([lens], again, "highest")
        self.assertEqual([row["id"] for row in highest], ["lens-2"])
        self.assertEqual(highest[0]["add"], 4)
        replaced = stack_effects(
            [make_effect("old", "die", "lens", "ada", "vision", add=1, stack="focus", priority=1)],
            make_effect("new", "die", "book", "ada", "vision", add=3, stack="focus", priority=2),
            "replace",
        )
        self.assertEqual([row["id"] for row in replaced], ["new"])
        refreshed = stack_effects([lens], {**lens, "expiry": "next round", "rounds": 2}, "refresh")
        self.assertEqual(len(refreshed), 1)
        self.assertEqual(refreshed[0]["expiry"], "next round")
        self.assertEqual(len(stack_effects([lens], glass, "accumulate")), 2)


class TestRound(unittest.TestCase):
    def test_a_skip_runs_only_marked_cleanup_and_a_boundary_refills_actions(self):
        rnd = Round("round-1", ["mara", "ivo"])
        ran = rnd.skip("mara", [
            {"id": "discard", "seat": "mara", "on_skip": True},
            {"id": "draw", "seat": "mara"},
            {"id": "ivo-upkeep", "seat": "ivo", "on_skip": True},
        ])
        self.assertEqual([hook["id"] for hook in ran], ["discard"])
        rnd.spend("ivo")
        self.assertEqual(rnd.budgets["ivo"], 0)
        with self.assertRaises(ProcedureError):
            rnd.spend("ivo")
        self.assertEqual(rnd.budgets["ivo"], 0)
        extra = rnd.extra_turn("ivo")
        self.assertEqual(extra, "round-1:ivo:1")
        self.assertNotEqual(extra, rnd.id)
        rnd.eliminate("mara")
        self.assertEqual(rnd.order(), ["ivo"])
        rnd.boundary()
        self.assertEqual(rnd.budgets["ivo"], 1)
        with self.assertRaises(ProcedureError):
            rnd.spend("mara")
        self.assertEqual(
            resolve_endings(["victory", "defeat"], ["defeat", "victory", "stalemate"]),
            "defeat",
        )
        with self.assertRaises(ProcedureError):
            resolve_endings(["mystery"], ["defeat"])


class TestGroup(unittest.TestCase):
    def test_arrival_order_does_not_change_the_settlement(self):
        snapshot = {"noise": 6}
        ada_first = Group("g1", ["ada", "bo"], snapshot)
        bo_first = Group("g1", ["ada", "bo"], snapshot)
        self.assertEqual(ada_first.answer("ada", "n1")["status"], "waiting")
        ada_done = ada_first.answer("bo", "c1")
        bo_first.answer("bo", "c1")
        bo_done = bo_first.answer("ada", "n1")
        self.assertEqual(ada_done, bo_done)
        self.assertEqual(ada_done["answers"], [("ada", "n1"), ("bo", "c1")])
        self.assertEqual(ada_first.answer("bo", "other"), ada_done)
        with self.assertRaises(ProcedureError):
            Group("g2", ["ada"], snapshot).answer("ivo", "m1")
        snapshot["noise"] = 0
        self.assertEqual(ada_done["snapshot"]["noise"], 6)


class TestHost(unittest.TestCase):
    def test_a_saved_reaction_matches_an_uninterrupted_run_and_pays_once(self):
        straight = run(
            _attack(), "attack", {},
            force={"blow": [8, 8, 8, 2, 2], "blow.reroll": [2, 2]},
            choices=[{"reaction": "riposte"}],
        )
        host = _host(_attack())
        opened = host.command({
            "command_id": "c-open",
            "kind": "start",
            "procedure": "attack",
            "seat": "ada",
            "force": {"blow": [8, 8, 8, 2, 2], "blow.reroll": [2, 2]},
        })
        self.assertEqual(opened["status"], "waiting_reaction")
        self.assertEqual(host.archive.session("camp")["budgets"]["instructions"] < LIMITS["instructions"], True)
        again = Host(host.archive, host.published, campaign_id="camp")
        done = again.command({
            "command_id": "c-answer",
            "kind": "answer",
            "seat": "ada",
            "choice": {"reaction": "riposte"},
        })
        self.assertEqual(done["outputs"]["successes"], straight["outputs"]["successes"])
        self.assertEqual(done["outputs"]["successes"], 1)
        self.assertEqual(done["spent"], 1)
        repeated = again.command({
            "command_id": "c-answer",
            "kind": "answer",
            "seat": "ada",
            "choice": {"reaction": "riposte"},
        })
        self.assertEqual(repeated, done)
        self.assertEqual(again.archive.counts()["commands"], 2)
        stored = again.archive.session("camp")["session"]["values"]['["ada", "token"]']
        self.assertEqual(stored, 0)
        with self.assertRaises(ProcedureError):
            again.command({
                "command_id": "c-answer",
                "kind": "answer",
                "choice": {"reaction": "pass"},
            })
        with self.assertRaises(ProcedureError):
            again.command({"command_id": "c-second", "kind": "answer", "choice": {"reaction": "riposte"}})

    def test_a_stop_after_the_child_pays_matches_after_two_reopens(self):
        from dmcore.procedures import _Rng

        force = {"blow": [8, 8, 8, 2, 2], "blow.reroll": [2, 2]}
        straight = _host(_attack(), "straight")
        straight.command({
            "command_id": "c-open", "kind": "start", "procedure": "attack",
            "seat": "ada", "force": force,
        })
        done = straight.command({
            "command_id": "c-answer", "kind": "answer", "seat": "ada",
            "choice": {"reaction": "riposte"},
        })
        host = _host(_attack(), "camp")
        host.command({
            "command_id": "c-open", "kind": "start", "procedure": "attack",
            "seat": "ada", "force": force,
        })
        paused = host.command({
            "command_id": "c-answer", "kind": "answer", "seat": "ada",
            "choice": {"reaction": "riposte"}, "break_after_pay": True,
        })
        self.assertEqual(paused["status"], "waiting_return")
        self.assertEqual(paused["spent"], 1)
        self.assertNotIn("successes", paused["outputs"])
        self.assertEqual(host.archive.session("camp")["session"]["values"]['["ada", "token"]'], 0)
        first = Host(host.archive, host.published, campaign_id="camp")
        self.assertEqual(first.archive.session("camp")["phase"], "waiting_return")
        self.assertEqual(first.archive.session("camp")["session"]["values"]['["ada", "token"]'], 0)
        second = Host(first.archive, first.published, campaign_id="camp")
        resumed = second.command({
            "command_id": "c-continue", "kind": "answer", "seat": "ada",
            "choice": {"step": "continue"},
        })
        self.assertEqual(resumed["outputs"]["successes"], done["outputs"]["successes"])
        self.assertEqual(resumed["spent"], done["spent"])
        self.assertEqual(resumed["events"], done["events"])
        self.assertEqual(resumed["outputs"]["successes"], 1)
        left = second.archive.session("camp")["random_state"]
        right = straight.archive.session("straight")["random_state"]
        self.assertEqual(left, right)
        self.assertEqual(_Rng.from_dict(left).face(20), _Rng.from_dict(right).face(20))
        third = Host(second.archive, second.published, campaign_id="camp")
        again = third.command({
            "command_id": "c-continue", "kind": "answer", "seat": "ada",
            "choice": {"step": "continue"},
        })
        self.assertEqual(again["receipt"], resumed["receipt"])
        self.assertEqual(again["outputs"], resumed["outputs"])

    def test_a_refusal_spends_nothing_and_a_missing_plan_is_not_written(self):
        poor = document([construct(
            "pay", "Pay",
            [{"op": "set", "name": "ok", "type": "boolean", "value": {"lit": True, "type": "boolean"}}],
            cost=[{"resource": "token", "amount": 1}],
        )], revision="poor", resources=[
            {"id": "token", "min": 0, "max": 3, "initial": 0, "owner": "personal"},
        ])
        host = _host(poor, "poor")
        refused = host.command({"command_id": "c-no", "kind": "start", "procedure": "pay", "seat": "ada"})
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(host.archive.session("poor")["session"]["values"]['["ada", "token"]'], 0)
        retry = host.command({"command_id": "c-no", "kind": "start", "procedure": "pay", "seat": "ada"})
        self.assertEqual(retry, refused)

        missing = _host(_attack(), "missing")
        with self.assertRaises(ProcedureError):
            missing.command({"command_id": "c-miss", "kind": "start", "procedure": "nope"})
        self.assertEqual(missing.archive.counts()["commands"], 0)
        self.assertIsNone(missing.archive.session("missing"))

    def test_a_secret_bid_is_absent_from_the_other_seat(self):
        host = _host(_bid(), "bid")
        host.command({"command_id": "c-open", "kind": "start", "procedure": "bid", "seat": "ada"})
        host.command({
            "command_id": "c-ada",
            "kind": "answer",
            "seat": "ada",
            "choice": {"option": "3"},
        })
        bo = host.view("bo")
        ada = host.view("ada")
        self.assertIn("bid_a", bo["hidden"])
        self.assertNotIn("bid_a", bo["values"])
        self.assertNotIn("3", json.dumps(bo))
        self.assertEqual(ada["values"]["bid_a"], 3)
        self.assertNotIn("bid_a", view({"session": host.archive.session("bid")["session"], "events": [], "outputs": {}}, "gm")["hidden"])

    def test_listeners_settle_after_the_procedure_and_the_outbox_acks_once(self):
        doc = document([construct(
            "total", "Total",
            [{"op": "set", "name": "total", "type": "number", "value": {"lit": 5}},
             {"op": "emit", "event": "proposed", "for": "table"}],
            outputs=[{"name": "total", "type": "number"}],
        )], revision="total")
        host = _host(doc, "total", listeners=[
            {"id": "ward", "source": "prism", "stage": "before", "priority": 1, "add": 2},
        ])
        done = host.command({"command_id": "c1", "kind": "start", "procedure": "total", "seat": "ada"})
        self.assertEqual(done["outputs"]["total"], 5)
        self.assertEqual(done["settled"]["value"], 7)
        self.assertEqual(host.archive.counts()["outbox"], 1)
        event_id = "total:1:0"
        self.assertEqual(host.archive.acknowledge(event_id), "acked")
        self.assertEqual(host.archive.acknowledge(event_id), "acked")
        self.assertEqual(host.archive.counts()["plans"], 1)
        host.archive.put_plan(host.published)
        self.assertEqual(host.archive.counts()["plans"], 1)

    def test_recover_waits_for_a_fault_and_a_fresh_host_reloads_the_plan(self):
        host = _host(_attack())
        with self.assertRaises(ProcedureError):
            host.command({"command_id": "c-recover", "kind": "recover"})
        host.command({
            "command_id": "c-open",
            "kind": "start",
            "procedure": "attack",
            "force": {"blow": [8, 8, 8, 2, 2], "blow.reroll": [2, 2]},
        })
        reloaded = Host(host.archive, host.published, campaign_id="camp")
        self.assertEqual(reloaded.view("ada")["status"], "waiting_reaction")
        self.assertEqual(reloaded.archive.plan_document(host.published["digest"])["revision"], "interrupt")


class TestCampaignSegment(unittest.TestCase):
    def _rows(self):
        session = {
            "digest": "plan-1", "sequence": 1, "phase": "completed",
            "session": {"stack": []}, "random_state": {"cursor": 4},
            "budgets": {"frames": 32}, "claims": {"pay-1": "paid"},
            "effects": [], "epochs": {"group": 1},
        }
        command = {
            "command_id": "c1", "seat": "ada", "kind": "answer",
            "request": "req-1", "stored": {"status": "completed"},
            "receipt": "rcpt-1", "input": {"step": "draw"},
            "base_version": 0, "outcome_version": 1,
        }
        events = [{
            "type": "draw", "visibility": "owner", "lineage": "hand",
            "source": "procedures.draw", "before": {"hand": 0}, "after": {"hand": 1},
            "tape": "4",
        }]
        return session, command, events

    def test_a_crash_before_commit_leaves_the_campaign_unchanged(self):
        folder = tempfile.TemporaryDirectory()
        path = str(Path(folder.name) / "camp.sqlite")
        store = StateStore(path, enable_mirror=False)
        try:
            self.assertEqual(store.schema_version(), SCHEMA_VERSION)
            self.assertEqual(SCHEMA_VERSION, 4)
            session, command, events = self._rows()
            with self.assertRaises(ProcedureError):
                commit_campaign_segment(store, "camp", session, command, events, crash=True)
            store.close()
            reopened = StateStore(path, enable_mirror=False)
            self.assertIsNone(reopened.conn.execute("SELECT receipt FROM procedure_commands").fetchone())
            self.assertIsNone(reopened.conn.execute("SELECT id FROM event_log").fetchone())
            receipt = commit_campaign_segment(reopened, "camp", session, command, events)
            self.assertEqual(receipt, "rcpt-1")
            reopened.close()
            recovered = StateStore(path, enable_mirror=False)
            row = recovered.conn.execute(
                "SELECT receipt, seat, outcome_version FROM procedure_commands"
            ).fetchone()
            self.assertEqual(row["receipt"], "rcpt-1")
            self.assertEqual(row["seat"], "ada")
            self.assertEqual(row["outcome_version"], 1)
            saved = recovered.conn.execute(
                "SELECT random_state, claims FROM procedure_sessions"
            ).fetchone()
            self.assertEqual(json.loads(saved["random_state"])["cursor"], 4)
            self.assertEqual(json.loads(saved["claims"])["pay-1"], "paid")
            self.assertEqual(
                recovered.conn.execute("SELECT type FROM event_log").fetchone()["type"],
                "procedure",
            )
            with self.assertRaises(Exception):
                commit_campaign_segment(recovered, "camp", session, command, events)
            self.assertEqual(
                recovered.conn.execute("SELECT COUNT(*) AS n FROM procedure_commands").fetchone()["n"],
                1,
            )
            published = {
                "digest": "plan-1",
                "plan": {
                    "compiler": 1, "catalogue_digest": "cat",
                    "document": {"version": 1}, "source": {}, "operations": [],
                },
            }
            pin_campaign_plan(recovered, published, "scene-1")
            published["plan"]["document"] = {"version": 1, "changed": True}
            pin_campaign_plan(recovered, published, "scene-9")
            pinned = recovered.conn.execute(
                "SELECT document, scenario_digest FROM procedure_plans WHERE digest = 'plan-1'"
            ).fetchone()
            self.assertEqual(json.loads(pinned["document"]), {"version": 1})
            self.assertEqual(pinned["scenario_digest"], "scene-1")
            recovered.close()
        finally:
            folder.cleanup()

    def test_a_command_commits_the_campaign_once_or_not_at_all(self):
        folder = tempfile.TemporaryDirectory()
        path = str(Path(folder.name) / "camp.sqlite")
        store = StateStore(path, enable_mirror=False)
        try:
            campaign = Campaign(
                id="camp", scenario_id="scene", ruleset="blank",
                entities={"ada": Entity("ada", "pc", "Ada", {"light": 1})},
            )
            store.save(campaign)
            published = publish(document([construct(
                "search", "Search",
                [{"op": "set", "name": "found", "type": "number", "value": {"lit": 1}}],
                outputs=[{"name": "found", "type": "number"}],
            )], revision="one-commit"), ruleset_id="blank")
            host = Host(Archive.on(store.conn), published, campaign_id="camp")
            host.pending = {"entity": ("ada", {"light": 0}), "edge": ("ada", "room", "in")}
            host.crash_before_commit = True
            with self.assertRaises(ProcedureError):
                host.command({"command_id": "c1", "kind": "start", "procedure": "search", "seat": "ada"})
            store.close()
            reopened = StateStore(path, enable_mirror=False)
            self.assertIsNone(reopened.conn.execute("SELECT receipt FROM procedure_commands").fetchone())
            self.assertIsNone(reopened.conn.execute("SELECT src FROM edges").fetchone())
            self.assertEqual(
                json.loads(reopened.conn.execute("SELECT data FROM entities WHERE id='ada'").fetchone()["data"])["light"],
                1,
            )
            self.assertIsNone(reopened.conn.execute("SELECT sequence FROM procedure_sessions").fetchone())

            host = Host(Archive.on(reopened.conn), published, campaign_id="camp")
            host.pending = {"entity": ("ada", {"light": 0}), "edge": ("ada", "room", "in")}
            host.crash_after_commit = True
            with self.assertRaises(ProcedureError):
                host.command({"command_id": "c1", "kind": "start", "procedure": "search", "seat": "ada"})
            reopened.close()
            recovered = StateStore(path, enable_mirror=False)
            self.assertEqual(
                recovered.conn.execute("SELECT receipt FROM procedure_commands").fetchone()["receipt"],
                "c1",
            )
            self.assertEqual(
                recovered.conn.execute("SELECT sequence FROM procedure_sessions").fetchone()["sequence"],
                1,
            )
            self.assertEqual(recovered.conn.execute("SELECT relation FROM edges").fetchone()["relation"], "in")
            self.assertEqual(
                json.loads(recovered.conn.execute("SELECT data FROM entities WHERE id='ada'").fetchone()["data"])["light"],
                0,
            )
            again = Host(Archive.on(recovered.conn), published, campaign_id="camp")
            replay = again.command({"command_id": "c1", "kind": "start", "procedure": "search", "seat": "ada"})
            self.assertEqual(replay["receipt"], "c1")
            self.assertEqual(
                recovered.conn.execute("SELECT sequence FROM procedure_sessions").fetchone()["sequence"],
                1,
            )
            again.pending = {"entity": ("ada", {"light": 0}), "edge": ("ada", "hall", "in")}
            second = again.command({"command_id": "c2", "kind": "start", "procedure": "search", "seat": "ada"})
            self.assertEqual(second["receipt"], "c2")
            self.assertEqual(
                recovered.conn.execute("SELECT sequence FROM procedure_sessions").fetchone()["sequence"],
                2,
            )
            self.assertEqual(recovered.conn.execute("SELECT COUNT(*) AS n FROM edges").fetchone()["n"], 2)
            self.assertEqual(recovered.schema_version(), SCHEMA_VERSION)
            recovered.close()
        finally:
            folder.cleanup()


class TestOffer(unittest.TestCase):
    def test_an_offer_refuses_a_client_total_and_a_stale_sequence(self):
        hidden = construct("hidden", "Hidden", [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}])
        look = construct(
            "look", "Look",
            [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
            outputs=[{"name": "n", "type": "number"}],
        )
        host = _host(document([look, hidden], revision="offer"), "camp")
        host.published["plan"]["public"] = ["look"]
        with self.assertRaises(ProcedureError) as forced:
            host.accept_offer({
                "command_id": "c-force", "campaign_id": "camp", "kind": "start",
                "procedure": "look", "force": {"n": [1]},
            }, seat="ada")
        self.assertIn("unknown field", str(forced.exception))
        self.assertNotIn("omen", str(forced.exception))
        started = host.accept_offer({
            "command_id": "c-704", "campaign_id": "camp", "kind": "start",
            "procedure": "look", "seen_sequence": 0, "root_id": "r-27",
        }, seat="ada")
        self.assertEqual(started["outputs"]["n"], 1)
        self.assertEqual(started["receipt"], "c-704")
        with self.assertRaises(ProcedureError) as stale:
            host.accept_offer({
                "command_id": "c-stale", "campaign_id": "camp", "kind": "start",
                "procedure": "look", "seen_sequence": 0,
            }, seat="ada")
        self.assertEqual(str(stale.exception), "revalidate")
        with self.assertRaises(ProcedureError) as private:
            host.accept_offer({
                "command_id": "c-hidden", "campaign_id": "camp", "kind": "start",
                "procedure": "hidden",
            }, seat="ada")
        self.assertEqual(str(private.exception), "not a public entry")
        proposed = host.accept_offer({
            "command_id": "c-propose", "campaign_id": "camp", "kind": "propose",
            "decision_id": "d-19", "selections": ["omen-9"], "prompt_epoch": 3,
        }, seat="ada")
        self.assertEqual(proposed["status"], "proposed")
        with self.assertRaises(ProcedureError) as denied:
            host.accept_offer({
                "command_id": "c-other", "campaign_id": "camp", "kind": "confirm",
                "decision_id": "d-19", "selections": ["omen-9"],
            }, seat="bo")
        self.assertEqual(str(denied.exception), "denied")
        self.assertNotIn("omen-9", str(denied.exception))
        confirmed = host.accept_offer({
            "command_id": "c-confirm", "campaign_id": "camp", "kind": "confirm",
            "decision_id": "d-19", "selections": ["omen-9"],
        }, seat="ada")
        self.assertEqual(confirmed["status"], "confirmed")
        self.assertEqual(
            host.accept_offer({
                "command_id": "c-confirm", "campaign_id": "camp", "kind": "confirm",
                "decision_id": "d-19", "selections": ["omen-9"],
            }, seat="ada")["receipt"],
            "c-confirm",
        )
        first = run(document([look], revision="offer"), "look")
        replay({
            "document": document([look], revision="offer"),
            "procedure": "look",
            "expect": {"post": {"status": first["status"], "outputs": first["outputs"]}},
        })
        with self.assertRaises(ProcedureError) as divergent:
            replay({
                "document": document([look], revision="offer"),
                "procedure": "look",
                "expect": {"post": {"status": "completed", "outputs": {"n": 9}}},
            })
        self.assertEqual(str(divergent.exception), "divergent")


class TestProjection(unittest.TestCase):
    def test_an_owner_event_is_not_in_the_other_players_view(self):
        result = {
            "status": "completed",
            "outputs": {"margin": 1, "bid_a": 3},
            "events": [
                {"id": "public", "for": "table"},
                {"id": "secret", "for": "table", "visibility": "owner", "owner": "ada"},
            ],
            "session": {"frames": [{
                "locals_meta": {
                    "bid_a": {"visibility": "owner", "owner": "ada", "value": 3},
                },
                "outputs": {},
            }]},
        }
        bo = view(result, "bo")
        ada = view(result, "ada")
        self.assertEqual([event["id"] for event in bo["events"]], ["public"])
        self.assertEqual([event["id"] for event in ada["events"]], ["public", "secret"])
        self.assertNotIn("bid_a", bo["outputs"])
        self.assertEqual(ada["values"]["bid_a"], 3)
        self.assertEqual(json.dumps(bo), json.dumps(view({
            **result,
            "outputs": {"margin": 1, "bid_a": 9},
            "session": {"frames": [{
                "locals_meta": {"bid_a": {"visibility": "owner", "owner": "ada", "value": 9}},
                "outputs": {},
            }]},
        }, "bo")))


class TestSessionSeat(unittest.TestCase):
    def _host(self):
        look = construct(
            "look", "Look",
            [
                {"op": "set", "name": "seen", "type": "number", "value": {"lit": 1}, "visibility": "public"},
                {"op": "set", "name": "note", "type": "number", "value": {"lit": 4}, "visibility": "owner"},
                {"op": "set", "name": "secret", "type": "number", "value": {"lit": 9}, "visibility": "gm"},
            ],
            outputs=[
                {"name": "seen", "type": "number"},
                {"name": "note", "type": "number"},
                {"name": "secret", "type": "number"},
            ],
        )
        return _host(document([look], revision="seat"), "camp")

    def test_a_player_cannot_claim_the_gm_seat_and_seats_see_their_own_view(self):
        from dmcore.serve import _request_ctx, procedure_command, procedure_projection

        host = self._host()
        _request_ctx.seat = "ada"
        _request_ctx.gm = False
        with self.assertRaises(ProcedureError) as refused:
            procedure_command(host, {
                "command_id": "c-spoof", "kind": "start", "procedure": "look", "seat": "gm",
            })
        self.assertNotIn("9", str(refused.exception))
        self.assertEqual(host.archive.counts()["commands"], 0)

        ada = procedure_command(host, {"command_id": "c-ada", "kind": "start", "procedure": "look"})
        self.assertEqual(ada["outputs"].get("seen"), 1)
        self.assertEqual(ada["outputs"].get("note"), 4)
        self.assertNotIn("secret", ada["outputs"])
        self.assertNotIn(9, ada["outputs"].values())

        _request_ctx.seat = "bo"
        bo = procedure_projection(host)
        self.assertEqual(bo["outputs"].get("seen"), 1)
        self.assertNotIn("note", bo["outputs"])
        self.assertNotIn("secret", bo["outputs"])
        self.assertNotIn(9, bo["outputs"].values())

        _request_ctx.seat = "ada"
        _request_ctx.gm = True
        granted = procedure_projection(host)
        self.assertEqual(host.archive.session("camp")["sequence"], 1)
        self.assertEqual(granted["outputs"].get("secret"), 9)
        self.assertEqual(granted["outputs"].get("note"), 4)


def _draw():
    return document([construct(
        "draw", "Draw",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "face", "type": "number", "value": {"read": "die", "reading": "sum"}},
        ],
        outputs=[{"name": "face", "type": "number"}],
        cost=[{"resource": "light", "amount": 1}],
    )], revision="draw", resources=[
        {"id": "light", "min": 0, "max": 6, "initial": 1, "owner": "personal"},
    ])


class TestLiveRandom(unittest.TestCase):
    def _live(self, seed: int, campaign_id: str = "camp"):
        folder = tempfile.TemporaryDirectory()
        path = str(Path(folder.name) / "camp.sqlite")
        store = StateStore(path, enable_mirror=False)
        campaign = Campaign(
            id=campaign_id, scenario_id="scene", ruleset="blank", seed=seed,
            entities={"ada": Entity("ada", "pc", "Ada", {"light": 1})},
        )
        store.save(campaign)
        published = publish(_draw(), ruleset_id="blank")
        host = Host(Archive.on(store.conn), published, campaign_id=campaign_id)
        return folder, store, host

    def test_a_live_command_cannot_supply_a_seed_or_a_forced_face(self):
        folder, store, host = self._live(11)
        try:
            with self.assertRaises(ProcedureError) as refused:
                host.command({
                    "command_id": "c-rig", "kind": "start", "procedure": "draw", "seat": "ada",
                    "seed": 99, "force": {"die": [6]},
                })
            self.assertNotIn("6", str(refused.exception))
            self.assertIsNone(store.conn.execute("SELECT sequence FROM procedure_sessions").fetchone())
            self.assertIsNone(store.conn.execute("SELECT receipt FROM procedure_commands").fetchone())
            self.assertEqual(
                json.loads(store.conn.execute("SELECT data FROM entities WHERE id='ada'").fetchone()["data"])["light"],
                1,
            )

            drawn = host.command({
                "command_id": "c-draw", "kind": "start", "procedure": "draw", "seat": "ada",
                "root_id": "client-root",
            })
            self.assertIn(drawn["outputs"]["face"], range(1, 7))
            state = host.archive.session("camp")["session"]["seed_state"]
            self.assertEqual(host.archive.session("camp")["session"]["root_id"], "root-1")
        finally:
            store.close()
            folder.cleanup()

        again_folder, again_store, again = self._live(11, "again")
        other_folder, other_store, other = self._live(12, "other")
        try:
            again.command({"command_id": "c-draw", "kind": "start", "procedure": "draw", "seat": "ada"})
            other.command({"command_id": "c-draw", "kind": "start", "procedure": "draw", "seat": "ada"})
            self.assertEqual(again.archive.session("again")["session"]["seed_state"], state)
            self.assertNotEqual(other.archive.session("other")["session"]["seed_state"], state)
        finally:
            again_store.close()
            other_store.close()
            again_folder.cleanup()
            other_folder.cleanup()

    def test_a_sandbox_force_is_marked_on_the_replay_tape(self):
        host = _host(_draw(), "try")
        done = host.command({
            "command_id": "c-try", "kind": "start", "procedure": "draw", "seat": "ada",
            "force": {"die": [4]},
        })
        self.assertEqual(done["outputs"]["face"], 4)
        tape = host.archive.session("try")["session"]["tape"]
        self.assertEqual(tape, [{"name": "die", "faces": [4], "forced": True}])
        reopened = Host(host.archive, host.published, campaign_id="try")
        self.assertEqual(reopened.archive.session("try")["session"]["tape"], tape)


def _ask():
    return document([construct(
        "ask", "Ask",
        [
            {"op": "choice", "as": "pick", "prompt": "Which", "options": [
                {"id": "yes", "label": "Yes", "value": True},
                {"id": "no", "label": "No", "value": False},
            ]},
            {"op": "branch", "when": {"ref": "pick"}, "then": [
                {"op": "adjust", "resource": "light", "amount": {"lit": -1}},
            ]},
        ],
    )], revision="ask", resources=[
        {"id": "light", "min": 0, "max": 3, "initial": 1, "owner": "personal"},
    ])


class TestAnswer(unittest.TestCase):
    def test_pass_requires_the_current_optional_prompt_and_its_recipient(self):
        host = _host(_attack())
        host.accept_offer({
            "command_id": "open", "kind": "start", "procedure": "attack",
        }, seat="ada")
        original = host.archive.session("camp")
        pause = original["session"]["pause"]
        offer = {"command_id": "skip", "kind": "pass",
                 "prompt_epoch": pause["prompt_epoch"], "decision_id": pause["decision_id"]}
        for seat, override in [
            ("bo", {}), ("ada", {"prompt_epoch": 0}), ("ada", {"decision_id": "other"}),
            ("ada", {"selections": ["riposte"]}), ("ada", {"prompt_epoch": True}),
        ]:
            with self.subTest(seat=seat, override=override):
                with self.assertRaises(ProcedureError):
                    host.accept_offer({**offer, **override}, seat=seat)
                self.assertEqual(original, host.archive.session("camp"))
        result = host.accept_offer(offer, seat="ada")
        self.assertEqual(result["status"], "completed")
        self.assertEqual(result, host.accept_offer(offer, seat="ada"))
        with self.assertRaises(ProcedureError):
            host.accept_offer({**offer, "decision_id": "different"}, seat="ada")

    def test_required_wait_cannot_be_passed(self):
        doc = _attack()
        attack = next(row for row in doc["procedures"] if row["id"] == "attack")
        attack["steps"][1]["optional"] = False
        host = _host(doc)
        host.accept_offer({"command_id": "open", "kind": "start", "procedure": "attack"}, seat="ada")
        pause = host.archive.session("camp")["session"]["pause"]
        with self.assertRaises(ProcedureError):
            host.accept_offer({"command_id": "skip", "kind": "pass",
                               "decision_id": pause["decision_id"],
                               "prompt_epoch": pause["prompt_epoch"]}, seat="ada")


    def test_an_answer_belongs_to_one_seat_one_epoch_and_one_offered_option(self):
        host = _host(_ask(), "ask")
        opened = host.accept_offer({
            "command_id": "c-open", "kind": "start", "procedure": "ask",
        }, seat="ada")
        self.assertTrue(str(opened["status"]).startswith("waiting"))
        pause = host.archive.session("ask")["session"]["pause"]
        decision = pause["decision_id"]
        epoch = pause["prompt_epoch"]
        self.assertEqual(pause["recipient"], "ada")
        self.assertEqual(pause["handles"], ["yes", "no"])

        def light():
            return host.archive.session("ask")["session"]["values"]['["ada", "light"]']

        self.assertEqual(light(), 1)
        with self.assertRaises(ProcedureError) as wrong_seat:
            host.accept_offer({
                "command_id": "c-bo", "kind": "answer", "decision_id": decision,
                "prompt_epoch": epoch, "selections": ["yes"],
            }, seat="bo")
        self.assertNotIn("CHOICE_STALE", str(wrong_seat.exception))
        self.assertEqual(light(), 1)
        self.assertEqual(host.archive.session("ask")["sequence"], 1)

        with self.assertRaises(ProcedureError) as stale:
            host.accept_offer({
                "command_id": "c-stale", "kind": "answer", "decision_id": decision,
                "prompt_epoch": epoch - 1, "selections": ["yes"],
            }, seat="ada")
        self.assertIn("CHOICE_STALE", str(stale.exception))
        self.assertEqual(light(), 1)
        self.assertEqual(host.archive.session("ask")["sequence"], 1)

        with self.assertRaises(ProcedureError):
            host.accept_offer({
                "command_id": "c-other", "kind": "answer", "decision_id": decision,
                "prompt_epoch": epoch, "selections": ["maybe"],
            }, seat="ada")
        self.assertEqual(light(), 1)
        self.assertEqual(host.archive.session("ask")["sequence"], 1)

        done = host.accept_offer({
            "command_id": "c-yes", "kind": "answer", "decision_id": decision,
            "prompt_epoch": epoch, "selections": ["yes"],
        }, seat="ada")
        self.assertEqual(done["receipt"], "c-yes")
        self.assertEqual(light(), 0)
        self.assertEqual(host.archive.session("ask")["sequence"], 2)
        repeated = host.accept_offer({
            "command_id": "c-yes", "kind": "answer", "decision_id": decision,
            "prompt_epoch": epoch, "selections": ["yes"],
        }, seat="ada")
        self.assertEqual(repeated["receipt"], done["receipt"])
        self.assertEqual(host.archive.session("ask")["sequence"], 2)


if __name__ == "__main__":
    unittest.main()
