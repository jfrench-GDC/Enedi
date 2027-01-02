use super::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn board(value: Value) -> Board {
    serde_json::from_value(value).unwrap()
}

fn live(value: Value) -> Live {
    serde_json::from_value(value).unwrap()
}

fn map(value: &Value, now: Value) -> Map {
    Map::new(&board(value.clone()), &live(now)).unwrap_or_else(|rows| panic!("{rows:#?}"))
}

/// The code and field of every problem.
fn problems(value: &Value, now: Value) -> Vec<(String, String)> {
    let rows = Map::new(&board(value.clone()), &live(now)).err();
    let rows = rows.unwrap_or_default().into_iter();
    rows.map(|row| (row.code.to_string(), row.path)).collect()
}

fn only(value: &Value, now: Value, code: &str, path: &str) {
    assert_eq!(problems(value, now), [(code.to_string(), path.to_string())]);
}

fn mover(value: Value) -> Mover {
    serde_json::from_value(value).unwrap()
}

fn steps(n: i64) -> Mover {
    mover(json!({"allowance": {"steps": n}}))
}

fn on(place: &str) -> Position {
    Position::Place(place.into())
}

fn stops(map: &Map, mover: &Mover, from: &str) -> Vec<String> {
    let found = map.reach(mover, &on(from)).unwrap();
    let names: BTreeSet<String> = found.into_iter().map(|row| row.place).collect();
    names.into_iter().collect()
}

fn way(places: &[&str]) -> Vec<Step> {
    let row = |to: &&str| Step {
        to: to.to_string(),
        by: None,
    };
    places.iter().map(row).collect()
}

fn refused(map: &Map, mover: &Mover, from: &str, path: &[&str]) -> (&'static str, Option<usize>) {
    let refusal = map.walk(mover, &on(from), &way(path)).unwrap_err();
    (refusal.code, refusal.step)
}

fn with(mut value: Value, path: &str, new: Value) -> Value {
    *value.pointer_mut(path).unwrap() = new;
    value
}

fn squares(columns: u32, rows: u32, diagonals: &str) -> Value {
    json!({
        "id": "b",
        "layouts": [{
            "id": "yard",
            "shape": {"kind": "squares", "columns": columns, "rows": rows, "diagonals": diagonals},
            "step": {"steps": 1}
        }],
        "edges": [], "links": [], "regions": []
    })
}

#[test]
fn points_join_only_by_their_links() {
    let plain = json!({
        "id": "b",
        "layouts": [{
            "id": "isle", "shape": {"kind": "points"}, "step": {"steps": 1},
            "spots": [{"id": "a"}, {"id": "b"}, {"id": "c"}]
        }],
        "links": [{"id": "ferry", "from": "isle/a", "to": "isle/c"}]
    });
    assert_eq!(
        stops(&map(&plain, json!({})), &steps(1), "isle/a"),
        ["isle/c"]
    );
    let road = json!({"id": "road", "from": "isle/a", "to": "isle/b", "one_way": true});
    let mut both = plain.clone();
    both["links"].as_array_mut().unwrap().push(road);
    let forward = map(&both, json!({}));
    assert_eq!(stops(&forward, &steps(1), "isle/a"), ["isle/b", "isle/c"]);
    both["links"][1]["from"] = json!("isle/b");
    both["links"][1]["to"] = json!("isle/a");
    let reversed = map(&both, json!({}));
    assert_eq!(stops(&reversed, &steps(1), "isle/a"), ["isle/c"]);
    assert_eq!(
        refused(&reversed, &steps(1), "isle/a", &["isle/b"]),
        ("NO_WAY", Some(0))
    );
    both["links"][1]["to"] = json!("isle/gone");
    only(&both, json!({}), "UNKNOWN_PLACE", "/links/1/to");
}

#[test]
fn squares_follow_walls_corners_and_occupants() {
    let middle = "yard/2,2";
    let four = ["yard/1,2", "yard/2,1", "yard/2,3", "yard/3,2"];
    assert_eq!(
        stops(&map(&squares(3, 3, "no"), json!({})), &steps(1), middle),
        four
    );
    for diagonals in ["free", "one_clear", "both_clear"] {
        let open = map(&squares(3, 3, diagonals), json!({}));
        assert_eq!(stops(&open, &steps(1), middle).len(), 8);
    }
    let wall = json!([{"id": "wall", "from": "yard/2,2", "to": "yard/2,1", "open": false}]);
    let crate_ = json!({"pieces": [{"id": "crate", "at": "yard/2,1", "blocks": "everything"}]});
    for (diagonals, left) in [("free", 7), ("one_clear", 7), ("both_clear", 5)] {
        let walled = with(squares(3, 3, diagonals), "/edges", wall.clone());
        let walled = map(&walled, json!({}));
        assert_eq!(stops(&walled, &steps(1), middle).len(), left);
        // A piece that fills the same square does what the wall did.
        let filled = map(&squares(3, 3, diagonals), crate_.clone());
        assert_eq!(stops(&filled, &steps(1), middle).len(), left);
    }
    let walled = map(
        &with(squares(3, 3, "both_clear"), "/edges", wall),
        json!({}),
    );
    assert_eq!(
        refused(&walled, &steps(1), middle, &["yard/1,1"]),
        ("CORNER", Some(0))
    );
    assert_eq!(
        refused(&walled, &steps(1), middle, &["yard/2,1"]),
        ("CLOSED", Some(0))
    );

    let apart = json!([{"id": "wall", "from": "yard/2,2", "to": "yard/2,4"}]);
    only(
        &with(squares(3, 4, "no"), "/edges", apart),
        json!({}),
        "NOT_NEIGHBOURS",
        "/edges/0",
    );
}

#[test]
fn a_changed_crossing_changes_what_can_be_reached() {
    let door = json!([{"id": "door", "from": "yard/1,1", "to": "yard/2,1"}]);
    let row = with(squares(4, 1, "no"), "/edges", door);
    let all = ["yard/2,1", "yard/3,1", "yard/4,1"];
    assert_eq!(stops(&map(&row, json!({})), &steps(3), "yard/1,1"), all);
    let dear = map(
        &row,
        json!({"crossings": {"door": {"price": {"steps": 2}}}}),
    );
    assert_eq!(stops(&dear, &steps(3), "yard/1,1"), all[..2]);
    let shut = map(&row, json!({"crossings": {"door": {"open": false}}}));
    assert!(stops(&shut, &steps(3), "yard/1,1").is_empty());
    assert!(!stops(&shut, &steps(3), "yard/4,1").contains(&"yard/1,1".to_string()));
    // A crossing with no id of its own, one way only.
    let one = map(
        &row,
        json!({"crossings": {"yard/2,1>yard/3,1": {"open": false}}}),
    );
    assert_eq!(stops(&one, &steps(3), "yard/1,1"), all[..1]);
    assert_eq!(stops(&one, &steps(3), "yard/3,1").len(), 3);
    let wrong = json!({"crossings": {"yard/2,1>yard/4,1": {"open": false}}});
    only(
        &row,
        wrong,
        "UNKNOWN_CROSSING",
        "/live/crossings/yard/2,1>yard/4,1",
    );
}

