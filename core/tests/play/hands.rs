//! M19. Hands, matches and series: a game played in parts, each laid out afresh.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

fn seated(book: &Value, seats: &[&str]) -> Project {
    let party: Vec<Value> = seats
        .iter()
        .map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}))
        .collect();
    published(book, Dice::Seed(4), &json!(party), &Value::Null)
}

fn need(name: &str, is: &str, than: i64) -> Value {
    json!({"count": ref_to(name), "is": is, "than": than})
}

/// Each hand deals three cards, and two tricks win it. Coins last.
fn whist(series: Value) -> Value {
    let deck: Vec<String> = (0..12).map(|n| format!("card-{n}")).collect();
    let cards: Vec<Value> = deck
        .iter()
        .map(|id| json!({"id": id, "label": id}))
        .collect();
    let first = json!({"available": {"calc": "eq", "of": [ref_to("hand.starts"), {"lit": 1}]}});
    book(
        "whist",
        json!([
            action("trick", json!([adjust("tricks", 1, json!({}))]), json!({})),
            action("tip", json!([adjust("coins", 1, json!({}))]), json!({})),
            action(
                "sulk",
                json!([{"op": "condition", "id": "cross"}]),
                json!({})
            ),
            action(
                "take",
                json!([{"op": "draw", "from": "stock", "to": "fan", "count": 1}]),
                json!({})
            ),
            action("cut", json!([adjust("coins", 1, json!({}))]), first),
        ]),
        json!({
            "presents": {"studio_piles": {"stock": "Stock", "fan": "Fan"}},
            "cards": cards,
            "zones": [
                {"id": "stock", "owner": "shared", "initial": deck},
                {"id": "fan", "owner": "personal", "initial": []},
            ],
            "resources": [
                resource("tricks", 0, 9, "personal", json!({})),
                resource("coins", 2, 9, "personal", json!({})),
            ],
            "conditions": [{"id": "cross", "label": "Cross"}],
            "turns": {"phases": [{"id": "play", "label": "Play", "who": "each"}]},
            "journeys": {"version": 1, "cards": {"shuffled": ["stock"], "deals": [
                {"from": "stock", "to": "fan", "count": 3}]}},
            "scoring": {
                "lines": [{"id": "tricks", "label": "Tricks", "count": ref_to("resource.tricks")}],
                "endings": [{"id": "two", "label": "Two tricks are in",
                    "needs": [need("resource.tricks", "at_least", 2)]}],
                "series": series,
            },
        }),
    )
}

fn held(table: &Project, zone: &str, seat: &str) -> u64 {
    by_id(&table.view(seat)["zones"], zone)["count"]
        .as_u64()
        .unwrap()
}

fn number(table: &Project, id: &str, seat: &str) -> i64 {
    table.balance(id, seat).as_i64().unwrap()
}

fn status(table: &Project) -> String {
    table.engine.campaign()["status"].s().to_string()
}

fn series(table: &Project) -> Value {
    table.view("ada")["score"]["series"].clone()
}

fn acting(table: &Project) -> String {
    text(table.view("ada")["turn"]["acting"][0]["id"].clone())
}

fn wins_hand(table: &Project, seat: &str) {
    while acting(table) != seat {
        table.play("end-turn", &acting(table), json!({}));
    }
    table.play("trick", seat, json!({}));
    table.play("trick", seat, json!({}));
}

#[test]
fn a_hand_ends_without_the_match_and_the_match_ends_when_it_is_decided() {
    let keeps = json!({"numbers": ["coins"]});
    let book = whist(json!([{"goal": 3, "by": "wins", "early": true, "keeps": keeps}]));
    let table = seated(&book, &["ada", "bo", "cy"]);
    table.refuse("cut", "bo", json!({}));
    table.play("cut", "ada", json!({}));
    table.play("sulk", "ada", json!({}));
    table.play("take", "ada", json!({}));
    assert_eq!(held(&table, "fan", "ada"), 4);
    assert_eq!(series(&table)["now"], json!(["Hand 1 of 3."]));
    wins_hand(&table, "ada");

    // The next hand is laid out as the first one was, apart from the coins.
    let laid_out = |table: &Project| {
        assert_eq!(status(table), "active");
        for seat in ["ada", "bo", "cy"] {
            assert_eq!(held(table, "fan", seat), 3, "{seat}");
            assert_eq!(number(table, "tricks", seat), 0);
        }
        assert_eq!(held(table, "stock", "ada"), 3);
        assert_eq!(number(table, "coins", "ada"), 3);
        assert_eq!(table.state()["conditions"], json!([]));
        assert_eq!(table.view("ada")["turn"]["round"], 1);
        assert_eq!(acting(table), "bo", "the start passes to the left");
        let told = series(table);
        assert_eq!(told["now"], json!(["Hand 2 of 3."]));
        assert_eq!(told["stand"], json!(["Hand wins: Ada 1, Bo 0, Cy 0."]));
        assert_eq!(
            told["told"],
            json!(["Hand 1: Two tricks are in. Ada wins with 2."])
        );
    };
    laid_out(&table);
    table.reload();
    laid_out(&table);
    table.refuse("trick", "ada", json!({}));
    table.refuse("cut", "cy", json!({}));
    table.play("cut", "bo", json!({}));

    // Two hands of three, so nobody can catch up.
    wins_hand(&table, "ada");
    assert_eq!(status(&table), "ended");
    let score = table.view("bo")["score"].clone();
    assert_eq!(score["says"], "Ada wins with 2.");
    assert_eq!(
        score["rows"][0]["parts"][1],
        json!({"label": "Hand 2", "points": 1})
    );
    table.refuse("trick", "bo", json!({}));
    table.proof();
}

