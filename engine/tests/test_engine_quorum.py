"""Quorum engine: pure protocol helpers + live moves + minimal fixture."""
from __future__ import annotations

import os
import unittest

from dmcore import engines
from dmcore.engine import Engine, EngineError
from dmcore.scenario import load_scenario
from dmcore.serve import describe_result
from dmcore.session import execute_action
from dmcore.systems import profile_for
from tests._util import FakeRoller

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "python_games", "scenarios", "fixtures", "quorum_minimal.yaml")


class TestQuorumPure(unittest.TestCase):
    def test_digest_stable(self):
        frame = [
            {"id": "w1", "text": "Handshake", "cites": ["a", "b"], "gap": False},
        ]
        a = engines.quorum.frame_digest(frame)
        b = engines.quorum.frame_digest([
            {"id": "w1", "text": "Handshake", "cites": ["b", "a"], "gap": False},
        ])
        self.assertEqual(a, b)
        c = engines.quorum.frame_digest([
            {"id": "w1", "text": "Handshake!", "cites": ["a", "b"], "gap": False},
        ])
        self.assertNotEqual(a, c)

    def test_warrant_grounded(self):
        self.assertTrue(engines.quorum.warrant_grounded({"cites": ["x"], "gap": False}))
        self.assertTrue(engines.quorum.warrant_grounded({"cites": [], "gap": True}))
        self.assertFalse(engines.quorum.warrant_grounded({"cites": [], "gap": False}))

    def test_retrieve_roll(self):
        fail = engines.quorum.retrieve(2, 4, bonus=0)
        self.assertFalse(fail.success)
        ok = engines.quorum.retrieve(4, 4, bonus=0)
        self.assertTrue(ok.success)
        style = engines.quorum.retrieve(6, 3, bonus=0)
        self.assertEqual(style.level, "style")
        scout = engines.quorum.retrieve(2, 4, bonus=2)
        self.assertTrue(scout.success)

    def test_default_protocol_order_and_attention(self):
        q = engines.quorum
        self.assertEqual(q.validate_protocol(q.default_protocol()), q.DEFAULT_PROTOCOL)
        expected = ("cite", "challenge", "revise", "propose", "retrieve", "seal", "pass")
        moves = [{"type": "unknown"}, *({"type": move} for move in reversed(expected))]
        self.assertEqual(tuple(row["type"] for row in q.sort_moves(moves)), (*expected, "unknown"))
        for move, cost in zip(expected, (0, 1, 0, 1, 1, 0, 0)):
            self.assertEqual(q.attention_cost("scout", move), cost)
        self.assertEqual(q.attention_cost("critic", "challenge"), 0)
        self.assertEqual(q.attention_cost("critic", "challenge", used_free_challenge=True), 1)
        self.assertEqual(q.attention_cost("composer", "propose", used_free_propose=False), 0)
        self.assertEqual(q.attention_cost("composer", "propose"), 1)

    def test_variant_move_order_costs_and_discount(self):
        q = engines.quorum
        spec = q.default_protocol()
        spec["moves"].insert(0, spec["moves"].pop())
        propose = next(move for move in spec["moves"] if move["id"] == "propose")
        propose["cost"]["Attention"] = 3
        propose["discounts"] = {"scout": 2}
        protocol = q.validate_protocol(spec)
        propose["cost"]["Attention"] = 9  # compiled config is independent of the source

        moves = [{"type": "CITE"}, {"type": "pass", "actor": "a"}, {"type": "pass", "actor": "b"}]
        self.assertEqual(q.sort_moves(moves, protocol=protocol), [moves[1], moves[2], moves[0]])
        self.assertEqual(q.attention_cost("scout", "propose", used_free_propose=False,
                                          protocol=protocol), 1)
        self.assertEqual(q.attention_cost("scout", "propose", used_free_propose=True,
                                          protocol=protocol), 3)
        self.assertEqual(q.attention_cost("composer", "propose", used_free_propose=False,
                                          protocol=protocol), 3)
        self.assertEqual(q.attention_cost("composer", "propose", used_free_propose=False), 0)

    def test_protocol_accepts_renamed_moves_when_each_binds_an_operation(self):
        q = engines.quorum
        spec = q.default_protocol()
        ops = {
            "cite": "add_cites", "challenge": "open_challenge", "revise": "amend_warrant",
            "propose": "insert_warrant", "retrieve": "reveal_fact", "seal": "seal_frame",
            "pass": "wait",
        }
        for row in spec["moves"]:
            row["op"] = ops[row["id"]]
        next(row for row in spec["moves"] if row["id"] == "propose")["id"] = "lodge"
        compiled = q.validate_protocol(spec)
        self.assertEqual({name for name, _ in compiled.moves}, {
            "cite", "challenge", "revise", "lodge", "retrieve", "seal", "pass",
        })
        bare = q.default_protocol()
        bare["moves"][3]["id"] = "lodge"
        with self.assertRaisesRegex(ValueError, r"moves\[3\]\.id"):
            q.validate_protocol(bare)

    def test_a_new_protocol_names_each_operation_and_accepts_renamed_ids(self):
        from dmcore import kernels

        starter = kernels.protocol_starter()["protocol"]
        self.assertTrue(all(row.get("op") for row in starter["moves"]))
        next(row for row in starter["moves"] if row["id"] == "propose")["id"] = "lodge"
        compiled = engines.quorum.validate_protocol(starter)
        self.assertIn("lodge", {name for name, _ in compiled.moves})
        self.assertNotIn("propose", {name for name, _ in compiled.moves})

    def test_protocol_rejects_bad_schema_and_unsupported_rules(self):
        q = engines.quorum
        cases = [
            (lambda spec: spec.update(id="quorum_v2"), r"protocol\.id"),
            (lambda spec: spec["moves"][0].update(id="intrude"), r"moves\[0\]\.id"),
            (lambda spec: spec["moves"][0].update(id="pass"), r"known, unique"),
            (lambda spec: spec["moves"].pop(), r"moves is missing"),
            (lambda spec: spec["moves"][0]["cost"].update(Attention=True), r"cost\.Attention"),
            (lambda spec: spec["moves"][0].update(discounts={"critic": 0}), r"\.discounts"),
            (lambda spec: spec["moves"][1]["discounts"].update(observer=1), r"\.discounts"),
            (lambda spec: spec["moves"][1]["discounts"].update(critic=2), r"exceed the move cost"),
            (lambda spec: spec["win"].update(min_seals=0), r"win\.min_seals"),
            (lambda spec: spec["win"].update(max_open_challenges=-1), r"win\.max_open_challenges"),
            (lambda spec: spec["lose"].update(drift_gte=0), r"lose\.drift_gte"),
            (lambda spec: spec["lose"].update(ticks_lte=-1), r"lose\.ticks_lte"),
        ]
        for edit, message in cases:
            with self.subTest(message=message):
                spec = q.default_protocol()
                edit(spec)
                with self.assertRaisesRegex(ValueError, message):
                    q.validate_protocol(spec)

    def test_win_and_lose(self):
        party = ["a", "b"]
        state = engines.quorum.empty_state(ticks=3, max_drift=3)
        state["frame"] = [{"id": "w", "text": "ok", "cites": ["seed"], "gap": False}]
        dig = engines.quorum.frame_digest(state["frame"])
        state["seals"] = {"a": dig, "b": dig}
        self.assertTrue(engines.quorum.win_predicate(state, party))

        state["challenges"] = [{"warrant": "w"}]
        self.assertTrue(engines.quorum.win_predicate(state, party))
        state["drift"] = 3
        state["ticks"] = 0
        self.assertFalse(engines.quorum.win_predicate(state, party))
        self.assertEqual(engines.quorum.lose_reason(state), "drift")
        state["drift"] = 0
        self.assertEqual(engines.quorum.lose_reason(state), "ticks")

    def test_variant_win_and_lose_thresholds(self):
        q = engines.quorum
        spec = q.default_protocol()
        spec["win"] = {"min_seals": 1, "max_open_challenges": 0}
        spec["lose"] = {"ticks_lte": 1, "drift_gte": 5}
        protocol = q.validate_protocol(spec)
        party = ["a", "b"]
        state = q.empty_state(ticks=2, protocol=protocol)
        self.assertEqual(state["max_drift"], 5)
        self.assertEqual(q.empty_state(max_drift=2, protocol=protocol)["max_drift"], 2)

        state["frame"] = [{"id": "w", "text": "ok", "gap": True}]
        digest = q.frame_digest(state["frame"])
        state["seals"] = {"a": "stale", "outsider": digest}
        self.assertFalse(q.win_predicate(state, party, protocol=protocol))
        state["seals"]["a"] = digest
        self.assertTrue(q.win_predicate(state, party, protocol=protocol))
        self.assertFalse(q.win_predicate(state, party))  # default still requires all seats
        state["challenges"] = [{"warrant": "w"}]
        self.assertFalse(q.win_predicate(state, party, protocol=protocol))
        state["challenges"] = []

        state["ticks"] = 1
        self.assertFalse(q.win_predicate(state, party, protocol=protocol))
        self.assertEqual(q.lose_reason(state, protocol=protocol), "ticks")
        state["ticks"] = 2
        state["drift"] = 5
        self.assertFalse(q.win_predicate(state, party, protocol=protocol))
        self.assertEqual(q.lose_reason(state, protocol=protocol), "drift")

    def test_describe_result_is_human(self):
        line = describe_result({
            "ok": True, "kind": "quorum_move", "move": "propose",
            "actor": "composer", "role": "composer",
            "warrant": {"text": "Handshake", "cites": ["seed-carrier"], "gap": False},
        })
        self.assertIn("proposes", line)
        self.assertNotIn("{", line)
        lodged = describe_result({
            "ok": True, "kind": "quorum_move", "move": "lodge", "op": "insert_warrant",
            "actor": "pc", "actor_name": "Relay One", "role": "composer",
            "warrant": {"text": "Carrier holds at 19.2 kHz", "cites": ["seed-carrier"], "gap": False},
        })
        self.assertIn("Relay One", lodged)
        self.assertIn("Carrier holds at 19.2 kHz", lodged)
        self.assertIn("seed-carrier", lodged)
        self.assertIn("(Composer)", lodged)
        self.assertNotIn("(composer)", lodged)
        self.assertNotIn("pc (composer)", lodged)
        self.assertNotIn("plays lodge", lodged)
        self.assertNotIn("{", lodged)
        sealed = describe_result({
            "ok": True, "kind": "quorum_move", "move": "seal",
            "actor": "scout", "role": "scout", "digest": "abc123",
            "seals": {"composer": "abc123", "scout": "abc123"},
            "locked": True,
        })
        self.assertIn("Frame locked", sealed)
        self.assertNotIn("{", sealed)


