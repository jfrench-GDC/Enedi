"""The procedure document is the game, and these are the games it has to play."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from dmcore import systems
from dmcore.engine import Engine
from dmcore.engines import storyteller
from dmcore.procedure_play import panel
from dmcore.procedures import (
    Runner, branch_from, cannot_act, compose, configure, construct, diagnose,
    dicebound_document, diceless_document, document, duplicate, fear_document,
    invoke, lantern_document, normalize, publish, replay, resume, rewind,
    run, run_chain, run_round, save_case, sheet_lists, simulate,
    storyteller_document, storyteller_outcome, view, vocabulary,
)
from dmcore.scenario import Location, Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore
from dmcore.systems import profile_for


def _roll(name, faces, **extra):
    step = {"op": "roll", "as": name, "count": {"lit": len(faces)}, "sides": extra.pop("sides", 20)}
    step.update(extra)
    return step


class TestDocument(unittest.TestCase):
    def test_only_an_automated_procedure_runs(self):
        body = construct(
            "wait", "Wait",
            [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
            outputs=[{"name": "n", "type": "number"}],
        )
        prompts = {
            "assisted": "Confirm this action before it runs.",
            "manual": "This action waits for you before it runs.",
            "adjudicated": "Approve this action before it runs.",
        }
        for level in ("manual", "assisted", "adjudicated"):
            body["automation_level"] = level
            waiting = run(document([body], revision="auto"), "wait")
            self.assertTrue(str(waiting["status"]).startswith("waiting"), level)
            self.assertEqual(waiting["outputs"], {}, level)
            self.assertEqual(waiting["spent"], 0, level)
            self.assertEqual(waiting["waiting"]["automation"], level)
            self.assertEqual(waiting["waiting"]["prompt"], prompts[level])
            self.assertEqual(waiting["waiting"]["options"], [{"id": "proceed", "label": "Continue"}])
            done = resume(waiting, {"option": "proceed"})
            self.assertEqual(done["status"], "completed", level)
            self.assertEqual(done["outputs"]["n"], 1, level)
        declined = run(document([body], revision="auto"), "wait")
        self.assertEqual(resume(declined, {"option": "no"})["status"], "cancelled")
        body["automation_level"] = "automated"
        done = run(document([body], revision="auto"), "wait")
        self.assertEqual(done["status"], "completed")
        self.assertEqual(done["outputs"]["n"], 1)
        del body["automation_level"]
        self.assertEqual(run(document([body], revision="auto"), "wait")["status"], "completed")
        body["automation_level"] = "Manual"
        self.assertTrue(diagnose(document([body], revision="auto")))

    def test_vocabulary_is_bound_operations(self):
        words = vocabulary()
        self.assertIn("roll", words["ops"])
        self.assertIn("number", words["types"])
        self.assertIn("floor", words["rounds"])
        self.assertNotIn("expression", words)

    def test_static_checks_name_the_control(self):
        missing = document([construct(
            "a", "A",
            [{"op": "set", "name": "x", "type": "number", "value": {"ref": "missing"}}],
            outputs=[{"name": "x", "type": "number"}],
        )])
        paths = [row["path"] for row in diagnose(missing)]
        self.assertTrue(any(path.endswith("value") for path in paths), paths)

        mismatch = document([construct(
            "a", "A",
            [{"op": "set", "name": "who", "type": "entity", "value": {"lit": "ada", "type": "entity"}},
             {"op": "compare", "as": "margin", "left": {"ref": "who"}, "right": {"lit": 1}}],
        )])
        self.assertTrue(any("different kinds" in row["message"] for row in diagnose(mismatch)))

    def test_authored_balance_policy_and_named_facts_save(self):
        kept = document(
            [construct(
                "sound", "Sound",
                [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
                outputs=[{"name": "n", "type": "number"}],
                available={"fact": "harbour-mark"},
            )],
            revision="policy",
            resources=[{
                "id": "hope", "label": "Hope", "type": "number",
                "min": 0, "max": 6, "initial": 2, "owner": "personal",
                "sheet": {"field": "tide"}, "visibility": "owner",
                "missing": "required", "read": "seed",
            }],
            facts=[{"id": "harbour-mark", "label": "Harbour mark", "type": "fact"}],
        )
        self.assertEqual(diagnose(kept), [])
        saved = normalize(kept)
        self.assertEqual(saved["resources"][0]["visibility"], "owner")
        self.assertEqual(saved["facts"][0]["id"], "harbour-mark")
        runner = Runner(saved)
        self.assertIn("harbour-mark", runner.facts)
        shared = document(
            [construct(
                "sound", "Sound",
                [{"op": "adjust", "resource": "alarm", "amount": {"lit": 1}}],
            )],
            revision="policy",
            resources=[{
                "id": "alarm", "label": "Alarm", "min": 0, "max": 6, "initial": 0,
                "owner": "shared", "other_write": False,
            }],
        )
        self.assertEqual(diagnose(shared), [])
        bad = document(
            [construct(
                "sound", "Sound",
                [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
                outputs=[{"name": "n", "type": "number"}],
            )],
            revision="policy",
            resources=[{
                "id": "hope", "min": 0, "max": 6, "initial": 2,
                "type": "fact",
            }],
        )
        self.assertTrue(any(row["path"].endswith(".type") for row in diagnose(bad)))

        unreachable = document([construct(
            "a", "A",
            [{"op": "branch", "when": {"lit": False, "type": "boolean"},
              "then": [{"op": "set", "name": "x", "type": "number", "value": {"lit": 1}}]},
             {"op": "set", "name": "y", "type": "number", "value": {"lit": 1}}],
        )])
        self.assertTrue(any(row["path"].endswith("then") for row in diagnose(unreachable)))

        incomplete = document([construct("a", "A", [])])
        self.assertTrue(any("no steps" in row["message"] for row in diagnose(incomplete)))

        costly = document(
            [construct("a", "A", [{"op": "set", "name": "x", "type": "number", "value": {"lit": 1}}],
                       cost=[{"resource": "hope", "amount": 9}])],
            resources=[{"id": "hope", "min": 0, "max": 3, "initial": 3, "owner": "personal"}],
        )
        self.assertTrue(any("never be paid" in row["message"] for row in diagnose(costly)))

        contradiction = document([construct(
            "a", "A",
            [{"op": "set", "name": "x", "type": "number", "value": {"lit": 1}}],
            available={"all": [{"fact": "night"}, {"not": {"fact": "night"}}]},
        )])
        self.assertTrue(any("contradict" in row["message"] for row in diagnose(contradiction)))

        cycle = document([
            construct("a", "A", [{"op": "call", "procedure": "b"},
                                 {"op": "set", "name": "ok", "type": "boolean",
                                  "value": {"lit": True, "type": "boolean"}}],
                      outputs=[{"name": "ok", "type": "boolean"}]),
            construct("b", "B", [{"op": "call", "procedure": "a"},
                                 {"op": "set", "name": "ok", "type": "boolean",
                                  "value": {"lit": True, "type": "boolean"}}],
                      outputs=[{"name": "ok", "type": "boolean"}]),
        ])
        self.assertTrue(any("depth bound" in row["message"] for row in diagnose(cycle)))
        self.assertRaises(Exception, normalize, cycle)

    def test_authoring_levels_write_one_document(self):
        tuned = configure("fear")
        built = fear_document()
        self.assertEqual(tuned["procedures"][0]["id"], built["procedures"][0]["id"])
        self.assertEqual(set(tuned), set(built))
        copy_of = duplicate(built["procedures"][0], "resolve_fear_2", "Resolve Fear, again")
        self.assertEqual(copy_of["inputs"][0]["type"], "entity")
        scene = compose("scene", "Scene", [{"procedure": "resolve_fear", "as": "fear", "inputs": {
            "character": {"lit": "ada", "type": "entity"},
            "intensity": {"lit": 1},
            "source": {"lit": "door", "type": "entity"},
            "will": {"lit": 4},
        }}])
        doc = document([built["procedures"][0], scene], revision="fear-1",
                       resources=built["resources"], conditions=built["conditions"])
        result = run(doc, "scene", {})
        self.assertEqual(result["status"], "completed")
        self.assertIn("resolve_fear", [row["procedure"] for row in result["trace"]])
        self.assertEqual(result["values"]['["table", "sanity"]'], 10)
        self.assertFalse(diagnose(doc))

    def test_an_instrument_rolls_its_authored_faces(self):
        steps = [
            {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6,
             "against": {"lit": 4}, "source": "Character"},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gte", "of": [{"read": "roll", "reading": "margin"}, {"lit": 0}]}},
        ]
        plain = document([construct(
            "check-1", "Check", steps,
            inputs=[{"name": "actor", "type": "entity"}],
            outputs=[{"name": "success", "type": "boolean"}],
        )])
        plain["procedures"][0]["player_action"] = True
        first = run(plain, "check-1", {"actor": "ada"}, seed=3)
        styled = json.loads(json.dumps(plain))
        styled["instruments"] = [{"id": "omen", "label": "Omen", "faces": [
            {"value": {"number": 99}, "weight": 1},
            {"value": {"symbol": "omen"}, "weight": 1},
        ]}]
        styled["procedures"][0]["steps"][0]["instrument"] = "omen"
        self.assertFalse(diagnose(styled))
        second = run(styled, "check-1", {"actor": "ada"}, seed=3)
        self.assertNotEqual(first["captures"], second["captures"])
        self.assertIn(second["captures"]["roll"]["faces"][0], (99, "omen"))
        # The campaign roller draws a ticket across the authored weights.
        plain_play = self._campaign_check(plain, "plain-die", formula="1d6", total=3)
        omen_play = self._campaign_check(styled, "omen-die", formula="1d2", total=1)
        self.assertEqual(plain_play["roll"], 3)
        self.assertEqual(omen_play["roll"], 99)

    def _campaign_check(self, body, ruleset, formula="1d6", total=3):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        with patch.object(systems, "OVERLAY_DIR", Path(folder.name)):
            systems.save_profile({
                "id": ruleset, "name": ruleset, "family": "blank",
                "procedures": body, "procedures_intent": "replace",
            })
            scenario = Scenario(
                "room", "Room", ruleset, starting_location="hall",
                locations={"hall": Location("hall", "Hall")},
                party=[{"id": "pc", "name": "Charles", "hp": 10}],
            )
            engine = Engine(
                scenario.build_campaign("camp-" + ruleset),
                store=StateStore(enable_mirror=False),
            )
        engine.roller = Mock()
        engine.roller.roll.return_value.total = total
        offered = panel(engine, engine.campaign.entities["pc"])
        action = next(row for row in offered["actions"] if row["id"] == "check-1")
        self.assertEqual(action["blocked"], "")
        result = execute_action(
            {"type": "kernel_action", "actor": "pc", "action": "check-1"}, engine,
        )
        engine.roller.roll.assert_called_once_with(formula)
        return {"roll": result["roll"], "hit": result["hit"]}


class TestRunner(unittest.TestCase):
    def test_one_roll_has_many_readings(self):
        doc = document([construct(
            "read", "Read",
            [_roll("blow", [8, 15]),
             {"op": "read", "roll": "blow", "reading": "count", "at": 10, "as": "tens"},
             {"op": "set", "name": "highest", "type": "number", "value": {"read": "blow", "reading": "highest"}},
             {"op": "set", "name": "lowest", "type": "number", "value": {"read": "blow", "reading": "lowest"}},
             {"op": "set", "name": "total", "type": "number", "value": {"read": "blow", "reading": "sum"}},
             {"op": "set", "name": "gap", "type": "number", "value": {"read": "blow", "reading": "difference"}},
             {"op": "set", "name": "tens", "type": "number", "value": {"ref": "tens"}}],
            outputs=[{"name": "highest", "type": "number"}, {"name": "lowest", "type": "number"},
                     {"name": "total", "type": "number"}, {"name": "gap", "type": "number"},
                     {"name": "tens", "type": "number"}],
        )], revision="readings")
        out = run(doc, "read", {}, force={"blow": [8, 15]})["outputs"]
        self.assertEqual(out, {"highest": 15, "lowest": 8, "total": 23, "gap": 7, "tens": 1})

    def test_failed_check_keeps_its_cost_and_an_illegal_one_spends_nothing(self):
        doc = lantern_document()
        failed = run(doc, "look", {}, force={"glance": [1]})
        self.assertEqual(failed["status"], "completed")
        self.assertFalse(failed["outputs"]["success"])
        self.assertEqual(failed["spent"], 1)
        self.assertTrue(any(row["group"] == "cost" and row["after"] == 2 for row in failed["mutations"]))
        broke = Runner(normalize(doc), seed=1)
        broke.values[("ada", "hope")] = 0
        frame = broke._open("look", {}, actor="ada", parent=None)
        self.assertEqual(frame["status"], "refused")
        self.assertEqual(frame["reason"], "illegal")
        self.assertEqual(broke.mutations, [])
        self.assertEqual(broke.amount("hope", "ada"), 0)

    def test_cancel_refunds_only_the_named_groups(self):
        doc = document([construct(
            "buy", "Buy",
            [{"op": "adjust", "resource": "gold", "amount": {"lit": -1}},
             {"op": "cancel", "refund": ["staged"], "stop": True}],
            cost=[{"resource": "gold", "amount": 1}],
        )], revision="refund", resources=[
            {"id": "gold", "min": 0, "max": 5, "initial": 4, "owner": "personal"},
        ])
        result = run(doc, "buy", {})
        self.assertEqual(result["status"], "cancelled")
        # The cost stays paid. The later adjustment is returned.
        self.assertEqual(result["values"]['["table", "gold"]'], 3)

    def test_resume_is_idempotent_and_a_reroll_keeps_the_original(self):
        doc = dicebound_document()
        paused = run_chain(
            doc, [("opening", {}), ("strike", {"proficiency": 3, "target": 14})],
            force={"dice": [4, 4, 4, 4], "blow": [10], "blow.reroll": [20]},
        )
        self.assertEqual(paused["status"], "waiting_reaction")
        done = resume(paused, {"reaction": "riposte"})
        self.assertEqual(done["outputs"], {"hit": True, "margin": 9})
        blow = done["captures"]["blow"]
        self.assertEqual(blow["original"], [10])
        self.assertEqual(blow["faces"], [20])
        self.assertEqual(blow["revisions"], [[20]])
        again = resume(paused, {"reaction": "riposte"})
        self.assertEqual(again["outputs"], done["outputs"])
        self.assertEqual(again["spent"], done["spent"])

    def test_same_seed_replays_and_a_different_revision_does_not(self):
        doc = lantern_document()
        first = run(doc, "look", {}, seed=4)
        second = run(doc, "look", {}, seed=4)
        self.assertEqual(first["outputs"], second["outputs"])
        case = save_case(doc, "look", {}, first, seed=4)
        self.assertEqual(replay(case)["outputs"], first["outputs"])
        case["revision"] = "other"
        self.assertRaises(Exception, replay, case)

    def test_explain_rewind_branch_simulate_and_deadlock(self):
        doc = document([construct(
            "check", "Check",
            [{"op": "roll", "as": "check", "count": {"lit": 1}, "sides": 20, "source": "Character",
              "modifiers": [
                  {"label": "Proficiency", "value": {"lit": 3}, "source": "Perception"},
                  {"label": "Darkness", "value": {"lit": -2}, "source": "Darkness"},
                  {"label": "Injury", "value": {"lit": -1}, "source": "Injury"},
              ],
              "against": {"lit": 14}},
             {"op": "set", "name": "success", "type": "boolean",
              "value": {"calc": "gte", "of": [{"read": "check", "reading": "margin"}, {"lit": 0}]}}],
            outputs=[{"name": "success", "type": "boolean"}],
        )], revision="explain")
        result = run(doc, "check", {}, force={"check": [12]})
        text = " ".join(row["text"] for row in result["explanation"])
        self.assertIn("base 12", text)
        self.assertIn("Proficiency +3", text)
        self.assertIn("Darkness -2", text)
        self.assertIn("Injury -1", text)
        self.assertIn("required 14", text)
        self.assertIn("failed by 2", text)
        self.assertIn("Perception", result["explanation"][-1]["source"])

        choice = document([construct(
            "ask", "Ask",
            [{"op": "choice", "as": "banked", "type": "boolean", "options": [
                {"id": "bank", "value": True}, {"id": "go", "value": False}]},
             {"op": "set", "name": "took", "type": "boolean", "value": {"ref": "banked"}}],
            outputs=[{"name": "took", "type": "boolean"}],
        )], revision="ask")
        paused = run(choice, "ask", {})
        self.assertEqual(paused["status"], "waiting_choice")
        earlier = rewind(paused, 1)
        self.assertIn("values", earlier)
        branched = branch_from(paused, {"option": "bank"})
        self.assertTrue(branched["outputs"]["took"])
        other = branch_from(paused, {"option": "go"})
        self.assertFalse(other["outputs"]["took"])

        sampled = simulate(lantern_document(), "look", {}, n=5, seed=1)
        self.assertEqual(sampled["n"], 5)
        self.assertEqual(sampled["spent"], 5)
        self.assertTrue(cannot_act(lantern_document(), actor="ada", resources={"hope": 0}))
        self.assertFalse(cannot_act(lantern_document(), actor="ada", resources={"hope": 2}))


class TestProofs(unittest.TestCase):
    def test_dicebound_pool_spend_staged_blow_and_reaction(self):
        result = run_chain(
            dicebound_document(),
            [("opening", {}), ("strike", {"proficiency": 3, "target": 14})],
            force={"dice": [4, 3, 2, 1], "blow": [15]},
            choices=["pass"],
        )
        self.assertTrue(result["outputs"]["hit"])
        self.assertEqual(result["outputs"]["margin"], 4)  # 15 + 3 - 14
        self.assertEqual(result["spent"], 1)

    def test_storyteller_matches_the_existing_roll(self):
        spec = {"difficulty": 6, "again": None, "ones_cancel": True, "botch": True,
                "marginal_at": 1, "complete_at": 3, "exceptional_at": 5,
                "attributes": ["Strength"], "abilities": ["Brawl"],
                "humanity_from": ["Conscience", "Self-Control"], "willpower_from": ["Courage"]}
        faces = [1, 6, 7]
        via = storyteller_outcome(spec, faces, difficulty=6)
        direct = storyteller.roll(faces, difficulty=6, ones_cancel=True, botch_on_ones=True)
        self.assertEqual(via.total, direct.total)
        self.assertEqual(via.level, direct.level)
        self.assertEqual(via.detail["dice"], direct.detail["dice"])
        boosted = storyteller_outcome(spec, [2, 3], difficulty=6, willpower=1)
        applied = storyteller.apply_willpower(
            storyteller.roll([2, 3], difficulty=6, ones_cancel=True, botch_on_ones=True), spent=1)
        self.assertEqual(boosted.total, applied.total)
        self.assertEqual(boosted.detail["willpower_spent"], 1)
        doc = storyteller_document(spec)
        humanity = run(doc, "humanity", {"conscience": 3, "self_control": 4})
        self.assertEqual(humanity["outputs"]["humanity"], 7)
        will = run(doc, "willpower", {"courage": 4})
        self.assertEqual(will["outputs"]["willpower"], 4)
        profile = profile_for("world-of-darkness")
        self.assertEqual(profile["procedures"]["procedures"][0]["id"], "check")
        self.assertIn("Strength", sheet_lists(profile)["attributes"])

    def test_diceless_contest(self):
        result = run(diceless_document(), "contest", {"left": 2, "right": 5})
        self.assertFalse(result["outputs"]["left_wins"])
        self.assertEqual(result["outputs"]["margin"], -3)

    def test_deck_builder_zones_buy_reshuffle_and_a_lasting_effect(self):
        doc = document([
            construct("buy", "Buy", [
                {"op": "move", "card": {"lit": "bolt", "type": "card"}, "from": "market", "to": "discard"},
                {"op": "draw", "from": "draw", "to": "hand", "as": "drawn", "reshuffle_from": "discard"},
            ], cost=[{"resource": "gold", "amount": 1}]),
            construct("play", "Play", [
                {"op": "move", "card": {"lit": "bandage", "type": "card"}, "from": "hand", "to": "play"},
                {"op": "effect", "id": "bandage", "while": {"zone": "play", "has": "bandage"},
                 "listen": "adjust", "resource": "health", "add": 1, "priority": 1},
                {"op": "adjust", "resource": "health", "amount": {"lit": 1}},
            ]),
        ], revision="deck", resources=[
            {"id": "gold", "min": 0, "max": 10, "initial": 5, "owner": "shared"},
            {"id": "health", "min": 0, "max": 10, "initial": 4, "owner": "personal"},
        ], zones=[
            {"id": "draw", "initial": []},
            {"id": "discard", "initial": []},
            {"id": "market", "initial": ["bolt"]},
            {"id": "hand", "initial": ["bandage"]},
            {"id": "play", "initial": []},
        ])
        bought = run(doc, "buy", {})
        self.assertIn("bolt", bought["zones"]["hand"])
        self.assertEqual(bought["zones"]["discard"], [])
        self.assertEqual(bought["zones"]["draw"], [])
        # A second procedure on a fresh table still shows the effect: healing 1 becomes 2.
        played = run(doc, "play", {})
        self.assertEqual(played["zones"]["play"], ["bandage"])
        self.assertEqual(played["values"]['["table", "health"]'], 6)

    def test_token_bag_draws_and_returns(self):
        doc = document([construct("draw", "Draw", [
            {"op": "token_draw", "from": "bag", "as": "pulled", "reveal": True},
            {"op": "token_return", "token": {"ref": "pulled"}, "to": "bag"},
        ])], revision="bag", zones=[
            {"id": "bag", "initial": [{"id": "sun"}, {"id": "moon"}, {"id": "sun"}]},
        ])
        result = run(doc, "draw", {}, seed=2)
        self.assertEqual(len(result["zones"]["bag"]), 3)
        self.assertEqual(result["captures"]["pulled"]["type"], "token")

    def test_push_your_luck_banks_or_busts(self):
        doc = document([construct(
            "push", "Push",
            [{"op": "set", "name": "banked", "type": "boolean", "value": {"lit": False, "type": "boolean"}},
             {"op": "repeat", "max": 4, "stop_when": {"ref": "banked"}, "steps": [
                {"op": "roll", "as": "pull", "count": {"lit": 1}, "sides": 6},
                {"op": "branch", "when": {"calc": "eq", "of": [{"read": "pull", "reading": "highest"}, {"lit": 1}]},
                 "then": [
                     {"op": "adjust", "resource": "stake", "set": 0},
                     {"op": "set", "name": "banked", "type": "boolean", "value": {"lit": True, "type": "boolean"}},
                 ],
                 "else": [
                     {"op": "adjust", "resource": "stake", "amount": {"read": "pull", "reading": "sum"}},
                     {"op": "choice", "as": "banked", "type": "boolean", "options": [
                         {"id": "bank", "value": True}, {"id": "go", "value": False}]},
                 ]},
            ]},
             {"op": "set", "name": "saved", "type": "number", "value": {"ref": "resource.stake"}}],
            outputs=[{"name": "saved", "type": "number"}],
        )], revision="push", resources=[
            {"id": "stake", "min": 0, "max": 30, "initial": 0, "owner": "personal"},
        ])
        # 4, bank immediately.
        banked = run(doc, "push", {}, force={"pull": [4]}, choices=[{"option": "bank"}])
        self.assertEqual(banked["outputs"]["saved"], 4)
        bust = run(doc, "push", {}, force={"pull": [1]})
        self.assertEqual(bust["outputs"]["saved"], 0)

    def test_hidden_bids_stay_with_their_owner_until_both_commit(self):
        doc = document([construct(
            "bid", "Bid",
            [{"op": "choice", "as": "bid_a", "participant": "ada", "visibility": "owner",
              "type": "number", "options": [{"id": "2", "value": 2}, {"id": "3", "value": 3}]},
             {"op": "choice", "as": "bid_b", "participant": "bo", "visibility": "owner",
              "type": "number", "options": [{"id": "2", "value": 2}, {"id": "3", "value": 3}]},
             {"op": "compare", "as": "margin", "left": {"ref": "bid_a"}, "right": {"ref": "bid_b"}},
             {"op": "set", "name": "margin", "type": "number", "value": {"ref": "margin"}}],
            outputs=[{"name": "margin", "type": "number"}],
        )], revision="bid")
        paused = run(doc, "bid", {}, choices=[{"option": "3"}])
        self.assertEqual(paused["status"], "waiting_participant")
        hidden = view(paused, "bo")
        self.assertIn("bid_a", hidden["hidden"])
        self.assertNotIn("bid_a", view(paused, "ada")["hidden"])
        self.assertNotIn("bid_a", view(paused, "gm")["hidden"])
        done = resume(paused, {"option": "2"})
        self.assertEqual(done["outputs"]["margin"], 1)

    def test_cooperative_survival_ends_the_table(self):
        doc = document([construct(
            "eat", "Eat",
            [{"op": "adjust", "resource": "rations", "amount": {"lit": -1}},
             {"op": "end", "outcome": "defeat"}],
        )], revision="coop", resources=[
            {"id": "rations", "min": 0, "max": 3, "initial": 1, "owner": "shared"},
        ], ends=[{"id": "defeat", "outcome": "defeat", "when": {"resource": "rations", "at_min": True}}],
          events=[{"id": "supplies_gone", "for": "narrative", "when": {"resource": "rations", "at_min": True}}])
        result = run(doc, "eat", {})
        self.assertEqual(result["ended"], "defeat")
        self.assertTrue(any(event["id"] == "supplies_gone" for event in result["events"]))
        seen = []
        before = dict(result["values"])
        publish(result["events"], seen.append)
        self.assertEqual(result["values"], before)
        self.assertTrue(any(event["id"] == "defeat" for event in seen))
        self.assertEqual(result["values"]['["shared", "rations"]'], 0)

    def test_nested_interruption_recalculates_the_same_roll(self):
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
        doc = document([attack, riposte], revision="interrupt", resources=[
            {"id": "token", "min": 0, "max": 3, "initial": 1, "owner": "personal"},
        ])
        paused = run(doc, "attack", {}, force={"blow": [8, 8, 8, 2, 2], "blow.reroll": [2, 2]})
        self.assertEqual(paused["status"], "waiting_reaction")
        done = resume(paused, {"reaction": "riposte"})
        self.assertEqual(done["captures"]["blow"]["original"], [8, 8, 8, 2, 2])
        self.assertEqual(done["outputs"]["successes"], 1)

    def test_instruments_trigger_each_other_and_a_die_can_trigger_itself(self):
        def bridge(name, first, second):
            return document([
                construct(name, name, [
                    first,
                    {"op": "call", "procedure": "next", "max_depth": 2},
                ]),
                construct("next", "Next", [second, {"op": "set", "name": "done", "type": "boolean",
                                                    "value": {"lit": True, "type": "boolean"}}],
                          outputs=[{"name": "done", "type": "boolean"}]),
            ], revision=name, zones=[
                {"id": "draw", "initial": ["spark"]},
                {"id": "hand", "initial": []},
                {"id": "bag", "initial": [{"id": "chip"}]},
            ])

        dice_to_card = bridge(
            "dice-card",
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
            {"op": "draw", "from": "draw", "to": "hand", "as": "drawn"},
        )
        self.assertEqual(run(dice_to_card, "dice-card", {}, force={"die": [4]})["zones"]["hand"], ["spark"])

        dice_to_token = bridge(
            "dice-token",
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
            {"op": "token_draw", "from": "bag", "as": "chip"},
        )
        self.assertEqual(run(dice_to_token, "dice-token", {}, force={"die": [4]})["captures"]["chip"]["type"], "token")

        card_to_die = bridge(
            "card-die",
            {"op": "draw", "from": "draw", "to": "hand", "as": "drawn"},
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
        )
        self.assertIn("die", run(card_to_die, "card-die", {}, force={"die": [5]})["captures"])

        card_to_token = bridge(
            "card-token",
            {"op": "draw", "from": "draw", "to": "hand", "as": "drawn"},
            {"op": "token_draw", "from": "bag", "as": "chip"},
        )
        self.assertEqual(run(card_to_token, "card-token", {})["captures"]["chip"]["type"], "token")

        token_to_die = bridge(
            "token-die",
            {"op": "token_draw", "from": "bag", "as": "chip"},
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
        )
        self.assertIn("die", run(token_to_die, "token-die", {}, force={"die": [3]})["captures"])

        token_to_card = bridge(
            "token-card",
            {"op": "token_draw", "from": "bag", "as": "chip"},
            {"op": "draw", "from": "draw", "to": "hand", "as": "drawn"},
        )
        self.assertEqual(run(token_to_card, "token-card", {})["zones"]["hand"], ["spark"])

        echo = document([construct(
            "echo", "Echo",
            [{"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
             {"op": "branch", "when": {"calc": "eq", "of": [{"read": "die", "reading": "highest"}, {"lit": 6}]},
              "then": [{"op": "call", "procedure": "echo", "max_depth": 4}]},
             {"op": "set", "name": "done", "type": "boolean", "value": {"lit": True, "type": "boolean"}}],
            outputs=[{"name": "done", "type": "boolean"}],
        )], revision="echo")
        echoed = run(echo, "echo", {}, force={"die": [6, 6, 1]})
        self.assertTrue(echoed["outputs"]["done"])
        rolls = [row for row in echoed["trace"] if row["kind"] == "roll"]
        self.assertEqual(len(rolls), 3)

    def test_effects_listen_and_a_round_is_a_procedure(self):
        doc = document([
            construct("refresh", "Refresh", [
                {"op": "effect", "id": "short", "listen": "adjust", "resource": "health", "add": 1,
                 "duration": {"rounds": 1}, "on_expire": {"clock": "doom", "advance": 1}, "priority": 2},
                {"op": "adjust", "resource": "health", "amount": {"lit": 1}},
            ]),
            construct("victory", "Victory", [
                {"op": "set", "name": "ok", "type": "boolean", "value": {"lit": True, "type": "boolean"}},
            ]),
        ], revision="time", resources=[
            {"id": "health", "min": 0, "max": 10, "initial": 1, "owner": "personal"},
        ], time={"kind": "sequential", "round": ["refresh", "victory"]})
        result = run_round(doc)
        self.assertEqual(result["values"]['["table", "health"]'], 3)
        self.assertTrue(any(event.get("payload", {}).get("clock") == "doom" for event in result["events"]))
        self.assertIn("refresh", [row["procedure"] for row in result["trace"]])

    def test_turn_scope_and_a_saved_session_resume(self):
        doc = document([construct(
            "hold", "Hold",
            [{"op": "roll", "as": "blow", "count": {"lit": 1}, "sides": 6,
              "scope": "turn", "lifetime": "retained", "visibility": "gm"},
             {"op": "choice", "as": "keep", "type": "boolean", "options": [
                 {"id": "yes", "value": True}, {"id": "no", "value": False}]}],
        )], revision="scope")
        paused = run(doc, "hold", {}, force={"blow": [4]})
        raw = json.loads(json.dumps(paused["session"]))
        restored = resume({"session": raw, "document": None} if False else raw, {"option": "yes"})
        # resume accepts the session dict itself.
        self.assertEqual(restored["status"], "completed")
        self.assertEqual(paused["captures"]["blow"]["scope"], "turn")
        self.assertEqual(paused["captures"]["blow"]["lifetime"], "retained")
        self.assertEqual(paused["captures"]["blow"]["visibility"], "gm")

    def test_fear_is_a_published_procedure(self):
        lost = run(fear_document(), "resolve_fear", {
            "character": "ada", "intensity": 4, "source": "door", "will": 1,
        })
        self.assertFalse(lost["outputs"]["resisted"])
        self.assertEqual(lost["outputs"]["sanity_lost"], 4)
        self.assertEqual(lost["outputs"]["condition_applied"], "frightened")
        self.assertEqual(lost["conditions"][0]["id"], "frightened")
        called = invoke(fear_document(), "resolve_fear", {
            "character": "ada", "intensity": 1, "source": "door", "will": 5,
        })
        self.assertTrue(called["outputs"]["resisted"])

    def test_lantern_watch_is_not_a_family(self):
        path = Path(__file__).resolve().parents[1] / "examples" / "lantern-watch.json"
        saved = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(saved["family"], "blank")
        self.assertEqual(saved["procedures"]["procedures"][0]["id"], "look")
        from dmcore.systems import _attach_procedures
        profile = {"sheet": "written", "family": "blank", "engine": False, "rules": {}}
        _attach_procedures(profile, saved)
        self.assertEqual(profile["runtime_status"], "procedures")
        self.assertTrue(profile["engine"])
        result = invoke(profile["procedures"], "look", {}, force={"glance": [2]})
        self.assertFalse(result["outputs"]["success"])
        self.assertEqual(result["spent"], 1)
        self.assertEqual(profile["procedures"]["presents"]["kit_action"], ["look"])


if __name__ == "__main__":
    unittest.main()
