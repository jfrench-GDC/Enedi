//! M13. A blank book lays out cards to take from Studio's own page, and pays for the
//! place a card had.
use super::tricks::{held, open_action, values};
use super::who_answers::{asking, by_keyboard, choose, press_on};
use super::*;

fn pile(a: &Author, id: &str) -> Vec<String> {
    let pile = held(a, "zones")[id].clone();
    let rows = pile.as_array().cloned().unwrap_or_default();
    rows.iter().map(enedi_core::piles::card_id).collect()
}

fn pick(a: &mut Author, card: &str) {
    let end = format!("-{card}");
    let keys = a.keys("@pick:");
    let key = keys.iter().find(|key| key.ends_with(&end));
    a.click(key.unwrap_or_else(|| panic!("{card} in {keys:?}")));
    let done = offers(a).into_iter().find(|key| key.contains("-pick"));
    a.click(&done.expect("the card can be sent"));
    assert!(!told(a).contains("Refused"), "{}", told(a));
}

#[test]
fn a_blank_book_lays_out_an_offer_and_a_pyramid() {
    let mut a = asking();
    values(&mut a);
    a.tab("play");
    a.topic("offers");
    assert!(!a.shows("play-offers-row"), "there are no cards yet");
    a.words("play-tricks-suits", "Sun, Moon");
    a.number("play-tricks-high", 9);
    a.click("play-tricks-make");
    by_keyboard(&mut a.0, "play-offers-row");
    a.number("play-offers-0-size", 3);
    a.click("play-offers-pyramid");
    a.click("play-offers-1-cover");
    a.click("play-offers-1-covers-3-by-6");
    let doc = a.doc();
    assert_eq!(
        doc["offers"][1]["covers"][3],
        json!({"place": 4, "by": [6]})
    );
    a.shot(1280, 2600, "/tmp/offers-page.png");
    a.click("play-offers-1-covers-3-remove");
    assert_eq!(
        a.doc()["offers"][1]["covers"].as_array().map(Vec::len),
        Some(3)
    );

    // A deck that runs out goes on with another pile, set in the step itself.
    values(&mut a);
    a.tab("play");
    a.topic("deals");
    a.click("play-deals-deal");
    a.click("play-deals-turn");
    open_action(&mut a, "deal-to-everyone");
    press_on(&mut a.0, "engine-step-0");
    let at = "w3-asking-deal-to-everyone/steps/0";
    choose(&mut a.0, &format!("{at}/reshuffle_from"), "discards");
    press_on(&mut a.0, &format!("{at}/in_order"));
    let step = a.doc()["procedures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "deal-to-everyone")
        .unwrap()["steps"][0]
        .clone();
    assert_eq!(step["in_order"], true, "{step}");
    a.shot(1280, 1400, "/tmp/offers-step.png");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    values(&mut a);
    a.tab("play");
    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
    a.click("play-offer-lay-out-on-offer");
    a.click("play-offer-lay-out-on-offer-2");
    a.click("play-offer-take-from-on-offer");
    pick(&mut a, "sun-2");
    assert_eq!(pile(&a, "on-offer"), ["sun-1", "sun-3", "moon-1"]);
    a.click("play-offer-take-from-on-offer-2");
    a.shot(1280, 1400, "/tmp/offers-table.png");
    pick(&mut a, "sun-9");
    assert_eq!(pile(&a, "ada/hand"), ["sun-2", "sun-9"]);
}