#[test]
fn hexes_charge_sides_and_ground() {
    let strip = json!({
        "id": "b",
        "layouts": [{
            "id": "map", "shape": {"kind": "hexes", "columns": 3, "rows": 1},
            "step": {"steps": 1}, "spots": []
        }],
        "edges": [{"id": "ford", "from": "map/1,1", "to": "map/2,1", "price": {"steps": 1}}]
    });
    let far = ["map/2,1", "map/3,1"];
    assert_eq!(stops(&map(&strip, json!({})), &steps(2), "map/1,1"), far);
    let dear = with(strip.clone(), "/edges/0/price/steps", json!(2));
    assert_eq!(
        stops(&map(&dear, json!({})), &steps(2), "map/1,1"),
        far[..1]
    );
    assert_eq!(
        stops(&map(&dear, json!({})), &steps(2), "map/3,1"),
        far[..1]
    );
    let shut = map(&strip, json!({"crossings": {"ford": {"open": false}}}));
    assert!(stops(&shut, &steps(2), "map/1,1").is_empty());
    let marsh = json!([{"id": "2,1", "price": {"steps": 1}, "tags": ["marsh"]}]);
    let marsh = map(&with(strip.clone(), "/layouts/0/spots", marsh), json!({}));
    assert_eq!(stops(&marsh, &steps(2), "map/1,1"), far[..1]);
    let boots = mover(json!({"allowance": {"steps": 9, "mud": 0}, "extra": {"marsh": {"mud": 1}}}));
    assert_eq!(
        refused(&marsh, &boots, "map/1,1", &["map/2,1"]),
        ("TOO_FAR", Some(0))
    );
    let barred = mover(json!({"barred": ["marsh"]}));
    assert_eq!(
        refused(&marsh, &barred, "map/1,1", &["map/2,1"]),
        ("NO_ENTRY", Some(0))
    );

    let mut twice = strip.clone();
    let other = json!({"id": "bank", "from": "map/2,1", "to": "map/1,1", "price": {"steps": 3}});
    twice["edges"].as_array_mut().unwrap().push(other);
    let found = problems(&twice, json!({}));
    assert!(
        found.contains(&("CONTRADICTION".into(), "/edges/1".into())),
        "{found:?}"
    );
}

#[test]
fn a_hex_has_six_neighbours_either_way_up() {
    for stagger in ["rows", "columns"] {
        let value = json!({"id": "b", "layouts": [{
            "id": "map", "step": {"steps": 1},
            "shape": {"kind": "hexes", "columns": 5, "rows": 5, "stagger": stagger}
        }]});
        let grid = map(&value, json!({}));
        for from in ["map/3,3", "map/2,2"] {
            assert_eq!(stops(&grid, &steps(1), from).len(), 6);
        }
        let to = on("map/5,5");
        for from in grid.places() {
            let walked = grid.distance(Metric::Crossings, &on(from), &to);
            assert_eq!(
                walked,
                grid.distance(Metric::Sides, &on(from), &to),
                "{from}"
            );
        }
    }
}

#[test]
fn sections_need_a_door_and_say_who_may_stop() {
    let room = json!({
        "id": "b",
        "layouts": [{
            "id": "room", "shape": {"kind": "points"}, "step": {"steps": 1},
            "spots": [{"id": "hall"}, {"id": "stair", "stop": false}, {"id": "loft"}]
        }],
        "links": [
            {"id": "door", "from": "room/hall", "to": "room/stair"},
            {"id": "hatch", "from": "room/stair", "to": "room/loft"}
        ]
    });
    assert_eq!(
        stops(&map(&room, json!({})), &steps(2), "room/hall"),
        ["room/loft"]
    );
    assert_eq!(
        refused(
            &map(&room, json!({})),
            &steps(2),
            "room/hall",
            &["room/stair"]
        ),
        ("NO_STOP", Some(0))
    );
    let may_stop = with(room.clone(), "/layouts/0/spots/1/stop", json!(true));
    let both = ["room/loft", "room/stair"];
    assert_eq!(
        stops(&map(&may_stop, json!({})), &steps(2), "room/hall"),
        both
    );
    let shut = map(&may_stop, json!({"crossings": {"door": {"open": false}}}));
    assert!(stops(&shut, &steps(2), "room/hall").is_empty());
    let gone = json!({"id": "stair", "gone": true});
    let removed = with(room, "/layouts/0/spots/1", gone);
    let found = problems(&removed, json!({}));
    let paths: Vec<&str> = found.iter().map(|(_, path)| path.as_str()).collect();
    assert_eq!(paths, ["/links/0/to", "/links/1/from"]);
}

fn circuit() -> Value {
    json!({
        "id": "b",
        "layouts": [{
            "id": "track", "step": {"steps": 1},
            "spots": [
                {"id": "a1"}, {"id": "a2"}, {"id": "a3"},
                {"id": "b1"}, {"id": "b2"}, {"id": "b3"}
            ],
            "shape": {"kind": "points", "lanes": [
                {"spots": ["a1", "a2", "a3"], "loops": true},
                {"spots": ["b1", "b2", "b3"], "loops": true}
            ]}
        }],
        "edges": [
            {"id": "line-a", "from": "track/a3", "to": "track/a1", "marks": ["lap"]},
            {"id": "line-b", "from": "track/b3", "to": "track/b1", "marks": ["lap"]}
        ],
        "links": [{"id": "switch", "from": "track/a2", "to": "track/b3", "one_way": true}]
    })
}

#[test]
fn a_track_counts_a_lap_only_when_its_line_is_crossed() {
    let track = map(&circuit(), json!({}));
    let roll = |n: u32| mover(json!({"steps": n, "exact": true}));
    let round = track.walk(
        &roll(3),
        &on("track/a1"),
        &way(&["track/a2", "track/b3", "track/b1"]),
    );
    assert_eq!(
        round.unwrap().marks,
        BTreeMap::from([("lap".to_string(), 1)])
    );
    let before = track.walk(&roll(2), &on("track/a1"), &way(&["track/a2", "track/a3"]));
    assert!(before.unwrap().marks.is_empty());
    assert_eq!(
        refused(&track, &roll(1), "track/a2", &["track/a1"]),
        ("NO_WAY", Some(0))
    );
    assert_eq!(
        refused(&track, &roll(1), "track/a1", &["track/b2"]),
        ("NO_WAY", Some(0))
    );
    assert_eq!(
        refused(&track, &roll(3), "track/a1", &["track/a2"]),
        ("BAD_STEPS", None)
    );
    assert_eq!(
        stops(&track, &roll(3), "track/a1"),
        ["track/a1", "track/b1"]
    );
    // Two laps are another way to the same spot, not a repeat of the first.
    let long = track.reach(&steps(6), &on("track/a1")).unwrap();
    let home = long.iter().filter(|row| row.place == "track/a1");
    let laps: Vec<u32> = home.map(|row| row.marks["lap"]).collect();
    assert_eq!(laps, [1, 2]);
    let moved = with(circuit(), "/links/0/from", json!("track/a1"));
    assert_eq!(
        stops(&map(&moved, json!({})), &roll(1), "track/a1"),
        ["track/a2", "track/b3"]
    );
}

