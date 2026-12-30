"""The dock lantern: a pickup persists, its light reaches the Vision gate, and a
refused look reads as plain language. Talking to someone never spends Vision.

In Dicebound, Vision is a die face in the round's pool. A carried lantern
downgrades fog/darkness for the DC; it does not add a Vision die.
"""
import os
import tempfile

from dmcore import environment
from dmcore.engine import Engine, EngineError, UnaffordableError, player_rejection
from dmcore.graph import refresh_object_edges
from dmcore.provider import ScriptedProvider
from dmcore.session import Session, execute_action
from dmcore.state import StateStore
from ._util import BaseTest, FakeRoller, make_campaign

DOCK = "tests/python_games/scenarios/nightmare_dicebound.yaml"


def _take_lantern(eng):
    execute_action({"type": "glance", "actor": "pc"}, eng)
    execute_action({"type": "take", "actor": "pc", "item": "lantern"}, eng)


class TestLanternPickupPersists(BaseTest):
    def test_taken_lantern_survives_reload_and_lights_the_fog(self):
        with tempfile.TemporaryDirectory() as d:
            db = os.path.join(d, "dock.sqlite")
            _sc, eng, store = make_campaign(DOCK, db=db)
            _take_lantern(eng)
            cid = eng.campaign.id
            store.close()

            store2 = StateStore(db)
            try:
                eng2 = Engine(store2.load_campaign(cid), store=store2,
                              roller=FakeRoller([15]))
                pc = eng2.campaign.entities["pc"]
                lantern = eng2.campaign.entities["lantern"]
                self.assertIn("lantern", eng2._hands(pc))
                self.assertEqual(lantern.data.get("held_by"), "pc")
                self.assertIsNone(lantern.data.get("at"))
                self.assertTrue(any(e.src == "pc" and e.dst == "lantern" and e.relation == "holds"
                                    for e in eng2.campaign.edges))
                self.assertFalse(any(e.src == "lantern" and e.relation == "placed_on"
                                     for e in eng2.campaign.edges))

                # The fog beat rolls in: the carried lantern cancels its Vision penalty.
                eng2.campaign.entities[eng2.campaign.current_location].data["environment"] = "fog"
                self.assertEqual(eng2._actor_light_tier(pc), 2)
                self.assertEqual(eng2._environment_vision_mod(pc), 0)

                pc.data["pool"] = {"Vision": 1}
                out = execute_action({"type": "look", "actor": "pc"}, eng2)
                self.assertEqual(out["kind"], "look")
                self.assertEqual(out["gate"]["env_mod"], 0)
            finally:
                store2.close()

    def test_a_lantern_moved_to_the_pack_no_longer_blocks_the_barrel(self):
        _sc, eng, _ = make_campaign(DOCK)
        _take_lantern(eng)
        pc = eng.campaign.entities["pc"]
        # Stow it: out of hand, still carried. Its authored ``feature`` key remains.
        pc.data["hands"] = []
        refresh_object_edges(eng.campaign, "lantern")
        self.assertEqual(eng.campaign.entities["lantern"].data.get("feature"), "barrel")
        eng.roller = FakeRoller([1])
        pc.data["pool"] = {"Brawn": 1}
        try:
            execute_action({"type": "examine", "actor": "pc", "feature": "barrel"}, eng)
        except Exception as e:  # other refusals (crowbar, dice) are fine here
            self.assertNotIn("take the Dock Lantern first", str(e))


