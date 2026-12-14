"""Entity clocks, world catalog, climate ops, chance, blocked_by, stingers."""

from copy import deepcopy

from dmcore import clocks as clocklib
from dmcore import world as worlds
from dmcore.engine import EngineError
from dmcore.state import Entity

from ._util import BaseTest, FakeRoller
from .test_dicebound import dock, townsman_here


class TestWorldCatalog(BaseTest):
    def test_normalize_seeds_trigger_kinds_and_climates(self):
        catalog = worlds.normalize_world({})
        self.assertIn("lit", catalog["climates"])
        self.assertIn("place_round", catalog["trigger_kinds"])
        self.assertIn("break_item", catalog["clock_ops"])
        self.assertEqual(catalog["climates"]["fog"]["severity"], 1)

    def test_dicebound_profile_carries_world(self):
        from dmcore.systems import profile_for

        profile = profile_for("dicebound")
        world = worlds.normalize_world(profile.get("world"))
        self.assertIn("item_use", world["trigger_kinds"])
        self.assertIn("climate", world["clock_ops"])


class TestTriggerMatch(BaseTest):
    def test_move_and_stat_below(self):
        self.assertTrue(clocklib.match_trigger(
            {"kind": "move", "to": "the-causeway"},
            {"kind": "move", "from": "the-dock", "to": "the-causeway"},
        ))
        self.assertFalse(clocklib.match_trigger(
            {"kind": "move", "to": "the-crypt"},
            {"kind": "move", "to": "the-causeway"},
        ))
        self.assertTrue(clocklib.match_trigger(
            {"kind": "stat_below", "stat": "hp", "value": 3},
            {"kind": "stat_below", "stat": "hp", "value": 2},
        ))
        self.assertFalse(clocklib.match_trigger(
            {"kind": "stat_below", "stat": "hp", "value": 3},
            {"kind": "stat_below", "stat": "hp", "value": 5},
        ))

    def test_any_combinator(self):
        self.assertTrue(clocklib.match_trigger(
            {"any": [{"kind": "event", "event": "fog"}, {"kind": "manual"}]},
            {"kind": "event", "event": "fog"},
        ))


class TestLegacyMigration(BaseTest):
    def test_legacy_place_clock_becomes_schedule(self):
        clocks = clocklib.legacy_place_clocks([
            {"after_round": 3, "do": "cast_off", "text": "Gone."},
            {"after_round": 4, "do": "climate", "climate": "fog", "stinger": "fog.mp3"},
        ])
        self.assertEqual(len(clocks), 1)
        self.assertEqual(clocks[0]["shape"], "schedule")
        self.assertEqual(clocks[0]["beats"][1]["climate"], "fog")
        self.assertEqual(clocks[0]["beats"][1]["stinger"], "fog.mp3")


class TestDockClimateAndBlocked(BaseTest):
    def test_fog_rolls_in_after_cast_off(self):
        _, eng, _ = dock(armed=True)
        eng.equip("pc", "lantern")
        eng.roller = FakeRoller(faces=[1] * 12)
        place = eng.campaign.entities["the-dock"]
        self.assertEqual(place.data.get("environment"), "lit")
        for _ in range(3):
            eng.roll_round("pc")
        self.assertEqual(eng.captain_state("pc"), "left")
        eng.roll_round("pc")  # climate → fog, layered over the lit dock
        self.assertEqual(place.data.get("environment"), "lit")
        self.assertEqual(place.data.get("weather"), ["fog"])
        reading = eng.light_reading("pc")
        self.assertEqual((reading["place"], reading["light"], reading["level"]), (-1, 1, "dim"))
        rolled = next(r for r in reversed(eng._results) if r.get("kind") == "roll_round")
        self.assertIn("fog", (rolled.get("clock") or "").lower())
        clock_rows = [r for r in eng._results if r.get("kind") == "clock" and r.get("op") == "climate"]
        self.assertTrue(clock_rows)
        self.assertEqual(clock_rows[-1].get("sfx"), "fog-roll.mp3")

    def test_barrel_blocked_until_lantern_taken(self):
        _, eng, _ = dock()
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        with self.assertRaises(EngineError) as caught:
            eng.examine("pc", "barrel")
        self.assertIn("lantern", str(caught.exception).lower())
        eng._scene(eng._resolve("pc"), create=True)["revealed"] = ["lantern", "crowbar"]
        eng.take("pc", "lantern")
        with self.assertRaises(EngineError) as caught:
            eng.examine("pc", "barrel")
        self.assertIn("Iron Wedge", str(caught.exception))


