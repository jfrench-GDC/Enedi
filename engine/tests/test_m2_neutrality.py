"""Exercise the installed Rust executor through the real seat and shipped catalogue."""

import json
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from dmcore import core_bridge, systems
from dmcore.engine import Engine
from dmcore.procedure_play import panel
from dmcore.procedures import document
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore
from tests.test_live_dice import _check, _seat


class MechanicalNeutrality(unittest.TestCase):
    def test_every_shipped_profile_has_an_explicit_route(self):
        # A legacy route is migration debt. It must never count as Rust coverage.
        routes = {
            "builtin": "amber brp coc7 contextbound d20 dicebound ember-lite fate fifth fitd "
                       "fourth gumshoe gurps icrpg ore osr quorum storyteller tiny",
            "authored": "vampire-masquerade world-of-darkness year-zero",
            "declarative": "lantern-struggle relay-compact",
            "book_only": "deathtodice ui-smoke-rites",
            "procedures": "ash-ledger",
        }
        from tests.test_m2_check_programs import MODES

        expected = {name: route for route, ids in routes.items() for name in ids.split()}
        shipped = Path(__file__).resolve().parents[1] / "rulesets"
        with patch.object(systems, "OVERLAY_DIR", shipped):
            actual = {p["id"]: p["runtime_status"] for p in systems.list_profiles()}
            self.assertEqual(actual, expected)
            self.assertEqual(set(actual), set(systems.PROFILES) | {p.stem for p in shipped.glob("*.json")})
            for name, route in actual.items():
                with (self.subTest(profile=name), core_bridge.python_gameplay_disabled(),
                      StateStore(enable_mirror=False) as store):
                    scene = Scenario.from_dict({
                        "id": "probe", "title": "Probe", "ruleset": name,
                        "starting_location": "hall", "locations": [{"id": "hall", "name": "Hall"}],
                        "party": [{"id": "ada", "name": "Ada", "hp": 10}],
                    })
                    if route == "book_only":
                        with self.assertRaisesRegex(ValueError, "does not have a runnable engine"):
                            systems.resolve_runtime(name)
                        with self.assertRaisesRegex(ValueError, "not supported for play"):
                            scene.build_campaign("probe-" + name, seed=7)
                        continue
                    resolved = systems.resolve_runtime(name)
                    self.assertEqual(resolved["kind"], route)
                    campaign = scene.build_campaign("probe-" + name, seed=7)
                    store.create_campaign(campaign)
                    saved = store.load_campaign(campaign.id)
                    self.assertEqual(saved.ruleset, name)
                    self.assertEqual(saved.runtime, campaign.runtime)
                    if name == "lantern-struggle":
                        self.assertEqual(saved.runtime["executor"], core_bridge.RUST)
                    if name in MODES:
                        pin = saved.runtime.get("check", saved.runtime)
                        self.assertEqual(pin["kind"], "checks")
                        self.assertEqual(pin["executor"], core_bridge.RUST)
                        self.assertEqual(pin["spec"]["ruleset"], name)
                        if route != "declarative":
                            self.assertIsNone(saved.runtime_spec())
                            continue
                    if route in {"authored", "builtin"}:
                        self.assertIsNone(saved.runtime)
                        self.assertFalse(saved.procedure_state)
                        continue
                    self.assertEqual(saved.runtime["kind"], route)
                    self.assertEqual(saved.runtime["revision"], resolved["revision"])
                    if route == "declarative":
                        self.assertEqual(saved.runtime_spec(), resolved["spec"])
                        self.assertFalse(saved.procedure_state)
                        continue
                    self.assertEqual(route, "procedures")
                    self.assertTrue(saved.runtime["digest"])
                    panel(Engine(campaign, store=store), campaign.entities["ada"])
                    self.assertEqual(campaign.procedure_state.get("executor"), core_bridge.RUST)
                    restored = store.load_campaign(campaign.id)
                    self.assertEqual(restored.procedure_state.get("executor"), core_bridge.RUST)

    def test_recursive_extra_faces_are_requested_once_per_command(self):
        row = _check("tide", "Tide")
        row["steps"][0].update(again=5, against={"lit": 13})
        with core_bridge.python_gameplay_disabled():
            engine = _seat(document([row], revision="tide"), "tide-roll")
            self.addCleanup(engine._overlay.cleanup)
            engine.roller.roll.side_effect = [Mock(total=n) for n in (5, 6, 2)]
            offer = panel(engine, engine.campaign.entities["pc"])
            self.assertFalse(next(a for a in offer["actions"] if a["id"] == "tide")["blocked"])
            command = {"type": "kernel_action", "actor": "pc", "action": "tide", "command_id": "wave"}
            result = execute_action(command, engine)
            self.assertEqual(result["roll"], 13)
            self.assertTrue(result["hit"])
            execute_action(command, engine)
            self.assertEqual([r.dice for r in engine.campaign.roll_log], [[5], [6], [2]])
            self.assertEqual(engine.roller.roll.call_count, 3)

    def test_repeat_rolls_keep_separate_draws_and_retries(self):
        row = _check("pulse", "Pulse")
        row["outputs"] = []
        row["steps"] = [{"op": "repeat", "max": 2, "steps": [row["steps"][0]]}]
        with core_bridge.python_gameplay_disabled():
            engine = _seat(document([row], revision="pulse"), "pulse-roll")
            self.addCleanup(engine._overlay.cleanup)
            engine.roller.roll.side_effect = [Mock(total=2), Mock(total=4)]
            command = {"type": "kernel_action", "actor": "pc", "action": "pulse", "command_id": "twice"}
            execute_action(command, engine)
            execute_action(command, engine)
            self.assertEqual([r.dice for r in engine.campaign.roll_log], [[2], [4]])
            self.assertEqual(engine.roller.roll.call_count, 2)

    def test_invalid_explosion_and_private_nested_roll_do_not_draw(self):
        from dmcore.engine import EngineError

        for key, changes in [("loop", {"again": 1}), ("secret", {"visibility": "gm"})]:
            with self.subTest(key=key), core_bridge.python_gameplay_disabled():
                row = _check(key, "Pulse")
                row["steps"][0].update(changes)
                row["outputs"] = []
                row["steps"] = [{"op": "repeat", "max": 2, "steps": [row["steps"][0]]}]
                engine = _seat(document([row], revision=key), key + "-roll")
                self.addCleanup(engine._overlay.cleanup)
                offer = panel(engine, engine.campaign.entities["pc"])
                self.assertTrue(next(a for a in offer["actions"] if a["id"] == key)["blocked"])
                with self.assertRaises(EngineError):
                    execute_action({"type": "kernel_action", "actor": "pc", "action": key}, engine)
                engine.roller.roll.assert_not_called()

    def test_cp01_renamed_dice_game_changes_reward_and_next_offer(self):
        from dmcore.procedures import construct

        def play(key, difficulty):
            cast = _check("sound", "Sound the water")
            cast["steps"][0]["against"] = {"lit": difficulty}
            cast["steps"].append({
                "op": "branch", "when": {"ref": "success"},
                "then": [{"op": "adjust", "resource": key, "amount": {"lit": 1}}],
                "else": [],
            })
            sail = construct(
                "cross", "Cross the bar",
                [{"op": "adjust", "resource": key, "amount": {"lit": -1}}],
                available={"calc": "gte", "of": [{"ref": "resource." + key}, {"lit": 1}]},
            )
            sail["player_action"] = True
            doc = document([cast, sail], revision="shoals", resources=[
                {"id": key, "label": "Depth", "min": 0, "max": 3, "initial": 0, "owner": "personal"},
            ])
            engine = _seat(doc, f"shoals-{key}-{difficulty}")
            self.addCleanup(engine._overlay.cleanup)
            engine.roller.roll.return_value.total = 4

            def state():
                view = panel(engine, engine.campaign.entities["pc"])
                depth = next(r["current"] for r in view["resources"] if r["id"] == key)
                cross = next(a for a in view["actions"] if a["id"] == "cross")
                return depth, not cross["blocked"]

            self.assertEqual(state(), (0, False))
            request = {"type": "kernel_action", "actor": "pc", "action": "sound", "command_id": "cast"}
            result = execute_action(request, engine)
            execute_action(request, engine)
            self.assertEqual(engine.roller.roll.call_count, 1)
            return result["hit"], state()

        with core_bridge.python_gameplay_disabled():
            for key in ("tide", "reaction", "spot"):
                with self.subTest(key=key):
                    self.assertEqual(play(key, 4), (True, (1, True)))
                    self.assertEqual(play(key, 5), (False, (0, False)))

    def test_cp09_broken_draft_references_block_host_publication_until_repaired(self):
        profile = json.loads((Path(__file__).resolve().parents[1] / "rulesets/ash-ledger.json").read_text())
        draft = core_bridge.compile_bundle(profile)["draft"]
        with core_bridge.python_gameplay_disabled():
            baseline = core_bridge.host_plan(draft)
            self.assertTrue(baseline["ok"], baseline["diagnostics"])
            for section, path in (
                ("values", "/rules/procedures/0/steps/0/against"),
                ("dice", "/rules/procedures/0/steps/0/die"),
                ("procedures", "/rules/actions/0/procedure"),
                ("seats", "/rules/actions/0/seat"),
                ("actions", "/presentation/panels/0/bindings/0"),
            ):
                with self.subTest(section=section):
                    broken = json.loads(json.dumps(draft))
                    broken["rules"][section] = []
                    refused = core_bridge.host_plan(broken)
                    self.assertFalse(refused["ok"])
                    self.assertIsNone(refused["plan"])
                    self.assertIn(path, [issue["path"] for issue in refused["diagnostics"]])
                    self.assertEqual(broken["rules"][section], [])
                    broken["rules"][section] = draft["rules"][section]
                    self.assertEqual(core_bridge.host_plan(broken), baseline)

    def test_cp09_a_missing_face_consumer_blocks_import(self):
        from dmcore.blank_play import change_face_document
        from dmcore.procedures import ProcedureError

        doc = change_face_document()
        step = doc["procedures"][0]["steps"][0]
        del step["resource"]
        with self.assertRaisesRegex(ProcedureError, "/resource"):
            core_bridge.import_checks({
                "id": "shoals", "name": "Shoals", "family": "blank", "sheet": "written",
                "runtime_status": "procedures", "built_in": False, "procedures": doc,
            })

    def test_custom_sheet_seed_is_exact_and_never_overwrites_a_paid_balance(self):
        from dmcore.procedures import construct

        row = construct("launch", "Launch", [
            {"op": "adjust", "resource": "depth", "amount": {"lit": -1}},
        ], available={"calc": "gte", "of": [{"ref": "resource.depth"}, {"lit": 1}]})
        row["player_action"] = True
        doc = document([row], revision="soundings", resources=[
            {"id": "depth", "label": "Crew", "owner": "personal", "initial": 0,
             "min": 0, "max": 9, "sheet": {"field": "sounding"}},
            {"id": "sounding", "label": "Depth", "owner": "personal", "initial": 8,
             "min": 0, "max": 9},
        ])
        with core_bridge.python_gameplay_disabled(), patch(
            "dmcore.procedure_play._resolve_sheet", side_effect=AssertionError("Python resolved the sheet")
        ):
            engine = _seat(doc, "soundings")
            self.addCleanup(engine._overlay.cleanup)
            pc = engine.campaign.entities["pc"]
            pc.data["fields"] = {"sounding": 2, "depth": 7, "Sounding": 9}

            def balances(host):
                view = panel(host, host.campaign.entities["pc"])
                return {r["id"]: r["current"] for r in view["resources"]}

            self.assertEqual(balances(engine), {"depth": 2, "sounding": 8})
            request = {"type": "kernel_action", "actor": "pc", "action": "launch", "command_id": "launch-1"}
            execute_action(request, engine)
            self.assertEqual(balances(engine)["depth"], 1)
            restored = Engine(engine.store.load_campaign(engine.campaign.id), store=engine.store)
            restored.campaign.entities["pc"].data["fields"]["sounding"] = 6
            execute_action(request, restored)
            self.assertEqual(balances(restored), {"depth": 1, "sounding": 8})

    def test_cp08_acquire_reshuffle_play_and_reload_an_original_deck(self):
        from dmcore.engine import EngineError
        from dmcore.procedures import construct

        def move(source, destination):
            return {"op": "move", "from": source, "to": destination,
                    "card": {"type": "card", "lit": "sounder"}}

        buy = construct("recruit", "Recruit", [
            move("quay", "spent"),
            {"op": "draw", "from": "stack", "to": "crew", "as": "drawn", "reshuffle_from": "spent"},
        ], cost=[{"resource": "stores", "amount": 1}])
        play = construct("survey", "Survey", [
            move("crew", "aboard"), {"op": "adjust", "resource": "charts", "amount": {"lit": 1}},
        ])
        for row in (buy, play):
            row["player_action"] = True
        doc = document([buy, play], revision="shoals-deck", resources=[
            {"id": "stores", "min": 0, "max": 3, "initial": 2, "owner": "shared"},
            {"id": "charts", "min": 0, "max": 3, "initial": 0, "owner": "shared"},
        ], zones=[{"id": key, "initial": ["sounder"] if key == "quay" else []}
                  for key in ("quay", "spent", "stack", "crew", "aboard")])
        with core_bridge.python_gameplay_disabled():
            host = _seat(doc, "shoals-deck")
            self.addCleanup(host._overlay.cleanup)

            def status():
                view = panel(host, host.campaign.entities["pc"])
                return ({a["id"] for a in view["actions"] if not a["blocked"]} & {"recruit", "survey"},
                        {r["id"]: r["current"] for r in view["resources"]})

            self.assertEqual(status(), ({"recruit"}, {"stores": 2, "charts": 0}))
            request = {"type": "kernel_action", "actor": "pc", "action": "recruit", "command_id": "r1"}
            execute_action(request, host)
            host = Engine(host.store.load_campaign(host.campaign.id), store=host.store)
            execute_action(request, host)
            self.assertEqual(status(), ({"survey"}, {"stores": 1, "charts": 0}))
            with self.assertRaises(EngineError):
                execute_action(dict(request, command_id="r2"), host)
            execute_action(dict(request, action="survey", command_id="s1"), host)
            self.assertEqual(status(), (set(), {"stores": 1, "charts": 1}))
            self.assertEqual(host.campaign.procedure_state["zones"]["aboard"], ["sounder"])

    def test_replay_consumes_only_new_draws_after_a_saved_player_choice(self):
        row = _check("cast", "Cast")
        row["steps"][1:1] = [
            {"op": "choice", "as": "stay", "type": "boolean",
             "options": [{"id": "yes", "label": "Yes", "value": True}]},
            {"op": "roll", "as": "second", "count": {"lit": 1}, "sides": 8},
        ]
        with core_bridge.python_gameplay_disabled():
            host = _seat(document([row], revision="cast"), "cast-pause")
            self.addCleanup(host._overlay.cleanup)
            host.roller.roll.return_value = Mock(total=5)
            request = dict(type="kernel_action", actor="pc", action="cast", command_id="start")
            with patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as apply:
                execute_action(request, host)
            opening = apply.call_args.args[1]
            self.assertEqual(host.roller.roll.call_count, 1)
            restored = Engine(host.store.load_campaign(host.campaign.id), store=host.store)
            restored.roller = Mock()
            restored.roller.roll.return_value = Mock(total=7)
            self.assertTrue(execute_action(request, restored)["duplicate"])
            actions = panel(restored, restored.campaign.entities["pc"])["actions"]
            answer = next(a["id"] for a in actions if a["id"].startswith("answer-"))
            reply = dict(request, action=answer, command_id="finish")
            execute_action(reply, restored)
            self.assertTrue(execute_action(reply, restored)["duplicate"])
            self.assertEqual(restored.roller.roll.call_count, 1)
            saved = host.store.load_campaign(host.campaign.id)
            log = saved.procedure_state["command_log"]
            self.assertEqual(log["finish"]["request"]["rolls"],
                             [{"sides": 6, "faces": [5]}, {"sides": 8, "faces": [7]}])
            replay = core_bridge.replay_logged(opening, log)
            self.assertTrue(replay["ok"], replay)
            log["finish"]["request"]["rolls"][0]["faces"] = [4]
            self.assertFalse(core_bridge.replay_logged(opening, log)["ok"])

    def test_weighted_expansion_limit_rolls_back_cost_and_accepts_exact_boundary(self):
        from dmcore.engine import EngineError

        row = _check("sound", "Sound")
        row["steps"][0].update(instrument="depth", again=8, against={"lit": 721})
        row["cost"] = [{"resource": "line", "amount": 1}]
        doc = document([row], revision="depth", resources=[
            {"id": "line", "owner": "personal", "min": 0, "max": 1, "initial": 1},
        ])
        doc["instruments"] = [{"id": "depth", "faces": [
            {"value": {"number": 1}, "weight": 2},
            {"value": {"number": 9}, "weight": 1},
        ]}]
        with core_bridge.python_gameplay_disabled():
            host = _seat(doc, "limit")
            self.addCleanup(host._overlay.cleanup)
            self.addCleanup(host.store.close)
            request = dict(type="kernel_action", actor="pc", action="sound", command_id="too-many")

            def available(engine):
                view = panel(engine, engine.campaign.entities["pc"])
                self.assertEqual(view["resources"][0]["current"], int(not view["actions"][0]["blocked"]))
                return not view["actions"][0]["blocked"]

            self.assertTrue(available(host))
            host.roller.roll.return_value.total = 3
            for _ in range(2):
                with self.assertRaisesRegex(EngineError, "Explosion limit exceeded"):
                    execute_action(request, host)
            self.assertEqual(host.roller.roll.call_count, 81)
            self.assertTrue(available(host))
            self.assertEqual(host.campaign.roll_log, [])
            loaded = Engine(host.store.load_campaign(host.campaign.id), store=host.store, roller=Mock())
            self.assertTrue(available(loaded))
            loaded.roller.roll.side_effect = [Mock(total=t) for t in [3] * 80 + [1]]
            exact = dict(request, command_id="exact")
            with patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as apply:
                result = execute_action(exact, loaded)
            self.assertEqual((result["roll"], result["hit"]), (721, True))
            restored = Engine(host.store.load_campaign(host.campaign.id), store=host.store)
            self.assertTrue(execute_action(exact, restored)["duplicate"])
            self.assertFalse(available(restored))
            self.assertEqual(len(restored.campaign.roll_log), 81)
            log = restored.campaign.procedure_state["command_log"]
            self.assertTrue(core_bridge.replay_logged(apply.call_args.args[1], log)["ok"])

    def test_weighted_expansion_uses_rust_faces_and_persists_the_original_draws(self):
        row = _check("chart", "Chart")
        row["steps"][0].update(instrument="shoal", explode=True, against={"lit": 19})
        doc = document([row], revision="weighted")
        doc["instruments"] = [{"id": "shoal", "faces": [
            {"value": {"number": 1}, "weight": 2},
            {"value": {"number": 9}, "weight": 1},
        ]}]
        with core_bridge.python_gameplay_disabled(), patch(
            "dmcore.procedures.roll_supply", side_effect=AssertionError("Python selected a face")
        ):
            host = _seat(doc, "weighted")
            self.addCleanup(host._overlay.cleanup)
            host.roller.roll.side_effect = [Mock(total=t) for t in (3, 3, 2)]
            request = {"type": "kernel_action", "actor": "pc", "action": "chart", "command_id": "w1"}
            with patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as apply:
                result = execute_action(request, host)
            opening = apply.call_args.args[1]
            self.assertTrue(result["hit"])
            self.assertEqual(result["roll"], 19)
            self.assertEqual(host.roller.roll.call_count, 3)
            restored = Engine(host.store.load_campaign(host.campaign.id), store=host.store)
            execute_action(request, restored)
            self.assertEqual([(r.formula, list(r.dice)) for r in restored.campaign.roll_log],
                             [("1d3", [9]), ("1d3", [9]), ("1d3", [1])])

            log = restored.campaign.procedure_state["command_log"]
            self.assertTrue(core_bridge.replay_logged(opening, log)["ok"])
            self.assertEqual(host.roller.roll.call_count, 3)
            for change in ("extra", "missing", "wrong die", "invented face"):
                altered = json.loads(json.dumps(log))
                rolls = altered["w1"]["request"]["rolls"]
                if change == "extra":
                    rolls.append(rolls[-1])
                elif change == "missing":
                    rolls.pop()
                elif change == "wrong die":
                    rolls[0]["sides"] = 2
                else:
                    rolls[-1]["faces"] = [2]
                # Forging the receipt as well cannot make an impossible draw legal.
                altered["w1"]["receipt"]["rolls"] = rolls
                self.assertFalse(core_bridge.replay_logged(opening, altered)["ok"], change)

    def test_invalid_instruments_refuse_before_drawing_or_paying(self):
        from dmcore.engine import EngineError

        die = {"id": "shoal", "faces": [{"value": {"number": 2}}, {"value": {"number": 8}}]}
        for i, (dice, threshold) in enumerate([
            ([], 8), ([die, die], 8), ([die], 2), ([die], 9),
            ([{"id": "shoal", "faces": [{"value": {"symbol": "crest"}}]}], 8),
            ([{"id": "shoal", "faces": [{"value": {"number": 8}, "weight": 0}]}], 8),
        ]):
            with self.subTest(case=i), core_bridge.python_gameplay_disabled():
                row = _check("sound", "Sound")
                row["steps"][0].update(instrument="shoal", again=threshold)
                row["cost"] = [{"resource": "stores", "amount": 1}]
                doc = document([row], revision="invalid", resources=[
                    {"id": "stores", "min": 0, "max": 3, "initial": 2, "owner": "shared"},
                ])
                doc["instruments"] = dice
                host = _seat(doc, f"invalid-{i}")
                self.addCleanup(host._overlay.cleanup)
                pc = host.campaign.entities["pc"]
                self.assertTrue(next(a["blocked"] for a in panel(host, pc)["actions"] if a["id"] == "sound"))
                with self.assertRaises(EngineError):
                    execute_action({"type": "kernel_action", "actor": "pc", "action": "sound"}, host)
                self.assertEqual(panel(host, pc)["resources"][0]["current"], 2)
                host.roller.roll.assert_not_called()

    def test_shipped_ash_ledger_replays_success_miss_and_refusal_with_python_disabled(self):
        from dmcore.dice import Roller
        from dmcore.engine import EngineError
        from dmcore.playtest_stats import replay_playthrough

        shipped = Path(__file__).resolve().parents[1] / "rulesets"
        with patch.object(systems, "OVERLAY_DIR", shipped), core_bridge.python_gameplay_disabled():
            for seed, face, success in [(9, 15, True), (1, 5, False)]:
                with self.subTest(seed=seed):
                    key = f"bell-{seed}"
                    scene = {
                        "id": key, "title": "Belfry", "ruleset": "ash-ledger",
                        "starting_location": "hall", "locations": [{"id": "hall", "name": "Hall"}],
                        "party": [{"id": name, "name": name.title(), "hp": 10} for name in ("ada", "bo")],
                    }
                    store = StateStore(enable_mirror=False)
                    campaign = Scenario.from_dict(scene).build_campaign(key, seed=seed)
                    campaign.seed = seed
                    campaign.deterministic = True
                    campaign.play_source = "human"
                    campaign.scenario_revision = store.upsert_scenario_version(key, scene, source="play")
                    store.create_campaign(campaign)
                    engine = Engine(campaign, store=store, roller=Roller(seed=seed))
                    before = {who: panel(engine, campaign.entities[who]) for who in ("ada", "bo")}
                    bell = next(a for a in before["ada"]["actions"] if a["id"] == "check-1")
                    self.assertEqual(bell["blocked"], "")
                    self.assertEqual(bell["targets"], [])
                    spec = {"type": "kernel_action", "actor": "ada", "action": "check-1", "command_id": "ring"}
                    with self.assertRaises(EngineError):
                        execute_action(dict(spec, target="bo", command_id="denied"), engine)
                    self.assertEqual(len(engine.roller.history), 0)
                    # Persist the exact Rust continuation at the host draw boundary.
                    # Re-open it before supplying the seed. No procedure is substituted.
                    supply = core_bridge._supply_faces
                    pauses = []

                    def reopen_draw(result, roller, command, draws, prior_log):
                        if result.get("status") == "waiting_roll":
                            pauses.append(result["waiting"]["sides"])
                            result = json.loads(json.dumps(result))
                        return supply(result, roller, command, draws, prior_log)

                    with patch.object(core_bridge, "_supply_faces", side_effect=reopen_draw):
                        result = execute_action(spec, engine)
                    self.assertEqual(pauses, [20])
                    self.assertEqual((result["roll"], result["hit"]), (face, success))
                    restored = Engine(store.load_campaign(key), store=store)
                    self.assertEqual(restored.campaign.procedure_state["executor"], core_bridge.RUST)
                    execute_action(spec, restored)
                    self.assertEqual([list(r.dice) for r in restored.campaign.roll_log], [[face]])
                    self.assertEqual({who: panel(restored, restored.campaign.entities[who])
                                      for who in ("ada", "bo")}, before)
                    replayed = replay_playthrough(store, key)
                    self.assertTrue(replayed["ok"], replayed)
                    with patch.object(core_bridge, "rust_available", return_value=False):
                        with self.assertRaisesRegex(EngineError, "EXECUTOR_UNAVAILABLE"):
                            panel(restored, restored.campaign.entities["ada"])
                    self.assertEqual(store.load_campaign(key).procedure_state["executor"], core_bridge.RUST)

    def test_studio_check_publishes_the_same_rule_rehearsed_and_played(self):
        profile = json.loads((Path(__file__).resolve().parents[1] / "rulesets/ash-ledger.json").read_text())
        profile["procedures"]["procedures"][0]["steps"][0]["again"] = 18
        bundle = core_bridge.compile_bundle(profile)
        self.assertTrue(bundle["ok"], bundle["diagnostics"])
        draft = json.loads(json.dumps(bundle["draft"]))
        with core_bridge.python_gameplay_disabled():
            for difficulty in (20, 21):
                with self.subTest(difficulty=difficulty):
                    value = next(v for v in draft["rules"]["values"]
                                 if v["owner"] == "actor" and v["id"] == "check-1")
                    value["initial"]["number"] = difficulty
                    plan = core_bridge.host_plan(draft)
                    self.assertTrue(plan["ok"], plan["diagnostics"])
                    host = _seat(plan["plan"], f"bell-published-{difficulty}")
                    self.addCleanup(host._overlay.cleanup)
                    host.roller.roll.side_effect = [Mock(total=t) for t in (18, 2)]
                    result = execute_action({"type": "kernel_action", "actor": "pc", "action": "check-1",
                                             "command_id": "published"}, host)
                    self.assertEqual((result["roll"], result["hit"]), (20, difficulty == 20))

    def test_explicit_track_binding_survives_compilation_and_never_reads_a_same_named_field(self):
        from dmcore.procedures import construct

        spend = construct("sail", "Sail", [
            {"op": "adjust", "resource": "wind", "amount": {"lit": -1}},
        ], available={"calc": "gte", "of": [{"ref": "resource.wind"}, {"lit": 1}]})
        spend["player_action"] = True
        doc = document([spend], revision="r1", resources=[
            {"id": "wind", "label": "Wind", "owner": "personal", "initial": 3,
             "min": 0, "max": 5, "sheet": {"track": "reserve"}},
        ])
        draft = core_bridge.import_checks({"id": "crossing", "name": "Crossing", "family": "blank",
                                          "sheet": "written", "procedures": doc})["draft"]
        plan = core_bridge.host_plan(json.loads(json.dumps(draft)))
        self.assertTrue(plan["ok"], plan["diagnostics"])
        self.assertEqual(plan["plan"]["resources"][0]["sheet"], {"track": "reserve"})
        with core_bridge.python_gameplay_disabled():
            for value, expected in [(0, 0), (2, 2), (None, 3)]:
                with self.subTest(value=value):
                    host = _seat(plan["plan"], f"crossing-{expected}")
                    self.addCleanup(host._overlay.cleanup)
                    pc = host.campaign.entities["pc"]
                    pc.data["fields"] = {"reserve": 5}
                    pc.data["tracks"] = {} if value is None else {"reserve": value}
                    view = panel(host, pc)
                    self.assertEqual(view["resources"][0]["current"], expected)
                    self.assertEqual(bool(next(a["blocked"] for a in view["actions"] if a["id"] == "sail")),
                                     expected == 0)
                    if expected:
                        execute_action({"type": "kernel_action", "actor": "pc", "action": "sail",
                                        "command_id": "depart"}, host)
                        self.assertEqual(panel(host, pc)["resources"][0]["current"], expected - 1)

    def test_live_required_field_blocks_only_its_readers_and_refreshes_after_reload(self):
        from dmcore.engine import EngineError
        from dmcore.procedures import construct, diagnose
        import copy

        for key in ("light", "insight", "swell"):
            with self.subTest(key=key), core_bridge.python_gameplay_disabled():
                action = construct("launch", "Launch", [
                    {"op": "adjust", "resource": "stores", "amount": {"lit": -1}},
                ], available={"calc": "gte", "of": [{"ref": f"resource.{key}"}, {"lit": 1}]})
                action["player_action"] = True
                rest = construct("rest", "Rest", [
                    {"op": "adjust", "resource": "stores", "amount": {"lit": 1}},
                ])
                rest["player_action"] = True
                selector = {"field": "depth", "live": True, "required": True}
                doc = document([action, rest], revision="shoals-1", resources=[
                    {"id": key, "label": "Channel", "owner": "personal", "initial": 3,
                     "min": 0, "max": 6, "sheet": selector},
                    {"id": "stores", "owner": "personal", "label": "Stores", "initial": 1,
                     "min": 0, "max": 6},
                ])
                if key != "light":
                    # Even a slot named for the unrelated, spendable balance
                    # must use its selected source through both import and pin.
                    doc["binding_version"] = 2
                    slot = {"name": "stores", "type": "number"}
                    doc["procedures"][0]["inputs"] = [slot]
                    doc["procedures"][0]["available"]["of"][0] = {"ref": "input.stores"}
                    from dmcore.procedures import ProcedureError
                    for missing in (None, {"ref": "resource.deleted"}, {"ref": "value.stores"}):
                        if missing:
                            slot["source"] = missing
                        with self.assertRaisesRegex(ProcedureError, "inputs/0/source"):
                            core_bridge.lower_inputs(doc)
                    slot["source"] = {"ref": f"resource.{key}"}
                    self.assertEqual(core_bridge.lower_inputs(doc)["procedures"][0]["inputs"], [])
                    self.assertIn("source", doc["procedures"][0]["inputs"][0])
                profile = {"id": "shoals", "name": "Shoals", "family": "blank",
                           "sheet": "written", "procedures": doc}
                draft = core_bridge.import_checks(profile)["draft"]
                plan = core_bridge.host_plan(json.loads(json.dumps(draft)))
                self.assertTrue(plan["ok"], plan["diagnostics"])
                self.assertEqual(next(x for x in plan["plan"]["resources"] if x["id"] == f"actor.{key}")["sheet"], selector)
                case = {"seed": 8, "commands": [{"kind": "play", "seat": "actor.seat.player",
                                                 "action": "actor.action.launch"}]}
                self.assertFalse(core_bridge.rehearse_authoring(draft, case)["receipts"][0]["accepted"])
                case["sheet_values"] = {"actor": {"field": {"depth": 2}}}
                self.assertTrue(core_bridge.rehearse_authoring(draft, case)["receipts"][0]["accepted"])
                host = _seat(doc if key == "swell" else plan["plan"], f"shoals-{key}")
                self.addCleanup(host._overlay.cleanup)

                def view():
                    p = panel(host, host.campaign.entities["pc"])
                    return ({a["id"]: a["blocked"] for a in p["actions"]},
                            {r["id"].removeprefix("actor."): r["current"] for r in p["resources"]})

                host.campaign.entities["pc"].data.update(fields={key: 5}, tracks={"depth": 4})
                blocked, balances = view()
                self.assertIn("required", blocked["launch"])
                self.assertFalse(blocked["rest"])
                self.assertNotIn(key, balances)
                request = {"type": "kernel_action", "actor": "pc", "action": "launch", "command_id": "one"}
                with self.assertRaisesRegex(EngineError, "required"):
                    execute_action(request, host)
                self.assertEqual(view(), (blocked, balances))
                execute_action(dict(request, action="rest", command_id="rest"), host)
                host = Engine(host.store.load_campaign(host.campaign.id), store=host.store)
                self.assertIn("required", view()[0]["launch"])
                host.campaign.entities["pc"].data["fields"]["depth"] = 2
                self.assertFalse(view()[0]["launch"])
                with self.assertRaisesRegex(EngineError, "required"):
                    execute_action(request, host)
                execute_action(dict(request, command_id="two"), host)
                host = Engine(host.store.load_campaign(host.campaign.id), store=host.store)
                host.campaign.entities["pc"].data["fields"]["depth"] = 0
                self.assertTrue(view()[0]["launch"])
                self.assertEqual(view()[1], {key: 0, "stores": 1})
                execute_action(dict(request, command_id="two"), host)
                self.assertEqual(view()[1]["stores"], 1)
                for invalid in ({"cost": [{"resource": key, "amount": 1}]},
                                {"steps": [{"op": "adjust", "resource": key, "amount": {"lit": 1}}]}):
                    broken = copy.deepcopy(doc)
                    broken["procedures"][0].update(invalid)
                    self.assertTrue(any("live sheet" in d["message"] for d in diagnose(broken)))


