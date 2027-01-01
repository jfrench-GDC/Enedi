"""What a GM keeps, rolls and shows to the players at a shipped game, over HTTP."""

import re
from pathlib import Path

from tests.test_gm_hand import _ember


def _shown(seat):
    return seat.ask("/api/state")[1]["shown"]


def _tokens(seat):
    return {row["id"]: row for row in _shown(seat)["show"]["battle"]["tokens"]}


def test_every_place_links_to_people_foes_items_and_ways_that_exist(tmp_path):
    with _ember(tmp_path) as (_, gm, _seat):
        world = gm.world()
        ids = {kind: {row["id"] for row in world[kind]} for kind in ("locations", "npcs", "enemies", "items")}
        for place in world["locations"]:
            for kind in ("npcs", "enemies", "items"):
                assert set(place[kind]) <= ids[kind]
            assert {way["id"] if isinstance(way, dict) else way for way in place["exits"]} <= ids["locations"]
        assert sum(place["here"] for place in world["locations"]) == 1
        assert {"names", "weather"} <= {table["id"] for table in world["tables"]}


def test_a_card_shows_what_players_may_know(tmp_path):
    with _ember(tmp_path) as (_, gm, seat):
        for ref, name in (("enemy-Ashward", "Ashward"), ("maren", "Old Maren"), ("ring", None)):
            assert gm.does("show", kind="card", ref=ref) == ""
            show = _shown(seat)["show"]
            assert show["title"] == show["row"]["name"]
            assert name in (None, show["title"])
            assert "art_url" in show["row"]
            assert not {"hp", "max_hp", "ac", "to_hit", "damage", "knowledge", "notes"} & set(show["row"])
        assert gm.does("show", kind="card", ref="nobody") == "there is nothing called 'nobody'"
        assert gm.does("curtain", on=True) == ""
        assert _shown(seat) == {"curtain": True}


def test_the_board_hides_a_waiting_foe_what_fog_covers_and_a_foes_health(tmp_path):
    with _ember(tmp_path) as (_, gm, seat):
        assert gm.does("spawn", template="guard-halven", count=1) == ""
        assert gm.does("show", kind="battle") == ""
        board = gm.world()["desk"]["battle"]["the-square"]["tokens"]
        foe = next(id_ for id_, token in board.items() if id_ not in ("pc", "maren"))
        assert board[foe]["hidden"] and foe not in _tokens(seat)
        assert gm.does("battle_hide", token=foe, hidden=False) == ""
        assert _tokens(seat)[foe]["hp"] is None
        assert gm.does("battle_fog", enabled=True) == ""
        assert _tokens(seat) == {}
        assert gm.does("battle_fog", cells=[[board[foe]["x"], board[foe]["y"]]], reveal=True) == ""
        assert set(_tokens(seat)) == {foe}


def test_a_smaller_grid_keeps_every_token_on_the_board(tmp_path):
    with _ember(tmp_path) as (_, gm, seat):
        assert gm.does("battle_marker", label="Rope", x=15, y=9) == ""
        assert gm.does("battle_grid", cols=6, rows=5) == ""
        assert gm.does("show", kind="battle") == ""
        tokens = _tokens(seat).values()
        assert {"Vessa", "Old Maren", "Rope"} <= {token["name"] for token in tokens}
        assert all(token["x"] < 6 and token["y"] < 5 for token in tokens), tokens


def test_pictures_maps_and_saved_screens_reach_the_players(tmp_path):
    with _ember(tmp_path) as (_, gm, seat):
        assert gm.does("show", kind="image", title="The bell", art="bell.png") == ""
        assert _shown(seat)["show"]["art_url"] == "/portrait/bell.png"
        assert gm.does("show", kind="map") == ""
        assert [node["id"] for node in _shown(seat)["show"]["map"]["nodes"]] == ["the-square"], "only known places"
        assert gm.does("show", kind="title", title="Chapter Two", text="The bell tolls.") == ""
        assert gm.does("set_save", name="Chapter") == ""
        assert gm.does("show_clear") == ""
        assert "show" not in _shown(seat)
        assert gm.does("set_apply", id=gm.world()["desk"]["sets"][0]["id"]) == ""
        assert _shown(seat)["show"]["title"] == "Chapter Two"


