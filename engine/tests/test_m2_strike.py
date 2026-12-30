"""Spend one pool point to strike the other seat.

The catalog decision is recorded here before a procedures campaign plays it.
A named point is spent, the wound is flat, and a natural 20 is not doubled.
React, the enemy blow, the dock clock, and hurt faces stay on the catalog engine.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import change_face_document, equip_document, open_pool_document, react_document, strike_document
from tests.host import (
    call, compile_profile, diagnose, Engine, EngineError, execute_action, FakeRoller, Held, panel,
    replay_playthrough, Roller, Scenario, StateStore, systems,
)
from tests.steps import construct, document, unaffordable_pool


def _pool(engine, actor):
    runner = Held(engine)
    runner.ensure_actor(actor)
    return runner.pool.get(actor)


def _wounds(engine, actor):
    runner = Held(engine)
    return int((runner.wounds or {}).get(actor) or 0)


def _offer(engine, actor, action):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == action)


class RustStrike(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc=None):
        if doc is None:
            doc = strike_document()
        systems.save_profile({
            "id": "strike", "name": "Strike", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Slipway", "ruleset": "strike",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10},
                {"id": "bo", "name": "Bo", "hp": 10},
            ],
        }
        built = Scenario.from_dict(scene).build_campaign(campaign, seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, scene, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=Roller(seed=7))

    def test_cp08_two_crews_contribute_to_one_shared_procedure(self):
        contribute = construct("contribute", "Add a section", [
            {"op": "adjust", "resource": "span", "amount": {"lit": 1}},
        ])
        roles = [construct(name, name.title(), [{"op": "call", "procedure": "contribute"}],
                           cost=[{"resource": "effort", "amount": 1}]) for name in ("lash", "hoist")]
        cross = construct("cross", "Cross", [
            {"op": "adjust", "resource": "span", "amount": {"lit": -2}},
        ], available={"calc": "gte", "of": [{"ref": "resource.span"}, {"lit": 2}]})
        for action in [*roles, cross]:
            action["player_action"] = True
        doc = document([contribute, *roles, cross], revision="bridge", resources=[
            {"id": "effort", "owner": "personal", "min": 0, "max": 1, "initial": 1},
            {"id": "span", "owner": "shared", "min": 0, "max": 2, "initial": 0},
        ])
        engine = self._open("bridge", doc)

        def act(actor, action, command):
            execute_action({"type": "kernel_action", "actor": actor, "action": action,
                            "command_id": command}, engine)

        def state(actor):
            view = panel(engine, engine.campaign.entities[actor])
            values = {r["id"]: r["current"] for r in view["resources"]}
            return values["effort"], values["span"], not _offer(engine, actor, "cross")["blocked"]

        act("ada", "lash", "a1")
        self.assertEqual(state("ada"), (0, 1, False))
        self.assertEqual(state("bo"), (1, 1, False))
        with self.assertRaises(EngineError):
            act("ada", "hoist", "a2")
        act("bo", "hoist", "b1")
        engine = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
        act("bo", "hoist", "b1")
        for actor in ("ada", "bo"):
            self.assertEqual(state(actor), (0, 2, True))
        act("ada", "cross", "a3")
        self.assertEqual(state("bo"), (0, 0, False))

    def test_cp02_edited_face_funds_a_later_spend_only_for_its_owner(self):
        doc = change_face_document()
        doc["procedures"].extend([open_pool_document()["procedures"][0],
                                  strike_document()["procedures"][0]])
        engine = self._open("smith", doc)

        def play(action, key, **options):
            engine.roller = FakeRoller(faces=[1])
            return execute_action(dict(type="kernel_action", actor="ada", action=action,
                                       command_id=key, **options), engine)

        play("open_pool", "blank")
        self.assertTrue(_offer(engine, "ada", "strike")["blocked"])
        play("change_face", "edit")
        play("change_face", "edit")
        engine = Engine(self.store.load_campaign("smith"), store=self.store)
        for actor, expected in (("ada", 2), ("bo", 1)):
            rows = panel(engine, engine.campaign.entities[actor])["resources"]
            self.assertEqual(next(r["current"] for r in rows if r["id"] == "brawn"), expected)
        play("open_pool", "written")
        self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
        self.assertFalse(_offer(engine, "ada", "strike")["blocked"])
        play("strike", "spend", target="bo")
        self.assertTrue(_offer(engine, "ada", "strike")["blocked"])
        self.assertEqual(_wounds(engine, "bo"), 0)

    def test_cp03_reaction_allowance_changes_the_offers_after_reload(self):
        for allowance in (1, 2):
            doc = react_document()
            doc["pools"]["Brawn"] = allowance
            with self.subTest(allowance=allowance):
                key = f"allowance-{allowance}"
                engine = self._open(key, doc)
                self.assertEqual(bool(_offer(engine, "ada", "react_short")["blocked"]), allowance < 2)
                engine.roller = FakeRoller(faces=[1])
                request = dict(type="kernel_action", actor="ada", action="react", command_id="guard")
                execute_action(request, engine)
                engine = Engine(self.store.load_campaign(key), store=self.store, roller=FakeRoller())
                execute_action(request, engine)
                self.assertEqual(_pool(engine, "ada").get("Brawn", 0), allowance - 1)
                self.assertEqual(_pool(engine, "bo"), {"Brawn": allowance})
                self.assertEqual(bool(_offer(engine, "ada", "react")["blocked"]), allowance == 1)

    def test_cp04_lantern_changes_the_scene_and_another_characters_options(self):
        doc = equip_document()
        doc["zones"].append({"id": "beacon", "initial": []})
        doc["tracks"] = [{"id": "light", "label": "Light", "initial": 0, "min": 0, "max": 1}]
        doc["resources"].append({"id": "signal", "label": "Signal", "min": 0, "max": 1,
                                 "initial": 0, "owner": "personal"})
        for name, start, end, change in (("light", "hand", "beacon", 1), ("darken", "beacon", "hand", -1)):
            row = construct(name, name.title(), [
                {"op": "move", "card": "lantern", "from": start, "to": end},
                {"op": "advance", "track": "light", "amount": {"lit": change}},
            ])
            row["player_action"] = True
            doc["procedures"].append(row)
        read = construct("read", "Read the signal", [
            {"op": "adjust", "resource": "signal", "amount": {"lit": 1}},
        ], available={"calc": "gte", "of": [{"ref": "track.light"}, {"lit": 1}]})
        read["player_action"] = True
        doc["procedures"].append(read)
        engine = self._open("beacon", doc)
        self.assertTrue(_offer(engine, "ada", "light")["blocked"])
        self.assertTrue(_offer(engine, "bo", "read")["blocked"])
        for action in ("equip", "light", "read", "darken"):
            actor = "bo" if action == "read" else "ada"
            self.assertFalse(_offer(engine, actor, action)["blocked"])
            request = dict(type="kernel_action", actor=actor, action=action, command_id=action)
            execute_action(request, engine)
            engine = Engine(self.store.load_campaign("beacon"), store=self.store)
            execute_action(request, engine)
            lit = action in ("light", "read")
            self.assertEqual(Held(engine).values[("track", "light")], int(lit))
            self.assertEqual(bool(_offer(engine, "bo", "read")["blocked"]), not lit)
        for actor, expected in (("ada", 0), ("bo", 1)):
            rows = panel(engine, engine.campaign.entities[actor])["resources"]
            self.assertEqual(next(r["current"] for r in rows if r["id"] == "signal"), expected)

    def test_cp05_action_duration_fires_the_scheduled_event_once(self):
        for duration in (1, 2):
            row = construct("weave", "Weave", [
                {"op": "advance", "track": "day", "amount": {"lit": duration}},
            ])
            row["player_action"] = True
            doc = document([row], revision="loom",
                tracks=[{"id": "day", "label": "Day", "initial": 0, "min": 0, "max": 6}],
                events=[{"id": "sunset", "for": "narrative", "when": {"track": "day", "at": 2}}])
            with self.subTest(duration=duration):
                key = f"loom-{duration}"
                engine = self._open(key, doc)
                for command_id, count in (("a", 1), ("a", 1), ("b", 2)):
                    execute_action(dict(type="kernel_action", actor="ada", action="weave",
                                        command_id=command_id), engine)
                    engine = Engine(self.store.load_campaign(key), store=self.store)
                    state = engine.campaign.procedure_state
                    self.assertEqual(state.get("fired", []), ["sunset"] if duration * count >= 2 else [])
                    self.assertEqual(Held(engine).values[("track", "day")], duration * count)

    def test_cp06_injury_and_cure_change_only_the_bound_check(self):
        from tests.test_live_dice import _check

        rows = [_check("climb", "Climb"), _check("listen", "Listen")]
        for name in ("injure", "cure"):
            row = construct(name, name.title(), [
                {"op": "condition", "target": "self", "id": "sprain", "remove": name == "cure"},
            ])
            row["player_action"] = True
            rows.append(row)
        doc = document(rows, revision="ridge", conditions=[
            {"id": "sprain", "label": "Sprain", "modifiers": [{"target": "climb", "delta": -2}]},
        ])
        engine = self._open("ridge", doc)
        for change in ("injure", "cure"):
            execute_action(dict(type="kernel_action", actor="ada", action=change,
                                command_id=change), engine)
            engine = Engine(self.store.load_campaign("ridge"), store=self.store)
            for actor, action in (("ada", "climb"), ("ada", "listen"), ("bo", "climb")):
                engine.roller = FakeRoller(faces=[4])
                result = execute_action(dict(type="kernel_action", actor=actor, action=action,
                                            command_id=f"{change}-{actor}-{action}"), engine)
                self.assertEqual(result["hit"], change == "cure" or actor == "bo" or action == "listen")

    def test_typed_other_seat_roundtrip(self):
        row = construct("share", "Share", [
            {"op": "call", "procedure": "give", "inputs": {}},
        ])
        helper = construct("give", "Give", [
            {"op": "adjust", "resource": "grain", "target": "other", "amount": {"lit": 2}},
        ])
        row["player_action"] = True
        helper["player_action"] = False
        doc = document([row, helper], revision="field", resources=[
            {"id": "grain", "label": "Grain", "min": 0, "max": 5, "initial": 1,
             "owner": "personal", "other_write": True, "sheet": {"field": "stock"}},
        ])
        source = dict(id="farm", name="Farm", family="blank", sheet="written", procedures=doc)
        draft = call("import_checks", source)["draft"]
        plan = call("host_plan", draft)["plan"]
        account = "actor.resource.grain"
        target = dict(id="bo", kind="pc", location="hall", alive=True, hidden=False)
        view = dict(actor="actor", kind="pc", location="hall", present=True,
                    alive=True, ended=False, seats=[target])
        play = dict(kind="play", seat="actor.seat.player", action="actor.action.share", target="bo")
        case = dict(seed=7, target_view=view, commands=[play, play],
                    sheet_values={"bo": {"field": {"stock": 2}}})
        results = call("rehearse", draft, case)["receipts"]
        self.assertEqual([r["state"]["other_balances"]["bo"][account] for r in results], [4, 5])
        self.assertEqual(results[-1]["state"]["balances"][account], 1)
        for change in ({"hidden": True}, {"alive": False}, {"location": "sea"}, {"id": "actor"}):
            denied = dict(case, target_view=dict(view, seats=[dict(target, **change)]))
            refusal = call("rehearse", draft, denied)["receipts"][0]
            self.assertFalse(refusal["accepted"])
            self.assertNotIn("other_balances", refusal["state"])
            self.assertEqual(refusal["trace"], [])
        helper_rule = next(r for r in draft["rules"]["procedures"] if r["id"] == "give")
        recursive = copy.deepcopy(draft)
        nested = next(r for r in recursive["rules"]["procedures"] if r["id"] == "give")
        nested["steps"] = [{"op": "effect", "effect": {"op": "call", "procedure": "actor.procedure.give"}}]
        self.assertFalse(call("host_plan", recursive)["ok"])
        helper_rule["automation_level"] = "manual"
        self.assertFalse(call("host_plan", draft)["ok"])
        helper_rule["automation_level"] = "automated"
        draft["rules"]["resources"][0]["other_write"] = False
        self.assertFalse(call("host_plan", draft)["ok"])
        engine = self._open("farm", plan)
        private = engine.campaign.entities["bo"].data
        private.update(hidden=True, fields={"stock": "private malformed value"})
        self.assertFalse(_offer(engine, "ada", "share")["targets"])
        with self.assertRaisesRegex(EngineError, "No available target"):
            execute_action(dict(type="kernel_action", actor="ada", action="share",
                                target="bo", command_id="hidden-helper"), engine)
        engine.campaign.entities["bo"].data.update(hidden=False, fields={"stock": 2})
        self.assertEqual([t["id"] for t in _offer(engine, "ada", "share")["targets"]], ["bo"])
        for command_id in ("first", "first", "second"):
            execute_action(dict(type="kernel_action", actor="ada", action="share",
                                target="bo", command_id=command_id), engine)
            engine = Engine(self.store.load_campaign("farm"), store=self.store, roller=FakeRoller())
            for actor, expected in (("ada", 1), ("bo", 4 if command_id == "first" else 5)):
                rows = panel(engine, engine.campaign.entities[actor])["resources"]
                self.assertEqual(next(r["current"] for r in rows if r["id"] == "actor.grain"), expected)

    def test_other_seat_adjustment_needs_permission_and_a_current_target(self):
        for paused in (False, True):
            with self.subTest(paused=paused):
                steps = [{"op": "adjust", "resource": "depth", "target": "other", "amount": {"lit": 1}}]
                if paused:
                    steps.insert(0, {"op": "choice", "as": "take", "type": "boolean",
                                     "options": [{"id": "yes", "label": "Yes", "value": True}]})
                row = construct("share", "Share", steps)
                row["player_action"] = True
                doc = document([row], revision="shoals", resources=[
                    {"id": "depth", "label": "Depth", "min": 0, "max": 5,
                     "owner": "personal", "initial": 1, "sheet": {"field": "depth"}},
                ])
                self.assertIn("another seat", str(diagnose(doc)))
                doc["resources"][0]["other_write"] = True
                engine = self._open(f"share-{int(paused)}", doc)

                def depth(actor):
                    rows = panel(engine, engine.campaign.entities[actor])["resources"]
                    return next(r["current"] for r in rows if r["id"] == "depth")

                self.assertEqual([t["id"] for t in _offer(engine, "ada", "share")["targets"]], ["bo"])
                request = {"type": "kernel_action", "actor": "ada", "action": "share",
                           "target": "bo", "command_id": "share-1"}
                for invalid in ("ada", "ghost"):
                    with self.assertRaises(EngineError):
                        execute_action(dict(request, target=invalid, command_id=invalid), engine)
                if paused:
                    execute_action(request, engine)
                    engine = Engine(self.store.load_campaign(engine.campaign.id), store=self.store,
                                    roller=FakeRoller())
                    self.assertTrue(engine.campaign.procedure_state["pending"])
                    self.assertEqual((depth("ada"), depth("bo")), (1, 1))
                    actions = panel(engine, engine.campaign.entities["ada"])["actions"]
                    answer = next(r["id"] for r in actions if r["id"].startswith("answer-"))
                    self.assertNotIn(answer, [r["id"] for r in panel(engine, engine.campaign.entities["bo"])["actions"]])
                    request = {"type": "kernel_action", "actor": "ada", "action": answer,
                               "command_id": "answer-1"}
                    with self.assertRaises(EngineError):
                        execute_action(dict(request, actor="bo", command_id="wrong-seat"), engine)
                    self.assertTrue(engine.campaign.procedure_state["pending"])
                engine.campaign.entities["bo"].data["hidden"] = True
                engine.campaign.entities["bo"].data["fields"] = {"depth": "private malformed value"}
                with self.assertRaisesRegex(EngineError, "No available target"):
                    execute_action(dict(request, command_id="hidden"), engine)
                engine.campaign.entities["bo"].data["hidden"] = False
                if not paused:
                    with self.assertRaisesRegex(EngineError, "No available target"):
                        execute_action(dict(request, command_id="invalid-sheet"), engine)
                del engine.campaign.entities["bo"].data["fields"]
                self.assertEqual(depth("bo"), 1)
                execute_action(request, engine)
                execute_action(request, engine)
                self.assertEqual((depth("ada"), depth("bo")), (1, 2))

    def test_the_author_selects_cost_die_and_exceptional_faces(self):
        cases = [
            (1, 1, {}, 3),
            (6, 7, {}, 0),
            (2, 5, {"auto_hit": 2}, 3),
            (5, 4, {"auto_miss": 5}, 0),
        ]
        for index, (face, target, exceptions, expected) in enumerate(cases):
            with self.subTest(face=face):
                doc = strike_document()
                doc["pool"] = {"Tide": 3}
                doc["procedures"][0]["steps"] = [{
                    "op": "strike", "attribute": "Tide", "sides": 6, "cost": 2,
                    "ac": target, "damage": 3, **exceptions,
                }]
                engine = self._open(f"tide-{index}", doc)
                engine.roller = FakeRoller(faces=[face])
                self.assertFalse(_offer(engine, "ada", "strike")["blocked"])
                request = {"type": "kernel_action", "actor": "ada", "action": "strike",
                           "target": "bo", "command_id": "wave"}
                execute_action(request, engine)
                execute_action(request, engine)
                self.assertEqual(_wounds(engine, "bo"), expected)
                self.assertEqual(_pool(engine, "ada"), {"Tide": 1})
                self.assertEqual(_pool(engine, "bo"), {"Tide": 3})
                self.assertEqual([r.total for r in engine.roller.history], [face])
                self.assertIn("Tide x1", _offer(engine, "ada", "strike")["blocked"])
                with self.assertRaises(EngineError):
                    execute_action(dict(request, command_id="short"), engine)
                restored = Engine(self.store.load_campaign(engine.campaign.id),
                                  store=self.store, roller=FakeRoller())
                self.assertEqual(_wounds(restored, "bo"), expected)
                self.assertEqual(_pool(restored, "ada"), {"Tide": 1})
                self.assertEqual(len(restored.table.session["tape"]), 1)

    def test_a_stale_or_invented_target_is_refused_before_payment(self):
        engine = self._open("stale-target")
        targets = _offer(engine, "ada", "strike")["targets"]
        self.assertEqual([item["id"] for item in targets], ["bo"])
        for key, target in enumerate(["ghost", "bo"]):
            if target == "bo":
                engine.campaign.entities["bo"].data["hidden"] = True
                self.assertEqual(_offer(engine, "ada", "strike")["targets"], [])
            with self.assertRaisesRegex(EngineError, "No available target"):
                execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "strike",
                     "target": target, "command_id": f"deny-{key}"}, engine,
                )
            self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
            self.assertEqual(len(engine.roller.history), 0)

    def test_authored_pool_key_survives_import_offers_and_live_payment(self):
        doc = strike_document()
        doc["pool"] = {"Tide": 1}
        doc["procedures"][0]["steps"][0]["attribute"] = "Tide"
        doc["procedures"][1]["steps"][0]["attribute"] = "Ebb"
        engine = self._open("tide", doc)
        self.assertFalse(_offer(engine, "ada", "strike")["blocked"])
        self.assertIn("Ebb x1", _offer(engine, "ada", "strike_bare")["blocked"])
        execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "strike",
             "target": "bo", "command_id": "tide-bo"}, engine,
        )
        self.assertEqual(_pool(engine, "ada"), {})
        self.assertEqual(_pool(engine, "bo"), {"Tide": 1})
        self.assertEqual(_wounds(engine, "bo"), 1)

    def test_the_compiler_strikes_and_the_pin_keeps_a_branch(self):
        doc = strike_document()
        self.assertEqual(diagnose(doc), [])
        profile = {
            "id": "strike", "name": "Strike", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = call("import_checks", profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "strike"
        )
        self.assertEqual(
            steps[0]["effect"],
            {"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10,
             "check": {"cost": 1, "sides": 20, "auto_hit": 20, "auto_miss": 1}},
        )
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        branched = strike_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10}],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"], "strike")
        engine = self._open("strike-branched", branched)
        struck = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "strike",
             "target": "bo", "command_id": "strike-branched"},
            engine,
        )
        self.assertEqual(struck["outcome"]["id"], "resolved")
        self.assertEqual(_wounds(engine, "bo"), 1)
        self.assertEqual(_wounds(engine, "ada"), 0)

    def test_the_pin_keeps_a_branch_that_takes_its_first_arm(self):
        doc = strike_document()
        profile = {
            "id": "strike", "name": "Strike", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        branched = strike_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10}],
        }]
        profile["procedures"] = branched
        imported = call("import_checks", profile)
        self.assertEqual(imported["scope"], "procedure_document")
        self.assertEqual(diagnose(branched), [])
        self.assertEqual(imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"], "strike")
        engine = self._open("strike-branched", branched)
        struck = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "strike",
             "target": "bo", "command_id": "strike-branched"},
            engine,
        )
        self.assertEqual(struck["outcome"]["id"], "resolved")
        self.assertEqual(_wounds(engine, "bo"), 1)
        self.assertEqual(_wounds(engine, "ada"), 0)

    def test_a_new_campaign_wounds_the_other_seat_and_leaves_their_pool(self):
        engine = self._open("strike-rust")
        offer = _offer(engine, "ada", "strike")
        bare = _offer(engine, "ada", "strike_bare")
        self.assertEqual(offer["target"], "other")
        self.assertFalse(offer["blocked"])
        self.assertEqual(bare["blocked"], unaffordable_pool("Finesse", 1, 0))
        self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as aimed:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "strike",
                 "target": "ada", "command_id": "strike-self"},
                engine,
            )
        self.assertIn("another actor", str(aimed.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)

        with self.assertRaises(EngineError) as missing:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "strike",
                 "command_id": "strike-none"},
                engine,
            )
        self.assertIn("no target", str(missing.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)

        with self.assertRaises(EngineError) as unpaid:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "strike_bare",
                 "target": "bo", "command_id": "strike-bare"},
                engine,
            )
        self.assertEqual(str(unpaid.exception), unaffordable_pool("Finesse", 1, 0))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_pool(engine, "ada"), {"Brawn": 1})
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})
        self.assertEqual(_wounds(engine, "bo"), 0)

        struck = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "strike",
             "target": "bo", "command_id": "strike-bo"},
            engine,
        )
        self.assertEqual(struck["outcome"]["id"], "resolved")
        natural = int(engine.roller.history[-1].dice[0])
        self.assertNotEqual(natural, 1)
        self.assertGreaterEqual(natural, 10)
        self.assertEqual(_pool(engine, "ada"), {})
        self.assertEqual(_pool(engine, "bo"), {"Brawn": 1})
        self.assertEqual(_wounds(engine, "ada"), 0)
        self.assertEqual(_wounds(engine, "bo"), 1)
        self.assertEqual(engine.campaign.entities["ada"].hp, 10)
        self.assertEqual(engine.campaign.entities["bo"].hp, 10)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(faces=[1]),
        )
        self.assertEqual(_pool(restored, "ada"), {})
        self.assertEqual(_pool(restored, "bo"), {"Brawn": 1})
        self.assertEqual(_wounds(restored, "bo"), 1)
