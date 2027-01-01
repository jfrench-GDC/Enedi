//! What a GM keeps, rolls and shows to the players at a shipped game, over HTTP.

use serde_json::{json, Value};

use crate::gm_hand::Ember;
use crate::program::Desk;
use crate::table::*;

fn shown(seat: &Desk) -> Value {
    seat.state()["shown"].clone()
}

fn tokens(seat: &Desk) -> Value {
    shown(seat)["show"]["battle"]["tokens"].clone()
}

#[test]
fn every_place_links_to_people_foes_items_and_ways_that_exist() {
    let world = Ember::new().gm.world();
    let there = |kind: &str, id: &Value| maybe_by_id(&world[kind], id.s()).is_some();
    let places = world["locations"].rows();
    for place in places {
        for kind in ["npcs", "enemies", "items"] {
            for id in place[kind].rows() {
                assert!(there(kind, id), "{id} is not among the {kind}");
            }
        }
        for way in place["exits"].rows() {
            let to = if way.is_object() { &way["id"] } else { way };
            assert!(there("locations", to), "{to}");
        }
    }
    assert_eq!(places.iter().filter(|place| place.on("here")).count(), 1);
    for table in ["names", "weather"] {
        assert!(maybe_by_id(&world["tables"], table).is_some(), "{table}");
    }
}

#[test]
fn a_card_shows_what_players_may_know() {
    let Ember {
        gm,
        vessa,
        program: _program,
        ..
    } = &Ember::new();
    for (id, name) in [
        ("enemy-Ashward", "Ashward"),
        ("maren", "Old Maren"),
        ("ring", ""),
    ] {
        assert_eq!(gm.does("show", json!({"kind": "card", "ref": id})), "");
        let show = shown(&vessa.desk)["show"].clone();
        assert_eq!(show["title"], show["row"]["name"]);
        assert!(name.is_empty() || show["title"] == name);
        assert!(show["row"].has("art_url"));
        for private in [
            "hp",
            "max_hp",
            "ac",
            "to_hit",
            "damage",
            "knowledge",
            "notes",
        ] {
            assert!(!show["row"].has(private), "{private}");
        }
    }
    let nobody = gm.does("show", json!({"kind": "card", "ref": "nobody"}));
    assert_eq!(nobody, "there is nothing called 'nobody'");
    assert_eq!(gm.does("curtain", json!({"on": true})), "");
    assert_eq!(shown(&vessa.desk), json!({"curtain": true}));
}

#[test]
fn the_board_hides_a_waiting_foe_what_fog_covers_and_a_foes_health() {
    let Ember {
        gm,
        vessa,
        program: _program,
        ..
    } = &Ember::new();
    assert_eq!(
        gm.does("spawn", json!({"template": "guard-halven", "count": 1})),
        ""
    );
    assert_eq!(gm.does("show", json!({"kind": "battle"})), "");
    let board = gm.world()["desk"]["battle"]["the-square"]["tokens"].clone();
    let foe = board
        .pairs()
        .keys()
        .find(|id| !["pc", "maren"].contains(&id.as_str()));
    let foe = foe.expect("the new guard").as_str();
    assert!(board[foe].on("hidden"));
    assert!(maybe_by_id(&tokens(&vessa.desk), foe).is_none());
    assert_eq!(
        gm.does("battle_hide", json!({"token": foe, "hidden": false})),
        ""
    );
    assert!(by_id(&tokens(&vessa.desk), foe)["hp"].is_null());
    assert_eq!(gm.does("battle_fog", json!({"enabled": true})), "");
    assert_eq!(tokens(&vessa.desk), json!([]));
    let cell = json!({"cells": [[board[foe]["x"], board[foe]["y"]]], "reveal": true});
    assert_eq!(gm.does("battle_fog", cell), "");
    let seen = tokens(&vessa.desk);
    assert_eq!(
        list(seen.rows().iter().map(|token| &token["id"])),
        json!([foe])
    );
}

#[test]
fn a_smaller_grid_keeps_every_token_on_the_board() {
    let Ember {
        gm,
        vessa,
        program: _program,
        ..
    } = &Ember::new();
    assert_eq!(
        gm.does("battle_marker", json!({"label": "Rope", "x": 15, "y": 9})),
        ""
    );
    assert_eq!(gm.does("battle_grid", json!({"cols": 6, "rows": 5})), "");
    assert_eq!(gm.does("show", json!({"kind": "battle"})), "");
    let tokens = tokens(&vessa.desk);
    for name in ["Vessa", "Old Maren", "Rope"] {
        assert!(
            tokens.rows().iter().any(|token| token["name"] == name),
            "{name}"
        );
    }
    for token in tokens.rows() {
        assert!(token["x"].n() < 6 && token["y"].n() < 5, "{token}");
    }
}

#[test]
fn pictures_maps_and_saved_screens_reach_the_players() {
    let Ember {
        gm,
        vessa,
        program: _program,
        ..
    } = &Ember::new();
    let show = || shown(&vessa.desk)["show"].clone();
    let bell = json!({"kind": "image", "title": "The bell", "art": "bell.png"});
    assert_eq!(gm.does("show", bell), "");
    assert_eq!(show()["art_url"], "/portrait/bell.png");
    assert_eq!(gm.does("show", json!({"kind": "map"})), "");
    let known = list(show()["map"]["nodes"].rows().iter().map(|node| &node["id"]));
    assert_eq!(known, json!(["the-square"]), "only known places");
    let two = json!({"kind": "title", "title": "Chapter Two", "text": "The bell tolls."});
    assert_eq!(gm.does("show", two), "");
    assert_eq!(gm.does("set_save", json!({"name": "Chapter"})), "");
    assert_eq!(gm.does("show_clear", json!({})), "");
    assert!(!shown(&vessa.desk).has("show"));
    let kept = gm.world()["desk"]["sets"][0]["id"].clone();
    assert_eq!(gm.does("set_apply", json!({"id": kept})), "");
    assert_eq!(show()["title"], "Chapter Two");
}