class TestPlainRejection(BaseTest):
    def test_unaffordable_look_reads_as_plain_language(self):
        err = UnaffordableError("pc", "The Slipway", "look", ["Vision"])
        self.assertIn("cannot afford", str(err))  # the log keeps the engine reason
        line = player_rejection(err)
        self.assertNotIn("afford", line)
        self.assertNotIn("Rejected", line)
        self.assertNotIn("'look'", line)
        self.assertNotIn("Slipway", line)
        self.assertIn("Vision", line)
        self.assertIn("next round", line)

    def test_session_rejection_carries_the_player_line(self):
        sc, eng, _ = make_campaign(DOCK)
        eng._resolve("pc").data["pool"] = {"Brawn": 2}
        eng.roller = FakeRoller()
        provider = ScriptedProvider(responses=[
            '```json\n{"actions": [{"type": "look", "actor": "pc"}]}\n```',
        ])
        tr = Session(sc, eng, provider=provider, manual=False).turn("I search the fog.")
        self.assertEqual(len(tr.rejections), 1)
        rej = tr.rejections[0]
        self.assertIn("cannot afford", rej["reason"])
        self.assertNotIn("afford", rej["player"])
        self.assertIn("look harder", rej["player"])


class TestSocialAskIsNotALook(BaseTest):
    """Talking costs no Vision (Dicebound: look spends Vision; talk spends nothing)."""

    def _ask(self, text, model_actions):
        sc, eng, _ = make_campaign(DOCK)
        _take_lantern(eng)
        eng.campaign.entities[eng.campaign.current_location].data["environment"] = "darkness"
        eng._resolve("pc").data["pool"] = {"Brawn": 2}  # no Vision this round
        eng.roller = FakeRoller()
        provider = ScriptedProvider(responses=[
            "He shifts on the thwart.\n\n```json\n"
            f'{{"actions": {model_actions}}}\n```',
        ])
        return eng, Session(sc, eng, provider=provider, manual=False).turn(text)

    def test_asking_the_skiffman_in_the_dark_is_not_blocked_by_look(self):
        eng, tr = self._ask(
            "Ask the Skiffman if he has anything to help with my investigation",
            '[{"type": "look", "actor": "pc"}, {"type": "talk", "actor": "pc", "topic": "ask"}]',
        )
        self.assertFalse(any((rj.get("action") or {}).get("type") == "look"
                             for rj in tr.rejections), tr.rejections)
        self.assertNotIn("look", [r.get("kind") for r in tr.results])
        self.assertIn("talk", [r.get("kind") for r in tr.results])
        self.assertEqual(eng._resolve("pc").data.get("pool"), {"Brawn": 2})

    def test_searching_yourself_still_looks(self):
        eng, tr = self._ask(
            "I search the planks for anything hidden",
            '[{"type": "look", "actor": "pc"}]',
        )
        self.assertTrue(any((rj.get("action") or {}).get("type") == "look"
                            for rj in tr.rejections))


