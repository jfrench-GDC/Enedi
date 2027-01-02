//! M16. Learning a fact opens a route, a page and an aim, and arriving changes
//! what can be chosen next. Growth and talk change a later offer.

use serde_json::{json, Value};

use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

/// The quay, the tower and the loft, by these names or by others.
fn world(cheap: i64) -> Value {
    let paid = |amount: i64| json!([{"resource": "coin", "amount": amount}]);
    json!({"places": {
        "quay": {"name": "The quay", "connections": [
            {"to": "tower", "label": "Walk the road", "directed": true, "cost": paid(3)},
            {"to": "tower", "label": "Take the tunnel", "directed": true, "cost": paid(cheap),
             "needs": [{"is": "fact", "fact": "gate-word"}]}]},
        "tower": {"name": "The tower", "enter": [{"do": "clock", "track": "tide", "by": 1}],
            "connections": [{"to": "loft", "label": "Climb up", "directed": true, "cost": paid(2),
                "needs": [{"is": "clock", "track": "tide", "at_least": 1}]}]},
        "loft": {"name": "The loft"}}})
}

fn scene(page: &str) -> Value {
    json!({
        "locations": [{"id": "quay", "name": "The quay", "exits": ["tower"]},
            {"id": "tower", "name": "The tower", "exits": ["loft"]}, {"id": "loft", "name": "The loft"}],
        "facts": [{"id": "gate-word", "text": "The word is ash."}, {"id": "other", "text": "Gulls."}],
        "journal": [{"id": "tunnel", "title": "The old tunnel", "text": "It runs under the wall.",
            "unlock": {"on": "learn", "fact": page}}],
        "objectives": [{"name": "Reach the loft", "text": "Reach the loft", "requires_fact": "gate-word"}],
    })
}

fn book(shelf: &Shelf, name: &str, cheap: i64) -> String {
    let section = json!({"travel": {"start": "quay"}, "topics": [{"id": "ask", "label": "Ask",
        "person": "keeper", "limit": 1, "gives": [{"do": "learn", "fact": "gate-word"}]}]});
    let parts = json!({"world": world(cheap)});
    publish(shelf, name, &journey_book(&section, json!({})), parts)
}

const ROAD: &str = "travel-quay-tower";
const TUNNEL: &str = "travel-quay-tower-2";
const UP: &str = "travel-tower-loft";

fn open_ways(table: &Table, seat: &str) -> Vec<&'static str> {
    let ways = [ROAD, TUNNEL, UP].into_iter();
    ways.filter(|id| table.offer(seat, id)["blocked"] == "")
        .collect()
}

fn reads(table: &Table, seat: &str) -> (bool, bool) {
    let seen = text(table.ask(seat, "/api/state"));
    (seen.contains("old tunnel"), seen.contains("Reach the loft"))
}

#[test]
fn a_learned_fact_opens_the_cheaper_of_two_routes_and_arriving_opens_the_next() {
    let shelf = &Shelf::new();
    let table = at_quay(
        shelf,
        &book(shelf, "book", 1),
        scene("gate-word"),
        Dice::Own,
    );
    assert_eq!(open_ways(&table, "ada"), [ROAD]);
    assert_eq!(reads(&table, "ada"), (false, false));
    table.refuses(|| table.play("ada", TUNNEL, &[]));

    table.play("ada", "talk-ask", &[]);
    assert_eq!(open_ways(&table, "ada"), [ROAD, TUNNEL]);
    assert_eq!(reads(&table, "ada"), (true, true));
    // Nobody else learned anything.
    assert_eq!(open_ways(&table, "bo"), [ROAD]);
    assert_eq!(reads(&table, "bo"), (false, false));
    table.refuses(|| table.play("bo", TUNNEL, &[]));
    table.refuses(|| table.play("ada", UP, &[]));

    let walk = json!({"command_id": "walk"});
    table.play_with("ada", TUNNEL, &[], walk.clone());
    assert_eq!(table.value("ada", "coin"), 2);
    assert_eq!(table.panel("ada")["journey"]["place"]["id"], "tower");
    assert_eq!(table.track("ada", "tide"), 1);
    assert_eq!(open_ways(&table, "ada"), [UP]);
    // Asking again is the same walk, and it arrives once.
    let before = table.campaign();
    table.play_with("ada", TUNNEL, &[], walk);
    assert_eq!(table.campaign(), before);
    table.reload();
    table.play("ada", UP, &[]);
    assert_eq!(table.value("ada", "coin"), 0);
    assert_eq!(table.panel("ada")["journey"]["place"]["id"], "loft");
    for way in [ROAD, TUNNEL, UP, "travel-loft-tower", "travel-quay-loft"] {
        table.refuses(|| table.play("ada", way, &[]));
    }
    table.replays();
}