#[test]
fn a_free_lap_without_end_is_refused_not_cut_short() {
    let free = with(circuit(), "/layouts/0/step", json!({}));
    let track = map(&free, json!({}));
    let refusal = track.reach(&Mover::default(), &on("track/a1")).unwrap_err();
    assert_eq!(refusal.code, "TOO_MANY_WAYS");
    assert!(track
        .reach(&mover(json!({"steps": 9})), &on("track/a1"))
        .is_ok());
}

#[test]
fn a_move_that_may_not_turn_back_goes_round() {
    let ring = json!({"id": "b", "layouts": [{
        "id": "ring", "spots": [{"id": "a"}, {"id": "b"}, {"id": "c"}, {"id": "d"}],
        "shape": {"kind": "points", "lanes": [
            {"spots": ["a", "b", "c", "d"], "loops": true, "both_ways": true}
        ]}
    }]});
    let ring = map(&ring, json!({}));
    let roll = json!({"steps": 2, "exact": true});
    assert_eq!(stops(&ring, &mover(roll), "ring/a"), ["ring/a", "ring/c"]);
    let onward = mover(json!({"steps": 2, "exact": true, "may_turn_back": false}));
    assert_eq!(stops(&ring, &onward, "ring/a"), ["ring/c"]);
    assert_eq!(
        refused(&ring, &onward, "ring/a", &["ring/b", "ring/a"]),
        ("TURNED_BACK", Some(1))
    );
}

#[test]
fn routes_that_differ_in_price_stay_apart() {
    let value = json!({
        "id": "b",
        "layouts": [{"id": "sea", "shape": {"kind": "points"}, "spots": [{"id": "a"}, {"id": "b"}]}],
        "links": [
            {"id": "sail", "from": "sea/a", "to": "sea/b", "price": {"days": 5}},
            {"id": "steam", "from": "sea/a", "to": "sea/b", "price": {"days": 1, "coal": 3}},
            {"id": "drift", "from": "sea/a", "to": "sea/b", "price": {"days": 9, "coal": 3}}
        ]
    });
    let sea = map(&value, json!({}));
    let found = sea.reach(&Mover::default(), &on("sea/a")).unwrap();
    let by: Vec<_> = found
        .iter()
        .map(|row| row.path[0].by.clone().unwrap())
        .collect();
    // Kinds of price are compared by name, so the way without coal is first.
    assert_eq!(by, ["sail", "steam"]);
    let poor = mover(json!({"allowance": {"days": 9}}));
    assert_eq!(
        sea.reach(&poor, &on("sea/a")).unwrap()[0].path[0]
            .by
            .as_deref(),
        Some("sail")
    );
    assert_eq!(
        refused(&sea, &poor, "sea/a", &["sea/b"]),
        ("WHICH_WAY", Some(0))
    );
    let drift = [Step {
        to: "sea/b".into(),
        by: Some("drift".into()),
    }];
    let drifted = sea.walk(&Mover::default(), &on("sea/a"), &drift).unwrap();
    assert_eq!(drifted.cost["days"], 9);
}

#[test]
fn pieces_block_by_what_they_say() {
    let row = squares(3, 1, "no");
    let reached = |blocks: &str, who: Value| {
        let piece = json!({"id": "guard", "at": "yard/2,1", "blocks": blocks, "tags": ["red"]});
        let own = json!({"id": "me", "at": "yard/1,1", "blocks": "everything"});
        stops(
            &map(&row, json!({"pieces": [piece, own]})),
            &mover(who),
            "yard/1,1",
        )
    };
    let (near, far) = ("yard/2,1", "yard/3,1");
    let me = json!({"piece": "me"});
    assert_eq!(reached("nothing", me.clone()), [near, far]);
    assert_eq!(reached("stopping", me.clone()), [far]);
    assert_eq!(reached("passing", me.clone()), [near]);
    assert!(reached("everything", me).is_empty());
    assert_eq!(
        reached("everything", json!({"piece": "me", "passes": ["red"]})),
        [far]
    );

    let small = with(
        row,
        "/layouts/0",
        json!({
            "id": "yard", "shape": {"kind": "squares", "columns": 2, "rows": 1},
            "spots": [{"id": "2,1", "room": 2}]
        }),
    );
    let piece = |id: &str| json!({"id": id, "at": "yard/2,1", "blocks": "nothing"});
    let one = map(&small, json!({"pieces": [piece("a")]}));
    assert_eq!(stops(&one, &Mover::default(), "yard/1,1"), [near]);
    let two = map(&small, json!({"pieces": [piece("a"), piece("b")]}));
    assert_eq!(
        refused(&two, &Mover::default(), "yard/1,1", &[near]),
        ("FULL", Some(0))
    );
    assert_eq!(two.pieces_on(near).unwrap().len(), 2);
}

fn tiles() -> Value {
    json!({
        "id": "b",
        "layouts": [{
            "id": "land", "step": {"steps": 1},
            "shape": {"kind": "tiles", "columns": 4, "rows": 4, "grid": "squares", "sides": "match"}
        }],
        "tiles": [
            {"id": "bend", "grid": "squares", "cells": [{"across": 0, "down": 0}], "spots": [{"id": "road"}, {"id": "field"}],
             "ports": [
                {"cell": {"across": 0, "down": 0}, "side": 0, "kind": "road", "spot": "road"},
                {"cell": {"across": 0, "down": 0}, "side": 1, "kind": "road", "spot": "road"}
             ]},
            {"id": "blank", "grid": "squares", "cells": [{"across": 0, "down": 0}], "spots": [{"id": "field"}]},
            {"id": "long", "grid": "squares", "cells": [{"across": 0, "down": 0}, {"across": 1, "down": 0}],
             "spots": [{"id": "west"}, {"id": "east"}], "turns": [0, 1],
             "links": [{"id": "gate", "from": "west", "to": "east"}]}
        ]
    })
}

fn lay(id: &str, tile: &str, column: u32, row: u32, turn: u8) -> Value {
    json!({"id": id, "tile": tile, "layout": "land", "column": column, "row": row, "turn": turn})
}

