"""The human GM's screen: linked world, GM powers, player screen, desk persistence."""
from __future__ import annotations

import os
import tempfile
import unittest

from dmcore import gm_desk
from dmcore.engine import EngineError
from dmcore.provider import ScriptedProvider
from dmcore.serve import App, _request_ctx, build_app

from tests.test_seats import SeatHTTPCase, TOKEN

HERE = os.path.dirname(__file__)
SCENARIOS = os.path.join(HERE, "python_games", "scenarios")


class GmDeskCase(unittest.TestCase):
    folder = SCENARIOS
    scenario = "nightmare_dicebound"

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.app = build_app(
            os.path.join(self.folder, f"{self.scenario}.yaml"),
            db=os.path.join(self.tmp.name, "c.db"), campaign_id="gm-desk",
            provider=ScriptedProvider(["ok"]), token="t", reset=True, manual=True, seed=3,
        )

    def tearDown(self) -> None:
        self.app.store.close()
        self.tmp.cleanup()

    def act(self, **body) -> dict:
        self.app.gm_desk()
        return self.app.commit_action(App.gm_act, body)

    def world(self) -> dict:
        return gm_desk.world(self.app)


class TestWorld(GmDeskCase):
    def test_every_place_links_its_people_foes_items_and_exits(self) -> None:
        w = self.world()
        ids = {kind: {row["id"] for row in w[kind]} for kind in ("locations", "npcs", "enemies", "items")}
        for loc in w["locations"]:
            self.assertTrue(set(loc["npcs"]) <= ids["npcs"])
            self.assertTrue(set(loc["enemies"]) <= ids["enemies"])
            self.assertTrue(set(loc["items"]) <= ids["items"])
            self.assertTrue({x["id"] for x in loc["exits"]} <= ids["locations"])
        self.assertTrue(any(loc["npcs"] for loc in w["locations"]))
        self.assertTrue(any(loc["clocks"] for loc in w["locations"]))
        self.assertTrue(any(f["secret"] for f in w["facts"]))
        self.assertEqual(sum(loc["here"] for loc in w["locations"]), 1)

    def test_bestiary_library_and_tables_come_from_the_ruleset_and_scenario(self) -> None:
        w = self.world()
        self.assertIn("sealed-abomata", {row["id"] for row in w["bestiary"]})
        self.assertTrue(w["npc_library"])
        tables = {t["id"]: t for t in w["tables"]}
        self.assertIn("names", tables)
        self.assertIn("The Sealed Abomata", tables["encounters"]["rows"])
        self.assertEqual(w["genre"], "gothic")