#[test]
fn initiative_orders_everyone_and_starts_a_new_round() {
    let Ember {
        gm,
        program: _program,
        ..
    } = &Ember::new();
    assert_eq!(
        gm.does("spawn", json!({"template": "guard-halven", "count": 1})),
        ""
    );
    assert_eq!(gm.does("init_roll", json!({})), "");
    let turns = || gm.world()["desk"]["initiative"].clone();
    let first = turns();
    let order = first["order"].rows();
    assert_eq!(order.len(), 2);
    assert!(maybe_by_id(&first["order"], "pc").is_some());
    assert!(order[0]["value"].n() >= order[1]["value"].n());
    for _ in order {
        assert_eq!(gm.does("init_next", json!({})), "");
    }
    let after = turns();
    assert_eq!(after["round"].n(), first["round"].n() + 1);
    assert_eq!(after["turn"], first["turn"]);
}

#[test]
fn tables_are_saved_and_rolled_and_a_made_up_person_joins_the_party() {
    let Ember {
        gm,
        program: _program,
        ..
    } = &Ember::new();
    let omens = json!({"name": "Omens", "rows": ["A crow", "A bell"]});
    assert_eq!(gm.does("table_save", omens), "");
    let table = gm.world()["desk"]["tables"][0]["id"].clone();
    assert_eq!(gm.does("table_roll", json!({"table": table})), "");
    let rolled = gm.world()["desk"]["rolls"][0].clone();
    assert_eq!(rolled["label"], "Omens");
    assert!(json!(["A crow", "A bell"]).has(&rolled["text"]));
    let empty = gm.does("table_save", json!({"name": "Empty", "rows": []}));
    assert_eq!(empty, "a table needs at least one row");
    assert_eq!(gm.does("generate_npc", json!({})), "");
    let person = gm.world()["desk"]["generated"]["npc"].clone();
    let joins = json!({"name": person["name"], "personality": person["personality"]});
    assert_eq!(gm.does("add_npc", joins), "");
    let world = gm.world();
    let row = world["npcs"]
        .rows()
        .iter()
        .find(|row| row["name"] == person["name"]);
    assert_eq!(row.expect("the new person")["location"], world["here"]);
}

#[test]
fn a_sound_the_gm_picks_plays_for_everyone_until_it_is_cleared() {
    let Ember {
        gm,
        vessa,
        program: _program,
        ..
    } = &Ember::new();
    let place = || vessa.desk.state()["location"].clone();
    let own = place()["ambience_file"].clone();
    let outside = gm.does("sound", json!({"ambience": "../secrets.mp3"}));
    assert_eq!(outside, "pick a sound from the table's audio");
    assert_eq!(gm.does("sound", json!({"ambience": "rain.ogg"})), "");
    assert_eq!(place()["ambience"], "/audio/rain.ogg");
    assert_eq!(gm.does("sound_clear", json!({})), "");
    assert_eq!(place()["ambience_file"], own);
}

#[test]
fn notes_time_and_the_map_are_kept_and_the_session_is_written_out() {
    let Ember {
        gm,
        vessa,
        program: _program,
        ..
    } = &Ember::new();
    assert!(!shown(&vessa.desk).has("clock"));
    for (op, more) in [
        ("note_save", json!({"title": "Hooks", "body": "The bell."})),
        ("sticky_save", json!({"text": "Bell at midnight"})),
        (
            "map_pos",
            json!({"location": "the-hollow", "x": 0.2, "y": 0.3}),
        ),
        ("time", json!({"minutes": 125})),
        ("calendar", json!({"share": true})),
        ("narrate", json!({"text": "The fog lifts."})),
    ] {
        assert_eq!(gm.does(op, more), "", "{op}");
    }
    let desk = gm.world()["desk"].clone();
    assert_eq!(desk["notes"][0]["title"], "Hooks");
    assert_eq!(desk["stickies"][0]["text"], "Bell at midnight");
    assert_eq!(desk["map"]["pos"]["the-hollow"], json!([0.2, 0.3]));
    assert_eq!(desk["calendar"]["minute"], 8 * 60 + 125);
    assert!(shown(&vessa.desk)["clock"].s().ends_with("10:05"));
    let (status, said) = gm.post(
        "/api/gm/act",
        json!({"op": "export_log", "command_id": "log"}),
    );
    assert_eq!(status, 200, "{said}");
    let told = said["message"].s();
    let file = told
        .split_once("saved to ")
        .and_then(|(_, file)| file.strip_suffix('.'));
    let log = std::fs::read_to_string(file.unwrap_or_else(|| panic!("{told}"))).expect("the log");
    assert!(
        log.contains("The fog lifts.") && log.contains("### Hooks"),
        "{log}"
    );
}

#[test]
fn a_power_or_a_foe_that_does_not_exist_is_refused() {
    let Ember {
        gm,
        program: _program,
        ..
    } = &Ember::new();
    assert_ne!(gm.does("nonsense", json!({})), "");
    let foe = gm.does("spawn", json!({"template": "no-such-thing"}));
    assert_eq!(foe, "Pick a foe of this scenario to copy.");
    let lava = json!({"location": "the-square", "environment": "lava"});
    assert_eq!(
        gm.does("environment", lava),
        "This book has no such climate."
    );
    let far = gm.does("travel", json!({"location": "the-hollow"}));
    assert_eq!(far, "No exit leads there from here.");
}