#[test]
fn a_dearer_route_and_another_page_change_only_themselves() {
    let shelf = &Shelf::new();
    let name = book(shelf, "book", 1);
    let kept = at_quay(shelf, &name, scene("gate-word"), Dice::Own);
    book(shelf, "book", 4);
    let fresh = at_quay(shelf, &name, scene("other"), Dice::Own);
    for table in [&kept, &fresh] {
        table.reload();
        table.play("ada", "talk-ask", &[]);
    }
    assert_eq!(open_ways(&kept, "ada"), [ROAD, TUNNEL]);
    assert_eq!(open_ways(&fresh, "ada"), [ROAD]);
    assert_eq!(reads(&kept, "ada"), (true, true));
    assert_eq!(reads(&fresh, "ada"), (false, true));
}

/// Two ways there are two ways back, each by its own name.
#[test]
fn two_ways_there_are_two_ways_back() {
    let shelf = &Shelf::new();
    let section = json!({"travel": {"start": "quay"}});
    let world = json!({"places": {
        "quay": {"name": "The quay", "connections": [{"to": "tower", "label": "Stairs"},
            {"to": "tower", "label": "Lift", "cost": [{"resource": "coin", "amount": 1}]}]},
        "tower": {"name": "The tower"}}});
    let parts = json!({"world": world});
    let name = publish(shelf, "book", &journey_book(&section, json!({})), parts);
    let table = at_quay(shelf, &name, json!({}), Dice::Own);
    table.play("ada", ROAD, &[]);
    let back = |id: &str| table.offer("ada", id)["label"].clone();
    assert_eq!(back("travel-tower-quay"), "Go to The quay (Stairs)");
    assert_eq!(back("travel-tower-quay-2"), "Go to The quay (Lift)");
    table.play("ada", "travel-tower-quay-2", &[]);
    assert_eq!(table.value("ada", "coin"), 2);
}

/// A level passed gives a choice. What was chosen opens a line of talk, and what
/// that line teaches opens a route, for the one who did it alone.
#[test]
fn growth_opens_a_talk_and_the_talk_opens_a_later_offer() {
    let shelf = &Shelf::new();
    let section = json!({"travel": {"start": "quay"},
        "rewards": [{"id": "rank", "label": "First rank", "limit": 1,
            "needs": [{"is": "resource", "resource": "grit", "at_least": 7}],
            "choose": [{"id": "tongue", "label": "A smooth tongue", "gives": [{"do": "change", "resource": "grit", "by": 2}]},
                       {"id": "purse", "label": "A purse", "gives": [{"do": "change", "resource": "coin", "by": 1}]}]}],
        "doings": [{"id": "train", "label": "Train", "gives": [{"do": "change", "resource": "grit", "by": 1}]}],
        "topics": [{"id": "press", "label": "Press for the word", "person": "keeper",
            "needs": [{"is": "reward", "reward": "rank"}],
            "check": {"dice": {"count": 1, "sides": 20}, "against": 12},
            "success": [{"do": "learn", "fact": "gate-word"}],
            "failure": [{"do": "change", "resource": "grit", "by": -1}]}]});
    let parts = json!({"world": world(1)});
    let name = publish(shelf, "book", &journey_book(&section, json!({})), parts);
    let table = at_quay(shelf, &name, scene("gate-word"), Dice::from([5, 15]));
    table.refuses(|| table.play("ada", "reward-rank", &[]));
    table.refuses(|| table.play("ada", "talk-press", &[]));
    table.play("ada", "do-train", &[]);
    table.play("ada", "reward-rank", &["A smooth tongue"]);
    assert_eq!(table.value("ada", "grit"), 9);
    table.refuses(|| table.play("ada", "reward-rank", &["A purse"]));
    table.reload();
    // A miss goes the author's other way and teaches nothing.
    table.play("ada", "talk-press", &[]);
    assert_eq!(table.value("ada", "grit"), 8);
    assert_eq!(open_ways(&table, "ada"), [ROAD]);
    table.play("ada", "talk-press", &[]);
    assert_eq!(open_ways(&table, "ada"), [ROAD, TUNNEL]);
    assert!(table.blocked("bo", "talk-press"));
    assert_eq!(open_ways(&table, "bo"), [ROAD]);
    table.replays();
}