#[test]
fn a_turned_tile_joins_by_its_ports_and_keeps_its_places() {
    let value = tiles();
    let joined = json!({"tiles": [lay("one", "bend", 2, 2, 0), lay("two", "bend", 3, 2, 2)]});
    let land = map(&value, joined.clone());
    assert_eq!(stops(&land, &steps(1), "land/one.road"), ["land/two.road"]);
    assert!(stops(&land, &steps(1), "land/one.field").is_empty());
    let turned = json!({"tiles": [lay("one", "bend", 2, 2, 0), lay("two", "bend", 3, 2, 1)]});
    only(&value, turned.clone(), "MISMATCH", "/live/tiles/1");
    let loose = with(value.clone(), "/layouts/0/shape/sides", json!("any"));
    let turned_away = turned.clone();
    let loose = map(&loose, turned);
    assert!(stops(&loose, &steps(1), "land/one.road").is_empty());
    assert_eq!(loose.places().count(), 4);
    // An edge between them waits until the tiles face each other.
    let toll = json!({"id": "toll", "from": "land/one.road", "to": "land/two.road", "price": {"steps": 2}});
    let mut value = with(value, "/layouts/0/shape/sides", json!("any"));
    value["edges"] = json!([toll]);
    assert!(problems(&value, turned_away).is_empty());
    let value = with(value, "/layouts/0/shape/sides", json!("match"));
    assert!(stops(&map(&value, joined), &steps(1), "land/one.road").is_empty());

    let long = json!({"tiles": [lay("l", "long", 4, 1, 1)], "crossings": {"land/l.gate": {"open": false}}});
    let shut = map(&value, long);
    assert!(stops(&shut, &steps(1), "land/l.west").is_empty());
    for (laid, code) in [
        (json!([lay("l", "long", 4, 1, 0)]), "OFF_BOARD"),
        (json!([lay("l", "long", 1, 1, 2)]), "BAD_TURN"),
        (
            json!([lay("l", "blank", 2, 1, 0), lay("m", "long", 1, 1, 0)]),
            "OVERLAP",
        ),
        (json!([lay("l", "gone", 1, 1, 0)]), "UNKNOWN_TILE"),
    ] {
        let found = problems(&value, json!({"tiles": laid}));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, code);
    }
}

#[test]
fn a_hidden_tile_says_nothing_about_its_face() {
    let value = tiles();
    let now = |face: &str, turn: u8, revealed: bool| {
        let mut two = lay("two", face, 3, 2, turn);
        two["revealed"] = json!(revealed);
        json!({
            "tiles": [lay("one", "bend", 2, 2, 0), two],
            "pieces": [{"id": "me", "at": "land/one.road"}]
        })
    };
    let answers = |now: Value| {
        let land = map(&value, now);
        let places: Vec<String> = land.places().map(str::to_string).collect();
        let reached = land.reach(&Mover::default(), &on("land/one.road")).unwrap();
        let seen = land.sight(&on("land/one.road"), &on("land/two.road"));
        (places, reached, seen, land.neighbours("land/one.road"))
    };
    let hidden = answers(now("bend", 2, false));
    assert_eq!(hidden, answers(now("blank", 0, false)));
    assert!(hidden.1.is_empty());
    assert_eq!(answers(now("bend", 2, true)).1.len(), 1);
}

#[test]
fn a_hex_tile_turns_all_the_way_round() {
    let hub = [0, 1, 2, 3, 4, 5].map(
        |side| json!({"cell": {"across": 0, "down": 0}, "side": side, "kind": "way", "spot": "s"}),
    );
    let value = json!({
        "id": "b",
        "layouts": [{"id": "land", "shape": {"kind": "tiles", "columns": 7, "rows": 7, "grid": "hexes"}}],
        "tiles": [
            {"id": "pair", "grid": "hexes", "spots": [{"id": "s"}],
             "cells": [{"across": 0, "down": 0}, {"across": 1, "down": 0}],
             "ports": [{"cell": {"across": 1, "down": 0}, "side": 2, "kind": "way", "spot": "s"}]},
            {"id": "hub", "grid": "hexes", "spots": [{"id": "s"}], "cells": [{"across": 0, "down": 0}],
             "ports": (hub)}
        ]
    });
    // Two cells away from 4,4 in each direction, clockwise from the right.
    let hubs = [(6, 4), (5, 6), (3, 6), (2, 4), (3, 2), (5, 2)];
    for (turn, (column, row)) in hubs.into_iter().enumerate() {
        let now =
            json!({"tiles": [lay("p", "pair", 4, 4, turn as u8), lay("h", "hub", column, row, 0)]});
        let land = map(&value, now);
        assert_eq!(
            stops(&land, &Mover::default(), "land/p.s"),
            ["land/h.s"],
            "{turn}"
        );
    }
}

fn levels() -> Value {
    json!({
        "id": "b",
        "layouts": [
            {"id": "wild", "shape": {"kind": "hexes", "columns": 4, "rows": 1}, "step": {"days": 1}},
            {"id": "crypt", "shape": {"kind": "points"}, "step": {"steps": 1},
             "spots": [{"id": "stair"}, {"id": "tomb"}]}
        ],
        "copies": [{"id": "vault", "of": "crypt"}],
        "links": [
            {"id": "gate", "from": "crypt/stair", "to": "crypt/tomb"},
            {"id": "west", "from": "wild/1,1", "to": "crypt/stair", "price": {"days": 1}},
            {"id": "east", "from": "wild/4,1", "to": "vault/stair", "price": {"days": 1}}
        ],
        "regions": [{"id": "below", "places": ["crypt/stair", "crypt/tomb"]}]
    })
}

#[test]
fn levels_join_by_links_and_a_copy_keeps_its_own_way_back() {
    let value = levels();
    let all = map(&value, json!({}));
    let one = mover(json!({"allowance": {"days": 1, "steps": 1}}));
    assert_eq!(stops(&all, &one, "crypt/stair"), ["crypt/tomb", "wild/1,1"]);
    assert_eq!(stops(&all, &one, "vault/stair"), ["vault/tomb", "wild/4,1"]);
    assert_eq!(
        all.region("vault.below").unwrap(),
        ["vault/stair", "vault/tomb"]
    );
    let shut = map(
        &value,
        json!({"crossings": {"vault.gate": {"open": false}}}),
    );
    assert_eq!(stops(&shut, &one, "vault/stair"), ["wild/4,1"]);
    assert_eq!(stops(&shut, &one, "crypt/stair").len(), 2);

    let mut drop = value.clone();
    drop["links"][2]["one_way"] = json!(true);
    let drop = map(&drop, json!({}));
    assert_eq!(stops(&drop, &one, "vault/stair"), ["vault/tomb"]);
    assert_eq!(stops(&drop, &one, "crypt/stair").len(), 2);
    let held = json!({"pieces": [{"id": "ghoul", "at": "crypt/stair", "blocks": "everything"}]});
    assert_eq!(
        refused(&map(&value, held), &one, "wild/1,1", &["crypt/stair"]),
        ("OCCUPIED", Some(0))
    );
    let gone = with(value.clone(), "/links/1/to", json!("crypt/landing"));
    only(&gone, json!({}), "UNKNOWN_PLACE", "/links/1/to");
    let lost = problems(&with(value, "/copies/0/of", json!("cave")), json!({}));
    assert_eq!(lost[0], ("UNKNOWN_LAYOUT".into(), "/copies/0/of".into()));
}