class TestChanceAndItemClock(BaseTest):
    def test_chance_miss_skips_op(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        knife = Entity(
            id="knife-edge-test",
            kind="item",
            name="Knife",
            data={
                "held_by": "pc",
                "clocks": [{
                    "id": "edge",
                    "type": "item",
                    "shape": "progress",
                    "when": {"kind": "item_use"},
                    "maximum": 1,
                    "current": 0,
                    "on_fill": {
                        "op": "break_item",
                        "chance": 0.01,
                        "miss_text": "The blade holds.",
                        "text": "Snaps.",
                        "stinger": "snap.mp3",
                        "chance_refund": True,
                    },
                }],
            },
        )
        eng.campaign.entities[knife.id] = knife
        eng.roller = FakeRoller(faces=[100])
        rows = eng.emit_clock_event("item_use", actor=pc, item=knife.id)
        self.assertTrue(rows)
        self.assertTrue(rows[-1].get("chance_miss"))
        self.assertIn("holds", (rows[-1].get("clock") or "").lower())
        self.assertFalse(knife.data.get("broken"))

    def test_item_use_break_on_fill(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        knife = Entity(
            id="knife-break-test",
            kind="item",
            name="Knife",
            data={
                "held_by": "pc",
                "clocks": [{
                    "id": "edge",
                    "type": "item",
                    "shape": "progress",
                    "when": {"kind": "item_use"},
                    "maximum": 1,
                    "current": 0,
                    "on_fill": {"op": "break_item", "text": "The Fisher's Knife snaps."},
                }],
            },
        )
        eng.campaign.entities[knife.id] = knife
        pc.data["hands"] = [knife.id]
        eng.roller = FakeRoller(faces=[1] * 4)
        rows = eng.emit_clock_event("item_use", actor=pc, item=knife.id)
        self.assertTrue(knife.data.get("broken"))
        self.assertIn("snaps", (rows[-1].get("clock") or "").lower())


class TestStatAndAttackClocks(BaseTest):
    def test_stat_below_edge_fires_once(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        enemy = Entity(
            id="foe-enrage",
            kind="enemy",
            name="Foe",
            data={
                "hp": 5,
                "max_hp": 5,
                "clocks": [{
                    "id": "enrage",
                    "type": "battle",
                    "shape": "schedule",
                    "when": {"kind": "stat_below", "stat": "hp", "value": 3, "who": "self"},
                    "beats": [{"after": 1, "op": "note", "text": "Eyes go red."}],
                }],
            },
        )
        eng.campaign.entities[enemy.id] = enemy
        eng.roller = FakeRoller(faces=[1] * 8)
        first = eng.emit_clock_event(
            "stat_below", actor=pc, entity=enemy.id, stat="hp", value=2,
        )
        self.assertTrue(any("red" in (r.get("clock") or "").lower() for r in first))
        second = eng.emit_clock_event(
            "stat_below", actor=pc, entity=enemy.id, stat="hp", value=1,
        )
        self.assertFalse(any("red" in (r.get("clock") or "").lower() for r in second))

    def test_killing_townsman_clears_dock_fog(self):
        _, eng, _ = dock(armed=True)
        place = eng.campaign.entities["the-dock"]
        place.data["environment"] = "fog"
        foe = townsman_here(eng, hp=3)
        clocks = foe.data.get("clocks") or []
        self.assertTrue(any(c.get("id") == "fog-lifts" for c in clocks if isinstance(c, dict)))
        eng.roller = FakeRoller(faces=[1] * 8)
        eng.apply_damage(foe.id, 3, source="test")
        self.assertEqual(foe.hp, 0)
        self.assertEqual(place.data.get("environment"), "lit")
        self.assertTrue(
            any(
                r.get("kind") == "clock" and "fog thins" in (r.get("line") or "").lower()
                for r in eng._results
            )
        )


class TestStudioAuthorClocks(BaseTest):
    def test_board_writes_climate_and_blocked_by(self):
        from dmcore.studio_author import board_changes

        current = {
            "locations": [{
                "id": "dock",
                "name": "Dock",
                "environment": "dim",
                "clock": [{"after_round": 1, "do": "note", "text": "A"}],
                "features": [{"id": "barrel", "name": "Barrel"}],
            }],
        }
        before = {
            "title": "T", "starting": "dock", "ruleset": "dicebound",
            "description": "", "setup": "", "voice": "", "art": "",
            "places": [{
                "id": "dock", "name": "Dock", "description": "",
                "climate": "dim", "clock": [
                    {"after_round": "1", "verb": "note", "encounter": "", "text": "A",
                     "climate": "", "stinger": "", "chance": "", "miss_text": ""},
                ],
                "features": [{
                    "id": "barrel", "name": "Barrel", "text": "", "words": "",
                    "hidden": False, "requires_item": "", "blocked_by": "",
                    "wake_encounter": "",
                    "check": {"ability": "", "tag": "", "dc": "", "partial": ""},
                    "prose": {"fail": "", "partial": "", "open": ""},
                    "fail_sound": {"file": "", "gain": ""},
                    "partial_sound": {"file": "", "gain": ""},
                    "open_sound": {"file": "", "gain": ""},
                }],
                "layers": [], "doors": [], "ambience_triggers": [], "exits": [],
            }],
            "items": [], "people": [], "facts": [], "threats": [],
            "sheets": [{"id": "pc", "name": "PC", "note": ""}],
            "aims": [],
        }
        after = deepcopy(before)
        after["places"][0]["climate"] = "lit"
        after["places"][0]["clock"][0]["verb"] = "climate"
        after["places"][0]["clock"][0]["climate"] = "fog"
        after["places"][0]["clock"][0]["stinger"] = "fog-roll.mp3"
        after["places"][0]["features"][0]["blocked_by"] = "lantern"
        after["places"][0]["features"][0]["requires_item"] = "crowbar"
        changed = board_changes(current, before, after)
        loc = changed["locations"][0]
        self.assertEqual(loc["environment"], "lit")
        self.assertEqual(loc["clock"][0]["do"], "climate")
        self.assertEqual(loc["clock"][0]["climate"], "fog")
        self.assertEqual(loc["clock"][0]["stinger"], "fog-roll.mp3")
        self.assertEqual(loc["features"][0]["blocked_by"], "lantern")
        self.assertEqual(loc["features"][0]["requires_item"], "crowbar")
