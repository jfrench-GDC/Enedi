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

            edited = _seat(doc, "soundings-edit")
            self.addCleanup(edited._overlay.cleanup)
            edited.campaign.entities["pc"].data["fields"] = {
                "sounding": 2, "depth": 7, "Sounding": 9,
            }
            self.assertEqual(balances(edited), {"depth": 2, "sounding": 8})
            edited.campaign.entities["pc"].data["fields"]["sounding"] = 5
            self.assertEqual(balances(edited)["depth"], 5)
            execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "launch", "command_id": "launch-edit"},
                edited,
            )
            self.assertEqual(balances(edited)["depth"], 4)
            reloaded = Engine(edited.store.load_campaign(edited.campaign.id), store=edited.store)
            reloaded.campaign.entities["pc"].data["fields"]["sounding"] = 6
            execute_action(
                {"type": "kernel_action", "actor": "pc", "action": "launch", "command_id": "launch-edit"},
                reloaded,
            )
            self.assertEqual(balances(reloaded), {"depth": 4, "sounding": 8})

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
            result = execute_action(request, host)
            self.assertTrue(result["hit"])
            self.assertEqual(result["roll"], 19)
            self.assertEqual(host.roller.roll.call_count, 3)
            restored = Engine(host.store.load_campaign(host.campaign.id), store=host.store)
            execute_action(request, restored)
            self.assertEqual([(r.formula, list(r.dice)) for r in restored.campaign.roll_log],
                             [("1d3", [9]), ("1d3", [9]), ("1d3", [1])])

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

                    def reopen_draw(result, roller, command, draws):
                        if result.get("status") == "waiting_roll":
                            pauses.append(result["waiting"]["sides"])
                            result = json.loads(json.dumps(result))
                        return supply(result, roller, command, draws)

                    with patch.object(engine.roller, "roll", side_effect=InterruptedError):
                        with self.assertRaises(InterruptedError):
                            execute_action(spec, engine)
                    paused = store.load_campaign(key)
                    self.assertEqual(paused.procedure_state["pending"]["kind"], "waiting_roll")
                    self.assertEqual(paused.roll_log, [])
                    paused_replay = replay_playthrough(store, key)
                    self.assertTrue(paused_replay["ok"], paused_replay)
                    engine = Engine(paused, store=store, roller=Roller(seed=seed))
                    with patch.object(core_bridge, "_supply_faces", side_effect=reopen_draw):
                        result = execute_action(spec, engine)
                    self.assertEqual(pauses, [20])
                    self.assertNotIn("pending", store.load_campaign(key).procedure_state)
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

    def test_party_custom_fields_survive_construction_refusal_and_replay(self):
        """M2.0: party custom fields seed the seated balance and survive replay."""
        from tempfile import TemporaryDirectory

        from dmcore.dice import Roller
        from dmcore.engine import EngineError
        from dmcore.playtest_stats import replay_playthrough

        spend = _check("sound", "Sound")
        spend["cost"] = [{"resource": "sounding", "amount": 1}]
        spend["available"] = {"calc": "gte", "of": [{"ref": "resource.sounding"}, {"lit": 1}]}
        doc = document([spend], revision="tide-fields", resources=[
            {"id": "sounding", "label": "Sounding", "owner": "personal", "initial": 0,
             "min": 0, "max": 9, "sheet": {"field": "tide"}},
        ])
        party = [
            {"id": "mara", "name": "Mara", "fields": {"tide": 1}},
            {"id": "bo", "name": "Bo", "fields": {"tide": 0}},
        ]
        scene = {
            "id": "tide-fields", "title": "The sounding", "ruleset": "tide-fields",
            "starting_location": "quay", "locations": [{"id": "quay", "name": "Quay"}],
            "party": party,
        }
        with TemporaryDirectory() as directory, patch.object(
            systems, "OVERLAY_DIR", Path(directory)
        ), core_bridge.python_gameplay_disabled():
            systems.save_profile({
                "id": "tide-fields", "name": "Tide Fields", "family": "blank",
                "procedures": doc, "procedures_intent": "replace",
            })
            path = str(Path(directory) / "campaign.sqlite")
            with StateStore(path, enable_mirror=False) as store:
                campaign = Scenario.from_dict(scene).build_campaign("tide-fields", seed=1)
                self.assertEqual(campaign.entities["mara"].data.get("fields"), {"tide": 1})
                self.assertEqual(campaign.entities["bo"].data.get("fields"), {"tide": 0})
                campaign.seed = 1
                campaign.deterministic = True
                campaign.play_source = "human"
                campaign.scenario_revision = store.upsert_scenario_version(
                    "tide-fields", scene, source="play")
                store.create_campaign(campaign)
                engine = Engine(campaign, store=store, roller=Roller(seed=1))
                mara = panel(engine, campaign.entities["mara"])
                bo = panel(engine, campaign.entities["bo"])
                self.assertEqual(next(r["current"] for r in mara["resources"] if r["id"] == "sounding"), 1)
                self.assertEqual(next(r["current"] for r in bo["resources"] if r["id"] == "sounding"), 0)
                self.assertFalse(next(a["blocked"] for a in mara["actions"] if a["id"] == "sound"))
                self.assertTrue(next(a["blocked"] for a in bo["actions"] if a["id"] == "sound"))
                before = dict(store.load_campaign("tide-fields").procedure_state or {})
                with self.assertRaises(EngineError):
                    execute_action({
                        "type": "kernel_action", "actor": "bo", "action": "sound",
                        "command_id": "unaffordable",
                    }, engine)
                self.assertEqual(store.load_campaign("tide-fields").procedure_state or {}, before)
                self.assertEqual(engine.roller.history, [])
            with StateStore(path, enable_mirror=False) as store:
                replay = replay_playthrough(store, "tide-fields")
                self.assertTrue(replay["ok"], replay)
                restored = Engine(store.load_campaign("tide-fields"), store=store)
                self.assertEqual(restored.campaign.entities["bo"].data.get("fields"), {"tide": 0})
                self.assertTrue(next(
                    a["blocked"] for a in panel(restored, restored.campaign.entities["bo"])["actions"]
                    if a["id"] == "sound"
                ))

    def test_party_custom_tracks_survive_construction_and_seed_the_bound_balance(self):
        """M2.0: party custom tracks seed the seated balance, including zero."""
        from tempfile import TemporaryDirectory

        from dmcore.procedures import construct

        spend = construct("sail", "Sail", [
            {"op": "adjust", "resource": "wind", "amount": {"lit": -1}},
        ], available={"calc": "gte", "of": [{"ref": "resource.wind"}, {"lit": 1}]})
        spend["player_action"] = True
        doc = document([spend], revision="track-fields", resources=[
            {"id": "wind", "label": "Wind", "owner": "personal", "initial": 3,
             "min": 0, "max": 5, "sheet": {"track": "reserve"}},
        ])
        scene = {
            "id": "track-fields", "title": "Crossing", "ruleset": "track-fields",
            "starting_location": "quay", "locations": [{"id": "quay", "name": "Quay"}],
            "party": [
                {"id": "mara", "name": "Mara", "tracks": {"reserve": 2}},
                {"id": "bo", "name": "Bo", "tracks": {"reserve": 0}},
            ],
        }
        with TemporaryDirectory() as directory, patch.object(
            systems, "OVERLAY_DIR", Path(directory)
        ), core_bridge.python_gameplay_disabled():
            systems.save_profile({
                "id": "track-fields", "name": "Track Fields", "family": "blank",
                "procedures": doc, "procedures_intent": "replace",
            })
            campaign = Scenario.from_dict(scene).build_campaign("track-fields", seed=1)
            self.assertEqual(campaign.entities["mara"].data.get("tracks"), {"reserve": 2})
            self.assertEqual(campaign.entities["bo"].data.get("tracks"), {"reserve": 0})
            engine = Engine(campaign, store=StateStore(enable_mirror=False))
            mara = panel(engine, campaign.entities["mara"])
            bo = panel(engine, campaign.entities["bo"])
            self.assertEqual(next(r["current"] for r in mara["resources"] if r["id"] == "wind"), 2)
            self.assertEqual(next(r["current"] for r in bo["resources"] if r["id"] == "wind"), 0)
            self.assertFalse(next(a["blocked"] for a in mara["actions"] if a["id"] == "sail"))
            self.assertTrue(next(a["blocked"] for a in bo["actions"] if a["id"] == "sail"))

    def test_character_choice_keeps_custom_fields_on_the_seated_sheet(self):
        """M2.0: choosing a blank-book character keeps custom fields the seat reads."""
        from tempfile import TemporaryDirectory

        spend = _check("sound", "Sound")
        spend["cost"] = [{"resource": "sounding", "amount": 1}]
        spend["available"] = {"calc": "gte", "of": [{"ref": "resource.sounding"}, {"lit": 1}]}
        doc = document([spend], revision="tide-choice", resources=[
            {"id": "sounding", "label": "Sounding", "owner": "personal", "initial": 0,
             "min": 0, "max": 9, "sheet": {"field": "tide"}},
        ])
        scene = {
            "id": "tide-choice", "title": "The sounding", "ruleset": "tide-choice",
            "starting_location": "quay", "locations": [{"id": "quay", "name": "Quay"}],
            "party": [{"id": "pc", "name": "Traveller", "fields": {"tide": 0}}],
        }
        with TemporaryDirectory() as directory, patch.object(
            systems, "OVERLAY_DIR", Path(directory)
        ), core_bridge.python_gameplay_disabled():
            systems.save_profile({
                "id": "tide-choice", "name": "Tide Choice", "family": "blank",
                "procedures": doc, "procedures_intent": "replace",
                "character": {"fields": [
                    {"id": "tide", "type": "number", "initial": 0, "min": 0, "max": 9},
                ]},
                "characters": [{"id": "mara", "name": "Mara", "traits": ["Curious"], "tide": 1}],
            })
            campaign = Scenario.from_dict(scene).build_campaign("tide-choice", seed=1)
            self.assertFalse(campaign.entities["pc"].data.get("sheet_chosen"))
            engine = Engine(campaign, store=StateStore(enable_mirror=False))
            engine.choose_character("pc", "premade", premade="mara")
            chosen = engine.campaign.entities["pc"]
            self.assertEqual(chosen.data.get("fields"), {"tide": 1})
            view = panel(engine, chosen)
            self.assertEqual(next(r["current"] for r in view["resources"] if r["id"] == "sounding"), 1)
            self.assertFalse(next(a["blocked"] for a in view["actions"] if a["id"] == "sound"))