fn table(obstacles: Value) -> Value {
    json!({"id": "b", "layouts": [{
        "id": "field", "touching": "clear", "step": {"move": 1}, "spots": [{"id": "gate", "at": {"x": 9000, "y": 9000}}],
        "shape": {"kind": "measured", "unit": "inch", "parts": 1000, "width": 20000, "height": 20000, "obstacles": obstacles}
    }]})
}

fn at(x: i64, y: i64) -> Position {
    Position::Point {
        layout: "field".into(),
        x,
        y,
    }
}

fn to(x: i64, y: i64) -> Point {
    Point { x, y }
}

fn base(radius: i64, allowance: i64) -> Mover {
    mover(json!({"radius": radius, "allowance": {"move": allowance}}))
}

#[test]
fn a_measured_move_is_exact_to_one_part() {
    let field = map(&table(json!([])), json!({}));
    let moved = field
        .travel(&base(0, 6000), &at(0, 0), &[to(3000, 4000)])
        .unwrap();
    assert_eq!((moved.length, moved.cost["move"]), (5000, 5000));
    assert!(field
        .travel(&base(0, 5000), &at(0, 0), &[to(3000, 4000)])
        .is_ok());
    let beyond = field.travel(&base(0, 5000), &at(0, 0), &[to(3000, 4001)]);
    assert_eq!(beyond.unwrap_err().code, "TOO_FAR");
    let round = [to(3000, 0), to(3000, 4000)];
    assert_eq!(
        field
            .travel(&base(0, 7000), &at(0, 0), &round)
            .unwrap()
            .length,
        7000
    );
    let short = field.travel(&base(0, 6000), &at(0, 0), &round).unwrap_err();
    assert_eq!((short.code, short.step), ("TOO_FAR", Some(1)));
    let edge = field.travel(&base(500, 6000), &at(500, 500), &[to(499, 900)]);
    assert_eq!(edge.unwrap_err().code, "OFF_BOARD");
    let far = field
        .distance(Metric::Straight, &at(0, 0), &at(1, 1))
        .unwrap();
    assert_eq!(far, Some(2));
}

#[test]
fn the_whole_base_must_clear_a_wall_on_the_way() {
    let wall = json!([{"id": "hut", "outline": [
        {"x": 4000, "y": 0}, {"x": 5000, "y": 0}, {"x": 5000, "y": 2000}, {"x": 4000, "y": 2000}
    ]}]);
    let value = table(wall);
    let field = map(&value, json!({}));
    let past = [to(8000, 2500)];
    let go = |field: &Map, radius| field.travel(&base(radius, 9000), &at(1000, 2500), &past);
    assert!(go(&field, 400).is_ok());
    assert!(go(&field, 500).is_ok());
    assert_eq!(go(&field, 501).unwrap_err().code, "BLOCKED");
    let strict = map(
        &with(value, "/layouts/0/touching", json!("blocks")),
        json!({}),
    );
    assert!(go(&strict, 499).is_ok());
    assert_eq!(go(&strict, 500).unwrap_err().code, "BLOCKED");
    // Both ends are clear and a point has no width, yet the wall is between.
    let through = field.travel(&base(0, 9000), &at(1000, 1000), &[to(8000, 1000)]);
    assert_eq!(through.unwrap_err().code, "BLOCKED");
    assert_eq!(
        field.sight(&at(1000, 1000), &at(8000, 1000)).unwrap(),
        Sight::Blocked("hut".into())
    );
    assert_eq!(
        field.sight(&at(1000, 2000), &at(8000, 2000)).unwrap(),
        Sight::Clear
    );
    assert_eq!(
        strict.sight(&at(1000, 2000), &at(8000, 2000)).unwrap(),
        Sight::Blocked("hut".into())
    );

    let foe = json!({"id": "foe", "at": {"layout": "field", "x": 8000, "y": 8000}, "radius": 500, "blocks": "everything"});
    let held = map(&table(json!([])), json!({"pieces": [foe]}));
    let near = |x| held.travel(&base(500, 9000), &at(1000, 8000), &[to(x, 8000)]);
    assert!(near(7000).is_ok());
    assert_eq!(near(7001).unwrap_err().code, "OCCUPIED");
}

#[test]
fn a_bad_outline_or_scale_is_explained() {
    let outline = |corners: &[(i64, i64)]| {
        let corners = corners.iter().map(|(x, y)| json!({"x": x, "y": y}));
        table(json!([{"id": "o", "outline": corners.collect::<Vec<_>>()}]))
    };
    let path = "/layouts/0/shape/obstacles/0/outline";
    for bad in [
        &[(0, 0), (5, 5)][..],
        &[(0, 0), (5, 5), (5, 0), (0, 5)],
        &[(0, 0), (5, 0), (2, 0)],
        &[(0, 0), (0, 0), (5, 5)],
        &[(0, 0), (-5, 0), (5, 5)],
    ] {
        only(&outline(bad), json!({}), "BAD_OUTLINE", path);
    }
    // A corner may lie on a straight side.
    assert!(problems(&outline(&[(0, 0), (2, 0), (5, 0), (5, 5)]), json!({})).is_empty());
    let scale = with(table(json!([])), "/layouts/0/shape/parts", json!(0));
    only(&scale, json!({}), "BAD_SIZE", "/layouts/0/shape/parts");
}

#[test]
fn sight_stops_at_walls_ground_and_pieces() {
    let (near, far) = (on("yard/1,1"), on("yard/4,1"));
    let row = squares(4, 1, "no");
    let sees = |value: &Value, now: Value| map(value, now).sight(&near, &far).unwrap();
    assert_eq!(sees(&row, json!({})), Sight::Clear);
    let door = json!([{"id": "door", "from": "yard/2,1", "to": "yard/3,1"}]);
    let door = with(row.clone(), "/edges", door);
    let shut = json!({"crossings": {"door": {"open": false}}});
    assert_eq!(sees(&door, json!({})), Sight::Clear);
    assert_eq!(sees(&door, shut.clone()), Sight::Blocked("door".into()));
    let mut window = door.clone();
    window["edges"][0]["sees"] = json!("always");
    assert_eq!(sees(&window, shut), Sight::Clear);
    window["edges"][0]["sees"] = json!("never");
    assert_eq!(sees(&window, json!({})), Sight::Blocked("door".into()));
    let smoke = json!({"pieces": [{"id": "smoke", "at": "yard/2,1", "blocks_sight": true}]});
    assert_eq!(sees(&row, smoke), Sight::Blocked("smoke".into()));

    let mut hill = row.clone();
    hill["layouts"][0]["spots"] = json!([{"id": "2,1", "height": 2}]);
    assert_eq!(sees(&hill, json!({})), Sight::Blocked("yard/2,1".into()));
    hill["layouts"][0]["spots"] = json!([{"id": "2,1", "height": 2}, {"id": "4,1", "height": 2}]);
    assert_eq!(sees(&hill, json!({})), Sight::Clear);
}

