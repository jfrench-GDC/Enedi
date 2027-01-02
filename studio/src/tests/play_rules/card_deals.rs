//! M13. A blank book deals to everyone, lets a player look at the next cards and put
//! them back in order, and turns a pile over, from Studio's own pages.
use super::tricks::{held, open_action, values};
use super::who_answers::{asking, by_keyboard, choose, press_on};
use super::*;

fn pile(a: &Author, id: &str) -> Value {
    held(a, "zones")[id].clone()
}

fn pick(a: &mut Author, cards: &[&str]) {
    for card in cards {
        let end = format!("-{card}");
        let keys = a.keys("@pick:");
        let key = keys.iter().find(|key| key.ends_with(&end));
        a.click(key.unwrap_or_else(|| panic!("{card} in {keys:?}")));
    }
    let done = offers(a).into_iter().find(|key| key.contains("-pick"));
    a.click(&done.expect("the cards can be sent"));
    assert!(!told(a).contains("Refused"), "{}", told(a));
}

#[test]
fn a_blank_book_deals_looks_and_turns_a_pile_over() {
    let mut a = asking();
    values(&mut a);
    a.tab("play");
    a.topic("deals");
    assert!(!a.shows("play-deals-deal"), "there are no cards to deal");
    a.words("play-tricks-suits", "Sun, Moon");
    a.number("play-tricks-high", 9);
    a.click("play-tricks-make");
    for deal in ["deal", "look", "swap", "turn"] {
        by_keyboard(&mut a.0, &format!("play-deals-{deal}"));
    }
    a.shot(1280, 1400, "/tmp/deals-page.png");

    // Two cards each are enough here, and the first action throws the hand away.
    open_action(&mut a, "deal-to-everyone");
    press_on(&mut a.0, "engine-step-0");
    a.number("w3-asking-deal-to-everyone/steps/0/cards/first/number", 2);
    a.shot(1280, 1400, "/tmp/deals-step.png");
    open_action(&mut a, "action-1");
    let first = a.doc()["procedures"][0]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    let at = "w3-asking-action-1";
    choose(&mut a.0, &format!("{at}/add-step"), "send");
    press_on(&mut a.0, &format!("engine-step-{first}"));
    let step = format!("{at}/steps/{first}");
    choose(&mut a.0, &format!("{step}/from"), "hand");
    choose(&mut a.0, &format!("{step}/cards"), "all");
    choose(&mut a.0, &format!("{step}/to"), "discards");
    let doc = a.doc();
    assert_eq!(
        doc["procedures"][0]["steps"][first],
        json!({"op": "send", "cards": {"all": true}, "from": "hand", "to": "discards"})
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    values(&mut a);
    a.tab("play");
    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
    a.click("play-offer-deal-to-everyone");
    assert_eq!(
        pile(&a, "ada/hand"),
        json!(["sun-1", "sun-2"]),
        "{}",
        told(&a)
    );
    assert_eq!(pile(&a, "cy/hand"), json!(["sun-5", "sun-6"]));
    a.click("play-offer-look-at-the-next-cards");
    pick(&mut a, &["sun-8"]);
    a.shot(1280, 1400, "/tmp/deals-table.png");
    pick(&mut a, &["sun-9", "sun-7"]);
    assert_eq!(pile(&a, "ada/hand"), json!(["sun-1", "sun-2", "sun-8"]));
    assert_eq!(pile(&a, "deck")[0], "sun-9");
    assert_eq!(pile(&a, "deck")[1], "sun-7");
    a.click("play-offer-action-1");
    assert_eq!(pile(&a, "discards"), json!(["sun-1", "sun-2", "sun-8"]));
    a.click("play-offer-turn-the-discards-over");
    let deck = pile(&a, "deck");
    let last: Vec<&Value> = deck.as_array().unwrap().iter().rev().take(3).collect();
    assert_eq!(json!(last), json!(["sun-1", "sun-2", "sun-8"]));
    a.click("play-offer-change-a-hand-for-a-new-one");
    assert_eq!(pile(&a, "ada/hand").as_array().map(Vec::len), Some(5));
}

#[test]
fn a_blank_book_drafts_cards_and_the_packs_go_round() {
    let mut a = asking();
    values(&mut a);
    a.tab("play");
    a.topic("deals");
    a.words("play-tricks-suits", "Sun, Moon");
    a.number("play-tricks-high", 9);
    a.click("play-tricks-make");
    by_keyboard(&mut a.0, "play-deals-draft");
    open_action(&mut a, "draft-from-packs");
    let steps = "w3-asking-draft-from-packs/steps";
    press_on(&mut a.0, "engine-step-0");
    a.number(&format!("{steps}/0/cards/first/number"), 2);
    press_on(&mut a.0, "engine-step-1");
    choose(&mut a.0, &format!("{steps}/1/pass"), "previous");
    a.shot(1280, 1400, "/tmp/draft-step.png");
    let doc = a.doc();
    let rows = doc["procedures"].as_array().unwrap();
    let row = rows.iter().find(|row| row["id"] == "draft-from-packs");
    assert_eq!(
        row.unwrap()["steps"][1],
        json!({"op": "draft", "prompt": "Pick a card", "from": "pack", "to": "hand",
            "pass": "previous"})
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    values(&mut a);
    a.tab("play");
    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
    a.click("play-offer-draft-from-packs");
    let seats = ["ada", "bo", "cy"];
    for round in 0..2 {
        for seat in seats {
            a.click(&format!("play-try-seat-{seat}"));
            let open = offers(&mut a);
            let answer = open.iter().find(|key| key.contains("answer-"));
            a.click(answer.unwrap_or_else(|| panic!("{seat} {round}: {open:?}")));
            assert!(!told(&a).contains("Refused"), "{}", told(&a));
        }
    }
    a.shot(1280, 1400, "/tmp/draft-table.png");
    // The first pick is from a player's own pack, the last from the next player's.
    assert_eq!(pile(&a, "ada/hand"), json!(["sun-1", "sun-4"]));
    assert_eq!(pile(&a, "cy/hand"), json!(["sun-5", "sun-2"]));
}