class TestQuorumLive(unittest.TestCase):
    def setUp(self):
        self.scenario = load_scenario(FIXTURE)
        issues = [i for i in self.scenario.validate() if not i.startswith("warning")]
        self.assertEqual(issues, [])
        self.campaign = self.scenario.build_campaign("quorum-test")
        self.engine = Engine(self.campaign, roller=FakeRoller([6]))

    def test_profile_and_meta(self):
        p = profile_for("quorum")
        self.assertEqual(p["family"], "quorum")
        self.assertEqual(p["sheet"], "quorum")
        self.assertTrue(self.engine.quorum_snapshot().get("ticks", 0) > 0)
        self.assertEqual(self.campaign.entities["pc"].data.get("role"), "composer")

    def test_propose_cite_seal_win(self):
        # Solo PC: each move closes the Pulse.
        eng = self.engine
        r = eng.quorum_move(
            "pc", "propose",
            text="Carrier handshake holds",
            cites=["seed-carrier"],
        )
        self.assertEqual(r["move"], "propose")
        snap = eng.quorum_snapshot()
        self.assertEqual(len(snap["frame"]), 1)
        digest = snap["digest"]

        # Pulse closed after propose — need Seal on a fresh Pulse.
        eng.campaign.entities["__quorum__"].data["ticks"] = 1
        r2 = eng.quorum_move("pc", "seal")
        self.assertEqual(r2["move"], "seal")
        self.assertTrue(r2.get("locked") or eng.quorum_snapshot().get("locked"))
        self.assertEqual(eng.campaign.status, "won")
        self.assertEqual(
            (eng.campaign.objectives.get("Lock the Beacon Frame") or {}).get("status"),
            "complete",
        )
        self.assertEqual(r2.get("digest") or eng.quorum_snapshot()["digest"], digest)
        self.assertEqual(r2["ticks"], 1)  # Final-pulse win precedes the tick spend.

    def test_challenge_then_strike(self):
        scenario = load_scenario(FIXTURE)
        eng = Engine(scenario.build_campaign("q-chal"), roller=FakeRoller([6]))
        eng.quorum_move("pc", "propose", text="Weak claim", cites=["seed-carrier"])
        wid = eng.quorum_snapshot()["frame"][0]["id"]
        eng.quorum_move("pc", "challenge", warrant=wid)
        # Challenge is due next Pulse; the Pulse that opened after challenge
        # must close unanswered to strike.
        out = eng.quorum_move("pc", "pass")
        self.assertIn(wid, out.get("struck") or [])
        self.assertEqual(eng.quorum_snapshot()["frame"], [])

    def test_retrieve_with_fake_roller(self):
        eng = self.engine
        before = len(eng.quorum_snapshot()["ledger"])
        r = eng.quorum_move("pc", "retrieve")
        self.assertTrue(r.get("check", {}).get("success"))
        self.assertEqual(len(eng.quorum_snapshot()["ledger"]), before + 1)

    def test_session_action(self):
        out = execute_action(
            {"type": "propose", "actor": "pc", "text": "Ok", "cites": ["seed-carrier"]},
            self.engine,
        )
        self.assertTrue(out.get("ok"))
        self.assertEqual(out.get("move"), "propose")

    def test_double_act_rejected(self):
        # Multi-PC so Pulse does not close after one move.
        from dmcore.state import Entity
        camp = self.scenario.build_campaign("q-multi")
        camp.entities["critic"] = Entity(
            id="critic", kind="pc", name="Critic",
            data={
                "role": "critic", "attention": 3, "refresh_attention": 3,
                "hp": 1, "max_hp": 1, "inventory": [], "conditions": [],
                "quorum_free_challenge": False, "quorum_free_propose_used": False,
            },
        )
        eng = Engine(camp, roller=FakeRoller([6]))
        eng.quorum_move("pc", "propose", text="A", cites=["seed-carrier"])
        with self.assertRaises(EngineError):
            eng.quorum_move("pc", "pass")


if __name__ == "__main__":
    unittest.main()
