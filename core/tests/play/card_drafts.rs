//! M13. Players pick from packs in secret, the packs go round, and a bad hand is dealt
//! again once.

use serde_json::{json, Value};

use crate::projects::{action, book, calc, lit, published, refused_publication, Project};
use crate::table::*;

const SEATS: [&str; 3] = ["ada", "bo", "cy"];

fn three(book: &Value) -> Project {
    let seats = SEATS.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn draft(more: Value) -> Value {
    merged(
        json!({"op": "draft", "prompt": "Take one", "from": "pack", "to": "taken"}),
        more,
    )
}

fn feast(rule: Value) -> Value {
    let own = |id: &str, seen: &str| json!({"id": id, "owner": "personal", "visibility": seen, "initial": []});
    let names = [
        "fig", "plum", "pear", "lime", "leek", "corn", "beet", "kale", "yam",
    ];
    let cards = names.map(|id| json!({"id": id, "label": capital(id), "icons": {}}));
    let deal = json!({"op": "send", "cards": {"first": lit(3)}, "from": "deck", "to": "pack",
        "seat": "everyone"});
    let once = calc(
        "lt",
        json!([{"done": ["again"], "since": "game"}, 1]),
        json!({}),
    );
    let count = json!({"ref": "zone.pack", "reading": "count"});
    let fewer = calc("sub", json!([count, 1]), json!({}));
    let all = json!({"all": true});
    book(
        "feast",
        json!([
            action("deal", json!([deal]), json!({})),
            action("draft", json!([rule]), json!({})),
            action(
                "again",
                json!([
                    {"op": "set", "name": "fewer", "type": "number", "value": fewer},
                    {"op": "send", "cards": all, "from": "pack", "to": "deck"},
                    {"op": "shuffle", "zone": "deck", "into": "deck"},
                    {"op": "send", "cards": {"first": {"ref": "fewer"}}, "from": "deck", "to": "pack"},
                ]),
                json!({"available": once})
            ),
        ]),
        json!({"cards": cards, "zones": [
            {"id": "deck", "owner": "shared", "visibility": "gm", "initial": names},
            {"id": "rest", "owner": "shared", "visibility": "gm", "initial": []},
            own("pack", "owner"), own("taken", "owner")]}),
    )
}

fn ids(table: &Project, zone: &str, seat: &str) -> Vec<String> {
    let pile = table.zone(zone, seat);
    let id = |card: &Value| card["id"].as_str().or(card.as_str()).map(str::to_string);
    pile.rows().iter().filter_map(id).collect()
}

/// Everything the table sends one seat.
fn sent(table: &Project, seat: &str) -> String {
    text(table.engine.ask(seat, "/api/state")) + &text(table.view(seat))
}

fn pick(table: &Project, seat: &str, card: &str) {
    let at = table.answers(seat).at(card).clone();
    assert!(at.is_string(), "{seat} {card}: {}", table.answers(seat));
    table.play(at.s(), seat, json!({}));
}

#[test]
fn three_seats_pick_in_secret_and_the_packs_go_left_and_then_right() {
    for (way, second) in [
        ("next", ["Beet", "Plum", "Leek"]),
        ("previous", ["Leek", "Beet", "Plum"]),
    ] {
        let table = three(&feast(draft(json!({"pass": way}))));
        table.play("deal", "ada", json!({}));
        table.play("draft", "ada", json!({}));
        pick(&table, "ada", "Fig");
        pick(&table, "cy", "Kale");
        table.reload();
        // Nobody passes before all have picked, and nobody learns what was picked.
        assert_eq!(ids(&table, "pack", "bo"), ["lime", "leek", "corn"]);
        let seen = sent(&table, "bo").to_lowercase();
        for hidden in ["fig", "plum", "kale", "beet"] {
            assert!(!seen.contains(&format!("\"{hidden}\"")), "{hidden}: {seen}");
        }
        assert!(table.answers("ada").pairs().is_empty(), "no late change");
        pick(&table, "bo", "Lime");
        table.reload();
        for (seat, card) in SEATS.iter().zip(second) {
            pick(&table, seat, card);
        }
        for seat in SEATS {
            let last = table.answers(seat).pairs().keys().next().cloned();
            pick(&table, seat, &last.expect("the last card"));
        }
        for seat in SEATS {
            assert_eq!(ids(&table, "taken", seat).len(), 3, "{seat}");
            assert!(ids(&table, "pack", seat).is_empty());
        }
        assert_eq!(
            ids(&table, "taken", "ada")[..2],
            ["fig", &second[0].to_lowercase()]
        );
        assert!(!table.state()["pause"].truthy());
        let seen = sent(&table, "bo").to_lowercase();
        assert!(!seen.contains("\"fig\""), "{seen}");
        table.proof();
    }
}

#[test]
fn a_growing_hand_takes_back_what_was_picked_and_the_rest_is_put_away() {
    let rule = json!({"again": true, "rounds": 2, "left": "rest", "change": true});
    let table = three(&feast(draft(rule)));
    table.play("deal", "ada", json!({}));
    table.play("draft", "ada", json!({}));
    // A pick can be changed until it is locked in.
    for (seat, card) in SEATS.iter().zip(["Fig", "Lime", "Beet"]) {
        pick(&table, seat, card);
        let lock = table.answers(seat);
        let lock = lock
            .pairs()
            .iter()
            .find(|(name, _)| name.starts_with("Lock"));
        table.play(lock.expect("a lock").1.s(), seat, json!({}));
    }
    table.reload();
    // Cy's pack came to Ada, who can let go of the fig now and take two others.
    pick(&table, "ada", "Kale");
    pick(&table, "ada", "Yam");
    pick(&table, "bo", "Plum");
    pick(&table, "bo", "Lime");
    pick(&table, "cy", "Beet");
    pick(&table, "cy", "Corn");
    for seat in SEATS {
        let lock = table.answers(seat);
        let lock = lock
            .pairs()
            .iter()
            .find(|(name, _)| name.starts_with("Lock"));
        table.play(lock.expect("a lock").1.s(), seat, json!({}));
    }
    assert_eq!(ids(&table, "taken", "ada"), ["kale", "yam"]);
    assert_eq!(ids(&table, "taken", "bo"), ["plum", "lime"]);
    assert_eq!(ids(&table, "rest", ""), ["fig", "pear", "leek"]);
    table.proof();
}

#[test]
fn a_hand_is_dealt_again_once_with_one_card_less() {
    let table = three(&feast(draft(json!({}))));
    table.play("deal", "ada", json!({}));
    table.play("again", "bo", json!({}));
    table.reload();
    assert_eq!(ids(&table, "pack", "bo").len(), 2);
    table.refuse("again", "bo", json!({}));
    table.play("again", "ada", json!({}));
    table.proof();
}

#[test]
fn a_draft_in_the_open_is_not_published() {
    let said = text(refused_publication(&feast(draft(json!({"from": "deck"})))));
    assert!(said.contains("a pile that each player has"), "{said}");
}