class TestEnvironmentLight(BaseTest):
    """D-018 as a Light value: darkness -2, fog -1, dim 0, lit +1, plus the
    strongest active source. Carried light lifts a place no higher than dim."""

    LANTERN = [{"name": "Dock Lantern", "light": 2, "held": True}]
    CANDLE = [{"name": "Candle", "light": 1, "held": True}]

    def test_the_scale(self):
        self.assertEqual({s: environment.light_value(s)
                          for s in ("pitch", "darkness", "fog", "dim", "lit")},
                         {"pitch": -3, "darkness": -2, "fog": -1, "dim": 0, "lit": 1})
        self.assertIsNone(environment.light_value(""))

    def test_sums_and_levels(self):
        cases = [
            ("fog", (), self.LANTERN, 1, "dim"),
            ("darkness", (), self.LANTERN, 0, "dim"),
            ("darkness", (), self.CANDLE, -1, "fog"),
            ("darkness", (), [], -2, "darkness"),
            ("fog", (), [], -1, "fog"),
            ("lit", (), self.LANTERN, 3, "lit"),
            ("darkness", ("fog",), [], -3, "pitch"),
            ("darkness", ("fog",), self.LANTERN, -1, "fog"),
            ("darkness", ("fog",), self.LANTERN + self.CANDLE, 0, "dim"),
            ("lit", ("fog",), [], -1, "fog"),           # fog smothers daylight
            ("lit", ("fog",), self.LANTERN, 1, "dim"),  # the Slipway after round 4
            ("fog", ("fog",), [], -1, "fog"),           # fog over fog counts once
        ]
        for status, weather, sources, light, level in cases:
            reading = environment.light_reading(status, sources, weather=weather)
            self.assertEqual((reading["light"], reading["level"]), (light, level),
                             (status, weather, [s["name"] for s in sources]))

    def test_totals_below_pitch_play_as_pitch(self):
        reading = environment.light_reading("pitch", [], weather=("fog",))
        self.assertEqual((reading["light"], reading["level"]), (-4, "pitch"))
        self.assertEqual(environment.vision_modifier("pitch", 0, weather=("fog",)), 3)
        self.assertEqual(environment.sanity_per_round("darkness", 0, weather=("fog",)), -3)

    def test_held_sources_stack(self):
        reading = environment.light_reading("darkness", self.LANTERN + self.CANDLE)
        self.assertEqual((reading["added"], reading["light"], reading["level"]), (3, 1, "dim"))

    def test_room_sources_count_only_the_strongest(self):
        room = [{"name": "Brazier", "light": 2}, {"name": "Taper", "light": 1}]
        reading = environment.light_reading("darkness", room)
        self.assertEqual(reading["added"], 2)
        taper = next(p for p in reading["parts"] if p["label"] == "Taper")
        self.assertEqual((taper["light"], taper.get("note")), (0, "outshone"))
        # A held source adds on top of the strongest room source.
        both = environment.light_reading("darkness", room + self.CANDLE, weather=("fog",))
        self.assertEqual((both["added"], both["light"], both["level"]), (3, 0, "dim"))

    def test_unlit_sources_add_nothing(self):
        out = [{"name": "Dock Lantern", "light": 2, "held": True, "lit": False}]
        reading = environment.light_reading("darkness", out + self.CANDLE)
        self.assertEqual((reading["added"], reading["light"]), (1, -1))
        lantern = next(p for p in reading["parts"] if p["label"] == "Dock Lantern")
        self.assertEqual((lantern["light"], lantern.get("note")), (0, "unlit"))
        self.assertEqual(environment.light_tier_of_item({"light": 2, "lit": False}), 0)

    def test_effects_follow_the_level(self):
        self.assertEqual(environment.vision_modifier("fog", 2), 0)
        self.assertEqual(environment.sanity_per_round("fog", 2), 0)
        self.assertEqual(environment.vision_modifier("fog", 0), 1)
        self.assertEqual(environment.sanity_per_round("fog", 0), -1)
        self.assertEqual(environment.vision_modifier("darkness", 1), 1)
        self.assertEqual(environment.sanity_per_round("darkness", 1), -1)

    def test_slipway_in_fog_with_the_lantern_reads_light_1_dim(self):
        _sc, eng, _ = make_campaign(DOCK)
        here = eng.campaign.entities[eng.campaign.current_location]
        self.assertEqual(eng.light_reading("pc")["level"], "lit")
        _take_lantern(eng)
        here.data["weather"] = ["fog"]  # the round-4 clock beat
        reading = eng.light_reading("pc")
        self.assertEqual((reading["status"], reading["place"], reading["light"], reading["level"]),
                         ("lit", -1, 1, "dim"))
        self.assertEqual(reading["source"]["id"], "lantern")
        pc = eng.campaign.entities["pc"]
        self.assertEqual(eng._environment_vision_mod(pc), 0)
        # Stowed in the pack it no longer shines: fog reads Light -1 again.
        pc.data["hands"] = []
        self.assertEqual(eng.light_reading("pc")["light"], -1)
        self.assertEqual(eng._environment_vision_mod(pc), 1)

    def test_put_out_and_relight_the_lantern(self):
        _sc, eng, _ = make_campaign(DOCK)
        here = eng.campaign.entities[eng.campaign.current_location]
        _take_lantern(eng)
        here.data["weather"] = ["fog"]
        out = execute_action({"type": "extinguish", "actor": "pc", "item": "lantern"}, eng)
        self.assertTrue(out["ok"], out)
        self.assertFalse(out["lit"])
        self.assertEqual((out["light"], out["level"]), (-1, "fog"))
        self.assertIs(eng.campaign.entities["lantern"].data["lit"], False)
        with self.assertRaises(EngineError):
            eng.extinguish("pc", "lantern")
        # No matches, no other flame: refused in plain words.
        self.assertFalse(eng.can_relight("pc", "lantern"))
        with self.assertRaises(EngineError) as refused:
            eng.relight("pc", "lantern")
        self.assertEqual(refused.exception.player_message, "You have nothing to light it with.")
        self.assertIs(eng.campaign.entities["lantern"].data["lit"], False)
        # The Inn Matchbook kindles; carrying it is enough (no use is spent).
        self.assertTrue(eng.campaign.entities["inn-matchbook"].data.get("kindles"))
        eng.campaign.entities["pc"].inventory.append({"id": "inn-matchbook", "name": "Inn Matchbook"})
        self.assertTrue(eng.can_relight("pc", "lantern"))
        lit = execute_action({"type": "relight", "actor": "pc", "item": "lantern"}, eng)
        self.assertTrue(lit["ok"], lit)
        self.assertEqual(lit["with"], "inn-matchbook")
        self.assertEqual((lit["light"], lit["level"]), (1, "dim"))

    def test_another_flame_in_the_room_can_light_it(self):
        from dmcore.state import Entity
        _sc, eng, _ = make_campaign(DOCK)
        _take_lantern(eng)
        eng.extinguish("pc", "lantern")
        brazier = Entity(id="brazier", kind="object", name="Brazier",
                         data={"at": eng.campaign.current_location, "light": 1})
        eng.campaign.entities["brazier"] = brazier
        lit = eng.relight("pc", "lantern")
        self.assertEqual((lit["with"], lit["note"]), ("brazier", "You light the Dock Lantern from the Brazier."))
        # An unlit flame lights nothing.
        eng.extinguish("pc", "lantern")
        brazier.data["lit"] = False
        self.assertFalse(eng.can_relight("pc", "lantern"))

    def test_saying_blow_out_the_lantern_puts_it_out(self):
        from dmcore.session import _light_change_asked
        _sc, eng, _ = make_campaign(DOCK)
        _take_lantern(eng)
        self.assertEqual(_light_change_asked(eng, "I blow out the lantern.", "pc"),
                         ("extinguish", "lantern"))
        self.assertIsNone(_light_change_asked(eng, "I relight the lantern.", "pc"))
        eng.extinguish("pc", "lantern")
        self.assertEqual(_light_change_asked(eng, "I relight it.", "pc"), ("relight", "lantern"))
        self.assertIsNone(_light_change_asked(eng, "I look at the light on the water.", "pc"))

    def test_light_climate_clears_weather(self):
        _sc, eng, _ = make_campaign(DOCK)
        here = eng.campaign.entities[eng.campaign.current_location]
        pc = eng.campaign.entities["pc"]
        scene = eng._scene(pc, create=True)
        eng._run_clock_beat(pc, scene, {"do": "climate", "climate": "darkness"}, here)
        eng._run_clock_beat(pc, scene, {"do": "climate", "climate": "fog"}, here)
        eng._run_clock_beat(pc, scene, {"do": "climate", "climate": "fog"}, here)
        self.assertEqual((here.data["environment"], here.data["weather"]), ("darkness", ["fog"]))
        # The lantern still burning on the barrel is a room source: -3 + 2.
        self.assertEqual(eng.light_reading("pc")["level"], "fog")
        eng.extinguish("pc", "lantern")
        reading = eng.light_reading("pc")
        self.assertEqual((reading["light"], reading["level"]), (-3, "pitch"))
        self.assertEqual(eng._environment_vision_mod(pc), 3)
        eng._run_clock_beat(pc, scene, {"do": "climate", "climate": "lit"}, here)
        self.assertEqual(here.data["environment"], "lit")
        self.assertNotIn("weather", here.data)
        self.assertEqual(eng.light_reading("pc")["level"], "lit")


