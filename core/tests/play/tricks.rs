//! M13. Tricks played by three seats: who must follow, who wins and who leads next.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, published, refused_publication, resource, Project,
};
use crate::table::*;

fn suited(name: &str, suit: &str, rank: i64) -> Value {
    json!({"id": name, "label": capital(name), "icons": {suit: 1, "rank": rank}})
}

/// Three seats, two cards each. A star is trump unless the book says otherwise.
fn book_of_tricks(trick: Value) -> Value {
    let mut row = json!({"id": "main", "label": "Trick", "hand": "hand", "table": "middle",
        "taken": "won", "suits": ["sun", "moon", "star"], "rank": "rank", "trump": "star"});
    for (key, value) in trick.as_object().into_iter().flatten() {
        row[key] = value.clone();
    }
    let steps = json!([
        {"op": "choice", "as": "card", "prompt": "Play a card", "type": "card",
            "options": [{"id": "any", "each": "trick.main"}]},
        {"op": "trick", "trick": "main", "card": {"ref": "card"}, "as": "winner"},
        adjust("points", 1, json!({"target": {"asked": "winner"}})),
    ]);
    book(
        "three-suits",
        json!([action("lay", steps, json!({}))]),
        json!({
            "resources": [resource("points", 0, 9, "personal", json!({"other_write": true}))],
            "cards": [suited("sun-two", "sun", 2), suited("sun-nine", "sun", 9),
                suited("sun-five", "sun", 5), suited("moon-nine", "moon", 9),
                suited("moon-three", "moon", 3), suited("star-one", "star", 1)],
            "zones": [
                {"id": "hand", "owner": "personal", "visibility": "owner", "starts": {
                    "ada": ["sun-five", "moon-three"], "bo": ["sun-nine", "star-one"],
                    "cy": ["sun-two", "moon-nine"]}},
                {"id": "middle", "owner": "shared", "visibility": "public"},
                {"id": "won", "owner": "personal", "visibility": "public"},
            ],
            "tricks": [row],
            "turns": {"phases": [{"id": "play", "label": "Play", "who": "each"}]},
        }),
    )
}

fn three_seats(book: &Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn open(table: &Project, seat: &str) -> Vec<String> {
    let answers = table.answers(seat);
    answers
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, _)| name.clone())
        .collect()
}

fn lay(table: &Project, seat: &str, card: &str) {
    table.play("lay", seat, json!({}));
    table.answer(card, seat);
    table.play("end-turn", seat, json!({}));
}

fn pile(table: &Project, seat: &str, name: &str) -> Value {
    by_id(&table.view(seat)["zones"], name).clone()
}

#[test]
fn three_seats_play_a_trick_and_a_restart_keeps_it() {
    let table = three_seats(&book_of_tricks(json!({})));
    lay(&table, "ada", "Sun-five");

    // Bo has a sun, so the trump stays in the hand.
    table.play("lay", "bo", json!({}));
    assert_eq!(open(&table, "bo"), ["Sun-nine"]);
    assert!(open(&table, "ada").is_empty() && open(&table, "cy").is_empty());
    for other in ["ada", "cy"] {
        let seen = table.view(other).to_string();
        assert!(!seen.contains("un-nine"), "{other} sees Bo's hand: {seen}");
    }
    let nine = table.answers("bo")["Sun-nine"].clone();
    table.refuse(nine.s(), "cy", json!({}));
    table.reload();
    table.answer("Sun-nine", "bo");
    table.refuse(nine.s(), "bo", json!({}));
    table.refuse("lay", "cy", json!({}));
    table.play("end-turn", "bo", json!({}));
    table.reload();

    let middle = pile(&table, "cy", "middle");
    assert_eq!(middle["says"], "sun led · star trump");
    assert_eq!(middle["cards"][1]["by"], "Bo");
    assert_eq!(
        table.balance("points", "bo"),
        0,
        "a trick is not over early"
    );
    lay(&table, "cy", "Sun-two");
    assert_eq!(table.balance("points", "bo"), 1);
    assert_eq!(
        table.zone("won", "bo"),
        json!(["sun-five", "sun-nine", "sun-two"])
    );
    assert_eq!(table.zone("middle", "bo"), json!([]));
    table.proof();
}

#[test]
fn cards_played_face_down_tell_nobody_what_was_led() {
    let mut authored = book_of_tricks(json!({"follow": "free"}));
    authored["procedures"]["journeys"] = json!({"version": 1, "cards": {"face_down": ["middle"]}});
    let table = three_seats(&authored);
    lay(&table, "ada", "Sun-five");
    for seat in ["bo", "cy"] {
        let seen = pile(&table, seat, "middle");
        assert_eq!(seen["count"], 1, "{seen}");
        assert!(seen["cards"].is_null() && seen["says"].is_null(), "{seen}");
        let seen = table.view(seat).to_string();
        assert!(!seen.contains("led"), "{seat}: {seen}");
    }
}

#[test]
fn a_book_that_cannot_play_its_trick_is_not_published() {
    let mut broken = book_of_tricks(json!({"rank": "height"}));
    let said = text(refused_publication(&broken));
    assert!(said.contains("ranks them"), "{said}");
    broken = book_of_tricks(json!({}));
    broken["procedures"]["procedures"][0]["steps"][1]["trick"] = json!("other");
    let said = text(refused_publication(&broken));
    assert!(said.contains("choose a trick"), "{said}");
    broken = book_of_tricks(json!({}));
    broken["procedures"]["journeys"] = json!({"version": 1, "cards": {"face_down": ["middle"]}});
    let said = text(refused_publication(&broken));
    assert!(said.contains("lies face down"), "{said}");
}

