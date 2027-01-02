//! M12 part 3. A blank book gets a number that changes while its source is there,
//! and a permission with an exception, from the Changing values page.
use super::who_answers::{asking, by_keyboard, choose, press_on};
use super::*;

fn page() -> Author {
    let mut a = asking();
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("changes");
    a
}

/// The key of a rule's controls on this page.
fn rule(a: &Author, path: &str) -> String {
    let book = a.0.state.book.clone().unwrap();
    format!("w3-{book}-/{path}")
}

#[test]
fn a_blank_book_gives_a_number_changes_in_order() {
    let mut a = page();
    by_keyboard(&mut a.0, "play-derived-add");
    a.words("play-derived-0-label", "Might");
    let base = rule(&a, "derived/0/base");
    a.number(&format!("{base}/number"), 3);
    a.click("play-derived-0-shown");
    by_keyboard(&mut a.0, "play-derived-0-change");
    a.click("play-derived-0-change");
    a.words("play-modifiers-0-label", "Ring");
    a.words("play-modifiers-1-label", "Rage");
    let by = rule(&a, "modifiers/0/by");
    a.number(&format!("{by}/number"), 2);
    a.click("play-modifiers-1-do-multiply");
    let by = rule(&a, "modifiers/1/by");
    a.number(&format!("{by}/number"), 2);
    // Rage counts only while the player holds one of their number.
    a.click("play-modifiers-1-when");
    let when = rule(&a, "modifiers/1/when");
    choose(&mut a.0, &format!("{when}/form"), "gte");
    a.shot(1280, 1800, "/tmp/changes-page.png");
    let doc = a.doc();
    assert_eq!(
        doc["derived"],
        json!([{"id": "value", "label": "Might", "base": {"lit": 3}, "shown": true}])
    );
    assert_eq!(doc["modifiers"][0]["by"], json!({"lit": 2}));
    assert_eq!(doc["modifiers"][1]["when"]["calc"], "gte");
    a.click("play-modifiers-1-up");
    assert_eq!(a.doc()["modifiers"][0]["label"], "Rage");

    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    // What a value rests on goes with it.
    a.click("play-derived-0-remove");
    assert!(a.doc().get("derived").is_none());
    assert!(a.doc().get("modifiers").is_none());
}

#[test]
fn a_blank_book_says_which_exception_wins() {
    let mut a = page();
    a.click("play-derived-add");
    a.click("play-derived-0-type-boolean");
    a.click("play-derived-0-change");
    a.click("play-derived-0-change");
    assert!(!a.shows("play-derived-0-wins-forbid"));
    a.click("play-modifiers-1-do-forbid");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert!(
        saved["compiled"]
            .to_string()
            .contains("choose which one wins"),
        "{}",
        saved["compiled"]
    );
    by_keyboard(&mut a.0, "play-derived-0-wins-allow");
    a.click("play-modifiers-silence");
    a.click("play-modifiers-2-of-change");
    a.shot(1280, 1600, "/tmp/changes-exceptions.png");
    let doc = a.doc();
    assert_eq!(doc["derived"][0]["wins"], "allow");
    assert_eq!(doc["modifiers"][2]["of"], json!(["change"]));
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    // A silenced change that goes is no longer named by what silenced it.
    a.click("play-modifiers-0-remove");
    assert_eq!(a.doc()["modifiers"][1]["of"], json!([]));
    press_on(&mut a.0, "play-derived-0-type-number");
    let doc = a.doc();
    assert_eq!(doc["modifiers"][0]["do"], "add");
    assert!(doc["derived"][0]["type"].is_null(), "{doc}");
}
