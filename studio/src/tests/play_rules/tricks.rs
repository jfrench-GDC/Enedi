//! M13. A blank book gets its cards, its trick and a point for the winner from
//! Studio, by pointer and by keyboard, and three seats play it.
use super::who_answers::{by_keyboard, choose, press_on};
use super::*;

pub(super) fn values(a: &mut Author) {
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
}

pub(super) fn open_action(a: &mut Author, id: &str) {
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.state.open_named_procedure(id);
    a.0.state.inspector.set_open(true);
    a.0.invalidate();
    settle(&mut a.0);
    press_on(&mut a.0, "engine-tab-steps");
}

#[test]
fn a_blank_book_makes_its_cards_and_plays_a_trick() {
    let mut a = super::who_answers::asking();
    // The first action deals a card to whoever takes it.
    values(&mut a);
    a.tab("play");
    a.topic("tricks");
    assert!(
        !a.shows("play-tricks-add"),
        "there are no cards to play yet"
    );
    a.words("play-tricks-suits", "Sun, Moon");
    a.number("play-tricks-high", 5);
    by_keyboard(&mut a.0, "play-tricks-make");
    assert_eq!(a.doc()["cards"].as_array().map(Vec::len), Some(10));
    assert_eq!(
        a.doc()["cards"][6],
        json!({"id": "moon-2", "label": "Moon 2", "icons": {"moon": 1, "rank": 2}})
    );
    by_keyboard(&mut a.0, "play-tricks-add");
    // Another trick gets a table of its own, and takes its action with it again.
    // That table is none of the author's own piles, since a trick clears it.
    a.tab("piles");
    a.click("value-create-pile");
    a.tab("play");
    a.topic("tricks");
    let actions = a.doc()["procedures"].clone();
    a.click("play-tricks-add");
    let two = a.doc()["tricks"].clone();
    assert_eq!(two[1]["table"], "on-the-table-2", "{two}");
    a.click("play-tricks-1-remove");
    let piles = a.doc()["zones"].clone();
    a.click("play-tricks-add");
    a.click("play-tricks-1-remove");
    assert_eq!(a.doc()["zones"], piles, "the free table is used again");
    assert_eq!(a.doc()["procedures"], actions);
    a.click("play-tricks-0-trump-suit/moon");
    a.shot(1280, 1400, "/tmp/tricks-page.png");
    let trick = a.doc()["tricks"][0].clone();
    assert_eq!(trick["table"], "on-the-table", "{trick}");
    assert_eq!(trick["suits"], json!(["moon", "sun"]), "{trick}");
    assert_eq!(trick["rank"], "rank");
    assert_eq!(trick["trump"], "moon");
    a.topic("turns");
    assert!(!a.shows("play-tricks-0-turn-first"));
    a.click("play-turns-add");
    a.topic("tricks");
    a.click("play-tricks-0-turn-first");
    let space = rune::Key::Text(" ".into());
    super::who_answers::reach_and(&mut a.0, "play-tricks-0-turn-done", space);
    assert_eq!(
        a.doc()["procedures"][1]["steps"][3],
        json!({"op": "turn", "do": "done"})
    );
    a.click("play-tricks-0-turn-done");
    let plays = a.doc()["procedures"][1]["steps"].clone();
    let first = json!({"op": "turn", "do": "first", "target": {"asked": "winner"}});
    assert_eq!(plays[2], first, "{plays}");
    assert_eq!(
        plays[3],
        Value::Null,
        "the second press took it out: {plays}"
    );

    let at = "w3-asking-action-1";
    open_action(&mut a, "action-1");
    let first = a.doc()["procedures"][0]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    choose(&mut a.0, &format!("{at}/add-step"), "draw");
    press_on(&mut a.0, &format!("engine-step-{first}"));
    a.shot(1280, 1400, "/tmp/tricks-deal.png");

    // The winner of the trick gains a coin.
    let play = a.doc()["procedures"][1]["id"].as_str().unwrap().to_owned();
    open_action(&mut a, &play);
    let at = format!("w3-asking-{play}");
    choose(&mut a.0, &format!("{at}/add-step"), "adjust");
    press_on(&mut a.0, "engine-step-3");
    choose(&mut a.0, &format!("{at}/steps/3/target"), "asked/winner/");
    a.number(&format!("{at}/steps/3/amount/number"), 1);
    a.shot(1280, 1400, "/tmp/tricks-step.png");
    let doc = a.doc();
    let steps = &doc["procedures"][1]["steps"];
    assert_eq!(steps[1]["op"], "trick", "{steps}");
    assert_eq!(steps[3]["target"], json!({"asked": "winner"}), "{steps}");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    values(&mut a);
    a.tab("play");
    a.topic("try");
    a.click("play-try-start");
    for seat in ["ada", "bo", "cy"] {
        a.click(&format!("play-try-seat-{seat}"));
        a.click("play-offer-action-1");
        assert!(!told(&a).contains("Refused"), "{seat}: {}", told(&a));
        a.click("play-offer-end-turn");
    }
    for (seat, lies) in [("ada", 1), ("bo", 2), ("cy", 0)] {
        a.click(&format!("play-try-seat-{seat}"));
        a.click(&format!("play-offer-{play}"));
        if seat == "cy" {
            a.shot(1280, 1400, "/tmp/tricks-table.png");
        }
        let open = offers(&mut a);
        let card = open.iter().find(|key| key.contains("answer-"));
        a.click(card.unwrap_or_else(|| panic!("{seat}: {} / {open:?}", told(&a))));
        assert!(!told(&a).contains("Refused"), "{seat}: {}", told(&a));
        let table = held(&a, "zones");
        assert_eq!(table["on-the-table"].as_array().map(Vec::len), Some(lies));
        a.click("play-offer-end-turn");
    }
    a.shot(1280, 1400, "/tmp/tricks-won.png");
    // The cards came in order, so the last of them was the highest sun.
    let (piles, coins) = (held(&a, "zones"), held(&a, "values"));
    assert_eq!(
        piles["cy/tricks-won"],
        json!(["sun-1", "sun-2", "sun-3"]),
        "{piles}"
    );
    assert_eq!(coins["[\"cy\", \"resource-1\"]"], 3, "{coins}");
    // The winner leads the next trick.
    let lead = held(&a, "seating")["turn"]["lead"][0].clone();
    assert_eq!(lead, "cy");
}

/// What the open table keeps under this name.
pub(super) fn held(a: &Author, key: &str) -> Value {
    let mut tables = a.0.state.drafts.values().filter_map(|edit| {
        let kept: Value = serde_json::from_str(&edit.text).ok()?;
        kept["desk"]
            .is_object()
            .then(|| kept["desk"]["state"][key].clone())
    });
    tables.next().unwrap_or_default()
}
