"""Theater envelope adapters + /api/act check paths for Wave 1 families."""
from __future__ import annotations

import unittest
from pathlib import Path

from dmcore.engine import Engine
from dmcore.dice import Roller
from dmcore.scenario import load_scenario
from dmcore.provider import Provider, ProviderResponse
from dmcore.serve import App, describe_result, _request_ctx
from dmcore.state import StateStore
from dmcore.theater import (
    as_gate_alias,
    from_check,
    from_enemy_attack,
    from_incoming,
    from_reaction,
    from_quorum_move,
    from_strike,
    from_use_ability,
    theater_from_result,
)


ROOT = Path(__file__).resolve().parents[1]
SCENARIOS = ROOT / "tests" / "python_games" / "scenarios"


class FakeProvider(Provider):
    name = "fake"

    def chat(self, messages, *, system=None, **kwargs):
        return ProviderResponse(text="")


def _app(scenario_path: Path, seed: int = 1, seat: str | None = None) -> App:
    scenario = load_scenario(str(scenario_path))
    campaign = scenario.build_campaign(f"test-{scenario.id}", seed=seed)
    store = StateStore(":memory:")
    store.create_campaign(campaign)
    engine = Engine(campaign, store=store, roller=Roller(seed=seed))
    app = App(scenario, engine, store, FakeProvider(), token="t",
              base_campaign=f"test-{scenario.id}", seed=seed)
    if seat:
        _request_ctx.seat = seat
        _request_ctx.gm = False
    else:
        _request_ctx.seat = None
        _request_ctx.gm = False
    return app