#[test]
fn a_line_between_two_cells_follows_the_authors_choice() {
    // The corner of two squares, and the side that two hexes share.
    let hexes = json!({"id": "b", "layouts": [{
        "id": "yard", "shape": {"kind": "hexes", "columns": 3, "rows": 3}
    }], "edges": [], "links": [], "regions": []});
    for (value, from, to, one, two) in [
        (squares(2, 2, "no"), "yard/1,1", "yard/2,2", "2,1", "1,2"),
        (hexes, "yard/2,1", "yard/2,3", "1,2", "2,2"),
    ] {
        let sees = |opaque: &[&str], touching: &str| {
            let mut value = value.clone();
            let spots = opaque.iter().map(|id| json!({"id": id, "opaque": true}));
            value["layouts"][0]["spots"] = spots.collect();
            value["layouts"][0]["touching"] = json!(touching);
            map(&value, json!({})).sight(&on(from), &on(to)).unwrap() == Sight::Clear
        };
        assert!(sees(&[one], "clear") && sees(&[two], "clear"));
        assert!(!sees(&[one, two], "clear"));
        assert!(!sees(&[one], "blocks") && !sees(&[two], "blocks"));
        assert!(sees(&[], "blocks"));
    }
}

/// The same numbers on every machine, so a failure can be repeated.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % sides
    }
}

#[test]
fn sight_agrees_with_points_sampled_along_the_line() {
    let mut dice = Dice(7);
    for kind in ["squares", "hexes"] {
        for _ in 0..6 {
            let ids: Vec<(i64, i64)> = (1..=5).flat_map(|r| (1..=5).map(move |c| (c, r))).collect();
            let dark: Vec<_> = ids.iter().copied().filter(|_| dice.roll(4) == 0).collect();
            let spots = dark
                .iter()
                .map(|(c, r)| json!({"id": format!("{c},{r}"), "opaque": true}));
            let mut value = json!({"id": "b", "layouts": [{
                "id": "yard", "shape": {"kind": kind, "columns": 5, "rows": 5},
                "spots": spots.collect::<Vec<_>>()
            }]});
            let hex = kind == "hexes";
            let middle = |(c, r): (i64, i64)| match hex {
                true => (
                    c as f64 + if r % 2 == 0 { 0.5 } else { 0.0 },
                    r as f64 * 0.75f64.sqrt(),
                ),
                false => (c as f64, r as f64),
            };
            // The cell of a point is the one whose middle is nearest.
            let cell = |p: (f64, f64)| {
                let away = |id: &(i64, i64)| (middle(*id).0 - p.0).hypot(middle(*id).1 - p.1);
                *ids.iter()
                    .min_by(|a, b| away(a).total_cmp(&away(b)))
                    .unwrap()
            };
            let clear = |from, to, side: f64| {
                let (p, q) = (middle(from), middle(to));
                let (x, y) = (q.0 - p.0, q.1 - p.1);
                let long = x.hypot(y);
                (0..=600).all(|n| {
                    let t = f64::from(n) / 600.0;
                    let at = (p.0 + x * t - y / long * side, p.1 + y * t + x / long * side);
                    // A line along the rim of the grid leaves it on one side.
                    let here = cell(at);
                    let off = (middle(here).0 - at.0).abs() > 0.5 + 1e-9
                        || (!hex && (middle(here).1 - at.1).abs() > 0.5 + 1e-9);
                    off || here == from || here == to || !dark.contains(&here)
                })
            };
            for touching in ["clear", "blocks"] {
                value["layouts"][0]["touching"] = json!(touching);
                let yard = map(&value, json!({}));
                for (n, &from) in ids.iter().enumerate() {
                    for &to in &ids[n + 1..] {
                        let (one, two) = (clear(from, to, 1e-4), clear(from, to, -1e-4));
                        let expected = if touching == "clear" {
                            one || two
                        } else {
                            one && two
                        };
                        let name = |(c, r)| on(&format!("yard/{c},{r}"));
                        let (there, back) = (
                            yard.sight(&name(from), &name(to)),
                            yard.sight(&name(to), &name(from)),
                        );
                        assert_eq!(
                            there.unwrap() == Sight::Clear,
                            expected,
                            "{kind} {from:?} {to:?} {dark:?}"
                        );
                        assert_eq!(back.unwrap() == Sight::Clear, expected);
                    }
                }
            }
        }
    }
}

#[test]
fn an_exact_line_agrees_with_points_sampled_along_it() {
    let mut dice = Dice(11);
    let mut both = [0, 0];
    for _ in 0..400 {
        let mut point = || to(dice.roll(9) as i64, dice.roll(9) as i64);
        let (a, b, c, p, q) = (point(), point(), point(), point(), point());
        let turn = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
            (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
        };
        let real = |p: Point| (p.x as f64, p.y as f64);
        if turn(real(a), real(b), real(c)) == 0.0 || p == q {
            continue;
        }
        let corners = [a, b, c].map(|p| json!({"x": p.x, "y": p.y}));
        let field = map(&table(json!([{"id": "o", "outline": corners}])), json!({}));
        let inside = (1..3000).any(|n| {
            let t = f64::from(n) / 3000.0;
            let at = (
                real(p).0 + (q.x - p.x) as f64 * t,
                real(p).1 + (q.y - p.y) as f64 * t,
            );
            let sides = [(a, b), (b, c), (c, a)].map(|(a, b)| turn(real(a), real(b), at));
            sides.iter().all(|n| *n > 1e-9) || sides.iter().all(|n| *n < -1e-9)
        });
        both[usize::from(inside)] += 1;
        let clear = field.sight(&at(p.x, p.y), &at(q.x, q.y)).unwrap() == Sight::Clear;
        assert_eq!(clear, !inside, "{a:?} {b:?} {c:?} {p:?} {q:?}");
    }
    assert!(both[0] > 50 && both[1] > 50, "{both:?}");
}

/// Every price at which a place can be reached, by trying every path.
#[derive(Default)]
struct Trial {
    enter: BTreeMap<(i64, i64), (i64, i64)>,
    closed: BTreeSet<((i64, i64), (i64, i64))>,
    found: BTreeMap<(i64, i64), BTreeSet<(i64, i64)>>,
}

