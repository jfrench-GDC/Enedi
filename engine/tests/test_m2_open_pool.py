"""Roll the dice into one seat's pool.

The catalog decision is recorded here before a procedures campaign plays it.
The shown faces replace the pool. A blank face adds nothing, and the dice
themselves stay. Opening an enemy blow stays on the catalog engine.
"""

import copy
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.blank_play import open_pool_document
from dmcore.contract import compile_profile
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import TableRunner, panel
from dmcore.procedures import ProcedureError
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller
from tests.test_dicebound import dock, townsman_here


class PythonOpenPool(unittest.TestCase):
    """The catalog decision, recorded before the procedures route plays it."""

    def test_dicebound_stays_a_python_builtin(self):
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})

    def test_a_round_builds_the_pool_and_a_blank_adds_nothing(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        before = copy.deepcopy(pc.data["dice"])
        count = len(before)
        engine.roller = FakeRoller(faces=[1] * count)
        pool = engine.roll_round("pc")
        self.assertEqual(pool, {"Brawn": 2, "Finesse": 1, "Insight": 1})
        self.assertEqual(pc.data["pool"], pool)
        self.assertEqual(pc.data["dice"], before)
        engine.roller = FakeRoller(faces=[1, 4, 3, 3])
        self.assertEqual(engine.roll_round("pc"), {"Brawn": 1})
        self.assertEqual(pc.data["dice"], before)
        self.assertIsNone(engine._scene(pc).get("examined"))

    def test_a_fight_still_opens_the_enemy_blow_on_the_catalog(self):
        _, engine, _ = dock()
        loc = engine.campaign.entities.get(engine.campaign.current_location)
        if loc is not None:
            loc.data["environment"] = "lit"
        townsman_here(engine)
        engine._ensure_fight(engine._resolve("pc"))
        count = len(engine._resolve("pc").data["dice"])
        engine.roller = FakeRoller(faces=[1] * count + [10])
        engine.roll_round("pc")
        pending = engine._resolve("pc").data.get("pending_attack")
        self.assertIsNotNone(pending)
        self.assertEqual(pending["d20"], 10)
        self.assertEqual(pending["attacker_name"], "Red Townsman")
        self.assertEqual(engine._resolve("pc").hp, 15)


def _pool(engine, actor):
    runner = TableRunner(engine)
    runner.ensure_actor(actor)
    return runner.pool.get(actor)


def _faces(engine, actor):
    runner = TableRunner(engine)
    runner.ensure_actor(actor)
    die = next(row for row in runner.dice[actor] if row["id"] == "iron")
    return die["faces"]


def _offer(engine, actor):
    rows = panel(engine, engine.campaign.entities[actor])["actions"]
    return next(row for row in rows if row["id"] == "open_pool")


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustOpenPool(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign):
        doc = open_pool_document()
        systems.save_profile({
            "id": "open-pool", "name": "Open the pool", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Slipway", "ruleset": "open-pool",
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

    def test_the_compiler_opens_the_pool_and_a_branch_cannot(self):
        doc = open_pool_document()
        self.assertEqual(procedures.diagnose(doc), [])
        profile = {
            "id": "open-pool", "name": "Open the pool", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        imported = core_bridge.import_checks(profile)
        steps = next(
            row["steps"] for row in imported["draft"]["rules"]["procedures"]
            if row["id"] == "open_pool"
        )
        self.assertEqual(steps[0]["effect"], {"op": "pool"})
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))
        branched = open_pool_document()
        branched["procedures"][0]["steps"] = [{
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [{"op": "pool"}],
        }]
        profile["procedures"] = branched
        with self.assertRaises(ProcedureError) as refused:
            core_bridge.import_checks(profile)
        self.assertIn("unsupported effect", str(refused.exception).lower())

    def test_a_new_campaign_replaces_one_pool_and_leaves_the_other_seat(self):
        engine = self._open("pool-rust")
        with patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")):
            with core_bridge.python_gameplay_disabled():
                offer = _offer(engine, "ada")
                self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.RUST)
                self.assertFalse(offer["blocked"])
                self.assertIsNone(_pool(engine, "ada"))
                self.assertIsNone(_pool(engine, "bo"))
                held = copy.deepcopy(_faces(engine, "ada"))
                faces = [{"Brawn": 1}, {}, {"Finesse": 1}, {"Insight": 1}]

                before = engine.campaign.state_signature()
                with self.assertRaises(EngineError) as aimed:
                    execute_action(
                        {"type": "kernel_action", "actor": "bo", "action": "open_pool",
                         "target": "ada", "command_id": "pool-ada"},
                        engine,
                    )
                self.assertIn("yourself", str(aimed.exception).lower())
                self.assertEqual(engine.campaign.state_signature(), before)

                opened = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "open_pool",
                     "command_id": "pool-once"},
                    engine,
                )
                self.assertEqual(opened["outcome"]["id"], "resolved")
                first = faces[int(engine.roller.history[-1].dice[0]) - 1]
                self.assertEqual(_pool(engine, "ada"), first)
                self.assertNotEqual(first, faces[1])
                self.assertIsNone(_pool(engine, "bo"))
                self.assertEqual(_faces(engine, "ada"), held)
                self.assertEqual(_faces(engine, "bo"), held)

                blank = execute_action(
                    {"type": "kernel_action", "actor": "ada", "action": "open_pool",
                     "command_id": "pool-blank"},
                    engine,
                )
                self.assertEqual(blank["outcome"]["id"], "resolved")
                second = faces[int(engine.roller.history[-1].dice[0]) - 1]
                self.assertNotEqual(second, first)
                self.assertEqual(_pool(engine, "ada"), second)
                self.assertIsNone(_pool(engine, "bo"))
                self.assertEqual(_faces(engine, "ada"), held)

                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
            roller=FakeRoller(faces=[1]),
        )
        self.assertEqual(restored.campaign.procedure_state.get("executor"), core_bridge.RUST)
        self.assertEqual(_pool(restored, "ada"), second)
        self.assertIsNone(_pool(restored, "bo"))
        self.assertEqual(_faces(restored, "ada"), held)
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})

    def test_a_played_unpinned_save_stays_on_python(self):
        engine = self._open("pool-python")
        engine.campaign.procedure_state = {"done_procs": ["older"]}
        engine.roller = FakeRoller(faces=[4])
        self.assertFalse(_offer(engine, "ada")["blocked"])
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        opened = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "open_pool"},
            engine,
        )
        self.assertEqual(opened["outcome"]["id"], "resolved")
        self.assertEqual(engine.campaign.procedure_state.get("executor"), core_bridge.PYTHON)
        self.assertEqual(_pool(engine, "ada"), {"Insight": 1})
        self.assertIsNone(_pool(engine, "bo"))
        self.assertEqual(systems.resolve_runtime("dicebound"), {"kind": "builtin"})


