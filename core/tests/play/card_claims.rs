//! M13. Claims about cards nobody has shown: a proof from what is in view, and a colour
//! that a player commits to.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

/// Three cards a side. Ada has laid a strong set, and Bo lacks one card.
fn border(ada: Value, bo: Value, deck: Value, prove: Value) -> Value {
    let cards: Vec<Value> = ["oak", "elm"]
        .iter()
        .flat_map(|suit| {
            (1..=6).map(move |n| {
                json!({"id": format!("{suit}-{n}"), "label": format!("{} {n}", capital(suit)),
                    "icons": {*suit: 1, "height": n}})
            })
        })
        .collect();
    let prove = merged(
        json!({"op": "prove", "as": "sure", "pile": "side", "against": "next", "size": 3,
            "groups": ["line", "stand"], "rank": "height"}),
        prove,
    );
    let suits = json!(["oak", "elm"]);
    let steps = json!([
        prove,
        branch(
            ref_to("sure"),
            json!([adjust("stones", 1, json!({}))]),
            json!([adjust("early", 1, json!({}))])
        )
    ]);
    let show = json!([
        {"op": "choice", "as": "card", "type": "card", "prompt": "Which card?",
            "options": [{"id": "any", "each": "zone.hand"}]},
        {"op": "move", "card": ref_to("card"), "from": "hand", "to": "away"}]);
    book(
        "border",
        json!([
            action("claim", steps, json!({})),
            action("show", show, json!({}))
        ]),
        json!({
            "resources": [resource("stones", 0, 9, "personal", json!({})),
                resource("early", 0, 9, "personal", json!({}))],
            "cards": cards,
            "groups": [
                {"id": "line", "label": "Line", "like": "run", "rank": "height", "least": 3, "most": 3,
                    "suits": suits, "suit": "one"},
                {"id": "stand", "label": "Stand", "like": "run", "rank": "height", "least": 3, "most": 3}],
            "zones": [
                {"id": "hand", "owner": "personal", "visibility": "owner", "starts": {"ada": ada, "bo": bo}},
                {"id": "side", "owner": "personal", "visibility": "public", "starts": {
                    "ada": ["oak-3", "oak-4", "oak-5"], "bo": ["elm-4", "elm-5"]}},
                {"id": "away", "owner": "shared", "visibility": "public", "initial": ["elm-3"]},
                {"id": "deck", "owner": "shared", "visibility": "gm", "initial": deck},
            ],
        }),
    )
}

