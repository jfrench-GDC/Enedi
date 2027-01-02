//! M13. A blank book puts cards in play from Studio's own page, under each other and
//! with one side showing, and a player plays and discards them.
use super::tricks::{held, open_action, values};
use super::who_answers::{asking, by_keyboard, choose, press_on};
use super::*;

fn pick(a: &mut Author, cards: &[&str]) {
    for card in cards {
        let end = format!("-{card}");
        let keys = a.keys("@pick:");
        let key = keys.iter().find(|key| key.ends_with(&end));
        a.click(key.unwrap_or_else(|| panic!("{card} in {keys:?}")));
        let done = offers(a).into_iter().find(|key| key.contains("-pick"));
        a.click(&done.expect("the card can be sent"));
        assert!(!told(a).contains("Refused"), "{}", told(a));
    }
}

#[test]
fn a_blank_book_puts_cards_in_play_and_under_each_other() {
    let mut a = asking();
    values(&mut a);
    a.tab("play");
    a.topic("in_play");
    assert!(!a.shows("play-in_play-add"), "there are no cards yet");
    a.words("play-tricks-suits", "Sun, Moon");
    a.number("play-tricks-high", 3);
    a.click("play-tricks-make");
    by_keyboard(&mut a.0, "play-in_play-add");
    a.click("play-in_play-0-tucked");
    by_keyboard(&mut a.0, "play-in_play-0-covered");
    a.click("play-in_play-0-joins-0-card-moon");
    a.click("play-in_play-card-moon-1");
    a.click("play-in_play-side");
    a.click("play-cards-3-sides-0-icons-sun");
    a.number("play-cards-3-sides-0-icons-sun-count", 4);
    a.shot(1280, 2200, "/tmp/in-play-page.png");
    let doc = a.doc();
    assert_eq!(doc["cards"][3]["sides"][0]["icons"], json!({"sun": 4}));
    assert_eq!(doc["in_play"][0]["joins"][1]["over"], true);
    // Which side shows is chosen in the action itself, and so is the hand dealt.
    open_action(&mut a, "put-a-card-under-another");
    press_on(&mut a.0, "engine-step-2");
    let at = "w3-asking-put-a-card-under-another/steps/2";
    choose(&mut a.0, &format!("{at}/side"), "side");
    a.shot(1280, 1400, "/tmp/in-play-step.png");
    values(&mut a);
    a.tab("play");
    a.topic("deals");
    a.click("play-deals-deal");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
    a.click("play-offer-deal-to-everyone");
    a.click("play-offer-put-a-card-in-play");
    pick(&mut a, &["sun-1"]);
    a.click("play-offer-put-a-card-under-another");
    pick(&mut a, &["moon-1", "sun-1"]);
    a.click("play-offer-put-a-card-on-top-of-another");
    pick(&mut a, &["sun-2", "sun-1"]);
    a.shot(1280, 1400, "/tmp/in-play-table.png");
    let pile = held(&a, "zones")["ada/cards-in-play"].clone();
    assert_eq!(pile[0]["id"], "sun-2", "{pile}");
    assert_eq!(pile[0]["with"].as_array().map(Vec::len), Some(2), "{pile}");
    a.click("play-offer-discard-from-play");
    pick(&mut a, &["sun-2"]);
    let gone = held(&a, "zones")["ada/discarded"].clone();
    assert_eq!(gone.as_array().map(Vec::len), Some(3), "{gone}");
}
