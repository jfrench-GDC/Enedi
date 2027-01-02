//! M13. Offers change as players take from them, and a deck runs out in mid-draw.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, calc, published, refused_publication, resource, Project,
};
use crate::table::*;

fn two_seats(book: &Value) -> Project {
    let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn select(from: &str, more: Value) -> Value {
    merged(
        json!({"op": "select", "as": "card", "prompt": "Which card?", "from": from}),
        more,
    )
}

fn send(cards: Value, from: &str, to: &str, more: Value) -> Value {
    merged(
        json!({"op": "send", "cards": cards, "from": from, "to": to}),
        more,
    )
}

fn zone(id: &str, seen: &str, cards: &[&str]) -> Value {
    json!({"id": id, "owner": "shared", "visibility": seen, "initial": cards})
}

fn market(more: Value) -> Value {
    let picked = json!({"picked": "card"});
    let place = json!({"picked": "card", "do": "sum", "of": {"item": "place"}});
    let card = |id: &str, icons: Value| json!({"id": id, "label": capital(id), "icons": icons});
    let none = json!({});
    let top = |icon: &str| json!({"ref": "zone.waste", "reading": "top", "at": {"lit": icon}});
    let fits = calc("eq", json!([{"item": "icon.rank"}, top("rank")]), json!({}));
    let open = json!([{"op": "refill", "of": "row"}, {"op": "refill", "of": "tokens"},
        {"op": "refill", "of": "pyramid"}]);
    let hand = json!({"id": "hand", "owner": "personal", "visibility": "owner", "initial": []});
    book(
        "market",
        json!([
            action("open", open, none.clone()),
            action(
                "use",
                json!([
                    select("zone.row", none.clone()),
                    send(picked.clone(), "row", "row", json!({"at": "next"})),
                    adjust("coin", place, none.clone())
                ]),
                none.clone()
            ),
            action(
                "pair",
                json!([select("zone.row", none.clone()),
                send(json!({"matching": "card"}), "tokens", "hand", none.clone()),
                send(picked.clone(), "row", "hand", none.clone()),
                {"op": "refill", "of": "tokens"}]),
                none.clone()
            ),
            action(
                "dig",
                json!([
                    select("zone.pyramid", none.clone()),
                    send(picked.clone(), "pyramid", "hand", none.clone())
                ]),
                none.clone()
            ),
            action(
                "shed",
                json!([
                    select("zone.hand", json!({"where": fits})),
                    send(picked, "hand", "waste", none.clone())
                ]),
                none.clone()
            ),
            action(
                "draw",
                json!([send(
                    json!({"first": {"lit": 2}}),
                    "pool",
                    "hand",
                    json!({"reshuffle_from": "used", "in_order": true})
                )]),
                none.clone()
            ),
        ]),
        merged(
            json!({"resources": [resource("coin", 0, 99, "personal", json!({}))], "cards": [
                card("a", json!({"rank": 1})), card("b", json!({"rank": 2})),
                card("c", json!({"rank": 1})), card("d", json!({"rank": 2})),
                card("e", none.clone()), card("f", none.clone()), card("g", none.clone()),
                card("h", none.clone()), card("i", none.clone()), card("j", none.clone()),
                card("k", none.clone()), card("l", none)],
            "zones": [
                zone("row", "public", &["a", "b", "c", "d"]), zone("deck", "gm", &["e"]),
                zone("tokens", "public", &[]), zone("bag", "gm", &["f", "g", "h", "i", "f"]),
                zone("pyramid", "public", &[]), zone("stock", "gm", &["j", "k", "l"]),
                zone("waste", "public", &["a"]), zone("pool", "gm", &["b"]),
                zone("used", "public", &["c", "d", "e"]), hand],
            "offers": [
                {"id": "row", "pile": "row", "from": "deck", "size": 4, "auto": true},
                {"id": "tokens", "pile": "tokens", "from": "bag", "size": 4, "stay": true},
                {"id": "pyramid", "pile": "pyramid", "from": "stock", "size": 3, "covers": [
                    {"place": 1, "by": [2, 3], "down": true}]}]}),
            more,
        ),
    )
}

fn act(table: &Project, seat: &str, how: &str, card: &str) {
    table.play(how, seat, json!({}));
    let view = table.view(seat);
    let mut rows = view["actions"].rows().iter();
    let ask = rows
        .find(|row| row["pick"].is_object())
        .expect("a question");
    table.play(ask["id"].s(), seat, json!({"picked": [{"id": card}]}));
}

fn ids(table: &Project, zone: &str, seat: &str) -> String {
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

fn shared(table: &Project, zone: &str) -> String {
    let pile = table.state()["zones"][zone].clone();
    let id = |card: &Value| {
        card["id"]
            .as_str()
            .or(card.as_str())
            .unwrap_or("?")
            .to_string()
    };
    pile.rows().iter().map(id).collect()
}

fn says(table: &Project, zone: &str) -> String {
    let view = table.view("bo");
    by_id(&view["zones"], zone)["says"].s().to_string()
}

#[test]
fn strength_goes_by_place_and_the_others_move_up() {
    let table = two_seats(&market(json!({})));
    act(&table, "ada", "use", "c");
    assert_eq!(table.balance("coin", "ada"), 3);
    assert_eq!(shared(&table, "row"), "cabd");
    table.reload();
    act(&table, "ada", "use", "b");
    assert_eq!(table.balance("coin", "ada"), 6);
    table.proof();
}

#[test]
fn a_pair_leaves_together_and_only_its_place_is_filled() {
    let table = two_seats(&market(json!({})));
    table.play("open", "ada", json!({}));
    assert_eq!(says(&table, "tokens"), "1: F · 2: G · 3: H · 4: I");
    act(&table, "bo", "pair", "b");
    assert_eq!(ids(&table, "hand", "bo"), "gb");
    assert_eq!(shared(&table, "tokens"), "ffhi");
    assert_eq!(
        shared(&table, "row"),
        "acde",
        "the row closes and fills by itself"
    );
    table.proof();
}

#[test]
fn a_covered_card_waits_for_the_last_one_over_it() {
    let table = two_seats(&market(json!({})));
    table.play("open", "ada", json!({}));
    assert_eq!(
        says(&table, "pyramid"),
        "1: Face down (covered) · 2: K · 3: L"
    );
    table.play("dig", "ada", json!({}));
    let view = table.view("ada");
    let ask = view["actions"]
        .rows()
        .iter()
        .find(|row| row["pick"].is_object());
    let ask = ask.expect("a question").clone();
    assert_eq!(ask["pick"]["things"].rows().len(), 2, "{ask}");
    table.refuse(ask["id"].s(), "ada", json!({"picked": [{"id": "j"}]}));
    table.play(ask["id"].s(), "ada", json!({"picked": [{"id": "k"}]}));
    table.reload();
    assert!(says(&table, "pyramid").starts_with("1: Face down (covered) · 2: empty"));
    act(&table, "bo", "dig", "l");
    assert_eq!(says(&table, "pyramid"), "1: J · 2: empty · 3: empty");
    act(&table, "ada", "dig", "j");
    table.proof();
}

#[test]
fn a_deck_goes_on_with_the_used_cards_and_a_card_matches_the_top() {
    let table = two_seats(&market(json!({})));
    table.play("draw", "ada", json!({}));
    assert_eq!(ids(&table, "hand", "ada"), "bc");
    assert_eq!(shared(&table, "pool"), "de", "in the order they were used");
    act(&table, "ada", "shed", "c");
    assert_eq!(shared(&table, "waste"), "ac");
    table.refuse("shed", "ada", json!({}));
    table.proof();
}

fn covered_line() -> Value {
    let none = json!({});
    book(
        "covered-line",
        json!([
            action(
                "open",
                json!([{"op": "refill", "of": "line"}]),
                none.clone()
            ),
            action(
                "advance",
                json!([{"op": "slide", "of": "line", "way": "up", "by": {"lit": 1}}]),
                none.clone()
            ),
            action(
                "take",
                json!([
                    select("zone.line", none.clone()),
                    send(json!({"picked": "card"}), "line", "hand", none.clone())
                ]),
                none
            ),
        ]),
        json!({
            "cards": [{"id": "j", "label": "J"}, {"id": "k", "label": "K"}],
            "zones": [
                zone("line", "public", &[]),
                zone("stock", "gm", &["j", "k"]),
                zone("gone", "public", &[]),
                {"id": "hand", "owner": "personal", "visibility": "owner", "initial": []},
            ],
            "offers": [{"id": "line", "pile": "line", "from": "stock", "size": 2, "stay": true,
                "out": "gone", "covers": [{"place": 1, "by": [2], "down": true}]}],
        }),
    )
}

fn drawn_row(more: Value) -> Value {
    let none = json!({});
    let host = json!({"id": "tree", "label": "Tree", "icons": {"host": 1}});
    let leaf = |id: &str| json!({"id": id, "label": capital(id), "icons": {"small": 1}});
    book(
        "drawn-row",
        json!([
            action("open", json!([{"op": "refill", "of": "row"}]), none.clone()),
            action(
                "draw",
                json!([{"op": "pull", "from": "row", "to": "spent", "empty": "stop"}]),
                none.clone()
            ),
            action(
                "play",
                json!([
                    {"op": "select", "as": "host", "prompt": "Which host?", "from": "zone.hand"},
                    send(json!({"picked": "host"}), "hand", "front", none.clone())
                ]),
                none.clone()
            ),
            action(
                "tuck",
                json!([
                    select("zone.row", none.clone()),
                    {"op": "select", "as": "host", "prompt": "Which host?", "from": "zone.front"},
                    {"op": "attach", "cards": {"picked": "card"}, "from": "row",
                        "to": "front", "onto": {"picked": "host"}, "how": "tuck"}
                ]),
                none
            ),
        ]),
        merged(
            json!({
                "cards": [host, leaf("a"), leaf("b"), leaf("c")],
                "zones": [
                    zone("row", "public", &[]),
                    zone("deck", "gm", &["a", "b", "c"]),
                    zone("spent", "public", &[]),
                    {"id": "hand", "owner": "personal", "visibility": "owner",
                        "starts": {"ada": ["tree"], "bo": []}, "initial": []},
                    {"id": "front", "owner": "shared", "visibility": "public", "initial": []},
                ],
                "offers": [{"id": "row", "pile": "row", "from": "deck", "size": 2, "auto": true}],
                "in_play": [{"id": "play", "piles": ["front"], "joins": [
                    {"id": "tuck", "host": "host", "card": "small"},
                ]}],
            }),
            more,
        ),
    )
}

#[test]
fn a_slide_turns_up_a_card_that_is_no_longer_covered() {
    let table = two_seats(&covered_line());
    table.play("open", "ada", json!({}));
    assert_eq!(says(&table, "line"), "1: Face down (covered) · 2: K");
    table.play("advance", "ada", json!({}));
    assert_eq!(says(&table, "line"), "1: empty · 2: J");
    assert_eq!(shared(&table, "gone"), "k");
    act(&table, "ada", "take", "j");
    assert_eq!(ids(&table, "hand", "ada"), "j");
    table.proof();
}

#[test]
fn a_draw_or_an_attachment_refills_an_automatic_offer() {
    let table = two_seats(&drawn_row(json!({})));
    table.play("open", "ada", json!({}));
    assert_eq!(shared(&table, "row"), "ab");
    table.play("draw", "ada", json!({}));
    assert_eq!(shared(&table, "spent"), "a");
    assert_eq!(shared(&table, "row"), "bc", "the gap fills by itself");
    act(&table, "ada", "play", "tree");
    table.play("tuck", "ada", json!({}));
    for card in ["b", "tree"] {
        let view = table.view("ada");
        let ask = view["actions"]
            .rows()
            .iter()
            .find(|row| row["pick"].is_object())
            .expect("a question")
            .clone();
        table.play(ask["id"].s(), "ada", json!({"picked": [{"id": card}]}));
    }
    assert_eq!(shared(&table, "row"), "c", "the offer fills after the tuck");
    table.proof();
}

#[test]
fn an_offer_that_could_never_open_is_not_published() {
    let offer = json!({"id": "row", "pile": "row", "from": "deck", "size": 2, "covers": [
        {"place": 1, "by": [2]}, {"place": 2, "by": [1]}]});
    let said = text(refused_publication(&market(json!({"offers": [offer]}))));
    assert!(said.contains("over each other"), "{said}");
}