fn two_seats(book: &Value) -> Project {
    let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

#[test]
fn a_claim_says_the_same_whoever_holds_the_card_that_beats_it() {
    // Elm 4, 5 and 6 beat the claim. The six is in Bo's hand, in the deck, or in Ada's own.
    let rest = json!(["oak-1", "oak-2", "elm-1", "elm-2", "oak-6"]);
    let deals = [
        (
            json!(["oak-1"]),
            json!(["elm-6"]),
            json!(["oak-2", "elm-1", "elm-2", "oak-6"]),
        ),
        (
            json!(["oak-1"]),
            json!(["elm-1"]),
            json!(["oak-2", "elm-6", "elm-2", "oak-6"]),
        ),
        (json!(["elm-6"]), json!(["elm-1"]), rest),
    ];
    for (ada, bo, deck) in deals {
        let table = two_seats(&border(ada.clone(), bo, deck, json!({})));
        table.play("claim", "ada", json!({}));
        assert_eq!(table.balance("early", "ada"), 1);
        assert_eq!(table.balance("stones", "ada"), 0);
        let seen = table.view("bo").to_string();
        assert!(!seen.contains(ada[0].s()), "Bo reads Ada's hand: {seen}");
    }
    // Once the six lies in view nothing can beat the claim.
    let deck = json!(["oak-1", "oak-2", "elm-1", "elm-2", "oak-6"]);
    let table = two_seats(&border(json!([]), json!(["elm-6"]), deck, json!({})));
    table.play("claim", "ada", json!({}));
    table.play("show", "bo", json!({}));
    table.answer("Elm 6", "bo");
    table.reload();
    table.play("claim", "ada", json!({}));
    assert_eq!(table.balance("early", "ada"), 1);
    assert_eq!(table.balance("stones", "ada"), 1);
    // Bo has laid too few cards to claim anything.
    table.refuse("claim", "bo", json!({}));
    table.proof();
}

/// Elm 6 lies under a host. When that host is face down, the six is unseen and can
/// still beat the claim. When the host is face up, everyone can see the six.
fn buried(down: bool) -> Value {
    let cards: Vec<Value> = ["oak", "elm"]
        .iter()
        .flat_map(|suit| {
            (1..=6).map(move |n| {
                json!({"id": format!("{suit}-{n}"), "label": format!("{} {n}", capital(suit)),
                    "icons": {*suit: 1, "height": n, "host": i64::from(*suit == "oak" && n == 1),
                        "small": i64::from(*suit == "elm" && n == 6)}})
            })
        })
        .collect();
    let host = json!({"id": "oak-1", "with": [{"id": "elm-6", "join": "tuck"}]});
    let host = match down {
        true => {
            let mut host = host;
            host["down"] = json!(true);
            host
        }
        false => host,
    };
    let steps = json!([
        {"op": "prove", "as": "sure", "pile": "side", "against": "next", "size": 3,
            "groups": ["line", "stand"], "rank": "height"},
        branch(
            ref_to("sure"),
            json!([adjust("stones", 1, json!({}))]),
            json!([adjust("early", 1, json!({}))])
        )
    ]);
    book(
        "buried",
        json!([action("claim", steps, json!({}))]),
        json!({
            "resources": [resource("stones", 0, 9, "personal", json!({})),
                resource("early", 0, 9, "personal", json!({}))],
            "cards": cards,
            "groups": [
                {"id": "line", "label": "Line", "like": "run", "rank": "height", "least": 3, "most": 3,
                    "suits": ["oak", "elm"], "suit": "one"},
                {"id": "stand", "label": "Stand", "like": "run", "rank": "height", "least": 3, "most": 3}],
            "zones": [
                {"id": "side", "owner": "personal", "visibility": "public", "starts": {
                    "ada": ["oak-3", "oak-4", "oak-5"], "bo": ["elm-4", "elm-5"]}},
                {"id": "away", "owner": "shared", "visibility": "public",
                    "initial": ["oak-2", "oak-6", "elm-1", "elm-2", "elm-3"]},
                {"id": "pit", "owner": "shared", "visibility": "public", "initial": [host]},
            ],
            "in_play": [{"id": "play", "label": "In play", "piles": ["pit"], "joins": [
                {"id": "tuck", "label": "Tucked", "host": "host", "card": "small", "most": 1}]}],
        }),
    )
}

#[test]
fn a_card_under_a_face_down_host_can_still_beat_a_claim() {
    let table = two_seats(&buried(true));
    table.play("claim", "ada", json!({}));
    // Elm 6 is hidden under the face-down host, so the claim does not hold.
    assert_eq!(table.balance("early", "ada"), 1);
    assert_eq!(table.balance("stones", "ada"), 0);
    table.proof();

    // With the host face up the six is in view, and nothing unseen beats the claim.
    let table = two_seats(&buried(false));
    table.play("claim", "ada", json!({}));
    assert_eq!(table.balance("stones", "ada"), 1);
    assert_eq!(table.balance("early", "ada"), 0);
    table.proof();
}

#[test]
fn a_proof_without_a_size_is_not_published() {
    let (ada, bo, deck) = (json!([]), json!([]), json!([]));
    let why = text(refused_publication(&border(
        ada,
        bo,
        deck,
        json!({"size": 0}),
    )));
    assert!(why.contains("a set has from 1 to 5 cards"), "{why}");
}

/// Players say a colour for a hidden card. The pair of colour and number is then taken,
/// whoever says it, and the card itself stays hidden.
fn colours() -> Value {
    let card = |n: i64| json!({"id": format!("shade-{n}"), "label": format!("Shade {n}"), "icons": {"number": n}});
    let say = |colour: &str| {
        json!({"id": colour, "label": capital(colour), "value": colour,
            "when": calc("eq", json!([{"ref": format!("zone.{colour}"), "reading": "icons",
                "at": {"lit": "number"}}, 0]), json!({}))})
    };
    let to = |colour: &str| {
        let same = calc("eq", json!([ref_to("colour"), {"lit": colour}]), json!({}));
        let card = json!({"picked": "card"});
        branch(
            same,
            json!([{"op": "send", "cards": card, "from": "hand", "to": colour}]),
            json!([]),
        )
    };
    let taken = |colour: &str| {
        let held = json!({"ref": format!("zone.{colour}"), "reading": "count"});
        calc("gte", json!([held, 1]), json!({}))
    };
    let none = json!({"all": [taken("teal"), taken("rust")]});
    book(
        "shades",
        json!([
            action(
                "say",
                json!([
                    {"op": "select", "as": "card", "prompt": "Which card?", "from": "zone.hand",
                        "most": {"lit": 1}},
                    {"op": "choice", "as": "colour", "type": "text", "prompt": "Which colour?",
                        "options": [say("teal"), say("rust")]},
                    to("teal"), to("rust"),
                    adjust("tricks", 1, json!({}))]),
                json!({})
            ),
            action(
                "give-up",
                json!([{"op": "end", "outcome": "paradox"}]),
                json!({"available": none})
            ),
        ]),
        json!({
            "resources": [resource("tricks", 0, 9, "personal", json!({}))],
            "cards": [card(1), card(2), card(3)],
            "zones": [
                {"id": "hand", "owner": "personal", "visibility": "owner", "starts": {
                    "ada": ["shade-1", "shade-2"], "bo": ["shade-3"]}},
                {"id": "teal", "owner": "shared", "visibility": "public", "initial": []},
                {"id": "rust", "owner": "shared", "visibility": "public", "initial": []},
            ],
        }),
    )
}

#[test]
fn a_colour_that_was_said_is_taken_and_no_colour_left_ends_the_game() {
    let table = two_seats(&colours());
    table.refuse("give-up", "ada", json!({}));
    table.play("say", "ada", json!({}));
    table.pick(&["shade-1"], "ada");
    table.answer("Teal", "ada");
    table.reload();
    // The colour that is taken is no answer any more, for anybody.
    table.play("say", "bo", json!({}));
    table.pick(&["shade-3"], "bo");
    let open = table.answers("bo");
    assert!(open["Teal"].is_null() && open["Rust"].is_string(), "{open}");
    table.answer("Rust", "bo");
    table.play("give-up", "ada", json!({}));
    assert!(text(table.state()).contains("paradox"));
    table.proof();
}
