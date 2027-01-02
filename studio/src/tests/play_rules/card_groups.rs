//! M13. A blank book gets its shapes, a climb and groups on the table from Studio,
//! by pointer and by keyboard, and three seats play them.
use super::tricks::{held, open_action, values};
use super::who_answers::{asking, by_keyboard, choose, press_on};
use super::*;

/// Three seats, a deal of one card, and six cards of two suits.
fn with_cards() -> Author {
    let mut a = asking();
    values(&mut a);
    a.tab("play");
    a.topic("groups");
    assert!(!a.shows("play-groups-add-pair"), "no cards to group yet");
    a.words("play-tricks-suits", "Sun, Moon");
    a.number("play-tricks-high", 3);
    a.click("play-tricks-make");
    a
}

fn put_cards(a: &mut Author, seat: &str, action: &str, cards: &[&str]) {
    a.click(&format!("play-try-seat-{seat}"));
    a.click(&format!("play-offer-{action}"));
    pick_cards(a, cards);
}

fn pick_cards(a: &mut Author, cards: &[&str]) {
    for card in cards {
        let end = format!("-{card}");
        let keys = a.keys("@pick:");
        let key = keys.iter().find(|key| key.ends_with(&end));
        a.click(key.unwrap_or_else(|| panic!("{card} in {keys:?}")));
    }
    let done = offers(a).into_iter().find(|key| key.contains("-pick"));
    a.click(&done.expect("the cards can be sent"));
}

fn table(a: &Author) -> Value {
    held(a, "zones")["on-the-table"].clone()
}

#[test]
fn a_blank_book_climbs_with_pairs_and_lays_down_a_run() {
    let mut a = with_cards();
    by_keyboard(&mut a.0, "play-groups-add-pair");
    a.click("play-groups-add-run");
    a.click("play-groups-add-single");
    a.click("play-groups-2-remove");
    a.shot(1280, 2000, "/tmp/groups-shapes.png");
    by_keyboard(&mut a.0, "play-groups-climb");
    a.shot(1280, 2400, "/tmp/groups-climb.png");
    let doc = a.doc();
    assert_eq!(
        doc["groups"][0],
        json!({"id": "pair", "label": "Pair", "like": "same", "rank": "rank",
            "least": 2, "most": 2})
    );
    assert_eq!(doc["groups"][1]["suit"], "one", "{}", doc["groups"]);
    assert_eq!(doc["climbs"][0]["groups"], json!(["pair", "run"]));
    a.topic("turns");
    a.click("play-turns-add");
    open_action(&mut a, "action-1");
    choose(&mut a.0, "w3-asking-action-1/add-step", "draw");
    open_action(&mut a, "play-cards");
    press_on(&mut a.0, "engine-step-1");
    a.shot(1280, 1400, "/tmp/groups-step.png");

    values(&mut a);
    a.tab("play");
    a.topic("try");
    a.click("play-try-start");
    for _ in 0..2 {
        for seat in ["ada", "bo", "cy"] {
            a.click(&format!("play-try-seat-{seat}"));
            a.click("play-offer-action-1");
            a.click("play-offer-end-turn");
        }
    }
    // The cards came in order, so each seat holds a pair.
    put_cards(&mut a, "ada", "play-cards", &["sun-1", "moon-1"]);
    a.click("play-offer-end-turn");
    put_cards(&mut a, "bo", "play-cards", &["sun-2"]);
    assert!(
        told(&a).contains("cannot be played together"),
        "{}",
        told(&a)
    );
    assert_eq!(table(&a).as_array().map(Vec::len), Some(2));
    pick_cards(&mut a, &["sun-2", "moon-2"]);
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
    a.click("play-offer-end-turn");
    a.click("play-try-seat-cy");
    a.shot(1280, 1400, "/tmp/groups-table.png");
    a.click("play-offer-pass-the-climb");
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
    assert_eq!(table(&a), json!([]));
    let won = held(&a, "zones")["bo/cards-won"].clone();
    assert_eq!(won.as_array().map(Vec::len), Some(4), "{won}");
}

#[test]
fn groups_on_the_table_bring_their_actions_and_take_them_away() {
    let mut a = with_cards();
    a.click("play-groups-add-run");
    let before = a.doc()["procedures"].clone();
    a.click("play-groups-layout");
    a.click("play-layouts-0-own");
    let doc = a.doc();
    assert_eq!(doc["layouts"][0]["own"], true, "{}", doc["layouts"]);
    open_action(&mut a, "add-to-a-group");
    press_on(&mut a.0, "engine-step-2");
    a.shot(1280, 1400, "/tmp/groups-add-step.png");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    values(&mut a);
    a.tab("play");
    a.topic("groups");
    a.click("play-layouts-0-remove");
    assert!(a.doc()["layouts"].is_null());
    assert_eq!(a.doc()["procedures"], before);
}
