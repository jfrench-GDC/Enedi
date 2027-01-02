//! M13. Cards in play belong to somebody, lie under each other and are new cards each
//! time they come in.

use serde_json::{json, Value};

use crate::projects::{action, book, published, refused_publication, Project};
use crate::table::*;

fn two_seats(book: &Value) -> Project {
    let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn select(name: &str, from: &str) -> Value {
    json!({"op": "select", "as": name, "prompt": format!("Which {name}?"), "from": from})
}

fn send(name: &str, from: &str, to: &str, more: Value) -> Value {
    merged(
        json!({"op": "send", "cards": {"picked": name}, "from": from, "to": to}),
        more,
    )
}

fn attach(how: &str, from: &str, source: &str, more: Value) -> Value {
    let step = json!({"op": "attach", "cards": {"picked": "card"}, "from": from, "to": "front",
        "onto": {"picked": "host"}, "how": how});
    json!([
        select("card", source),
        select("host", "zone.front"),
        merged(step, more)
    ])
}

/// Aim at a strong card and then take it back into the hand. With `gone` it leaves
/// play and comes back in between.
fn blink(gone: bool) -> Value {
    let strong = json!({"where": {"calc": "gt", "of": [{"item": "icon.bite"}, {"lit": 0}]}});
    let mut steps = vec![merged(select("card", "zone.front"), strong)];
    if gone {
        steps.push(send("card", "front", "gone", json!({})));
        steps.push(select("again", "zone.gone"));
        steps.push(send("again", "gone", "front", json!({})));
    }
    steps.push(json!({"op": "recheck", "of": "card", "gone": "drop"}));
    steps.push(send("card", "front", "hand", json!({})));
    json!(steps)
}

fn garden(more: Value) -> Value {
    let zone = |id: &str, seen: &str, cards: Value| {
        json!({"id": id, "owner": "personal",
        "visibility": seen, "starts": cards, "initial": []})
    };
    let all = json!({"ada": ["pup", "wolf", "tree", "pair"], "bo": ["bear", "stone"]});
    let none = json!({});
    let side = |side: &str| json!({"side": side});
    book(
        "garden",
        json!([
            action(
                "play",
                json!([
                    select("card", "zone.hand"),
                    send("card", "hand", "front", none.clone())
                ]),
                none.clone()
            ),
            action(
                "borrow",
                json!([
                    select("card", "theirs.front"),
                    send("card", "front", "front", none.clone())
                ]),
                none.clone()
            ),
            action(
                "leave",
                json!([
                    select("card", "zone.front"),
                    send("card", "front", "gone", json!({"seat": "owner"}))
                ]),
                none.clone()
            ),
            action(
                "return",
                json!([
                    select("card", "zone.gone"),
                    send("card", "gone", "front", none.clone())
                ]),
                none.clone()
            ),
            action(
                "copy",
                json!([
                    select("card", "theirs.front"),
                    send("card", "front", "front", json!({"copy": true}))
                ]),
                none.clone()
            ),
            action(
                "left",
                attach("tuck", "hand", "zone.hand", side("left")),
                none.clone()
            ),
            action(
                "flip",
                attach("tuck", "front", "under.front", side("right")),
                none.clone()
            ),
            action(
                "grow",
                attach("grow", "hand", "zone.hand", none.clone()),
                none.clone()
            ),
            action(
                "lift",
                json!([
                    select("card", "under.front"),
                    send("card", "front", "hand", none.clone())
                ]),
                none.clone()
            ),
            action("blink", blink(true), none.clone()),
            action("aim", blink(false), none),
        ]),
        merged(
            json!({"cards": [
                {"id": "pup", "label": "Pup", "icons": {"host": 1, "bark": 1, "bite": 1}},
                {"id": "wolf", "label": "Wolf", "icons": {"bite": 4}},
                {"id": "tree", "label": "Tree", "icons": {"host": 1}},
                {"id": "pair", "label": "Pair", "icons": {"small": 1}, "sides": [
                    {"id": "left", "label": "Fox", "icons": {"fur": 2}},
                    {"id": "right", "label": "Jay", "icons": {"wing": 3}}]},
                {"id": "bear", "label": "Bear", "icons": {"bite": 5}},
                {"id": "stone", "label": "Stone", "icons": {"host": 1}},
            ], "zones": [zone("hand", "owner", all), zone("front", "public", json!({})),
                zone("gone", "public", json!({}))],
            "in_play": [{"id": "play", "label": "In play", "piles": ["front"], "joins": [
                {"id": "tuck", "label": "Tucked", "host": "host", "card": "small", "most": 1},
                {"id": "grow", "label": "Grown", "over": true, "same": true, "shows": ["bark"]},
            ]}]}),
            more,
        ),
    )
}

fn pick(table: &Project, seat: &str, card: &str) {
    let view = table.view(seat);
    let mut rows = view["actions"].rows().iter();
    let ask = rows
        .find(|row| row["pick"].is_object())
        .expect("a question");
    table.play(ask["id"].s(), seat, json!({"picked": [{"id": card}]}));
}

fn act(table: &Project, seat: &str, how: &str, cards: &[&str]) {
    table.play(how, seat, json!({}));
    cards.iter().for_each(|card| pick(table, seat, card));
}

fn ids(table: &Project, zone: &str, seat: &str) -> Vec<String> {
    let pile = table.zone(zone, seat);
    let id = |card: &Value| {
        card["id"]
            .as_str()
            .or(card.as_str())
            .unwrap_or("?")
            .to_string()
    };
    pile.rows().iter().map(id).collect()
}

#[test]
fn a_card_goes_back_to_its_owner_and_its_copy_is_gone() {
    let table = two_seats(&garden(json!({})));
    act(&table, "bo", "play", &["bear"]);
    act(&table, "ada", "copy", &["bear"]);
    act(&table, "ada", "borrow", &["bear"]);
    assert_eq!(ids(&table, "front", "ada"), ["bear", "bear"]);
    assert_eq!(ids(&table, "front", "bo"), [""; 0]);
    table.reload();
    // The copy is the first of the two.
    act(&table, "ada", "leave", &["bear"]);
    assert_eq!(ids(&table, "front", "ada"), ["bear"]);
    assert_eq!(ids(&table, "gone", "bo"), [""; 0]);
    act(&table, "ada", "leave", &["bear"]);
    assert_eq!(ids(&table, "gone", "bo"), ["bear"]);
    assert_eq!(ids(&table, "gone", "ada"), [""; 0]);
    table.proof();
}

#[test]
fn an_effect_does_not_find_a_card_that_left_and_came_back() {
    for (how, cards, left) in [
        ("aim", &["bear"][..], 0),
        ("blink", &["bear", "bear"][..], 1),
    ] {
        let table = two_seats(&garden(json!({})));
        act(&table, "bo", "play", &["bear"]);
        table.reload();
        act(&table, "bo", how, cards);
        assert_eq!(ids(&table, "front", "bo").len(), left, "{how}");
        let seen = text(table.engine.ask("ada", "/api/state"));
        assert!(!seen.contains("\"n\":"), "{seen}");
        table.proof();
    }
}

#[test]
fn cards_lie_under_others_and_part_when_they_leave() {
    let table = two_seats(&garden(json!({})));
    act(&table, "ada", "play", &["tree"]);
    act(&table, "ada", "play", &["pup"]);
    act(&table, "ada", "left", &["pair", "tree"]);
    act(&table, "ada", "flip", &["pair", "tree"]);
    act(&table, "ada", "grow", &["wolf", "pup"]);
    table.reload();
    assert_eq!(ids(&table, "front", "ada"), ["tree", "wolf"]);
    let says = by_id(&table.view("ada")["zones"], "front")["says"].clone();
    assert_eq!(says, "Under Tree: Pair, Jay · Under Wolf: Pup");
    act(&table, "ada", "leave", &["wolf"]);
    assert_eq!(ids(&table, "gone", "ada"), ["wolf", "pup"]);
    assert_eq!(table.zone("front", "ada")[0]["with"][0]["side"], "right");
    act(&table, "ada", "lift", &["pair"]);
    assert_eq!(ids(&table, "hand", "ada"), ["pair"]);
    assert_eq!(ids(&table, "front", "ada"), ["tree"]);
    table.proof();
}

/// Shared piles in play, so a card can be laid face down and still keep what play wrote.
fn hidden_field() -> Value {
    let none = json!({});
    let hand = json!({"ada": ["pup", "tree", "pair"], "bo": []});
    book(
        "hidden-field",
        json!([
            action(
                "play",
                json!([
                    select("card", "zone.hand"),
                    send("card", "hand", "field", none.clone())
                ]),
                none.clone()
            ),
            action(
                "hide",
                json!([
                    select("card", "zone.field"),
                    send("card", "field", "field", json!({"down": true}))
                ]),
                none.clone()
            ),
            action(
                "tuck",
                json!([
                    select("card", "zone.hand"),
                    select("host", "zone.field"),
                    {"op": "attach", "cards": {"picked": "card"}, "from": "hand",
                        "to": "field", "onto": {"picked": "host"}, "how": "tuck"}
                ]),
                none
            ),
        ]),
        json!({"cards": [
            {"id": "pup", "label": "Pup", "icons": {"host": 1, "bark": 1}},
            {"id": "tree", "label": "Tree", "icons": {"host": 1}},
            {"id": "pair", "label": "Pair", "icons": {"small": 1}},
        ], "zones": [
            {"id": "hand", "owner": "personal", "visibility": "owner",
                "starts": hand, "initial": []},
            {"id": "field", "owner": "shared", "visibility": "public", "initial": []},
        ],
        "in_play": [{"id": "play", "piles": ["field"], "joins": [
            {"id": "tuck", "host": "host", "card": "small", "most": 1},
        ]}]}),
    )
}

#[test]
fn a_face_down_send_keeps_what_play_wrote_on_the_card() {
    let table = two_seats(&hidden_field());
    act(&table, "ada", "play", &["tree"]);
    act(&table, "ada", "tuck", &["pair", "tree"]);
    let before = table.state()["zones"]["field"][0].clone();
    assert_eq!(before["owner"], "ada");
    assert_eq!(before["n"], 1);
    assert_eq!(before["with"][0]["id"], "pair");
    act(&table, "ada", "hide", &["tree"]);
    let hidden = table.state()["zones"]["field"][0].clone();
    assert_eq!(hidden["down"], true);
    assert_eq!(hidden["owner"], before["owner"]);
    assert_eq!(hidden["n"], before["n"]);
    assert_eq!(hidden["with"], before["with"]);
    for seat in ["ada", "bo"] {
        let field = by_id(&table.view(seat)["zones"], "field").clone();
        assert_eq!(field["cards"][0]["label"], "Face down", "{field}");
        let seen = text(table.engine.ask(seat, "/api/state"));
        assert!(!seen.contains("\"n\":"), "{seen}");
    }
    table.reload();
    assert_eq!(table.state()["zones"]["field"][0], hidden);
    table.proof();
}

#[test]
fn piles_in_play_that_cannot_work_are_not_published() {
    for (more, why) in [
        (
            json!({"in_play": [{"id": "play", "piles": ["hand"]}]}),
            "everyone can see",
        ),
        (json!({"in_play": null}), "In play page"),
    ] {
        let said = text(refused_publication(&garden(more)));
        assert!(said.contains(why), "{why}: {said}");
    }
}
