//! M19. The shipped game of nights: its score, its last round, going back, and the
//! adventure that comes after it.

use serde_json::{json, Value};

use crate::projects::{published, Project};
use crate::table::*;

fn adventure(name: &str) -> Value {
    let file = engine_folder()
        .join("scenarios")
        .join(format!("{name}.yaml"));
    serde_yaml::from_str(&std::fs::read_to_string(file).expect("the adventure")).expect("a scene")
}

fn street(seed: u32) -> Project {
    let scene = adventure("wick_street");
    let table = published(
        &shipped_book("lamplighters"),
        Dice::Seed(seed),
        &scene["party"],
        &json!({"play": scene["play"]}),
    );
    let next = table.engine.shelf.path().join("scenarios");
    let file = next.join("harbour_contract.yaml");
    std::fs::write(file, adventure("harbour_contract").to_string()).expect("the next one");
    table
}

fn status(table: &Project) -> String {
    table.engine.campaign()["status"].s().to_string()
}

fn acting(table: &Project) -> String {
    text(table.view("hesper")["turn"]["acting"][0]["id"].clone())
}

/// Everybody lights what they can, and fetches oil when there is none.
fn turn(table: &Project) {
    let seat = acting(table);
    let oil = table.balance("oil", &seat);
    let does = if oil == 0 { "fetch" } else { "light" };
    table.play(does, &seat, json!({}));
}

fn go_on(table: &Project) {
    table
        .engine
        .post("gm", "/api/next", json!({"path": "harbour"}));
    table.reload();
}

fn nights(table: &Project) -> Value {
    table.view("hesper")["score"]["series"].clone()
}

#[test]
fn a_crew_plays_its_nights_and_takes_the_next_contract() {
    let table = street(3);
    let first = acting(&table);
    table.play("favour", &first, json!({}));
    let other = acting(&table);
    assert_ne!(first, other, "one thing is a whole turn");
    table.refuse("light", &first, json!({}));
    let seen = by_id(&table.view(&other)["score"]["rows"], &first)["parts"].to_string();
    assert!(!seen.contains("Favours"), "a favour is quiet: {seen}");

    let mut night = 1;
    for _ in 0..200 {
        if status(&table) != "active" {
            break;
        }
        let oil: Vec<Value> = ["hesper", "tobias", "odile"]
            .iter()
            .map(|seat| table.balance("oil", seat))
            .collect();
        turn(&table);
        let now = nights(&table)["hand"]["number"].as_i64().unwrap_or(night);
        if now != night {
            night = now;
            let kept = ["hesper", "tobias", "odile"].map(|seat| table.balance("oil", seat));
            let spent = oil.iter().zip(&kept).filter(|(a, b)| a != b).count();
            assert_eq!(spent, 1, "only the last turn changed the oil");
            assert_eq!(table.balance("lamps", "odile"), 0);
            table.reload();
        }
    }
    assert!(night >= 3, "three nights, or more when they are level");
    assert_eq!(status(&table), "ended");
    let score = table.view("odile")["score"].clone();
    assert!(score["says"].s().contains("win"), "{score}");
    table.proof();

    go_on(&table);
    assert_eq!(table.engine.campaign()["title"], "The Harbour Contract");
    assert_eq!(table.balance("lamps", "hesper"), 0);
    // The gale blows at the harbour only. There a two puts a lamp out as well.
    assert_eq!(
        table.engine.campaign()["scenario"]["modules"],
        json!(["gale"])
    );
    let calm = street(3);
    for (table, lit) in [(&calm, 1), (&table, 0)] {
        let seat = acting(table);
        if table.balance("oil", &seat) == 0 {
            table.play("fetch", &seat, json!({}));
        }
        let mut seat = acting(table);
        while table.balance("oil", &seat) == 0 {
            table.play("fetch", &seat, json!({}));
            seat = acting(table);
        }
        table.engine.set_out([2]);
        table.play("light", &seat, json!({}));
        assert_eq!(table.balance("lamps", &seat), lit);
    }
}

#[test]
fn whoever_hangs_up_the_pole_is_gone_for_good() {
    let table = street(5);
    let leaves = acting(&table);
    table.play("hang-up", &leaves, json!({}));
    table.refuse("light", &leaves, json!({}));
    for _ in 0..200 {
        if status(&table) != "active" {
            break;
        }
        assert_ne!(acting_any(&table, &leaves), leaves);
        let seat = acting_any(&table, &leaves);
        let does = match table.balance("oil", &seat).as_i64() {
            Some(0) => "fetch",
            _ => "light",
        };
        table.play(does, &seat, json!({}));
    }
    assert_eq!(status(&table), "ended");
    go_on(&table);
    table.refuse("light", &leaves, json!({}));
}

#[test]
fn the_crew_agrees_to_walk_a_round_again() {
    let table = street(7);
    let crew = ["hesper", "tobias", "odile"];
    let oil = crew.map(|seat| table.balance("oil", seat));
    for _ in 0..crew.len() {
        turn(&table);
    }
    let says = |who: &str, does: &str, moment: &Value| {
        let body = json!({"type": "rewind", "op": "rewind", "do": does, "moment": moment});
        table.engine.post(who, "/api/act", body)
    };
    let list = table.engine.ask("hesper", "/api/state")["rewind"]["list"].clone();
    let start = list.rows()[0]["id"].clone();
    says("hesper", "ask", &start);
    says("tobias", "agree", &Value::Null);
    let lamps = crew.map(|seat| table.balance("lamps", seat));
    assert!(lamps.iter().any(|lit| *lit != 0), "Odile has not answered");
    table.reload();
    says("odile", "agree", &Value::Null);
    for (seat, held) in crew.iter().zip(oil) {
        assert_eq!(table.balance("lamps", seat), 0);
        assert_eq!(table.balance("oil", seat), held);
    }
    turn(&table);
    table.engine.replays();
}

/// Whose turn it is, as somebody who still plays reads it.
fn acting_any(table: &Project, gone: &str) -> String {
    let reader = ["hesper", "tobias"]
        .into_iter()
        .find(|seat| *seat != gone)
        .unwrap();
    text(table.view(reader)["turn"]["acting"][0]["id"].clone())
}