#[test]
fn nothing_about_the_next_deal_can_be_read_by_another_player() {
    let table = seated(&whist(json!([{"goal": 2, "by": "wins"}])), &["ada", "bo"]);
    let fan = |seat: &str| {
        let mut cards: Vec<String> = by_id(&table.view(seat)["zones"], "fan")["cards"]
            .as_array()
            .unwrap()
            .iter()
            .map(|card| text(card["id"].clone()))
            .collect();
        cards.sort();
        cards
    };
    let first = fan("ada");
    assert_eq!(first.len(), 3);
    wins_hand(&table, "ada");
    let (mine, theirs) = (fan("ada"), fan("bo"));
    assert!(mine.iter().all(|card| !theirs.contains(card)));
    assert_ne!(mine, first, "the cards are shuffled again");
    let seen = table.view("ada").to_string();
    assert!(!seen.contains("scorebook"), "{seen}");
    table.proof();
}

#[test]
fn matches_make_a_series_and_play_goes_on_until_one_is_left() {
    // A second game, with other names: stakes run out, and the last one left wins.
    let series = json!([
        {"label": "Deal", "over": "last", "first": "winner", "keeps": {"numbers": ["coins"]},
            "leaves": [need("resource.coins", "at_most", 0)]},
        {"label": "Evening", "over": "goal", "goal": 2, "by": "wins"}]);
    let mut stakes = whist(series);
    stakes["procedures"]["procedures"]
        .as_array_mut()
        .unwrap()
        .push(action(
            "bet",
            json!([adjust("coins", -2, json!({}))]),
            json!({}),
        ));
    let table = seated(&stakes, &["ada", "bo", "cy"]);
    let bet = |seat: &str| {
        while acting(&table) != seat {
            table.play("end-turn", &acting(&table), json!({}));
        }
        table.play("bet", seat, json!({}));
        table.play("end-turn", seat, json!({}));
    };
    bet("bo");
    wins_hand(&table, "ada");
    assert_eq!(status(&table), "active");
    assert_eq!(acting(&table), "ada", "the winner starts");
    assert_eq!(held(&table, "stock", "ada"), 6, "nobody deals to Bo");
    table.refuse("trick", "bo", json!({}));
    table.reload();
    bet("cy");
    wins_hand(&table, "ada");

    // Ada is the last one left, so that evening is hers and everybody is back.
    let told = self::series(&table);
    assert_eq!(
        told["now"],
        json!([
            "Evening 2. The first to win 2 wins.",
            "Deal 1. Play goes on until one player is left."
        ])
    );
    assert_eq!(told["told"][1], "Evening 1: Ada wins with 4.");
    assert_eq!(acting(&table), "bo");
    for seat in ["ada", "bo", "cy"] {
        assert_eq!(number(&table, "coins", seat), 2);
        assert_eq!(held(&table, "fan", seat), 3);
    }
    table.proof();
}

#[test]
fn a_match_that_cannot_be_played_is_not_published() {
    let said = text(refused_publication(&whist(json!([{"over": "last"}]))));
    assert!(said.contains("play never ends"), "{said}");
}

#[test]
fn the_pieces_go_back_to_where_they_start_for_the_next_hand() {
    let mut book = whist(json!([{"goal": 3, "by": "wins", "early": true}]));
    let walk = json!({"op": "board", "do": "move", "board": "yard", "piece": "pawn", "as": "went",
        "points": {"lit": 1}});
    book["procedures"]["procedures"]
        .as_array_mut()
        .unwrap()
        .push(action("walk", json!([walk]), json!({})));
    book["procedures"]["boards"] = json!([{"id": "yard", "name": "The yard",
        "layouts": [{"id": "floor", "step": {"move": 1},
            "shape": {"kind": "squares", "columns": 3, "rows": 2}}],
        "pieces": [{"id": "pawn", "name": "Pawn", "start": ["floor/1,1", "floor/1,2"]}]}]);
    let table = seated(&book, &["ada", "bo"]);
    let stand = |table: &Project| {
        let boards = table.view("bo")["boards"].clone();
        let pieces = boards[0]["pieces"].rows().to_vec();
        pieces
            .iter()
            .map(|row| (text(row["owner"].clone()), text(row["place"].clone())))
            .collect::<Vec<_>>()
    };
    let start = stand(&table);
    assert_eq!(start.len(), 2);
    table.play("walk", "ada", json!({}));
    table.answer("B1 · 1 movement", "ada");
    assert_ne!(stand(&table), start);
    wins_hand(&table, "ada");
    assert_eq!(series(&table)["now"], json!(["Hand 2 of 3."]));
    assert_eq!(stand(&table), start);
    table.reload();
    assert_eq!(stand(&table), start);
    table.proof();
}