class TheaterAdapterTests(unittest.TestCase):
    def test_d20_from_ember_check(self):
        result = {
            "kind": "check",
            "ability": "WIS",
            "dc": 15,
            "result": {
                "success": True, "natural": 14, "modifier": 3, "total": 17,
                "dc": 15, "margin": 2, "family": "ember",
            },
        }
        env = from_check(result, family="ember")
        self.assertEqual(env["mode"], "d20")
        self.assertEqual(env["natural"], 14)
        self.assertEqual(env["total"], 17)
        self.assertEqual(env["outcome"], "success")
        self.assertEqual(as_gate_alias(env)["d20"], 14)

    def test_percentile_from_brp_check(self):
        result = {
            "kind": "check",
            "ability": "Spot Hidden",
            "result": {
                "success": True, "level": "hard", "roll": 22, "value": 60,
                "difficulty": "regular", "dc": 60, "natural": 22,
                "tens": [2], "units": 2, "family": "brp",
            },
        }
        env = from_check(result, family="brp")
        self.assertEqual(env["mode"], "percentile")
        self.assertEqual(env["outcome"], "hard")
        self.assertIn("hard", env["grades"])

    def test_fudge_from_fate_check(self):
        result = {
            "kind": "check",
            "ability": "Investigate",
            "result": {
                "success": True, "level": "success", "natural": 1, "total": 4,
                "modifier": 3, "difficulty": 0, "margin": 4,
                "dice": [1, 0, -1, 1], "shifts": 4, "skill": 3, "invokes": 0,
                "family": "fate",
            },
        }
        env = from_check(result, family="fate")
        self.assertEqual(env["mode"], "fudge")
        self.assertEqual(env["dice"], [1, 0, -1, 1])
        self.assertEqual(env["outcome"], "success")

    def test_protocol_from_quorum_pass(self):
        env = from_quorum_move({
            "kind": "quorum_move", "move": "pass", "actor": "pc",
            "attention_spent": 0, "digest": "abc",
        })
        self.assertEqual(env["mode"], "protocol")
        self.assertEqual(env["action"], "Pass")
        lodged = from_quorum_move({
            "kind": "quorum_move", "move": "lodge", "op": "insert_warrant",
            "actor": "pc", "actor_name": "Relay One",
            "warrant": {"text": "Carrier holds at 19.2 kHz", "cites": ["seed-carrier"]},
            "digest": "abc",
        })
        self.assertIn("Carrier holds at 19.2 kHz", lodged["bands"]["success"])
        self.assertNotIn("lodge resolves", lodged["bands"]["success"])

    def test_retrieve_d6_from_quorum(self):
        env = from_quorum_move({
            "kind": "quorum_move", "move": "retrieve", "actor": "pc",
            "opacity": 4,
            "check": {
                "success": True, "natural": 5, "total": 5, "difficulty": 4,
                "level": "success", "margin": 1,
            },
            "fact": {"id": "f1", "text": "A beacon ping"},
        })
        self.assertEqual(env["mode"], "d6")
        self.assertEqual(env["natural"], 5)
        self.assertIn("beacon", (env.get("note") or "").lower())

    def test_strike_and_incoming_and_resolve(self):
        strike = from_strike({
            "kind": "strike", "d20": 14, "ac": 12, "hit": True, "damage": 1,
        }, family="dicebound")
        self.assertEqual(strike["mode"], "d20")
        self.assertEqual(strike["natural"], 14)
        self.assertEqual(strike["outcome"], "success")

        pending = {
            "attacker_name": "Red Townsman", "d20": 9, "to_hit": 0,
            "total": 9, "ac": 10, "effective_ac": 10, "would_hit": False,
        }
        incoming = from_incoming(pending, family="dicebound")
        self.assertTrue(incoming["incoming"])
        self.assertTrue(incoming["enemy"])
        self.assertEqual(incoming["d20"], 9)
        self.assertEqual(incoming["outcome"], "fail")

        offered = {
            "attacker_name": "Red Townsman", "d20": 13, "to_hit": 0,
            "total": 13, "ac": 10, "effective_ac": 10, "would_hit": True,
            "reactions": [
                {"id": "block", "name": "Block", "cost": {"Brawn": 1}, "defence": 2},
                {"id": "dodge", "name": "Dodge", "cost": {"Finesse": 1}, "defence": 2},
                {"id": "cover", "name": "Cover", "cost": {"Vision": 1}, "defence": 2},
            ],
        }
        hit = from_incoming(offered, family="dicebound", pool={"Finesse": 1})
        band = hit["bands"]["success"]
        self.assertIn("Dodge · Finesse 1", band)
        self.assertNotIn("Block", band)
        self.assertNotIn("Cover", band)
        self.assertIn("take the blow", band)

        blocked = from_reaction({
            "kind": "react",
            "reaction": "block",
            "counter": {
                "name": "Block", "d20": 16, "total": 18, "dc": 13,
                "success": True, "slipped": True, "proficiency": 2,
                "die": "player", "die_label": "Action Die",
                "note": "Block holds. You slip the blow.",
            },
        }, family="dicebound")
        self.assertEqual(blocked["die"], "player")
        self.assertEqual(blocked["outcome"], "success")
        self.assertNotIn("enemy", blocked)
        self.assertNotIn("incoming", blocked)
        self.assertIn("slip the blow", blocked["bands"]["success"])

        resolved = from_enemy_attack({
            "kind": "enemy_attack", "attacker_name": "Red Townsman",
            "d20": 9, "to_hit": 0, "ac": 10, "effective_ac": 12,
            "hit": False, "damage": 0,
        }, family="dicebound")
        self.assertEqual(resolved["outcome"], "fail")
        self.assertTrue(resolved["enemy"])
        self.assertFalse(resolved["tumble"])
        self.assertEqual(theater_from_result({
            "kind": "enemy_attack", "d20": 9, "hit": False, "effective_ac": 12,
        }, family="dicebound")["d20"], 9)

    def test_gated_use_ability_keeps_gate_d20(self):
        env = from_use_ability({
            "kind": "use_ability", "ability": "hard_stab", "damage": 4,
            "gate": {"d20": 17, "total": 18, "outcome": "success",
                     "effective_dc": 14, "ability": "Finesse", "action": "hard_stab"},
        }, family="dicebound")
        self.assertEqual(env["d20"], 17)
        self.assertIn("4 damage", env.get("note") or "")

    def test_hits_from_storyteller_check(self):
        result = {
            "kind": "check",
            "ability": "Strength",
            "result": {
                "success": True, "natural": 10, "total": 2, "modifier": 3,
                "difficulty": 6, "level": "marginal", "margin": 2, "dc": 6,
                "dice": [6, 10, 4], "successes": 2, "raw_successes": 2,
                "ones": 0, "again": None, "exploded": [], "extra_successes": 0,
                "family": "storyteller",
            },
        }
        env = from_check(result, family="storyteller")
        self.assertEqual(env["mode"], "hits")
        self.assertEqual(env["sides"], 10)
        self.assertEqual(env["dice"], [6, 10, 4])
        self.assertEqual(env["successes"], 2)
        self.assertEqual(env["total"], 2)
        self.assertEqual(env["target"], 6)
        self.assertEqual(env["outcome"], "marginal")
        self.assertNotIn("d20", env)
        self.assertIsNone(env.get("proficiency"))
        alias = as_gate_alias(env)
        self.assertEqual(alias["mode"], "hits")
        self.assertEqual(alias["dice"], [6, 10, 4])

    def test_hits_from_pool_check(self):
        result = {
            "kind": "check",
            "ability": "Strength+Force",
            "result": {
                "success": True, "natural": 6, "total": 2, "modifier": 0,
                "difficulty": 6, "level": "success", "margin": 1, "dc": 6,
                "dice": [6, 2, 6, 1], "hits": [6, 6], "need": 1,
                "read": "count", "sides": 6, "family": "pool",
            },
        }
        env = from_check(result, family="pool")
        self.assertEqual(env["mode"], "hits")
        self.assertEqual(env["sides"], 6)
        self.assertEqual(env["dice"], [6, 2, 6, 1])
        self.assertEqual(env["successes"], 2)
        self.assertEqual(env["success_on"], 6)
        self.assertEqual(env["pool"], 4)
        self.assertNotIn("d20", env)