def test_initiative_orders_everyone_and_starts_a_new_round(tmp_path):
    with _ember(tmp_path) as (_, gm, _seat):
        assert gm.does("spawn", template="guard-halven", count=1) == ""
        assert gm.does("init_roll") == ""
        first = gm.world()["desk"]["initiative"]
        assert "pc" in {row["id"] for row in first["order"]} and len(first["order"]) == 2
        assert [row["value"] for row in first["order"]] == sorted((row["value"] for row in first["order"]), reverse=True)
        for _ in first["order"]:
            assert gm.does("init_next") == ""
        after = gm.world()["desk"]["initiative"]
        assert (after["round"], after["turn"]) == (first["round"] + 1, first["turn"])


def test_tables_are_saved_and_rolled_and_a_made_up_person_joins_the_party(tmp_path):
    with _ember(tmp_path) as (_, gm, _seat):
        assert gm.does("table_save", name="Omens", rows=["A crow", "A bell"]) == ""
        assert gm.does("table_roll", table=gm.world()["desk"]["tables"][0]["id"]) == ""
        rolled = gm.world()["desk"]["rolls"][0]
        assert rolled["label"] == "Omens" and rolled["text"] in ("A crow", "A bell")
        assert gm.does("table_save", name="Empty", rows=[]) == "a table needs at least one row"
        assert gm.does("generate_npc") == ""
        person = gm.world()["desk"]["generated"]["npc"]
        assert gm.does("add_npc", name=person["name"], personality=person["personality"]) == ""
        world = gm.world()
        assert next(row for row in world["npcs"] if row["name"] == person["name"])["location"] == world["here"]


def test_a_sound_the_gm_picks_plays_for_everyone_until_it_is_cleared(tmp_path):
    with _ember(tmp_path) as (_, gm, seat):
        own = seat.ask("/api/state")[1]["location"]["ambience_file"]
        assert gm.does("sound", ambience="../secrets.mp3") == "pick a sound from the table's audio"
        assert gm.does("sound", ambience="rain.ogg") == ""
        assert seat.ask("/api/state")[1]["location"]["ambience"] == "/audio/rain.ogg"
        assert gm.does("sound_clear") == ""
        assert seat.ask("/api/state")[1]["location"]["ambience_file"] == own


def test_notes_time_and_the_map_are_kept_and_the_session_is_written_out(tmp_path):
    with _ember(tmp_path) as (_, gm, seat):
        assert "clock" not in _shown(seat)
        for op, more in (
            ("note_save", {"title": "Hooks", "body": "The bell."}), ("sticky_save", {"text": "Bell at midnight"}),
            ("map_pos", {"location": "the-hollow", "x": 0.2, "y": 0.3}), ("time", {"minutes": 125}),
            ("calendar", {"share": True}), ("narrate", {"text": "The fog lifts."}),
        ):
            assert gm.does(op, **more) == ""
        desk = gm.world()["desk"]
        assert (desk["notes"][0]["title"], desk["stickies"][0]["text"]) == ("Hooks", "Bell at midnight")
        assert desk["map"]["pos"]["the-hollow"] == [0.2, 0.3]
        assert desk["calendar"]["minute"] == 8 * 60 + 125
        assert _shown(seat)["clock"].endswith("10:05")
        status, said = gm.ask("/api/gm/act", {"op": "export_log", "command_id": "log"})
        assert status == 200
        log = Path(re.search(r"saved to (.+)\.$", said["message"])[1]).read_text(encoding="utf-8")
        assert "The fog lifts." in log and "### Hooks" in log


def test_a_power_or_a_foe_that_does_not_exist_is_refused(tmp_path):
    with _ember(tmp_path) as (_, gm, _seat):
        assert gm.does("nonsense")
        assert gm.does("spawn", template="no-such-thing") == "Pick a foe of this scenario to copy."
        assert gm.does("environment", location="the-square", environment="lava") == "This book has no such climate."
        assert gm.does("travel", location="the-hollow") == "No exit leads there from here."
