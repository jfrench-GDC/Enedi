//! M13. Lists of cards that players build, and what a list may hold.

use serde_json::{json, Value};

use crate::projects::{action, book, published, refused_publication, Project};
use crate::table::*;

fn two_seats(book: &Value) -> Project {
    let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

/// A collection to build a deck of two or three cards from, and a place for spares.
/// `supply` says whether the collection is shared, and whether it ever runs out.
fn binder(owner: &str, copy: bool, more: Value) -> Value {
    let card = |id: &str, icons: Value, more: Value| {
        merged(
            json!({"id": id, "label": capital(id), "icons": icons}),
            more,
        )
    };
    let add = |to: &str| {
        let mut send = json!({"op": "send", "cards": {"picked": "cards"}, "from": "shelf",
            "to": to});
        if copy {
            send["copy"] = json!(true);
        }
        json!([{"op": "select", "as": "cards", "prompt": "Which cards?", "from": "zone.shelf",
            "most": {"lit": 9}}, send])
    };
    let open = json!({"calc": "eq", "of": [
        {"ref": "zone.registered", "reading": "count"}, {"lit": 0}]});
    let seen = if owner == "shared" { "public" } else { "owner" };
    let own = |id: &str| json!({"id": id, "owner": "personal", "visibility": "owner"});
    let mut list = json!({"id": "deck", "label": "Deck", "copies": 2, "keep": "registered",
        "parts": [{"pile": "main", "label": "Deck", "least": 2, "most": 3},
            {"pile": "spares", "label": "Spares", "most": 1}]});
    for (key, value) in more.as_object().into_iter().flatten() {
        list[key] = value.clone();
    }
    let back = json!([{"op": "send", "cards": {"all": true}, "from": "main", "to": "shelf"}]);
    let gate = json!({"available": open});
    book(
        "binder",
        json!([
            action("add", add("main"), gate.clone()),
            action("spare", add("spares"), gate.clone()),
            action("empty", back, gate),
            action("lock", json!([{"op": "register", "of": "deck"}]), json!({})),
        ]),
        json!({"cards": [
            card("ember", json!({"old": 1, "fire": 1}), json!({})),
            card("ember-foil", json!({"new": 1, "fire": 1}), json!({"of": "ember", "label": "Ember"})),
            card("wave", json!({"new": 1, "sea": 1}), json!({"needs": ["shell"]})),
            card("shell", json!({"new": 1, "sea": 1}), json!({})),
        ], "zones": [
            {"id": "shelf", "owner": owner, "visibility": seen,
                "initial": ["ember", "ember-foil", "wave", "shell"]},
            own("main"), own("spares"), own("registered"),
        ], "lists": [list]}),
    )
}

fn put(table: &Project, seat: &str, how: &str, cards: &[&str]) {
    table.play(how, seat, json!({}));
    let view = table.view(seat);
    let mut rows = view["actions"].rows().iter();
    let ask = rows
        .find(|row| row["pick"].is_object())
        .expect("a question");
    let picked: Vec<Value> = cards.iter().map(|id| json!({"id": id})).collect();
    table.play(ask["id"].s(), seat, json!({"picked": picked}));
}

fn says(table: &Project, seat: &str) -> String {
    let view = table.view(seat);
    by_id(&view["zones"], "main")["says"].s().to_string()
}

#[test]
fn equal_printings_share_a_limit_and_a_locked_list_stays() {
    let table = two_seats(&binder("personal", true, json!({})));
    put(&table, "ada", "add", &["ember", "ember-foil"]);
    put(&table, "ada", "spare", &["ember"]);
    table.reload();
    let why = "3 copies of Ember, and 2 can be used";
    assert_eq!(says(&table, "ada"), why);
    let said = table.refuse("lock", "ada", json!({}));
    assert!(said.contains(why), "{said}");
    assert_eq!(table.zone("registered", "ada"), json!([]));
    // Nobody else learns what is in the list, or what is wrong with it.
    let seen = text(table.engine.ask("bo", "/api/state"));
    assert!(!seen.contains("copies of"), "{seen}");

    put(&table, "bo", "add", &["ember", "wave"]);
    assert_eq!(says(&table, "bo"), "Wave needs Shell in the list");
    put(&table, "bo", "spare", &["shell"]);
    assert_eq!(says(&table, "bo"), "This list can be used");
    table.play("lock", "bo", json!({}));
    table.reload();
    assert_eq!(says(&table, "bo"), "This list is registered");
    table.refuse("add", "bo", json!({}));
    let kept = table.zone("registered", "bo");
    assert_eq!(kept[2], json!({"id": "shell", "part": "spares"}));
    table.proof();
}

#[test]
fn a_shared_collection_has_one_copy_for_whoever_takes_it_first() {
    let table = two_seats(&binder("shared", false, json!({"copies": null})));
    put(&table, "ada", "add", &["shell", "ember"]);
    table.play("lock", "ada", json!({}));
    let shelf = table.state()["zones"]["shelf"].clone();
    assert_eq!(shelf, json!(["ember-foil", "wave"]));
    put(&table, "bo", "add", &["ember-foil", "wave"]);
    let said = table.refuse("lock", "bo", json!({}));
    assert!(said.contains("needs Shell"), "{said}");
    // Each has a shelf of their own, and both can have it.
    let table = two_seats(&binder("personal", false, json!({"copies": null})));
    for seat in ["ada", "bo"] {
        put(&table, seat, "add", &["shell", "ember"]);
        table.play("lock", seat, json!({}));
    }
    table.proof();
}

#[test]
fn a_list_that_cannot_be_checked_is_not_published() {
    for (more, why) in [
        (json!({"banned": ["ember-foil"]}), "not other printings"),
        (json!({"sets": ["lost"]}), "marks the cards have"),
        (json!({"keep": "main"}), "nobody else sees"),
        (json!({"parts": [{"pile": "shelf"}]}), "each player has"),
    ] {
        let said = text(refused_publication(&binder("shared", false, more)));
        assert!(said.contains(why), "{why}: {said}");
    }
}