impl Trial {
    fn go(&mut self, path: &mut Vec<(i64, i64)>, spent: (i64, i64), most: (i64, i64)) {
        let from = path[path.len() - 1];
        for (x, y) in [(0, 1), (1, 0), (0, -1), (-1, 0)] {
            let to = (from.0 + x, from.1 + y);
            let Some(price) = self.enter.get(&to) else {
                continue;
            };
            let cost = (spent.0 + 1 + price.0, spent.1 + price.1);
            let shut = self.closed.contains(&(from, to));
            if shut || path.contains(&to) || cost.0 > most.0 || cost.1 > most.1 {
                continue;
            }
            self.found.entry(to).or_default().insert(cost);
            path.push(to);
            self.go(path, cost, most);
            path.pop();
        }
    }
}

#[test]
fn reach_finds_what_trying_every_path_finds() {
    let mut dice = Dice(3);
    let name = |(c, r): (i64, i64)| format!("yard/{c},{r}");
    for _ in 0..40 {
        let mut trial = Trial::default();
        let mut value = squares(3, 3, "no");
        let (mut spots, mut edges) = (Vec::new(), Vec::new());
        for cell in (1..=3).flat_map(|r| (1..=3).map(move |c| (c, r))) {
            let price = (dice.roll(3) as i64, dice.roll(3) as i64);
            trial.enter.insert(cell, price);
            let id = format!("{},{}", cell.0, cell.1);
            spots.push(json!({"id": id, "price": {"steps": price.0, "fuel": price.1}}));
            for to in [(cell.0 + 1, cell.1), (cell.0, cell.1 + 1)] {
                if to.0 > 3 || to.1 > 3 || dice.roll(4) > 0 {
                    continue;
                }
                let one_way = dice.roll(2) == 0;
                trial.closed.insert((cell, to));
                if !one_way {
                    trial.closed.insert((to, cell));
                }
                let id = format!("e{}", edges.len());
                edges.push(json!({"id": id, "from": name(cell), "to": name(to), "open": false, "one_way": one_way}));
            }
        }
        value["layouts"][0]["spots"] = json!(spots);
        value["edges"] = json!(edges);
        let yard = map(&value, json!({}));
        let most = (4 + dice.roll(5) as i64, dice.roll(7) as i64);
        trial.go(&mut vec![(1, 1)], (0, 0), most);
        let mut expected = BTreeSet::new();
        for (place, costs) in &trial.found {
            for cost in costs {
                let better = |other: &&(i64, i64)| other.0 <= cost.0 && other.1 <= cost.1;
                if costs.iter().filter(better).count() == 1 {
                    expected.insert((name(*place), cost.0, cost.1));
                }
            }
        }
        let who = mover(json!({"allowance": {"steps": most.0, "fuel": most.1}}));
        let found = yard.reach(&who, &on("yard/1,1")).unwrap();
        let listed = found
            .iter()
            .map(|row| (row.place.clone(), row.cost["steps"], row.cost["fuel"]));
        assert_eq!(listed.clone().collect::<BTreeSet<_>>(), expected);
        assert_eq!(listed.count(), expected.len());
        // Every way it offers is accepted as it stands, at the price it named.
        for row in &found {
            assert_eq!(&yard.walk(&who, &on("yard/1,1"), &row.path).unwrap(), row);
        }
    }
}

#[test]
fn a_loop_encloses_its_inside_until_it_is_broken() {
    let yard = map(&squares(5, 5, "no"), json!({}));
    let ring = ["2,2", "3,2", "4,2", "2,3", "4,3", "2,4", "3,4", "4,4"];
    let mut ring: Vec<String> = ring.iter().map(|id| format!("yard/{id}")).collect();
    assert_eq!(yard.enclosed(&ring).unwrap(), [["yard/3,3"]]);
    assert_eq!(yard.parts(&ring).unwrap().len(), 1);
    ring.remove(1);
    assert!(yard.enclosed(&ring).unwrap().is_empty());
    assert_eq!(yard.parts(&ring).unwrap().len(), 1);
    ring.remove(5);
    assert_eq!(yard.parts(&ring).unwrap().len(), 2);
    assert_eq!(
        yard.enclosed(&["moon/1".to_string()]).unwrap_err().code,
        "UNKNOWN_PLACE"
    );
}

#[test]
fn distances_name_how_they_are_measured() {
    let wall = json!([{"id": "w", "from": "yard/1,1", "to": "yard/2,1", "open": false}]);
    let yard = map(&with(squares(4, 5, "no"), "/edges", wall), json!({}));
    let between = |metric, to: &str| yard.distance(metric, &on("yard/1,1"), &on(to)).unwrap();
    assert_eq!(between(Metric::Crossings, "yard/2,1"), Some(3));
    assert_eq!(between(Metric::Sides, "yard/4,5"), Some(7));
    assert_eq!(between(Metric::Diagonals, "yard/4,5"), Some(4));
    assert_eq!(between(Metric::Straight, "yard/4,5"), Some(500));
    assert_eq!(between(Metric::Straight, "yard/2,2"), Some(142));
    let all = map(&levels(), json!({}));
    let apart = all.distance(Metric::Sides, &on("wild/1,1"), &on("crypt/stair"));
    assert_eq!(apart, Ok(None));
}

#[test]
fn too_large_a_board_is_refused_before_it_is_built() {
    let huge = squares(u32::MAX, u32::MAX, "no");
    only(&huge, json!({}), "TOO_LARGE", "/layouts");
    let mut copied = squares(100, 100, "no");
    assert!(problems(&copied, json!({})).is_empty());
    copied["copies"] = json!([{"id": "again", "of": "yard"}]);
    only(&copied, json!({}), "TOO_LARGE", "/layouts");
    let long = json!({"id": "b", "layouts": [{
        "id": "land", "shape": {"kind": "tiles", "columns": 4294967295u32, "rows": 1, "grid": "hexes"}
    }]});
    only(&long, json!({}), "TOO_LARGE", "/layouts/0/shape");
    let dear = with(
        squares(2, 2, "no"),
        "/layouts/0/step/steps",
        json!(i64::MAX),
    );
    only(&dear, json!({}), "BAD_PRICE", "/layouts/0/step");
    let crowd: Vec<Value> = (0..=MAX_PIECES)
        .map(|n| json!({"id": format!("p{n}"), "at": "yard/1,1"}))
        .collect();
    only(
        &squares(2, 2, "no"),
        json!({"pieces": crowd}),
        "TOO_LARGE",
        "/live/pieces",
    );
    let yard = map(&squares(2, 2, "no"), json!({}));
    let long = vec![way(&["yard/2,1"])[0].clone(); MAX_PATH + 1];
    let refusal = yard
        .walk(&Mover::default(), &on("yard/1,1"), &long)
        .unwrap_err();
    assert_eq!(refusal.code, "TOO_LARGE");
}