class TestUnblockedFeatureText(BaseTest):
    def test_barrel_text_changes_once_the_lantern_is_taken(self):
        _sc, eng, _ = make_campaign(DOCK)
        barrel = next(f for f in eng._here_features() if f.get("id") == "barrel")
        self.assertIn("sits on", eng.feature_text(barrel))
        before = execute_action({"type": "glance", "actor": "pc"}, eng)
        self.assertIn("sits on", before["note"])
        execute_action({"type": "take", "actor": "pc", "item": "lantern"}, eng)
        self.assertEqual(eng.feature_text(barrel), barrel["text_unblocked"])
        self.assertNotIn("sits on", eng._seen_place_prose(eng._scene(eng.campaign.entities["pc"])))

    def test_no_alternate_keeps_the_authored_text(self):
        _sc, eng, _ = make_campaign(DOCK)
        barrel = dict(next(f for f in eng._here_features() if f.get("id") == "barrel"))
        barrel.pop("text_unblocked", None)
        _take_lantern(eng)
        self.assertEqual(eng.feature_text(barrel), barrel["text"])

    def test_studio_board_saves_the_field(self):
        from copy import deepcopy
        from dmcore.studio_author import board_changes
        feature = {"id": "barrel", "name": "Barrel", "text": "Lantern on top.",
                   "blocked_by": "lantern", "check": {}, "prose": {}}
        current = {"locations": [{"id": "dock", "name": "Dock", "features": [dict(feature)]}]}
        place = {"id": "dock", "name": "Dock", "description": "", "features": [feature],
                 "clock": [], "layers": [], "ambience_triggers": [], "exits": [], "doors": []}
        before = {"title": "T", "starting": "dock", "ruleset": "dicebound", "description": "",
                  "setup": "", "voice": "", "places": [place], "people": [], "items": [],
                  "facts": [], "threats": [], "sheets": [], "aims": []}
        after = deepcopy(before)
        after["places"][0]["features"][0]["text_unblocked"] = "A pale ring where it stood."
        saved = board_changes(current, before, after)["locations"][0]["features"][0]
        self.assertEqual(saved["text_unblocked"], "A pale ring where it stood.")
        self.assertEqual(saved["blocked_by"], "lantern")


