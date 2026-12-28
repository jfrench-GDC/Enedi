"""New Dicebound tables play the remaining catalog verbs on the Rust pin.

A save whose runtime has no Dicebound document stays on the catalog engine.
"""

import copy
import unittest

from dmcore import core_bridge
from dmcore.dice import normalise_face
from dmcore.engine import Engine, EngineError, UnaffordableError
from dmcore.session import execute_action
from dmcore.state import StateStore
from tests._util import FakeRoller
from tests.test_dicebound import dock, townsman_here


PINNED = [
    "open_pool", "change_face", "strike_brawn", "strike_finesse",
    "study_mark", "recall_mark", "equip", "react", "count_round",
    "hurt_shown", "stage_blow", "choose_attack", "land_blow",
    "play_card", "play_card_plain", "keep_bargain", "charge_sanity",
    "fire_clock", "match_hurt", "preview_blow", "deal_damage", "read_table",
    "scale_damage", "unlock_defeat",
]


def _lit(engine):
    loc = engine.campaign.entities.get(engine.campaign.current_location)
    if loc is not None:
        loc.data["environment"] = "lit"


def _wake(engine):
    _lit(engine)
    townsman_here(engine)
    engine._ensure_fight(engine._resolve("pc"))


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class DiceboundRoutes(unittest.TestCase):
    def test_a_new_dock_table_pins_the_dicebound_document(self):
        _, engine, _ = dock()
        held = engine.campaign.runtime.get("dicebound")
        self.assertEqual(engine.campaign.runtime.get("kind"), "checks")
        self.assertEqual(held.get("kind"), "procedures")
        self.assertEqual(held.get("revision"), "dicebound-routes-7")
        ids = [row["id"] for row in held["document"]["procedures"]]
        self.assertEqual(ids, PINNED)

    def test_opening_the_pool_uses_the_shown_faces_and_survives_reload(self):
        _, engine, store = dock()
        engine.roller = FakeRoller(faces=[1, 2, 1, 1])
        rolled = execute_action(
            {"type": "roll_round", "actor": "pc", "tick_clock": False}, engine,
        )
        self.assertEqual(rolled["pool"], {"Brawn": 2, "Vision": 1, "Insight": 1})
        self.assertEqual(
            [row["die"] for row in rolled["shown"]],
            ["iron", "glass", "bone", "ash"],
        )
        self.assertFalse(rolled.get("clock"))
        loaded = Engine(store.load_campaign(engine.campaign.id), store=store)
        self.assertEqual(loaded._resolve("pc").data.get("pool"), rolled["pool"])
        self.assertEqual(
            loaded.campaign.runtime["dicebound"]["digest"],
            engine.campaign.runtime["dicebound"]["digest"],
        )

    def test_a_blank_face_takes_one_point_and_a_full_face_stays_put(self):
        _, engine, store = dock()
        pc = engine._resolve("pc")
        pc.data["face_points"] = 1
        spent = execute_action(
            {"type": "spend_face", "actor": "pc", "die": "iron", "face": 3, "attribute": "Insight"},
            engine,
        )
        self.assertEqual(spent["face_now"], {"Insight": 1})
        self.assertEqual(spent["face_points"], 0)
        self.assertEqual(pc.data["dice"][0]["faces"][3], {"Insight": 1})
        loaded = Engine(store.load_campaign(engine.campaign.id), store=store)
        self.assertEqual(loaded._resolve("pc").data["dice"][0]["faces"][3], {"Insight": 1})
        pc.data["face_points"] = 1
        held = copy.deepcopy(pc.data["dice"])
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "spend_face", "actor": "pc", "die": "iron", "face": 0, "attribute": "Brawn"},
                engine,
            )
        self.assertEqual(pc.data["dice"], held)
        self.assertEqual(pc.data["face_points"], 1)

    def test_a_fist_spends_brawn_and_a_fifteen_hits_the_townsman(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        townsman_here(engine)
        pc.data["pool"] = {"Brawn": 2}
        engine.roller = FakeRoller(faces=[15])
        struck = execute_action(
            {"type": "strike", "actor": "pc", "target": "red townsman", "attribute": "Brawn"},
            engine,
        )
        self.assertEqual(struck["d20"], 15)
        self.assertTrue(struck["hit"])
        self.assertFalse(struck["critical"])
        self.assertEqual(struck["damage"], 1)
        self.assertEqual(pc.data["pool"], {"Brawn": 1})
        self.assertEqual(engine._resolve("enemy-Red Townsman").hp, 5)
        self.assertEqual(engine.campaign.procedure_state["values"]['["pc", "hp"]'], pc.hp)

    def test_an_unpinned_save_still_opens_the_pool_on_the_catalog(self):
        from pathlib import Path
        from dmcore.scenario import load_scenario
        from tests.test_dicebound import DOCK

        scenario = load_scenario(str(Path(__file__).resolve().parents[1] / DOCK))
        campaign = scenario.build_campaign("legacy-dock")
        runtime = dict(campaign.runtime)
        runtime.pop("dicebound")
        campaign.runtime = runtime
        store = StateStore(enable_mirror=False)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller(faces=[1, 2, 1, 1]))
        pool = engine.roll_round("pc", tick_clock=False)
        self.assertEqual(pool, {"Brawn": 2, "Vision": 1, "Insight": 1})
        self.assertNotIn("dicebound", engine.campaign.runtime)
        store.close()

    def test_a_combined_face_adds_every_pip(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        pc.data["dice"][0]["faces"][0] = {"Brawn": 2, "Insight": 1}
        engine.roller = FakeRoller(faces=[1, 4, 4, 4])
        rolled = execute_action(
            {"type": "roll_round", "actor": "pc", "tick_clock": False}, engine,
        )
        self.assertEqual(rolled["shown"][0]["face"], {"Brawn": 2, "Insight": 1})
        self.assertEqual(rolled["pool"].get("Brawn"), 2)
        self.assertEqual(rolled["pool"].get("Insight"), 1)

    def test_study_recall_and_equip_run_on_the_pin_and_survive_reload(self):
        _, engine, store = dock(armed=True)
        engine.glance("pc")
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Vision": 1, "Insight": 1, "Brawn": 1}
        engine.roller = FakeRoller(faces=[1])
        missed = execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        self.assertFalse(missed.get("revealed"))
        self.assertEqual(pc.data.get("pool"), {"Insight": 1, "Brawn": 1})
        with self.assertRaises(EngineError):
            execute_action({"type": "recall", "actor": "pc", "feature": "barrel"}, engine)
        self.assertEqual(pc.data.get("pool"), {"Insight": 1, "Brawn": 1})
        pc.data["pool"] = {"Vision": 1, "Insight": 1}
        engine.roller = FakeRoller(faces=[20])
        seen = execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        self.assertTrue(seen.get("revealed"))
        self.assertIn("sigil", seen["note"].lower())
        self.assertEqual(pc.data.get("pool"), {"Insight": 1})
        self.assertEqual(pc.data.get("face_points"), 1)
        memory = execute_action({"type": "recall", "actor": "pc", "feature": "barrel"}, engine)
        self.assertIn("seen that mark before", memory["note"].lower())
        self.assertEqual(pc.data.get("pool"), {})
        self.assertEqual(
            engine.campaign.procedure_state["values"]['["pc", "Insight"]'],
            0,
        )
        self.assertIn("dock-barrel", {row["id"] for row in engine.journal_for("pc")})
        ready = execute_action({"type": "equip", "actor": "pc", "item": "lantern"}, engine)
        self.assertEqual(ready["item"], "lantern")
        self.assertEqual(pc.data.get("hands"), ["lantern"])
        loaded = Engine(store.load_campaign(engine.campaign.id), store=store)
        held = loaded._resolve("pc")
        self.assertIn("barrel", loaded._scene(held).get("marks_seen") or [])
        self.assertIn("barrel", loaded._scene(held).get("marks_recalled") or [])
        self.assertEqual(held.data.get("hands"), ["lantern"])
        self.assertIn("dock-barrel", {row["id"] for row in loaded.journal_for("pc")})

    def test_a_combat_lock_still_refuses_study_and_recall_on_the_pin(self):
        from dmcore.engine import CombatLockError
        from tests.test_combat_lock import _stage_standoff

        _, engine, _ = dock()
        engine.glance("pc")
        pc = _stage_standoff(engine)
        before = copy.deepcopy(pc.data.get("pool"))
        with self.assertRaises(CombatLockError):
            execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        with self.assertRaises(CombatLockError):
            execute_action({"type": "recall", "actor": "pc", "feature": "barrel"}, engine)
        self.assertEqual(pc.data.get("pool"), before)
        self.assertNotIn("barrel", engine._scene(pc).get("marks_seen") or [])

    def test_a_refused_study_leaves_the_pool_unchanged(self):
        _, engine, _ = dock()
        engine.glance("pc")
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Brawn": 1}
        before = copy.deepcopy(pc.data.get("pool"))
        with self.assertRaises(UnaffordableError):
            execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        self.assertEqual(pc.data.get("pool"), before)
        self.assertNotIn("barrel", engine._scene(pc).get("marks_seen") or [])

    def test_the_dock_clock_counts_on_the_pin(self):
        _, engine, _ = dock(armed=True)
        execute_action({"type": "equip", "actor": "pc", "item": "lantern"}, engine)
        engine.roller = FakeRoller(faces=[1, 1, 1, 1])
        first = execute_action({"type": "roll_round", "actor": "pc"}, engine)
        self.assertEqual(int(engine._scene(engine._resolve("pc")).get("clock_round") or 0), 1)
        self.assertIn("whisper", (first.get("clock") or "").lower())
        engine.roller = FakeRoller(faces=[1, 1, 1, 1])
        second = execute_action({"type": "roll_round", "actor": "pc"}, engine)
        self.assertEqual(engine.captain_state("pc"), "here")
        self.assertIn("will not stay", (second.get("clock") or "").lower())
        engine.roller = FakeRoller(faces=[1, 1, 1, 1])
        third = execute_action({"type": "roll_round", "actor": "pc"}, engine)
        self.assertEqual(engine.captain_state("pc"), "left")
        self.assertIn("pushes away", third.get("clock") or "")

    def test_a_hurt_face_costs_one_hit_point_on_the_pin(self):
        _, engine, _ = dock(armed=True)
        execute_action({"type": "equip", "actor": "pc", "item": "lantern"}, engine)
        pc = engine._resolve("pc")
        glass = next(die for die in pc.data["dice"] if die.get("id") == "glass")
        index = next(i for i, face in enumerate(glass["faces"]) if not normalise_face(face))
        pc.data["hurt_faces"] = [{"die": "glass", "index": index}]
        engine.roller = FakeRoller(faces=[1, index + 1, 18])
        execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
        self.assertEqual(pc.hp, 14)

    def test_the_enemy_blow_reacts_and_resolves_on_the_pin(self):
        _, engine, _ = dock()
        _wake(engine)
        engine.roller = FakeRoller(faces=[1, 1, 1, 1, 10, 2])
        opened = execute_action(
            {"type": "roll_round", "actor": "pc", "tick_clock": False}, engine,
        )
        pending = opened.get("pending_attack") or engine._resolve("pc").data.get("pending_attack")
        self.assertEqual(pending["d20"], 10)
        self.assertEqual(pending["attacker_name"], "Red Townsman")
        self.assertTrue(pending["would_hit"])
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Brawn": 1}
        engine.roller = FakeRoller(faces=[20])
        reacted = execute_action({"type": "react", "actor": "pc", "reaction": "block"}, engine)
        self.assertTrue(reacted["counter"]["success"])
        self.assertEqual(reacted["pending_attack"]["effective_ac"], 12)
        self.assertFalse(reacted["pending_attack"]["would_hit"])
        engine.roller = FakeRoller(faces=[3])
        slipped = execute_action({"type": "resolve", "actor": "pc"}, engine)
        self.assertFalse(slipped["hit"])
        self.assertEqual(slipped["damage"], 0)
        self.assertEqual(pc.hp, 15)

        _, engine, _ = dock()
        _wake(engine)
        engine.roller = FakeRoller(faces=[1, 1, 1, 1, 15, 2])
        execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
        before = engine._resolve("pc").hp
        engine.roller = FakeRoller(faces=[3])
        hit = execute_action({"type": "resolve", "actor": "pc"}, engine)
        self.assertTrue(hit["hit"])
        self.assertEqual(hit["damage"], 3)
        self.assertEqual(hit["damage_dice"], [3])
        self.assertEqual(engine._resolve("pc").hp, before - 3)

        _, engine, _ = dock()
        _wake(engine)
        engine.roller = FakeRoller(faces=[1, 1, 1, 1, 14, 2])
        execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
        engine._resolve("pc").data["pool"] = {"Brawn": 1}
        engine.roller = FakeRoller(faces=[4, 3])
        failed = execute_action({"type": "react", "actor": "pc", "reaction": "block"}, engine)
        self.assertTrue(failed.get("resolved"))
        self.assertTrue(failed["resolution"]["hit"])
        self.assertIsNone(engine._resolve("pc").data.get("pending_attack"))

    def test_an_unpinned_save_still_studies_on_the_catalog(self):
        from pathlib import Path
        from dmcore.scenario import load_scenario
        from tests.test_dicebound import DOCK

        scenario = load_scenario(str(Path(__file__).resolve().parents[1] / DOCK))
        campaign = scenario.build_campaign("legacy-study")
        runtime = dict(campaign.runtime)
        runtime.pop("dicebound")
        campaign.runtime = runtime
        store = StateStore(enable_mirror=False)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller(faces=[20]))
        engine.glance("pc")
        engine._resolve("pc").data["pool"] = {"Vision": 1}
        seen = execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        self.assertTrue(seen.get("revealed"))
        self.assertNotIn("dicebound", engine.campaign.runtime)
        store.close()

    def test_python_gameplay_stays_off_for_the_pinned_routes(self):
        _, engine, _ = dock()
        engine.glance("pc")
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[1, 2, 1, 1])
            rolled = execute_action(
                {"type": "roll_round", "actor": "pc", "tick_clock": False}, engine,
            )
            self.assertEqual(rolled["pool"], {"Brawn": 2, "Vision": 1, "Insight": 1})
            engine._resolve("pc").data["pool"] = {"Vision": 1}
            engine.roller = FakeRoller(faces=[20])
            seen = execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
            self.assertTrue(seen.get("revealed"))

    def test_python_gameplay_stays_off_for_hurt_clock_sanity_equip_pending_and_bargain(self):
        from tests.test_dicebound import go

        _, engine, _ = dock(armed=True)
        pc = engine._resolve("pc")
        glass = next(die for die in pc.data["dice"] if die.get("id") == "glass")
        index = next(i for i, face in enumerate(glass["faces"]) if not normalise_face(face))
        pc.data["hurt_faces"] = [{"die": "glass", "index": index}]
        with core_bridge.python_gameplay_disabled():
            execute_action({"type": "equip", "actor": "pc", "item": "lantern"}, engine)
            self.assertEqual(pc.data.get("hands"), ["lantern"])
            engine.roller = FakeRoller(faces=[1, index + 1, 18])
            execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
            self.assertEqual(pc.hp, 14)
            engine.unequip("pc", "lantern")
            go(engine, "the-causeway")
            before = int(pc.data.get("sanity") or 0)
            engine.roller = FakeRoller(faces=[1, 1, 1, 1])
            execute_action({"type": "roll_round", "actor": "pc"}, engine)
            self.assertLess(int(pc.data.get("sanity") or 0), before)
            self.assertGreaterEqual(int(engine._scene(pc).get("clock_round") or 0), 1)

        _, engine, _ = dock()
        _wake(engine)
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller(faces=[1, 1, 1, 1, 10, 2])
            execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
            pending = engine._resolve("pc").data.get("pending_attack")
            self.assertIsNotNone(pending)
            self.assertTrue(pending.get("attack_id") or pending.get("attack_name"))

        _, engine, _ = dock()
        engine.campaign.current_location = "the-town-square"
        engine.campaign.entity("the-curio-shop-keeper").data["location"] = "the-town-square"
        engine.campaign.entity("pc").data["location"] = "the-town-square"
        engine.add_item("pc", "red-seal-scrap")
        with core_bridge.python_gameplay_disabled():
            execute_action({"type": "quilp_bargain", "actor": "pc"}, engine)
        self.assertEqual(engine._resolve("pc").data["dice"][4]["id"], "ember")

    def test_use_ability_improvise_and_quilp_run_on_the_pin(self):
        from tests.test_dicebound import go

        _, engine, store = dock(armed=True)
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Vision": 1}
        pc.data["sanity"] = 9
        engine.roller = FakeRoller(faces=[15])
        played = execute_action(
            {"type": "use_ability", "actor": "pc", "item": "lantern", "ability": "decipher"},
            engine,
        )
        self.assertEqual(played["result"], "success")
        self.assertEqual(pc.data.get("pool"), {})
        self.assertEqual(pc.data.get("sanity"), 10)

        go(engine, "the-causeway", "the-town-square", "the-side-street", "the-inn")
        engine.glance("pc")
        engine._scene(pc, create=True)["threat"] = True
        townsman_here(engine)
        pc.data["pool"] = {"Finesse": 2}
        engine.roller = FakeRoller(faces=[9])
        snatched = execute_action(
            {"type": "improvise", "actor": "pc", "item": "bottle",
             "ability": "hurl_bottle", "target": "red townsman"},
            engine,
        )
        self.assertTrue(snatched.get("improvised"))
        self.assertTrue(snatched.get("broken"))
        self.assertEqual(engine._resolve("bottle").data.get("uses"), 0)

        engine.campaign.current_location = "the-town-square"
        engine.campaign.entity("the-curio-shop-keeper").data["location"] = "the-town-square"
        engine.campaign.entity("pc").data["location"] = "the-town-square"
        engine.add_item("pc", "red-seal-scrap")
        dealt = execute_action({"type": "quilp_bargain", "actor": "pc"}, engine)
        self.assertEqual(dealt["dice_unlocked"], 5)
        self.assertEqual(pc.data["dice"][4]["id"], "ember")
        self.assertFalse(engine.has_item("pc", "red-seal-scrap"))
        loaded = Engine(store.load_campaign(engine.campaign.id), store=store)
        held = loaded._resolve("pc")
        self.assertEqual(held.data.get("dice_unlocked"), 5)
        self.assertEqual(held.data["dice"][4]["id"], "ember")
        self.assertFalse(loaded.has_item("pc", "red-seal-scrap"))

    def test_a_refused_card_play_leaves_the_pool_unchanged(self):
        _, engine, _ = dock(armed=True)
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Brawn": 1}
        before = copy.deepcopy(pc.data.get("pool"))
        with self.assertRaises(UnaffordableError):
            execute_action(
                {"type": "use_ability", "actor": "pc", "item": "lantern", "ability": "decipher"},
                engine,
            )
        self.assertEqual(pc.data.get("pool"), before)

    def test_renamed_mark_and_reaction_costs_still_spend_the_authored_names(self):
        _, engine, _ = dock()
        engine.glance("pc")
        barrel = next(
            row for row in engine.campaign.entities[engine.campaign.current_location].data["features"]
            if row.get("id") == "barrel"
        )
        barrel["mark"]["cost"] = {"Sight": 1}
        barrel["mark"]["check"]["ability"] = "Sight"
        barrel["mark"]["recall"] = {"cost": {"Memory": 1}}
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Sight": 1, "Memory": 1}
        engine.roller = FakeRoller(faces=[20])
        seen = execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        self.assertTrue(seen.get("revealed"))
        self.assertEqual(pc.data.get("pool"), {"Memory": 1})
        memory = execute_action({"type": "recall", "actor": "pc", "feature": "barrel"}, engine)
        self.assertEqual(memory["cost"], {"Memory": 1})
        self.assertEqual(pc.data.get("pool"), {})

        _, engine, _ = dock()
        _wake(engine)
        engine.roller = FakeRoller(faces=[1, 1, 1, 1, 10, 2])
        execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
        pending = engine._resolve("pc").data.get("pending_attack")
        pending["reactions"] = [
            {"id": "block", "name": "Block", "cost": {"Might": 1}, "defence": 2},
        ]
        engine._resolve("pc").data["pending_attack"] = pending
        engine._resolve("pc").data["pool"] = {"Might": 1}
        engine.roller = FakeRoller(faces=[20])
        reacted = execute_action({"type": "react", "actor": "pc", "reaction": "block"}, engine)
        self.assertTrue(reacted["counter"]["success"])
        self.assertEqual(engine._resolve("pc").data.get("pool"), {})

    def test_a_fog_round_charges_the_authored_sanity_toll_on_the_pin(self):
        from tests.test_dicebound import go

        _, engine, _ = dock()
        go(engine, "the-causeway")
        pc = engine._resolve("pc")
        before = int(pc.data.get("sanity") or 0)
        engine.roller = FakeRoller(faces=[1, 1, 1, 1])
        rolled = execute_action(
            {"type": "roll_round", "actor": "pc", "tick_clock": False}, engine,
        )
        after = int(pc.data.get("sanity") or 0)
        self.assertLess(after, before)
        self.assertEqual(rolled.get("sanity_from"), before)
        self.assertEqual(rolled.get("sanity_to"), after)

    def test_an_unpinned_save_still_plays_a_card_on_the_catalog(self):
        from pathlib import Path
        from dmcore.scenario import load_scenario
        from tests.test_dicebound import DOCK

        scenario = load_scenario(str(Path(__file__).resolve().parents[1] / DOCK))
        campaign = scenario.build_campaign("legacy-card")
        runtime = dict(campaign.runtime)
        runtime.pop("dicebound")
        campaign.runtime = runtime
        store = StateStore(enable_mirror=False)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller(faces=[15]))
        engine._scene(engine._resolve("pc"), create=True)["revealed"] = ["lantern"]
        engine.take("pc", "lantern")
        engine.unequip("pc", "lantern")
        engine._resolve("pc").data["pool"] = {"Vision": 1}
        engine._resolve("pc").data["sanity"] = 9
        played = execute_action(
            {"type": "use_ability", "actor": "pc", "item": "lantern", "ability": "decipher"},
            engine,
        )
        self.assertEqual(played["result"], "success")
        self.assertNotIn("dicebound", engine.campaign.runtime)
        store.close()

    def test_python_gameplay_stays_off_for_a_card_play(self):
        _, engine, _ = dock(armed=True)
        engine._resolve("pc").data["pool"] = {"Vision": 1}
        engine._resolve("pc").data["sanity"] = 9
        engine.roller = FakeRoller(faces=[15])
        with core_bridge.python_gameplay_disabled():
            played = execute_action(
                {"type": "use_ability", "actor": "pc", "item": "lantern", "ability": "decipher"},
                engine,
            )
        self.assertEqual(played["result"], "success")

    def test_direct_engine_methods_use_the_pin(self):
        _, engine, _ = dock()
        engine.roller = FakeRoller(faces=[1, 2, 1, 1])
        with core_bridge.python_gameplay_disabled():
            pool = engine.roll_round("pc", tick_clock=False)
        self.assertEqual(pool, {"Brawn": 2, "Vision": 1, "Insight": 1})
        self.assertEqual(
            engine.campaign.procedure_state["pool"]["pc"],
            pool,
        )

    def test_a_fist_offer_seats_the_foe_as_an_enemy(self):
        from dmcore.procedure_play import TableRunner, _offer_view

        _, engine, _ = dock()
        townsman_here(engine)
        engine._resolve("pc").data["pool"] = {"Brawn": 1}
        held = engine.campaign.runtime["dicebound"]
        previous = engine.procedure_doc
        engine.procedure_doc = held["document"]
        try:
            runner = TableRunner(engine)
            view = _offer_view(engine, runner, "pc", None)
        finally:
            engine.procedure_doc = previous
        foe = next(seat for seat in view["seats"] if seat["id"] == "enemy-Red Townsman")
        self.assertEqual(foe["kind"], "enemy")
        view["pool"] = {"pc": {"Brawn": 1}}
        offered = core_bridge.offers(json_view(view, held["document"]))
        strike = next(row for row in offered["actions"] if row["id"] == "strike_brawn")
        self.assertTrue(any(
            target["id"] == "enemy-Red Townsman" and target["kind"] == "enemy"
            for target in strike.get("targets") or []
        ))

    def test_face_procedures_lower_onto_the_host_plan(self):
        _, engine, _ = dock()
        document = engine.campaign.runtime["dicebound"]["document"]
        lowered = core_bridge.host_plan(document)
        self.assertTrue(lowered.get("ok"), lowered.get("diagnostics"))
        ops = [
            step.get("op")
            for row in lowered["plan"]["procedures"]
            for step in row.get("steps") or []
        ]
        self.assertIn("pool", ops)
        self.assertIn("face", ops)
        self.assertIn("strike", ops)

    def test_bargain_rules_are_flat_studio_fields(self):
        from dmcore.rulings import catalog_for
        from dmcore.systems import profile_for

        rules = profile_for("dicebound")["rules"]
        self.assertNotIn("bargain", rules)
        self.assertEqual(rules["bargain_npc"], "the-curio-shop-keeper")
        self.assertEqual(rules["bargain_item"], "red-seal-scrap")
        keys = {
            field["key"]
            for section in catalog_for("dice")
            for field in section["fields"]
        }
        self.assertIn("bargain_npc", keys)
        self.assertNotIn("bargain", keys)
        _, engine, _ = dock()
        held = engine.campaign.runtime["dicebound"]["bargain"]
        self.assertEqual(held["npc"], "the-curio-shop-keeper")
        self.assertEqual(held["die"], "ember")

    def test_an_omen_and_a_natural_twenty_are_decided_on_the_pin(self):
        _, engine, _ = dock()
        engine.glance("pc")
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Vision": 1}
        pc.data["ailments"] = [{"id": "omen", "does": "d20-2"}]
        engine.roller = FakeRoller(faces=[10])
        missed = execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        self.assertFalse(missed.get("revealed"))
        pc.data["pool"] = {"Vision": 1}
        pc.data["ailments"] = []
        engine.roller = FakeRoller(faces=[20])
        seen = execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        self.assertTrue(seen.get("revealed"))
        self.assertEqual(seen.get("result"), "crit")

    def test_spending_the_last_fist_point_clears_the_pool(self):
        _, engine, _ = dock()
        _wake(engine)
        engine._resolve("pc").data["pool"] = {"Brawn": 1}
        engine.roller = FakeRoller(faces=[20])
        struck = execute_action(
            {"type": "strike", "actor": "pc", "target": "red townsman", "attribute": "Brawn"},
            engine,
        )
        self.assertTrue(struck["hit"])
        self.assertEqual(engine._resolve("pc").data.get("pool") or {}, {})
        self.assertEqual(engine.campaign.procedure_state["pool"]["pc"], {})

    def test_a_lethal_darkness_toll_still_finishes_the_round(self):
        from tests.test_dicebound import warp

        _, engine, _ = dock()
        warp(engine, "the-crypt")
        engine._resolve("pc").data["sanity"] = 1
        engine.roller = FakeRoller(faces=[1, 1, 1, 1])
        execute_action({"type": "roll_round", "actor": "pc"}, engine)
        self.assertEqual(engine._resolve("pc").data["sanity"], 0)

    def test_a_natural_one_misses_the_pending_blow_on_the_pin(self):
        _, engine, _ = dock()
        _wake(engine)
        engine.roller = FakeRoller(faces=[1, 1, 1, 1, 1, 2])
        execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
        pending = engine._resolve("pc").data.get("pending_attack")
        self.assertEqual(pending["d20"], 1)
        before = engine._resolve("pc").hp
        landed = execute_action({"type": "resolve", "actor": "pc"}, engine)
        self.assertFalse(landed["hit"])
        self.assertEqual(engine._resolve("pc").hp, before)

    def test_the_pin_holds_the_bargain_die_and_journal_zone(self):
        _, engine, _ = dock()
        document = engine.campaign.runtime["dicebound"]["document"]
        ids = [row["id"] for row in document.get("dice") or []]
        self.assertIn("ember", ids)
        self.assertEqual(len(engine._resolve("pc").data.get("dice") or []), 4)
        zones = [row["id"] for row in document.get("zones") or []]
        self.assertIn("journal", zones)
        self.assertIn("closed", zones)

    def test_recall_unlocks_the_journal_from_the_written_zone(self):
        _, engine, _ = dock(armed=True)
        engine.glance("pc")
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Vision": 1, "Insight": 1}
        engine.roller = FakeRoller(faces=[20])
        execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        execute_action({"type": "recall", "actor": "pc", "feature": "barrel"}, engine)
        written = (engine.campaign.procedure_state or {}).get("zones") or {}
        held = written.get("pc/journal") or written.get("journal") or []
        self.assertIn("dock-barrel", [str(item) for item in held])
        self.assertIn("dock-barrel", {row["id"] for row in engine.journal_for("pc")})

    def test_an_authored_fog_toll_is_looked_up_on_the_pin(self):
        from unittest.mock import patch
        from tests.test_dicebound import warp

        _, engine, _ = dock()
        warp(engine, "the-causeway")
        engine.roller = FakeRoller(faces=[1, 1, 1, 1])
        with patch("dmcore.environment.sanity_per_round", return_value=0):
            execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
        self.assertEqual(engine._resolve("pc").data["sanity"], 9)
        charge = next(
            row for row in engine.campaign.runtime["dicebound"]["document"]["procedures"]
            if row["id"] == "charge_sanity"
        )
        sanity = [
            step for step in charge["steps"]
            if step.get("op") == "adjust" and step.get("resource") == "sanity"
        ]
        self.assertEqual(len(sanity), 1)
        self.assertEqual(sanity[0].get("amount"), {"ref": "toll"})
        fog = next(
            row for row in engine.campaign.runtime["dicebound"]["document"]["values"]
            if row["id"] == "sanity_fog"
        )
        self.assertEqual(fog["initial"], -1)

    def test_the_third_clock_round_writes_captain_left_on_the_pin(self):
        _, engine, _ = dock(armed=True)
        execute_action({"type": "equip", "actor": "pc", "item": "lantern"}, engine)
        for _ in range(3):
            engine.roller = FakeRoller(faces=[1, 1, 1, 1])
            execute_action({"type": "roll_round", "actor": "pc"}, engine)
        self.assertEqual(engine.captain_state("pc"), "left")
        self.assertEqual(
            engine.campaign.procedure_state["values"]['["pc", "captain_left"]'],
            1,
        )

    def test_a_hurt_face_writes_hit_points_on_the_pin(self):
        _, engine, _ = dock(armed=True)
        execute_action({"type": "equip", "actor": "pc", "item": "lantern"}, engine)
        pc = engine._resolve("pc")
        glass = next(die for die in pc.data["dice"] if die.get("id") == "glass")
        index = next(i for i, face in enumerate(glass["faces"]) if not normalise_face(face))
        pc.data["hurt_faces"] = [{"die": "glass", "index": index}]
        engine.roller = FakeRoller(faces=[1, index + 1, 18])
        execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
        self.assertEqual(pc.hp, 14)
        self.assertEqual(engine.campaign.procedure_state["values"]['["pc", "hp"]'], 14)

    def test_the_bargain_die_faces_come_from_the_pin(self):
        from tests.test_dicebound import go

        _, engine, _ = dock()
        engine.campaign.current_location = "the-town-square"
        engine.campaign.entity("the-curio-shop-keeper").data["location"] = "the-town-square"
        engine.campaign.entity("pc").data["location"] = "the-town-square"
        engine.add_item("pc", "red-seal-scrap")
        execute_action({"type": "quilp_bargain", "actor": "pc"}, engine)
        document = engine.campaign.runtime["dicebound"]["document"]
        authored = next(row for row in document["dice"] if row["id"] == "ember")
        held = engine._resolve("pc").data["dice"][4]
        self.assertEqual(held["id"], "ember")
        self.assertEqual(
            [normalise_face(face) for face in held["faces"]],
            [normalise_face(face) for face in authored["faces"]],
        )

    def test_study_copies_the_pin_omen_and_total(self):
        _, engine, _ = dock()
        engine.glance("pc")
        pc = engine._resolve("pc")
        pc.data["pool"] = {"Vision": 1}
        pc.data["ailments"] = [{"id": "omen", "does": "d20-2"}]
        engine.roller = FakeRoller(faces=[10])
        missed = execute_action({"type": "study", "actor": "pc", "feature": "barrel"}, engine)
        gate = missed.get("gate") or {}
        self.assertEqual(gate.get("omen"), 2)
        self.assertEqual(gate.get("total"), 10 + int(gate.get("proficiency") or 0) - 2)
        self.assertEqual(
            engine.campaign.procedure_state["values"]['["pc", "omen"]'],
            2,
        )

    def test_a_glance_body_shot_is_scaled_on_the_pin(self):
        _, engine, _ = dock(armed=True)
        boss = engine._resolve("enemy-The Bell-Horror")
        boss.data["location"] = "the-dock"
        boss.data["hp"] = 20
        pc = engine._resolve("pc")
        engine.equip("pc", "knife")
        pc.data["hand_ready"] = {"knife": 0}
        engine._ensure_fight(pc)
        pc.data["pool"] = {"Finesse": 2, "Brawn": 2}
        engine.roller = FakeRoller(faces=[20, 4])
        body = engine.use_ability("pc", "knife", "hard_stab", target="The Sealed Abomata")
        self.assertTrue(body.get("glancing"))
        self.assertEqual(body.get("damage"), 3)
        self.assertEqual(boss.hp, 17)
        self.assertEqual(
            engine.campaign.procedure_state["values"]['["pc", "scaled_damage"]'],
            3,
        )

    def test_a_status_clock_beat_writes_the_ailment_from_the_pin(self):
        from dmcore import clocks as clocklib

        _, engine, _ = dock(armed=True)
        execute_action({"type": "equip", "actor": "pc", "item": "lantern"}, engine)
        here = engine.campaign.entities[engine.campaign.current_location]
        if here.data.get("clock") and not here.data.get("clocks"):
            here.data["clocks"] = clocklib.legacy_place_clocks(here.data.get("clock"))
        clock = next(
            row for row in here.data["clocks"]
            if str(row.get("shape") or "schedule") == "schedule"
        )
        clock["beats"][0] = {
            "after": 1, "op": "status", "status": "Shaken",
            "text": "The piles groan.",
        }
        engine.roller = FakeRoller(faces=[1, 1, 1, 1])
        execute_action({"type": "roll_round", "actor": "pc"}, engine)
        names = [str(row.get("name") or "") for row in engine._ailments(engine._resolve("pc"))]
        self.assertIn("Shaken", names)
        self.assertEqual(
            engine.campaign.procedure_state["values"]['["pc", "status_on"]'],
            1,
        )

    def test_a_fist_copies_the_pin_foe_hit_points(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        foe = townsman_here(engine)
        pc.data["pool"] = {"Brawn": 2}
        engine.roller = FakeRoller(faces=[15])
        struck = execute_action(
            {"type": "strike", "actor": "pc", "target": "red townsman", "attribute": "Brawn"},
            engine,
        )
        self.assertTrue(struck["hit"])
        self.assertEqual(foe.hp, 5)
        self.assertEqual(engine.campaign.procedure_state["values"]['["pc", "hp"]'], pc.hp)
        self.assertNotEqual(engine.campaign.procedure_state["values"]['["pc", "hp"]'], foe.hp)

    def test_direct_begin_pending_attack_uses_the_pin(self):
        _, engine, _ = dock()
        _wake(engine)
        pc = engine._resolve("pc")
        engine.roller = FakeRoller(faces=[6, 6])
        pending = engine.begin_pending_attack(pc, "enemy-Red Townsman")
        self.assertIsNotNone(pending)
        self.assertEqual(pending.get("attack_id"), "heavy-blow")
        self.assertTrue(engine.campaign.procedure_state)

    def test_defeat_unlocks_the_journal_from_the_written_zone(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        foe = townsman_here(engine, hp=1)
        book = list(pc.data.get("journal_book") or [])
        book.append({
            "id": "townsman-down",
            "text": "The townsman is down.",
            "unlock": {"on": "defeat", "enemy": foe.id},
        })
        pc.data["journal_book"] = book
        pc.data["pool"] = {"Brawn": 2}
        engine.roller = FakeRoller(faces=[15])
        execute_action(
            {"type": "strike", "actor": "pc", "target": "red townsman", "attribute": "Brawn"},
            engine,
        )
        self.assertEqual(foe.hp, 0)
        written = (engine.campaign.procedure_state or {}).get("zones") or {}
        held = written.get("pc/journal") or written.get("journal") or []
        self.assertIn("townsman-down", [str(item) for item in held])
        self.assertIn("townsman-down", {row["id"] for row in engine.journal_for("pc")})

    def test_the_pin_reads_the_authored_light_without_the_host_ladder(self):
        from unittest.mock import patch
        from tests.test_dicebound import go

        _, engine, _ = dock()
        go(engine, "the-causeway")
        before = int(engine._resolve("pc").data.get("sanity") or 0)
        engine.roller = FakeRoller(faces=[1, 1, 1, 1])
        with patch("dmcore.environment.place_light", return_value=1), patch(
            "dmcore.environment.level_for", return_value="lit",
        ):
            execute_action({"type": "roll_round", "actor": "pc", "tick_clock": False}, engine)
        self.assertLess(int(engine._resolve("pc").data.get("sanity") or 0), before)
        self.assertEqual(
            engine.campaign.procedure_state["values"]['["pc", "light_level"]'],
            -1,
        )

    def test_an_overlay_rebuilds_the_pin_with_renamed_resources(self):
        from copy import deepcopy
        from unittest.mock import patch
        from dmcore.dicebound_play import catalog_document
        from dmcore.procedures import ProcedureError, normalize
        from dmcore.systems import profile_for

        profile = deepcopy(profile_for("dicebound"))
        renamed = ["Might", "Grace", "Sight", "Memory"]
        profile["attributes"] = list(renamed)
        profile.setdefault("rules", {})
        profile["rules"]["attributes"] = list(renamed)
        profile["rules"]["fist_attributes"] = ["Might", "Grace"]
        profile["rules"]["recall_cost"] = {"Memory": 1}
        document = catalog_document(profile)
        ids = [row["id"] for row in document["resources"]]
        for name in renamed:
            self.assertIn(name, ids)
        self.assertNotIn("Brawn", ids)
        strikes = [row["id"] for row in document["procedures"] if str(row["id"]).startswith("strike_")]
        self.assertEqual(strikes, ["strike_might", "strike_grace"])
        normalize(document)

        broken = catalog_document()
        rename = {"Brawn": "Might", "Finesse": "Grace", "Vision": "Sight", "Insight": "Memory"}
        for row in broken["resources"]:
            if row["id"] in rename:
                row["id"] = rename[row["id"]]
        with self.assertRaises(ProcedureError):
            normalize(broken)

        from pathlib import Path
        from dmcore.scenario import load_scenario
        from tests.test_dicebound import DOCK

        scenario = load_scenario(str(Path(__file__).resolve().parents[1] / DOCK))
        with patch("dmcore.systems.profile_for", return_value=profile):
            campaign = scenario.build_campaign("overlay-dock")
        held = campaign.runtime["dicebound"]["document"]
        self.assertIn("Might", [row["id"] for row in held["resources"]])
        self.assertIn("strike_might", [row["id"] for row in held["procedures"]])

    def test_an_unrelated_pool_key_does_not_spend_the_actor(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        townsman_here(engine)
        pc.data["pool"] = {"Brawn": 1, "Tide": 9}
        engine.roller = FakeRoller(faces=[15])
        execute_action(
            {"type": "strike", "actor": "pc", "target": "red townsman", "attribute": "Brawn"},
            engine,
        )
        self.assertEqual(pc.data.get("pool"), {"Tide": 9})

    def test_a_foe_that_is_not_here_leaves_the_pool_unchanged(self):
        _, engine, _ = dock()
        pc = engine._resolve("pc")
        foe = townsman_here(engine)
        foe.data["location"] = "the-causeway"
        pc.data["pool"] = {"Brawn": 2}
        before_hp = foe.hp
        with self.assertRaises(EngineError):
            execute_action(
                {"type": "strike", "actor": "pc", "target": "red townsman", "attribute": "Brawn"},
                engine,
            )
        self.assertEqual(pc.data.get("pool"), {"Brawn": 2})
        self.assertEqual(foe.hp, before_hp)


def json_view(view, document):
    held = dict(view)
    held["procedures"] = list(document.get("procedures") or [])
    return held


if __name__ == "__main__":
    unittest.main()