/// A game about something else: the smallest lantern takes the haul, and the colour
/// to beat is turned up on the table.
#[test]
fn another_game_plays_low_with_a_turned_up_trump() {
    let lamp = |id: &str, hue: &str, glow: i64| json!({"id": id, "label": capital(id), "icons": {hue: 1, "glow": glow}});
    let steps = json!([
        {"op": "choice", "as": "lamp", "prompt": "Hang a lamp", "type": "card",
            "options": [{"id": "one", "each": "trick.haul"}]},
        {"op": "trick", "trick": "haul", "card": {"ref": "lamp"}, "as": "keeper"},
        {"op": "set", "name": "hauls", "type": "number", "value": {"asked": "keeper"}},
        {"op": "advance", "track": "nights", "amount": {"ref": "hauls"}},
    ]);
    let authored = book(
        "lamps",
        json!([action("hang", steps, json!({}))]),
        json!({
            "tracks": [{"id": "nights", "label": "Nights", "min": 0, "max": 9, "initial": 0}],
            "cards": [lamp("ember", "red", 4), lamp("coal", "red", 2), lamp("moss", "green", 1),
                lamp("fern", "green", 7), lamp("sky", "blue", 1), lamp("sign", "green", 9)],
            "zones": [
                {"id": "hooks", "owner": "personal", "visibility": "owner", "starts": {
                    "ada": ["ember"], "bo": ["coal", "moss"], "cy": ["fern", "sky"]}},
                {"id": "pier", "owner": "shared", "visibility": "public"},
                {"id": "pole", "owner": "shared", "visibility": "public", "initial": ["sign"]},
                {"id": "chest", "owner": "shared", "visibility": "public"},
            ],
            "tricks": [{"id": "haul", "hand": "hooks", "table": "pier", "taken": "chest",
                "suits": ["red", "green", "blue"], "rank": "glow", "low": true,
                "follow": "trump", "trump": {"last_in": "pole"}}],
        }),
    );
    let table = three_seats(&authored);
    table.play("hang", "ada", json!({}));
    table.answer("Ember", "ada");
    table.play("hang", "bo", json!({}));
    assert_eq!(open(&table, "bo"), ["Coal"], "red was led");
    table.answer("Coal", "bo");
    assert_eq!(
        table.blocked("hang", "bo"),
        "You have nothing to choose here"
    );
    assert_eq!(table.state()["values"]["nights"].or(json!(0)), 0);
    table.play("hang", "cy", json!({}));
    assert_eq!(open(&table, "cy"), ["Fern"], "no red, so the trump is owed");
    table.answer("Fern", "cy");
    assert_eq!(table.zone("chest", ""), json!(["ember", "coal", "fern"]));
    // Ada has no lamp left, so the next haul is over without them.
    table.play("hang", "cy", json!({}));
    table.answer("Sky", "cy");
    table.reload();
    table.play("hang", "bo", json!({}));
    table.answer("Moss", "bo");
    assert_eq!(table.zone("chest", "").rows().len(), 5);
    table.proof();
}

/// Two tricks and the start of a third: whoever won the last one leads, whoever that is.
#[test]
fn the_winner_of_each_trick_leads_the_next_and_a_restart_keeps_it() {
    let mut authored = book_of_tricks(json!({}));
    let steps = authored["procedures"]["procedures"][0]["steps"]
        .as_array_mut()
        .unwrap();
    steps.push(json!({"op": "turn", "do": "first", "target": {"asked": "winner"}}));
    // The hand is over once its last trick is won.
    let empty = |pile: &str| json!({"calc": "eq", "of": [{"ref": format!("zone.{pile}"), "reading": "count"}, {"lit": 0}]});
    let over = json!({"all": [empty("hand"), empty("middle")]});
    steps.push(branch(
        over,
        json!([{"op": "turn", "do": "end_phase"}]),
        json!([]),
    ));
    steps.push(json!({"op": "turn", "do": "done"}));
    authored["procedures"]["turns"]["phases"][0]["until"] = json!("ended");
    let table = three_seats(&authored);
    let lay = |seat: &str, card: &str| {
        table.play("lay", seat, json!({}));
        table.answer(card, seat);
    };
    lay("ada", "Sun-five");
    lay("bo", "Sun-nine");
    table.reload();
    lay("cy", "Sun-two");
    assert_eq!(table.balance("points", "bo"), 1);

    // Bo won, so nobody else may lead, also after a restart.
    for other in ["ada", "cy"] {
        table.refuse("lay", other, json!({}));
    }
    table.reload();
    table.refuse("lay", "ada", json!({}));
    lay("bo", "Star-one");
    table.refuse("lay", "bo", json!({}));
    lay("cy", "Moon-nine");
    lay("ada", "Moon-three");
    assert_eq!(table.balance("points", "bo"), 2, "a trump beats both moons");
    let says = table.view("cy")["turn"]["says"].s().to_string();
    assert!(
        says.contains("Round 2") && says.contains("Bo's turn"),
        "{says}"
    );
    table.proof();
}