class TestStartsLit(BaseTest):
    def _board(self, item_after):
        from copy import deepcopy
        from dmcore.studio_author import board_changes
        item = {"id": "lantern", "name": "Dock Lantern", "kind": "tool", "light": 2,
                "tucked": False, "clocks": []}
        current = {"items": [{"id": "lantern", "name": "Dock Lantern", "kind": "tool", "light": 2}]}
        before = {"title": "T", "starting": "dock", "ruleset": "dicebound", "description": "",
                  "setup": "", "voice": "", "places": [], "people": [], "items": [item],
                  "facts": [], "threats": [], "sheets": [], "aims": []}
        after = deepcopy(before)
        after["items"][0].update(item_after)
        return board_changes(current, before, after)["items"][0]

    def test_studio_toggle_saves_lit_false_and_back(self):
        self.assertIs(self._board({"kindles": True})["kindles"], True)
        self.assertNotIn("kindles", self._board({"kindles": False}))
        self.assertIs(self._board({"lit": False})["lit"], False)
        self.assertNotIn("lit", self._board({"lit": None}))
        self.assertNotIn("light", self._board({"light": 0}))

    def test_an_authored_unlit_lantern_starts_out(self):
        from dmcore import kit
        self.assertIs(kit.merge_template({"lit": False}, {"light": 2, "lit": True})["lit"], False)
        _sc, eng, _ = make_campaign(DOCK)
        eng.campaign.entities["lantern"].data["lit"] = False
        _take_lantern(eng)
        self.assertEqual(eng.light_reading("pc")["added"], 0)