class TestPowers(GmDeskCase):
    def test_travel_follows_roads_moves_the_party_and_spends_time(self) -> None:
        w = self.world()
        far = next(loc for loc in w["locations"] if loc["id"] == "the-warehouse")
        out = self.act(op="travel", location=far["id"])
        c = self.app.engine.campaign
        self.assertEqual(c.current_location, "the-warehouse")
        self.assertIn("the-warehouse", c.entity("pc").data["known_places"])
        self.assertIn("minutes", out["message"])
        self.assertGreater(self.app.gm_desk().data["calendar"]["minute"], 8 * 60)
        self.assertTrue(any("You arrive at The Warehouse" in t["text"] for t in self.app.transcript))

    def test_spawned_foes_fight_and_reach_the_players_enemies_tab(self) -> None:
        out = self.act(op="spawn", template="sealed-abomata", count=2)
        self.assertEqual(len(out["spawned"]), 2)
        self.act(op="start_fight")
        state = self.app.state_payload()
        self.assertEqual({e["id"] for e in state["enemies"]} & set(out["spawned"]), set(out["spawned"]))
        codex = {row["id"] for row in state["journal_codex"]["enemies"]}
        self.assertIn("enemy:sealed-abomata", codex)
        foe = out["spawned"][0]
        self.act(op="damage", target=foe, amount=3)
        self.assertEqual(self.app.engine.campaign.entity(foe).hp, 19)
        self.act(op="defeat", target=foe)
        self.assertFalse(self.app.engine.campaign.entity(foe).alive())
        self.act(op="end_fight")
        self.assertFalse(self.app.state_payload()["scene"]["threat"])

    def test_spawn_refuses_an_unknown_bestiary_entry(self) -> None:
        with self.assertRaises(EngineError):
            self.act(op="spawn", template="no-such-thing")

    def test_secrets_reveal_to_the_party_and_stop_being_secret(self) -> None:
        secret = next(f for f in self.world()["facts"] if f["secret"])
        self.act(op="reveal_fact", fact=secret["id"])
        fact = next(f for f in self.app.engine.campaign.facts if f.id == secret["id"])
        self.assertIn("pc", fact.known_by)
        self.assertNotEqual(fact.kind, "gm_secret")
        self.assertIn(secret["text"], {f["text"] for f in self.app.state_payload()["facts"]})

    def test_give_a_catalog_item_the_scenario_never_placed(self) -> None:
        out = self.act(op="give", to="pc", item="crowbar")
        inv = self.app.engine.campaign.entity("pc").data["inventory"]
        self.assertIn(out["item"], {card["id"] for card in inv})
        self.act(op="take_away", **{"from": "pc"}, item=out["item"])
        inv = self.app.engine.campaign.entity("pc").data["inventory"]
        self.assertNotIn(out["item"], {card["id"] for card in inv})

    def test_clock_ticks_fire_the_authored_beats(self) -> None:
        clock = next(row for row in self.world()["clocks"] if row["beats"])
        out = self.act(op="clock", owner=clock["owner"], clock=clock["id"], amount=1)
        after = next(row for row in self.world()["clocks"]
                     if row["id"] == clock["id"] and row["owner"] == clock["owner"])
        self.assertEqual(after["current"], clock["current"] + 1)
        self.assertIn("fired", out)

    def test_weather_can_set_the_place_climate(self) -> None:
        self.act(op="environment", location="the-dock", environment="darkness")
        self.assertEqual(self.app.engine.campaign.entity("the-dock").data["environment"], "darkness")
        with self.assertRaises(EngineError):
            self.act(op="environment", location="the-dock", environment="lava")

    def test_initiative_orders_everyone_and_rolls_over_rounds(self) -> None:
        self.act(op="spawn", template="fog-maggot", count=1)
        self.act(op="init_roll")
        init = self.app.gm_desk().data["initiative"]
        self.assertEqual(len(init["order"]), 2)
        self.act(op="init_next")
        self.act(op="init_next")
        self.assertEqual(self.app.gm_desk().data["initiative"]["round"], 2)

    def test_generated_npc_joins_the_cast_at_the_party(self) -> None:
        self.act(op="generate_npc")
        draft = self.app.gm_desk().data["generated"]["npc"]
        out = self.act(op="add_npc", name=draft["name"], personality=draft["personality"])
        npc = self.app.engine.campaign.entity(out["npc"])
        self.assertEqual(npc.data["location"], self.app.engine.campaign.current_location)
        self.assertIn(out["npc"], {row["id"] for row in self.world()["npcs"]})

    def test_tables_roll_and_gm_tables_save(self) -> None:
        self.act(op="table_save", name="Omens", rows=["A crow", "A bell"])
        tid = self.app.gm_desk().data["tables"][0]["id"]
        out = self.act(op="table_roll", table=tid)
        self.assertIn(out["message"], ("A crow", "A bell"))
        self.assertEqual(self.app.gm_desk().data["rolls"][0]["label"], "Omens")
        with self.assertRaises(EngineError):
            self.act(op="table_save", name="Empty", rows=[])