class CatalogueRound(unittest.TestCase):
    def test_shipped_round_uses_pinned_faces_through_reload_retry_and_replay(self):
        from dmcore.scenario import load_scenario

        scene = load_scenario(str(Path(__file__).resolve().parents[1] /
                                  "scenarios/nightmare_dicebound.yaml"))
        with tempfile.TemporaryDirectory() as folder, core_bridge.python_gameplay_disabled():
            path = str(Path(folder) / "round.db")
            request = {"type": "roll_round", "actor": "pc", "command_id": "round-1"}
            with StateStore(path, enable_mirror=False) as store:
                campaign = scene.build_campaign("pool", seed=37)
                campaign.seed = 37
                campaign.scenario_revision = store.upsert_scenario_version(scene.id, scene.raw)
                store.create_campaign(campaign)
                host = Engine(campaign, store=store, roller=Roller(seed=37))
                original = copy.deepcopy(campaign.entities["pc"].data["dice"])
                legacy = Engine(scene.build_campaign("old", seed=37, pinned_runtime={"kind": "legacy"}),
                                roller=Roller(seed=37))
                expected = legacy.roll_round("pc")
                with patch.object(Engine, "_legacy_round_pool", side_effect=AssertionError), patch.object(
                    core_bridge, "apply_command", wraps=core_bridge.apply_command,
                ) as apply:
                    actual = execute_action(request, host)
                self.assertEqual(apply.call_count, 1)
                self.assertEqual(actual["pool"], expected)
                showed = next(r["shown"] for r in legacy._results if r["kind"] == "roll_round")
                self.assertEqual(actual["shown"], showed)
                self.assertEqual(host.roller.capture(), legacy.roller.capture())
                self.assertEqual(campaign.entities["pc"].data["dice"], original)
            with StateStore(path, enable_mirror=False) as store, patch.object(
                Engine, "_legacy_round_pool", side_effect=AssertionError,
            ):
                restored = Engine(store.load_campaign("pool"), store=store)
                before = restored.roller.capture()
                self.assertEqual(execute_action(request, restored), dict(actual, duplicate=True))
                self.assertEqual(restored.roller.capture(), before)
                self.assertEqual(len(store.load_action_log("pool")), 1)
                replay = replay_playthrough(store, "pool")
                self.assertTrue(replay["ok"], replay)
                with patch.object(core_bridge, "rust_available", return_value=False):
                    with self.assertRaisesRegex(EngineError, "EXECUTOR_UNAVAILABLE"):
                        execute_action(dict(request, command_id="missing"), restored)
                self.assertEqual(restored.roller.capture(), before)
                self.assertEqual(store.load_campaign("pool").entities["pc"].data["pool"], expected)

    def test_paid_edit_changes_the_next_real_roll_and_replays_once(self):
        from dmcore.scenario import load_scenario

        raw = load_scenario(str(Path(__file__).resolve().parents[1] /
                                "scenarios/nightmare_dicebound.yaml")).raw
        raw["party"][0]["face_points"] = 1
        scene = Scenario.from_dict(raw)
        edit = dict(type="spend_face", actor="pc", die="ash", face=3,
                    attribute="Vision", command_id="edit")
        with tempfile.TemporaryDirectory() as folder, core_bridge.python_gameplay_disabled():
            path = str(Path(folder) / "edit.db")
            legacy = Engine(scene.build_campaign("legacy", seed=37, pinned_runtime={"kind": "legacy"}),
                            roller=Roller(seed=37))
            expected = legacy.spend_face_point("pc", "ash", 3, "Vision")
            expected_pool = legacy.roll_round("pc")
            self.assertEqual(expected_pool["Vision"], 1)
            with StateStore(path, enable_mirror=False) as store, patch.object(
                Engine, "_legacy_face_edit", side_effect=AssertionError,
            ):
                campaign = scene.build_campaign("edit", seed=37)
                campaign.seed = 37
                campaign.scenario_revision = store.upsert_scenario_version(scene.id, raw)
                store.create_campaign(campaign)
                host = Engine(campaign, store=store, roller=Roller(seed=37))
                before = copy.deepcopy(campaign.entities["pc"].data)
                with self.assertRaisesRegex(EngineError, "at most"):
                    execute_action(dict(edit, face=0, command_id="cap"), host)
                self.assertEqual(host.campaign.entities["pc"].data, before)
                with patch.object(core_bridge, "rust_available", return_value=False):
                    with self.assertRaisesRegex(EngineError, "EXECUTOR_UNAVAILABLE"):
                        execute_action(edit, host)
                self.assertEqual(host.campaign.entities["pc"].data, before)
                self.assertEqual(len(store.load_action_log("edit")), 1)
                result = execute_action(edit, host)
                self.assertEqual(result, dict(expected, ok=True))
                self.assertEqual(result["proficiency"]["Vision"], before["proficiency"]["Vision"] + 1)
            with StateStore(path, enable_mirror=False) as store, patch.object(
                Engine, "_legacy_face_edit", side_effect=AssertionError,
            ), patch.object(Engine, "_legacy_round_pool", side_effect=AssertionError):
                host = Engine(store.load_campaign("edit"), store=store)
                self.assertEqual(execute_action(edit, host), dict(result, duplicate=True))
                rolled = execute_action(dict(type="roll_round", actor="pc", command_id="roll"), host)
                self.assertEqual(rolled["pool"], expected_pool)
                self.assertEqual(host.campaign.entities["pc"].data["face_points"], 0)
                replay = replay_playthrough(store, "edit")
                self.assertTrue(replay["ok"], replay)

    def test_seal_and_journal_stay_private_across_restarts(self):
        from dmcore.gate import Gate
        from dmcore.scenario import load_scenario

        raw = load_scenario(str(Path(__file__).resolve().parents[1] /
                                "scenarios/nightmare_dicebound.yaml")).raw
        raw["party"][0]["face_points"] = 1
        raw["party"].append(dict(copy.deepcopy(raw["party"][0]), id="bo", name="Bo"))
        scene = Scenario.from_dict(raw)
        steps = [
            dict(type="spend_face", die="ash", face=3, attribute="Vision"),
            dict(type="roll_round"), dict(type="glance"),
            dict(type="study", feature="barrel"), dict(type="recall", feature="barrel"),
            dict(type="take", item="lantern"), dict(type="unequip", item="lantern"),
            dict(type="equip", item="lantern"),
            # The fifth round brings the encounter to the dock.
            *[dict(type="roll_round") for _ in range(4)],
            dict(type="strike", target="enemy-Red Townsman", attribute="Brawn"),
            dict(type="roll_round"),
            dict(type="react", reaction="block"),
        ]
        legacy = Engine(scene.build_campaign("old", seed=19, pinned_runtime={"kind": "legacy"}),
                        roller=Roller(seed=19))
        expected = [copy.deepcopy(execute_action(dict(step, actor="pc"), legacy)) for step in steps]
        self.assertEqual(expected[1]["pool"]["Vision"], 1)
        self.assertTrue(expected[3]["revealed"])
        self.assertEqual(expected[4]["unlocked"], ["dock-barrel"])
        self.assertTrue(expected[-3]["hit"])
        self.assertEqual(expected[-2]["pending_attack"]["attacker"], "enemy-Red Townsman")
        self.assertEqual(expected[-1]["reaction"], "block")
        with tempfile.TemporaryDirectory() as folder, core_bridge.python_gameplay_disabled(), patch.object(
            Engine, "_legacy_face_edit", side_effect=AssertionError,
        ), patch.object(Engine, "_legacy_round_pool", side_effect=AssertionError), patch.object(
            Engine, "_legacy_strike", side_effect=AssertionError,
        ), patch.object(
            Gate, "resolve", side_effect=AssertionError,
        ), patch("dmcore.engine.affordability_gaps", side_effect=AssertionError):
            path = str(Path(folder) / "two.db")
            with StateStore(path, enable_mirror=False) as store:
                campaign = scene.build_campaign("two", seed=19)
                campaign.seed = 19
                campaign.scenario_revision = store.upsert_scenario_version(scene.id, raw)
                store.create_campaign(campaign)
            for i, step in enumerate(steps):
                request = dict(step, actor="pc", command_id=str(i))
                with StateStore(path, enable_mirror=False) as store:
                    host = Engine(store.load_campaign("two"), store=store)
                    if i == 3:
                        with self.assertRaises(EngineError):
                            execute_action(dict(request, actor="bo", command_id="blocked"), host)
                    actual = execute_action(request, host)
                    if i == len(steps) - 2:
                        # Map generated ids once, then require the response and
                        # all nested references to retain the original attack.
                        pending = actual["pending_attack"]
                        original = expected[i]["pending_attack"]
                        self.assertTrue(pending["id"])
                        pick = original["attack_choice"]["roll_id"]
                        index = [r.id for r in legacy.campaign.roll_log].index(pick)
                        expected = json.loads(json.dumps(expected).replace(
                            original["id"], pending["id"],
                        ).replace(pick, host.campaign.roll_log[index].id))
                    self.assertEqual(actual, expected[i])
                with StateStore(path, enable_mirror=False) as store:
                    host = Engine(store.load_campaign("two"), store=store)
                    self.assertEqual(execute_action(request, host), dict(actual, duplicate=True))
                    pc, other = host._resolve("pc"), host._resolve("bo")
                    self.assertNotIn("barrel", host._scene(pc).get("examined", []))
                    self.assertNotIn("barrel", host._scene(other).get("marks_seen", []))
                    self.assertNotIn("dock-barrel", host._journal_unlocked_ids(other))
                    if i >= 4:
                        self.assertIn("dock-barrel", host._journal_unlocked_ids(pc))
                    if i in (3, 4, len(steps) - 1):
                        self._check_seal_views(scene, store, i == 3, expected[4]["note"])
                    if i == 4:
                        self.assertNotIn("Insight", pc.data["pool"])
                        self.assertNotIn("Vision", pc.data["pool"])
                    if i == len(steps) - 1:
                        self.assertEqual(pc.data["reactions_used"], 1)
                        self.assertEqual(host._resolve("enemy-Red Townsman").hp,
                                         legacy._resolve("enemy-Red Townsman").hp)
                        self.assertEqual(host.roller.capture(), legacy.roller.capture())
                        replay = replay_playthrough(store, "two")
                        self.assertTrue(replay["ok"], replay)

    def _check_seal_views(self, scene, store, awaiting_recall, private_text):
        from dmcore import gm_desk, serve
        from dmcore.provider import ScriptedProvider

        app = serve.App(scene, Engine(store.load_campaign("two"), store=store), store,
                        ScriptedProvider([]), "local", "two", seed=19, manual=True)
        views = {}
        for seat in ("pc", "bo"):
            with patch.object(serve._request_ctx, "seat", seat, create=True), patch.object(
                serve._request_ctx, "gm", False, create=True,
            ):
                views[seat] = app.state_payload()
            self.assertEqual(views[seat]["seat"], seat)
        self.assertEqual(views["pc"]["scene"]["recall_mark"], awaiting_recall)
        self.assertFalse(views["bo"]["scene"]["recall_mark"])
        self.assertNotIn(private_text, json.dumps(views["bo"], ensure_ascii=False))
        for seat, should_see in (("pc", not awaiting_recall), ("bo", False)):
            facts = [row["text"] for row in views[seat]["facts"]]
            self.assertEqual(private_text in facts, should_see)
            journal = json.dumps(views[seat]["journal"], ensure_ascii=False)
            self.assertEqual("dock-barrel" in journal, should_see)
        with patch.object(serve._request_ctx, "gm", True, create=True):
            gm = gm_desk.world(app)
        grants = [fact["known_by"] for fact in gm["facts"] if fact["text"] == private_text]
        self.assertEqual(grants, [] if awaiting_recall else [["pc"]])