class ActApiTests(unittest.TestCase):
    def tearDown(self) -> None:
        _request_ctx.seat = None
        _request_ctx.gm = False

    def _finish(self, app, ok, err, payload):
        if ok and payload.get("waiting") == "Waiting for the roll":
            return app.run_act({"type": "continue_roll"})
        return ok, err, payload

    def test_ember_act_check_opens_theater(self):
        app = _app(SCENARIOS / "ember_hollow.yaml", seed=7)
        ok, err, payload = self._finish(app, *app.run_act({
            "type": "check", "ability": "WIS", "difficulty": "medium",
        }))
        self.assertTrue(ok, err)
        self.assertIsNone(err)
        theater = payload.get("last_theater") or payload.get("last_gate")
        self.assertIsNotNone(theater)
        self.assertEqual(theater.get("mode"), "d20")
        self.assertEqual(theater.get("ability"), "WIS")
        self.assertIsNotNone(theater.get("natural"))

    def test_brp_act_check_percentile(self):
        app = _app(SCENARIOS / "the_haunting.yaml", seed=3)
        # Pick a skill the investigator definitely has.
        pc = app._pc()
        skills = pc.data.get("skills") or {}
        ability = next(iter(skills), "Spot Hidden")
        ok, err, payload = self._finish(app, *app.run_act({
            "type": "check", "ability": ability, "difficulty": "regular",
        }))
        self.assertTrue(ok, err)
        theater = payload.get("last_theater") or payload.get("last_gate")
        self.assertEqual(theater.get("mode"), "percentile")
        self.assertEqual(theater.get("ability"), ability)

    def test_fate_act_check_and_invoke_spend(self):
        app = _app(SCENARIOS / "lattice_handshake.yaml", seed=5, seat="composer")
        pc = app._pc()
        before = int(pc.data.get("fate_points") or 0)
        skills = pc.data.get("skills") or {}
        ability = next(iter(skills), "Investigate")
        ok, err, payload = self._finish(app, *app.run_act({
            "type": "check", "ability": ability, "dc": 0, "purpose": "overcome",
        }))
        self.assertTrue(ok, err)
        theater = payload.get("last_theater") or payload.get("last_gate")
        self.assertEqual(theater.get("mode"), "fudge")

        if before > 0:
            ok2, err2, payload2 = self._finish(app, *app.run_act({
                "type": "check", "ability": ability, "invokes": 1,
                "purpose": "invoke", "dc": 0,
            }))
            self.assertTrue(ok2, err2)
            after = int(app._pc().data.get("fate_points") or 0)
            self.assertEqual(after, before - 1)
            t2 = payload2.get("last_theater") or payload2.get("last_gate")
            self.assertEqual(t2.get("mode"), "fudge")

    def test_quorum_retrieve_or_pass(self):
        app = _app(SCENARIOS / "signal_accord.yaml", seed=2, seat="composer")
        # Pass is always fully specified.
        ok, err, payload = app.run_act({"type": "pass"})
        self.assertTrue(ok, err)
        theater = payload.get("last_theater") or payload.get("last_gate")
        self.assertEqual(theater.get("mode"), "protocol")
        self.assertEqual(theater.get("move"), "pass")
        line = describe_result({"kind": "quorum_move", "move": "pass", "actor": "composer"})
        self.assertTrue(line)

    def test_storyteller_act_check_hits_theater(self):
        path = SCENARIOS / "vampire_smoke.yaml"
        if not path.is_file():
            self.skipTest("vampire_smoke scenario not present")
        app = _app(path, seed=11)
        ok, err, payload = self._finish(app, *app.run_act({
            "type": "check", "ability": "Strength+Athletics", "difficulty": 6,
        }))
        self.assertTrue(ok, err)
        theater = payload.get("last_theater") or payload.get("last_gate")
        self.assertEqual(theater.get("mode"), "hits")
        self.assertEqual(theater.get("sides"), 10)
        dice = theater.get("dice") or []
        self.assertGreaterEqual(len(dice), 3)
        self.assertTrue(all(isinstance(n, int) and 1 <= n <= 10 for n in dice))
        self.assertNotIn("d20", theater)
        self.assertIsNone(theater.get("proficiency"))
        self.assertIn("successes", theater)
        self.assertEqual(theater.get("target") or theater.get("difficulty"), 6)

    def test_pool_act_check_hits_theater(self):
        path = SCENARIOS / "year_zero_smoke.yaml"
        if not path.is_file():
            self.skipTest("year_zero_smoke scenario not present")
        app = _app(path, seed=13)
        ok, err, payload = self._finish(app, *app.run_act({
            "type": "check", "ability": "Strength+Force",
        }))
        self.assertTrue(ok, err)
        theater = payload.get("last_theater") or payload.get("last_gate")
        self.assertEqual(theater.get("mode"), "hits")
        self.assertEqual(theater.get("sides"), 6)
        dice = theater.get("dice") or []
        self.assertGreaterEqual(len(dice), 1)
        self.assertTrue(all(isinstance(n, int) and 1 <= n <= 6 for n in dice))
        self.assertNotIn("d20", theater)
        self.assertEqual(theater.get("pool"), len(dice))


if __name__ == "__main__":
    unittest.main()
