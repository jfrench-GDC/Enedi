//! M13. A blank book uses cards part by part, moves them along a line, draws with bonus
//! cards and claims a set, all from Studio's own pages.
use super::tricks::{held, open_action, values};
use super::who_answers::{asking, by_keyboard, choose, press_on};
use super::*;

fn cards(a: &mut Author, topic: &str, high: i64) {
    values(a);
    a.tab("play");
    a.topic(topic);
    a.words("play-tricks-suits", "Sun, Moon");
    a.number("play-tricks-high", high);
    a.click("play-tricks-make");
}

fn start(a: &mut Author) {
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    values(a);
    a.tab("play");
    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
}

fn action(a: &Author, id: &str) -> Value {
    let doc = a.doc();
    let rows = doc["procedures"].as_array().unwrap();
    let row = rows.iter().find(|row| row["id"] == id);
    row.unwrap_or_else(|| panic!("{id} in {doc}")).clone()
}

fn answer(a: &mut Author, last: bool) {
    let open: Vec<String> = offers(a)
        .into_iter()
        .filter(|key| key.contains("answer-"))
        .collect();
    let key = if last { open.last() } else { open.first() };
    a.click(key.unwrap_or_else(|| panic!("{}", told(a))));
    assert!(!told(a).contains("Refused"), "{}", told(a));
}

#[test]
fn a_blank_book_uses_a_part_of_each_card_and_moves_others_along_a_line() {
    let mut a = asking();
    cards(&mut a, "parts", 4);
    by_keyboard(&mut a.0, "play-parts-pair");
    a.click("play-in_play-card-sun-1");
    a.click("play-in_play-side");
    a.click("play-cards-0-sides-0-does-new");
    a.click("play-in_play-side");
    by_keyboard(&mut a.0, "play-cards-0-sides-1-does-new");
    a.shot(1280, 1800, "/tmp/parts-page.png");
    a.click("play-in_play-card-other");
    a.click("play-in_play-card-sun-2");
    for side in [0, 1] {
        a.click("play-in_play-side");
        let does = if side == 0 { "side-1" } else { "side-2" };
        a.click(&format!("play-cards-1-sides-{side}-does-{does}"));
    }
    a.click("play-parts-line");
    a.click("play-parts-line");
    let lines = a.doc()["offers"].clone();
    assert_eq!(lines[1]["pile"], "line-2", "{lines}");
    a.click("play-offers-1-remove");
    a.number("play-offers-0-size", 2);
    let doc = a.doc();
    assert_eq!(doc["cards"][0]["sides"][1]["does"], "side-2", "{doc}");
    assert_eq!(doc["offers"].as_array().map(Vec::len), Some(1));
    a.topic("offers");
    assert!(
        !a.shows("play-offers-0-size"),
        "a line has a page of its own"
    );

    // The second part is worth three, and every player holds four cards.
    open_action(&mut a, "side-2");
    press_on(&mut a.0, "engine-step-0");
    a.number("w3-asking-side-2/steps/0/amount/number", 3);
    values(&mut a);
    a.tab("play");
    a.topic("deals");
    a.click("play-deals-deal");
    open_action(&mut a, "deal-to-everyone");
    press_on(&mut a.0, "engine-step-0");
    a.number("w3-asking-deal-to-everyone/steps/0/cards/first/number", 2);
    open_action(&mut a, "use-two-cards-together");
    press_on(&mut a.0, "engine-step-1");
    choose(
        &mut a.0,
        "w3-asking-use-two-cards-together/steps/1/instead",
        "side-1",
    );
    a.shot(1280, 1400, "/tmp/parts-step.png");
    assert_eq!(
        action(&a, "use-two-cards-together")["steps"][1],
        json!({"op": "perform", "cards": {"picked": "cards"}, "from": "hand", "to": "used-cards",
            "prompt": "Which card first, and which part of it?", "differ": true, "instead": "side-1"})
    );
    open_action(&mut a, "put-a-card-in-line");
    press_on(&mut a.0, "engine-step-1");
    a.shot(1280, 1400, "/tmp/parts-slide.png");

    start(&mut a);
    a.click("play-offer-deal-to-everyone");
    a.click("play-offer-use-two-cards-together");
    for card in ["sun-1", "sun-2"] {
        let end = format!("-{card}");
        let keys = a.keys("@pick:");
        let key = keys.iter().find(|key| key.ends_with(&end));
        a.click(key.unwrap_or_else(|| panic!("{card} in {keys:?}")));
    }
    let done = offers(&mut a).into_iter().find(|key| key.contains("-pick"));
    a.click(&done.expect("the cards can be sent"));
    a.shot(1280, 1400, "/tmp/parts-table.png");
    answer(&mut a, false);
    answer(&mut a, false);
    let (piles, coins) = (held(&a, "zones"), held(&a, "values"));
    assert_eq!(
        piles["ada/used-cards"],
        json!(["sun-1", "sun-2"]),
        "{piles}"
    );
    assert_eq!(coins["[\"ada\", \"resource-1\"]"], 6, "{coins}");

    a.click("play-try-seat-bo");
    for last in [false, false] {
        a.click("play-offer-put-a-card-in-line");
        answer(&mut a, last);
    }
    a.click("play-offer-move-line-on");
    let piles = held(&a, "zones");
    assert_eq!(
        piles["bo/line"],
        json!([{"id": "sun-4", "slot": 2}]),
        "{piles}"
    );
    assert_eq!(piles["bo/hand"], json!(["sun-3"]), "{piles}");
}