class TestPlayerScreen(GmDeskCase):
    def test_card_show_is_redacted_and_the_curtain_hides_it(self) -> None:
        self.act(op="show", kind="card", ref="enemy-Red Townsman")
        shown = self.app.state_payload()["shown"]
        row = shown["show"]["row"]
        self.assertEqual(row["name"], "Red Townsman")
        self.assertNotIn("hp", row)
        self.assertNotIn("attack_table", row)
        self.act(op="curtain", on=True)
        self.assertNotIn("show", self.app.state_payload()["shown"])

    def test_battle_board_hides_hidden_tokens_and_fogged_cells(self) -> None:
        self.act(op="spawn", template="fog-maggot", count=1)
        here = self.app.engine.campaign.current_location
        board = gm_desk.battle_board(self.app, here)
        foe = next(t for t in board["tokens"] if t["kind"] == "enemy")
        self.assertTrue(foe["hidden"])
        self.act(op="show", kind="battle")
        tokens = self.app.state_payload()["shown"]["show"]["battle"]["tokens"]
        self.assertNotIn(foe["id"], {t["id"] for t in tokens})
        self.act(op="battle_hide", token=foe["id"], hidden=False)
        self.act(op="battle_fog", enabled=True)
        tokens = self.app.state_payload()["shown"]["show"]["battle"]["tokens"]
        self.assertNotIn(foe["id"], {t["id"] for t in tokens})
        self.act(op="battle_fog", cells=[[foe["x"], foe["y"]]], reveal=True)
        tokens = self.app.state_payload()["shown"]["show"]["battle"]["tokens"]
        shown_foe = next(t for t in tokens if t["id"] == foe["id"])
        self.assertIsNone(shown_foe["hp"])

    def test_shrinking_the_grid_keeps_every_token_on_the_board(self) -> None:
        self.act(op="spawn", template="fog-maggot", count=2)
        self.act(op="battle_marker", label="Rope", x=15, y=9)
        self.act(op="battle_grid", cols=6, rows=5)
        board = gm_desk.battle_board(self.app, self.app.engine.campaign.current_location)
        for token in board["tokens"]:
            self.assertLess(token["x"], 6, token["name"])
            self.assertLess(token["y"], 5, token["name"])

    def test_shown_art_carries_a_url_the_web_player_can_load(self) -> None:
        self.act(op="show", kind="image", title="The bell", art="bell.png")
        show = self.app.state_payload()["shown"]["show"]
        self.assertEqual(show["art_url"], "/portrait/bell.png")
        self.act(op="show", kind="card", ref="enemy-Red Townsman")
        row = self.app.state_payload()["shown"]["show"]["row"]
        self.assertIn("art_url", row)

    def test_map_shows_only_places_the_party_knows(self) -> None:
        self.act(op="show", kind="map")
        nodes = {n["id"] for n in self.app.state_payload()["shown"]["show"]["map"]["nodes"]}
        known = set(self.app.engine.campaign.entity("pc").data["known_places"])
        self.assertEqual(nodes, known & {loc["id"] for loc in self.world()["locations"]})

    def test_sets_recall_a_saved_screen(self) -> None:
        self.act(op="show", kind="title", title="Chapter Two", text="The bell tolls.")
        self.act(op="set_save", name="Chapter")
        self.act(op="show_clear")
        sid = self.app.gm_desk().data["sets"][0]["id"]
        self.act(op="set_apply", id=sid)
        self.assertEqual(self.app.state_payload()["shown"]["show"]["title"], "Chapter Two")


class TestSound(GmDeskCase):
    folder = os.path.join(HERE, "..", "scenarios")  # The loops stay beside the shipped adventure.

    def test_sound_override_reaches_every_client(self) -> None:
        loop = self.world()["audio"][0]
        self.act(op="sound", ambience=loop)
        self.assertEqual(self.app.state_payload()["location"]["ambience_file"], loop)
        with self.assertRaises(EngineError):
            self.act(op="sound", ambience="../secrets.mp3")
        self.act(op="sound_clear")
        self.assertNotEqual(self.app.state_payload()["location"]["ambience_file"], loop)


