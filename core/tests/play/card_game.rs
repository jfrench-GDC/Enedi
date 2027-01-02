//! Underhedge, the shipped example of a deck that grows, a row to buy from, prices that
//! read the cards in play and cards that lie on others. It is played from its own file.

use serde_json::{json, Value};

use crate::projects::{published, Project};
use crate::table::*;

/// Hands, decks and the row are set, so that each case knows what comes.
fn hedge(satchel: &[&str], supply: &[&str]) -> Project {
    // A designer starts from a copy, and the copy plays the same.
    let mut book = merged(
        shipped_book("underhedge"),
        json!({"id": "orchard", "name": "Orchard"}),
    );
    let rules = &mut book["procedures"];
    rules["journeys"]["cards"]["shuffled"] = json!([]);
    by_id_mut(&mut rules["zones"], "satchel")["initial"] = json!(satchel);
    by_id_mut(&mut rules["zones"], "supply")["initial"] = json!(supply);
    table(&book, 1)
}

fn table(book: &Value, seed: u32) -> Project {
    let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat)}));
    published(book, Dice::Seed(seed), &json!(seats), &Value::Null)
}

fn asked(table: &Project, seat: &str) -> Value {
    let view = table.view(seat);
    let mut rows = view["actions"].rows().iter();
    let ask = rows.find(|row| row["pick"].is_object());
    ask.expect("a question about cards").clone()
}

/// What can be picked, by its label.
fn open(table: &Project, seat: &str) -> Vec<String> {
    let ask = asked(table, seat);
    let things = ask["pick"]["things"].rows().iter();
    things.map(|row| text(&row["label"])).collect()
}

fn pick(table: &Project, seat: &str, cards: &[&str]) {
    let ask = asked(table, seat);
    let picked: Vec<Value> = cards.iter().map(|id| json!({ "id": id })).collect();
    table.play(ask["id"].s(), seat, json!({ "picked": picked }));
}

fn act(table: &Project, seat: &str, how: &str, cards: &[&[&str]]) {
    table.play(how, seat, json!({}));
    cards.iter().for_each(|cards| pick(table, seat, cards));
}

fn ids(table: &Project, zone: &str, seat: &str) -> Vec<String> {
    let pile = table.zone(zone, seat);
    let id = |card: &Value| card["id"].as_str().or(card.as_str()).map(str::to_string);
    pile.rows().iter().filter_map(id).collect()
}

fn bloom(table: &Project, seat: &str) -> i64 {
    by_id(&table.view(seat)["derived"], "bloom")["current"].n()
}

#[test]
fn what_stands_in_the_garden_makes_the_hedge_cheaper() {
    let satchel = ["hazelnut", "acorn", "hive", "nettle", "rose", "hazelnut"];
    let supply = ["fern", "foxglove", "hawthorn", "ivy", "rose", "chestnut"];
    let table = hedge(&satchel, &supply);
    assert!(table.blocked("trade", "ada").truthy(), "no nuts yet");
    table.play("crack", "ada", json!({}));
    assert_eq!(open(&table, "ada"), ["Hazelnut", "Acorn cache"]);
    table.reload();
    pick(&table, "ada", &["hazelnut", "acorn"]);
    assert_eq!(table.balance("nuts", "ada"), 3);
    // Three nuts do not buy a hawthorn or a rose, and a hive changes that for the rose.
    table.play("trade", "ada", json!({}));
    assert_eq!(open(&table, "ada"), ["Fern", "Foxglove", "Ivy"]);
    pick(&table, "ada", &["fern"]);
    assert_eq!(table.balance("nuts", "ada"), 1);
    act(&table, "ada", "plant", &[&["hive"]]);
    table.play("trade", "ada", json!({}));
    assert_eq!(open(&table, "ada"), ["Ivy"]);
    pick(&table, "ada", &["ivy"]);
    assert_eq!(table.balance("nuts", "ada"), 0);
    assert_eq!(
        ids(&table, "hedge", ""),
        ["foxglove", "hawthorn", "rose", "chestnut"]
    );
    assert_eq!(
        ids(&table, "used", "ada"),
        ["hazelnut", "acorn", "fern", "ivy"]
    );
    table.proof();
}