#[test]
fn a_blank_book_draws_with_bonus_cards_and_claims_a_set() {
    let mut a = asking();
    cards(&mut a, "deals", 2);
    a.click("play-deals-bonus");
    a.topic("groups");
    a.click("play-groups-add-run");
    a.click("play-groups-add-three");
    by_keyboard(&mut a.0, "play-groups-claim");
    open_action(&mut a, "claim-the-set");
    press_on(&mut a.0, "engine-step-0");
    let at = "w3-asking-claim-the-set/steps/0";
    a.number(&format!("{at}/size"), 2);
    a.click(&format!("{at}/groups-three"));
    a.click(&format!("{at}/groups-three"));
    a.shot(1280, 1400, "/tmp/parts-claim.png");
    let claim = action(&a, "claim-the-set")["steps"][0].clone();
    assert_eq!(claim["groups"], json!(["run", "three"]), "{claim}");
    assert_eq!(
        (&claim["size"], &claim["rank"]),
        (&json!(2), &json!("rank"))
    );
    open_action(&mut a, "draw-with-bonus-cards");
    press_on(&mut a.0, "engine-step-0");
    let at = "w3-asking-draw-with-bonus-cards/steps/0";
    choose(&mut a.0, &format!("{at}/more"), "moon");
    choose(&mut a.0, &format!("{at}/stop"), "sun");
    a.shot(1280, 1400, "/tmp/parts-pull.png");
    assert_eq!(
        action(&a, "draw-with-bonus-cards")["steps"][0],
        json!({"op": "pull", "as": "drawn", "from": "deck", "to": "discards", "count": {"lit": 1},
            "more": "moon", "stop": "sun", "empty": "reshuffle", "reshuffle_from": "discards"})
    );
    values(&mut a);
    a.tab("play");
    a.topic("deals");
    a.click("play-deals-deal");
    open_action(&mut a, "deal-to-everyone");
    press_on(&mut a.0, "engine-step-0");
    let at = "w3-asking-deal-to-everyone/steps/0";
    a.number(&format!("{at}/cards/first/number"), 2);
    choose(&mut a.0, &format!("{at}/to"), "laid-cards");
    choose(&mut a.0, &format!("{at}/seat"), "");

    start(&mut a);
    // Ada lays the run of suns. The moons could only match it, and that does not beat it.
    a.click("play-offer-deal-to-everyone");
    a.click("play-offer-draw-with-bonus-cards");
    let piles = held(&a, "zones");
    assert_eq!(
        piles["ada/laid-cards"],
        json!(["sun-1", "sun-2"]),
        "{piles}"
    );
    assert_eq!(piles["discards"], json!(["moon-1", "moon-2"]), "{piles}");
    a.click("play-offer-claim-the-set");
    let coins = held(&a, "values");
    assert_eq!(coins["[\"ada\", \"resource-1\"]"], 3, "{coins}");
}