#[test]
fn a_board_and_its_game_come_back_from_a_file_the_same() {
    for (value, now) in [
        (circuit(), json!({"crossings": {"switch": {"open": false}}})),
        (
            levels(),
            json!({"pieces": [{"id": "me", "at": "vault/tomb"}]}),
        ),
        (tiles(), json!({"tiles": [lay("l", "long", 4, 1, 1)]})),
        (
            table(json!([])),
            json!({"pieces": [{"id": "me", "at": {"layout": "field", "x": 3000, "y": 4000}}]}),
        ),
    ] {
        let (first, now) = (board(value), live(now));
        let file = serde_json::to_string(&(&first, &now)).unwrap();
        let again: (Board, Live) = serde_json::from_str(&file).unwrap();
        assert_eq!(again, (first, now));
        assert!(Map::new(&again.0, &again.1).is_ok());
    }
    for (path, word) in [
        ("", "colour"),
        ("/layouts/0", "zoom"),
        ("/layouts/0/shape", "zoom"),
    ] {
        let mut value = circuit();
        value.pointer_mut(path).unwrap()[word] = json!(1);
        assert!(serde_json::from_value::<Board>(value).is_err(), "{path}");
    }
}

#[test]
fn a_game_that_does_not_fit_its_board_is_explained() {
    let yard = squares(2, 2, "no");
    let piece = |at: &str| json!({"pieces": [{"id": "me", "at": at}]});
    only(
        &yard,
        piece("yard/3,1"),
        "UNKNOWN_PLACE",
        "/live/pieces/0/at",
    );
    only(
        &yard,
        piece("yard/01,1"),
        "UNKNOWN_PLACE",
        "/live/pieces/0/at",
    );
    let point = json!({"pieces": [{"id": "me", "at": {"layout": "yard", "x": 1, "y": 1}}]});
    only(&yard, point, "UNKNOWN_LAYOUT", "/live/pieces/0/at");
    let twice = json!({"pieces": [{"id": "me", "at": "yard/1,1"}, {"id": "me", "at": "yard/2,1"}]});
    only(&yard, twice, "DUPLICATE_ID", "/live/pieces/1/id");
    let cell = with(
        yard.clone(),
        "/layouts/0",
        json!({
            "id": "yard", "shape": {"kind": "squares", "columns": 2, "rows": 2}, "spots": [{"id": "3,1"}]
        }),
    );
    only(&cell, json!({}), "UNKNOWN_CELL", "/layouts/0/spots/0/id");
    only(
        &with(yard, "/layouts/0/id", json!("a/b")),
        json!({}),
        "BAD_ID",
        "/layouts/0/id",
    );
}

#[test]
fn a_link_lands_on_a_named_point_only_where_the_base_fits() {
    let mut value = table(json!([]));
    let camp = json!({"id": "camp", "shape": {"kind": "points"}, "spots": [{"id": "tent"}]});
    value["layouts"].as_array_mut().unwrap().push(camp);
    value["links"] = json!([{"id": "path", "from": "camp/tent", "to": "field/gate"}]);
    let foe = |x: i64| {
        let at = json!({"layout": "field", "x": x, "y": 9000});
        map(
            &value,
            json!({"pieces": [{"id": "foe", "at": at, "radius": 500}]}),
        )
    };
    let who = mover(json!({"radius": 500}));
    assert_eq!(stops(&foe(8000), &who, "camp/tent"), ["field/gate"]);
    assert_eq!(
        refused(&foe(8001), &who, "camp/tent", &["field/gate"]),
        ("OCCUPIED", Some(0))
    );
    // The same spot, whether it is given by name or by its numbers.
    let back = foe(2000).walk(&who, &at(9000, 9000), &way(&["camp/tent"]));
    assert_eq!(back.unwrap().place, "camp/tent");
    let lost = foe(2000).walk(&who, &at(9000, 9001), &way(&["camp/tent"]));
    assert_eq!(lost.unwrap_err().code, "NO_WAY");
}

#[test]
fn a_place_knows_its_regions() {
    let all = map(&levels(), json!({}));
    assert_eq!(all.regions_of("crypt/tomb").unwrap(), ["below"]);
    assert!(all.regions_of("wild/1,1").unwrap().is_empty());
    assert_eq!(all.region("above").unwrap_err().code, "UNKNOWN_REGION");
    let wrong = with(levels(), "/regions/0/places/0", json!("crypt/pit"));
    only(&wrong, json!({}), "UNKNOWN_PLACE", "/regions/0/places/0");
    let twice = with(levels(), "/copies/0/id", json!("wild"));
    assert_eq!(problems(&twice, json!({}))[0].1, "/copies/0/id");
    let mut later = levels();
    later["copies"] = json!([{"id": "lost", "of": "cave"}, {"id": "a/b", "of": "crypt"}]);
    let paths: Vec<String> = problems(&later, json!({}))
        .into_iter()
        .map(|row| row.1)
        .collect();
    assert!(paths.contains(&"/copies/1/id".to_string()), "{paths:?}");
}

#[test]
fn every_way_offered_is_short_enough_to_submit() {
    // Only the far end is a stop, so the one way offered is the longest.
    let corridor = |steps: usize| {
        let names: Vec<String> = (0..=steps).map(|n| format!("s{n}")).collect();
        let spots = names.iter().enumerate();
        let spots = spots.map(|(n, id)| json!({"id": id, "stop": n == steps}));
        let spots: Vec<Value> = spots.collect();
        let shape = json!({"kind": "points", "lanes": [{"spots": names}]});
        let layout = json!({"id": "hall", "shape": shape, "spots": spots});
        map(&json!({"id": "b", "layouts": [layout]}), json!({}))
    };
    let start = on("hall/s0");
    let whole = corridor(MAX_PATH);
    let found = whole.reach(&Mover::default(), &start).unwrap();
    assert_eq!((found.len(), found[0].path.len()), (1, MAX_PATH));
    let walked = whole.walk(&Mover::default(), &start, &found[0].path);
    assert_eq!(walked.unwrap(), found[0]);
    let longer = corridor(MAX_PATH + 1).reach(&Mover::default(), &start);
    assert_eq!(longer.unwrap_err().code, "TOO_MANY_WAYS");
}

#[test]
fn a_long_way_round_does_not_hide_the_short_ones() {
    let names: Vec<String> = (0..MAX_PATH + 200).map(|n| format!("s{n}")).collect();
    let spots: Vec<Value> = names.iter().map(|id| json!({"id": id})).collect();
    let lane = json!({"spots": names, "loops": true, "both_ways": true});
    let value = json!({"id": "b", "layouts": [{
        "id": "ring", "step": {"steps": 1}, "spots": spots,
        "shape": {"kind": "points", "lanes": [lane]}
    }]});
    let ring = map(&value, json!({}));
    let onward = mover(json!({"may_turn_back": false}));
    let found = ring.reach(&onward, &on("ring/s0")).unwrap();
    assert_eq!(found.len(), names.len() - 1);
    let longest = found.iter().map(|row| row.path.len()).max();
    assert_eq!(longest, Some(names.len() / 2));
}
