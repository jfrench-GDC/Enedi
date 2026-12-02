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
FIXTURE = os.path.join(HERE, "..", "scenarios", "fixtures", "quorum_minimal.yaml")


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

    def test_win_and_lose(self):
        party = ["a", "b"]
        state = engines.quorum.empty_state(ticks=3, max_drift=3)
        state["frame"] = [{"id": "w", "text": "ok", "cites": ["seed"], "gap": False}]
        dig = engines.quorum.frame_digest(state["frame"])
        state["seals"] = {"a": dig, "b": dig}
        self.assertTrue(engines.quorum.win_predicate(state, party))

        state["drift"] = 3
        self.assertEqual(engines.quorum.lose_reason(state), "drift")
        state["drift"] = 0
        state["ticks"] = 0
        self.assertEqual(engines.quorum.lose_reason(state), "ticks")

    def test_describe_result_is_human(self):
        line = describe_result({
            "ok": True, "kind": "quorum_move", "move": "propose",
            "actor": "composer", "role": "composer",
            "warrant": {"text": "Handshake", "cites": ["seed-carrier"], "gap": False},
        })
        self.assertIn("proposes", line)
        self.assertNotIn("{", line)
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
        r2 = eng.quorum_move("pc", "seal")
        self.assertEqual(r2["move"], "seal")
        self.assertTrue(r2.get("locked") or eng.quorum_snapshot().get("locked"))
        self.assertEqual(eng.campaign.status, "won")
        self.assertEqual(
            (eng.campaign.objectives.get("Lock the Beacon Frame") or {}).get("status"),
            "complete",
        )
        self.assertEqual(r2.get("digest") or eng.quorum_snapshot()["digest"], digest)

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