class TestDeskPersistence(GmDeskCase):
    def test_notes_tables_sets_and_maps_survive_a_reload(self) -> None:
        self.act(op="note_save", title="Session 1", body="Met [[The Captain]].")
        self.act(op="sticky_save", text="Bell at midnight")
        self.act(op="map_pos", location="the-dock", x=0.2, y=0.3)
        self.act(op="time", minutes=125)
        desk = self.app.gm_desk()
        again = gm_desk.Desk(desk.campaign_id, desk.path)
        self.assertEqual(again.data["notes"][0]["title"], "Session 1")
        self.assertEqual(again.data["stickies"][0]["text"], "Bell at midnight")
        self.assertEqual(again.data["map"]["pos"]["the-dock"], [0.2, 0.3])
        self.assertEqual(again.data["calendar"]["minute"], 8 * 60 + 125)

    def test_a_gm_shared_calendar_survives_but_an_old_default_share_does_not(self) -> None:
        import json
        self.act(op="calendar", share=True)
        desk = self.app.gm_desk()
        again = gm_desk.Desk(desk.campaign_id, desk.path, genre="gothic")
        self.assertTrue(again.data["calendar"]["share"])
        # A desk saved when sharing was on by default, with the fantasy months.
        legacy = json.loads(desk.path.read_text(encoding="utf-8"))
        legacy["calendar"] = {"day": 1, "minute": 480, "share": True,
                              "months": list(gm_desk.Desk("", None).data["calendar"]["months"])}
        desk.path.write_text(json.dumps(legacy), encoding="utf-8")
        old = gm_desk.Desk(desk.campaign_id, desk.path, genre="gothic")
        self.assertFalse(old.data["calendar"]["share"])
        self.assertEqual(old.data["calendar"]["months"][0], "January")
        self.assertTrue(gm_desk.calendar_label(old.data["calendar"]).startswith("1 January"))

    def test_session_log_exports_the_transcript_and_notes(self) -> None:
        self.act(op="narrate", text="The fog lifts.")
        self.act(op="note_save", title="Hooks", body="The bell.")
        out = self.act(op="export_log")
        text = open(out["path"], encoding="utf-8").read()
        self.assertIn("The fog lifts.", text)
        self.assertIn("### Hooks", text)


class TestEveryScenarioOpensOnTheGmScreen(unittest.TestCase):
    def test_world_builds_for_every_shipped_scenario(self) -> None:
        for name in sorted(os.listdir(SCENARIOS)):
            if not name.endswith(".yaml") or name.endswith("_journal.yaml"):
                continue
            with self.subTest(name), tempfile.TemporaryDirectory() as tmp:
                app = build_app(os.path.join(SCENARIOS, name), db=os.path.join(tmp, "c.db"),
                                campaign_id="gm-all", provider=ScriptedProvider(["ok"]),
                                token="t", reset=True, manual=True)
                try:
                    w = gm_desk.world(app)
                    self.assertEqual(len(w["locations"]), len(app.scenario.locations))
                    self.assertTrue(w["tables"])
                    if not app._party_pcs():
                        continue
                    _request_ctx.gm = True
                    try:
                        self.assertIn("shown", app.state_payload())
                    finally:
                        _request_ctx.gm = False
                finally:
                    app.store.close()


class TestGmHTTP(SeatHTTPCase):
    manual = True

    def test_only_the_host_reaches_the_gm_screen(self) -> None:
        gm = self._opener()
        phone = self._opener()
        self._get(gm, f"/gm?k={TOKEN}")
        self._hold(gm)
        self._get(phone, f"/join?k={TOKEN}")
        self._post(phone, "/api/seats/claim", {"seat": "alpha"})
        code, body = self._post(phone, "/api/gm/act", {"op": "damage", "target": "beta", "amount": 1})
        self.assertEqual(code, 403)
        try:
            code, _ = self._get(phone, "/api/gm/world")
        except Exception as exc:  # urllib raises on 403
            code = getattr(exc, "code", 0)
        self.assertEqual(code, 403)
        code, world = self._get(gm, "/api/gm/world")
        self.assertEqual(code, 200)
        self.assertEqual({p["id"] for p in world["party"]}, {"alpha", "beta", "gamma"})
        code, body = self._post(gm, "/api/gm/act", {"op": "damage", "target": "beta", "amount": 1})
        self.assertEqual(code, 200)
        self.assertEqual(self.app.engine.campaign.entity("beta").hp, 1)
        code, body = self._post(gm, "/api/gm/act", {"op": "nonsense"})
        self.assertEqual(code, 400)
        self.assertIn("unknown GM action", body["error"])