#[test]
fn a_climber_counts_with_its_plant_and_the_used_cards_come_back() {
    let satchel = ["fern", "rose", "nettle", "ivy", "hazelnut", "hawthorn"];
    let table = hedge(&satchel, &["foxglove"]);
    assert!(
        table.blocked("climb", "ada").truthy(),
        "nothing to climb on"
    );
    act(&table, "ada", "plant", &[&["fern"]]);
    act(&table, "ada", "climb", &[&["rose"], &["fern"]]);
    assert_eq!(bloom(&table, "ada"), 4);
    // The fern carries one climber already, so the ivy waits for another plant.
    assert!(
        table.blocked("climb", "ada").truthy(),
        "no room on the fern"
    );
    table.reload();
    table.play("dusk", "ada", json!({}));
    assert_eq!(bloom(&table, "ada"), 4);
    table.proof();
}

#[test]
fn a_day_ends_with_a_fresh_hand_and_only_one_dusk() {
    let satchel = ["fern", "rose", "nettle", "ivy", "hazelnut", "hawthorn"];
    let table = hedge(&satchel, &["foxglove"]);
    act(&table, "ada", "compost", &[&["nettle"]]);
    assert!(table.blocked("compost", "ada").truthy(), "once a day");
    act(&table, "ada", "crack", &[&["hazelnut"]]);
    table.play("dusk", "ada", json!({}));
    assert_eq!(table.balance("nuts", "ada"), 0);
    // The hawthorn first, then four of the used cards, and the nettle never again.
    let hand = ids(&table, "hand", "ada");
    assert_eq!((hand.len(), hand[0].as_str()), (5, "hawthorn"));
    assert!(!hand.contains(&"nettle".to_string()));
    assert_eq!(ids(&table, "heap", ""), ["nettle"]);
    for over in ["dusk", "rummage", "plant"] {
        table.refuse(over, "ada", json!({}));
    }
    table.reload();
    table.play("end-turn", "ada", json!({}));
    table.play("rummage", "bo", json!({}));
    assert_eq!(ids(&table, "hand", "bo").len(), 6);
    let seen = text(table.engine.ask("ada", "/api/state"));
    assert!(!seen.contains("\"hand\":[\"fern\",\"rose\""), "{seen}");
    table.proof();
}

/// A whole game between two seats that buy the dearest plant they can.
#[test]
fn a_game_is_played_until_a_garden_blooms() {
    let table = table(&shipped_book("underhedge"), 5);
    let free = |how: &str, seat: &str| !table.blocked(how, seat).truthy();
    let first = |seat: &str| -> String {
        let ask = asked(&table, seat);
        text(&ask["pick"]["things"].rows().last().expect("a card")["id"])
    };
    for turn in 0..80 {
        let seat = ["ada", "bo"][turn % 2];
        if free("rummage", seat) {
            table.play("rummage", seat, json!({}));
        }
        for how in ["plant", "climb", "crack", "trade"] {
            while free(how, seat) {
                table.play(how, seat, json!({}));
                while table.view(seat)["actions"]
                    .rows()
                    .iter()
                    .any(|row| row["pick"].is_object())
                {
                    let card = first(seat);
                    pick(&table, seat, &[&card]);
                }
                if bloom(&table, seat) >= 12 {
                    assert!(table.blocked("dusk", seat).truthy(), "the game is over");
                    table.proof();
                    return;
                }
            }
        }
        table.play("dusk", seat, json!({}));
        table.play("end-turn", seat, json!({}));
    }
    panic!("nobody's garden bloomed");
}
