//! M13. A blank book lets players build a list of cards from Studio's own page, says
//! what it can hold, and a player registers one.
use super::tricks::{held, values};
use super::who_answers::{asking, by_keyboard};
use super::*;

fn pick(a: &mut Author, action: &str, cards: &[&str]) {
    a.click(&format!("play-offer-{action}"));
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
fn a_blank_book_builds_and_registers_a_list() {
    let mut a = asking();
    values(&mut a);
    a.tab("play");
    a.topic("lists");
    assert!(!a.shows("play-lists-add"), "there are no cards yet");
    a.words("play-tricks-suits", "Sun, Moon");
    a.number("play-tricks-high", 3);
    a.click("play-tricks-make");
    by_keyboard(&mut a.0, "play-lists-add");
    a.number("play-lists-0-parts-0-least", 2);
    a.click("play-lists-0-part");
    a.number("play-lists-0-parts-1-most", 1);
    a.click("play-lists-0-ban-moon-3");
    a.click("play-lists-0-limited-moon-2");
    a.click("play-lists-0-limit");
    a.number("play-lists-0-limits-0-most", 9);
    a.click("play-lists-card-sun-2");
    a.click("play-lists-card-of-sun-1");
    a.click("play-lists-card-other");
    a.click("play-lists-card-moon-1");
    // A chip is turned on with the space bar.
    let space = rune::Key::Text(" ".into());
    super::who_answers::reach_and(&mut a.0, "play-lists-card-needs-moon-2", space);
    a.shot(1280, 3200, "/tmp/lists-page.png");
    let doc = a.doc();
    let list = &doc["lists"][0];
    assert_eq!(list["parts"][1]["pile"], "reserves", "{list}");
    assert_eq!(list["banned"], json!(["moon-3"]));
    assert_eq!(list["limited"], json!({"moon-2": 1}));
    assert_eq!(doc["cards"][1]["of"], "sun-1");
    assert_eq!(
        doc["cards"][3]["needs"],
        json!(["moon-2"]),
        "{}",
        doc["cards"]
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    values(&mut a);
    a.tab("play");
    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
    pick(
        &mut a,
        "put-cards-in-deck-list",
        &["sun-1", "sun-2", "moon-1"],
    );
    pick(&mut a, "put-cards-in-reserves", &["sun-1"]);
    a.click("play-offer-register-the-list");
    let why = told(&a);
    assert!(
        why.contains("3 copies of Sun 1, and 2 can be used"),
        "{why}"
    );
    assert!(why.contains("Moon 1 needs Moon 2"), "{why}");
    a.shot(1280, 1400, "/tmp/lists-table.png");
    pick(&mut a, "take-cards-out-of-reserves", &["sun-1"]);
    pick(&mut a, "put-cards-in-reserves", &["moon-2"]);
    a.click("play-offer-register-the-list");
    let kept = held(&a, "zones")["ada/registered-list"].clone();
    assert_eq!(kept.as_array().map(Vec::len), Some(4), "{}", told(&a));
}