def play_bound_book(book, balance="fuel", action="launch"):
    """Round-trip the native editor's actual Book, including its premades."""
    from tempfile import TemporaryDirectory
    from build_catalog import save_studio_book
    from dmcore.creation import premades

    with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
        saved = save_studio_book(save_studio_book(book, {}), {})
        ruleset = saved["id"]
        profile = systems.profile_for(ruleset, book=True)
        assert profile["procedures"]["binding_version"] == 2
        party = []
        for member in premades(ruleset, profile):
            assert not member["issues"], member["issues"]
            party.append(dict(member["sheet"], id=member["id"]))
        scene = {"id": "shoals-room", "title": "Room", "ruleset": ruleset,
                 "starting_location": "hall", "locations": [{"id": "hall", "name": "Hall"}],
                 "party": party, "facts": []}
        store = StateStore(enable_mirror=False)
        campaign = Scenario.from_dict(scene).build_campaign("shoals-table", seed=3)
        campaign.scenario_revision = store.upsert_scenario_version(scene["id"], scene, source="play")
        store.create_campaign(campaign)
        host = Engine(campaign, store=store)

        def balances():
            return [next(r["current"] for r in panel(host, host.campaign.entities[actor])["resources"]
                         if r["id"] == balance) for actor in ("ada", "bo")]

        with core_bridge.python_gameplay_disabled():
            results = [balances()]
            command = {"type": "kernel_action", "actor": "ada", "action": action, "command_id": "cast"}
            execute_action(command, host)
            results.append(balances())
            host = Engine(store.load_campaign(campaign.id), store=store)
            execute_action(command, host)
            return results + [balances()]
