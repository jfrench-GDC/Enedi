//! Rebuilt games on the real table program, over HTTP.

use serde_json::{json, Value};

use crate::program::{Place, GUEST};
use crate::table::*;

const SCENARIO: &str = "id: cellar
title: The Cellar
ruleset: tiny
starting_location: cellar
locations:
- {id: cellar, name: The Cellar, description: Cold stone.}
party:
- {id: ada, name: Ada, hp: 6, max_hp: 6, heritage: Human}
- {id: bo, name: Bo, hp: 6, max_hp: 6, heritage: Human}
encounters:
- id: rats
  name: Rats
  location: cellar
  enemies:
  - {id: rat, name: A rat, hp: 1, max_hp: 1, ac: 10, damage: 1d6}
";

/// What the seat holds, by the name of each number.
pub fn held(state: &Value) -> Value {
    let rows = state["authored"]["resources"].rows().iter();
    object(rows.map(|row| (text(&row["id"]), row["current"].clone())))
}

fn labels(state: &Value) -> Value {
    list(
        state["authored"]["actions"]
            .rows()
            .iter()
            .map(|row| &row["label"]),
    )
}

#[test]
fn a_player_builds_a_character_by_the_books_own_form_and_plays_it() {
    let place = Place::new("tiny", SCENARIO);
    let program = place.open(&[]);
    let ada = program.desk(GUEST);
    let (status, state) = ada.post("/api/seats/claim", json!({"seat": "ada"}));
    assert_eq!(status, 200, "{state}");
    let choice = &state["character_choice"];
    assert!(choice["schema"].on("title") && choice["schema"].on("sections"));
    assert_eq!(choice["written"]["name"], "Ada");
    let draft = json!({"name": "Isa", "heritage": "Dwarf"});
    let (status, state) = ada.post("/api/character/check", json!({"sheet": draft, "rev": 3}));
    let shown = state["character_choice"]["draft"].clone();
    assert_eq!((status, shown["rev"].n()), (200, 3));
    assert!(shown["result"].on("issues"));
    let (status, state) = ada.post(
        "/api/character/choose",
        json!({"mode": "build", "sheet": draft}),
    );
    assert_eq!(
        (status, &state["error"]),
        (400, &shown["result"]["issues"][0])
    );
    assert!(state["state"].on("character_choice"), "still open");

    let whole = merged(&cast("tiny")[0]["draft"], json!({"name": "Isa"}));
    let plan = shipped_book("tiny")["creation"].clone();
    let checked = call("creation", json!(["check", plan, whole]))["sheet"].clone();
    let chosen = json!({"mode": "build", "sheet": whole, "command_id": "pick"});
    let (status, state) = ada.post("/api/character/choose", chosen);
    assert_eq!(status, 200, "{state}");
    assert!(!state.get_or("character_choice", Value::Null).truthy());
    let names = list(state["party"].rows().iter().map(|row| &row["name"]));
    assert_eq!(names, json!(["Isa", "Bo"]));
    assert_eq!(held(&state)["hp"], checked["hp"]);
    assert_eq!(
        ada.post("/api/character/choose", json!({"mode": "written"}))
            .0,
        400
    );

    let bo = program.desk(GUEST);
    let state = bo.post("/api/seats/claim", json!({"seat": "bo"})).1;
    assert_eq!(state["character_choice"]["written"]["name"], "Bo");
    assert_eq!(
        bo.post("/api/character/choose", json!({"mode": "written"}))
            .0,
        200
    );

    let (status, state) = ada.press("evade", "e1", json!({}));
    assert_eq!(status, 200, "{state}");
    assert_eq!(
        (held(&state)["actions"].n(), held(&state)["evading"].n()),
        (1, 1)
    );
    let (status, state) = ada.press("attack-strike", "a1", json!({"target": "rat"}));
    assert_eq!(status, 200, "{state}");

    // The table closed while the attack waits for its odds. It opens where it stopped.
    drop(program);
    let program = place.open(&[]);
    ada.moved_to(&program.address);
    let state = ada.state();
    assert!(!state.get_or("character_choice", Value::Null).truthy());
    let rows = state["authored"]["actions"].rows().iter();
    let even = rows.clone().find(|row| row["label"] == "Even: two dice");
    let even = even.unwrap_or_else(|| panic!("{}", labels(&state)))["id"].clone();
    // The question is Ada's: Bo is not offered the answers and cannot give one.
    bo.moved_to(&program.address);
    assert!(!labels(&bo.state()).has("Even: two dice"));
    assert_eq!(bo.press(even.s(), "b1", json!({})).0, 400);
    let answer = json!({"type": "procedure_answer", "value": "even", "command_id": "b1"});
    assert_eq!(bo.post("/api/act", answer).0, 400);
    let (status, state) = ada.press(even.s(), "a2", json!({}));
    assert_eq!(status, 200, "{state}");
    assert_eq!(held(&state)["actions"], 0);
    let again = ada.press(even.s(), "a2", json!({})).1;
    assert_eq!(held(&again), held(&state), "a retry is the same command");
    let (status, state) = ada.press("focus", "f1", json!({}));
    assert_eq!((status, state["error"].s()), (400, "Insufficient Actions"));
}
