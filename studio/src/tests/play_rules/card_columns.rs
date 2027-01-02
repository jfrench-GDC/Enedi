//! M13. A blank book lays out columns from Studio's own page, changes how they work,
//! and a player moves cards between them.
use super::tricks::{held, open_action, values};
use super::who_answers::{asking, by_keyboard, choose, press_on};
use super::*;

fn pile(a: &Author, id: &str) -> Value {
    held(a, "zones")[id].clone()
}

#[test]
fn a_blank_book_lays_out_columns_and_moves_a_card() {
    let mut a = asking();
    values(&mut a);
    a.tab("play");
    a.topic("columns");
    assert!(!a.shows("play-columns-add"), "there are no cards yet");
    a.words("play-tricks-suits", "Sun, Moon");
    a.number("play-tricks-high", 4);
    a.click("play-tricks-make");
    a.number("play-columns-count", 3);
    by_keyboard(&mut a.0, "play-columns-add");
    let doc = a.doc();
    assert_eq!(
        doc["columns"][0]["piles"],
        json!(["column-1", "column-2", "column-3"])
    );
    assert_eq!(doc["columns"][1]["piles"].as_array().map(Vec::len), Some(2));
    a.click("play-columns-0-first-set");
    a.number("play-columns-0-first", 4);
    assert_eq!(a.doc()["columns"][0]["first"], 4);
    a.shot(1280, 2600, "/tmp/columns-page.png");
    // Another kind of pile, where one card can wait.
    a.click("play-columns-kind");
    assert_eq!(a.doc()["columns"][3]["most"], 1);
    a.click("play-columns-3-remove");

    // The same step can be built by hand in an action of the author's own.
    open_action(&mut a, "action-1");
    let at = "w3-asking-action-1";
    let first = a.doc()["procedures"][0]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    for (n, gives) in ["card", "entity"].into_iter().enumerate() {
        let n = first + n;
        choose(&mut a.0, &format!("{at}/add-step"), "choice");
        press_on(&mut a.0, &format!("engine-step-{n}"));
        choose(&mut a.0, &format!("{at}/steps/{n}/gives"), gives);
        let asked = a.doc()["procedures"][0]["steps"][first]["as"].clone();
        let pick = match gives {
            "card" => "lift.any",
            _ => asked.as_str().unwrap(),
        };
        choose(&mut a.0, &format!("{at}/steps/{n}/options/0/each"), pick);
    }
    let n = first + 2;
    choose(&mut a.0, &format!("{at}/add-step"), "shift");
    press_on(&mut a.0, &format!("engine-step-{n}"));
    let steps = a.doc()["procedures"][0]["steps"].clone();
    let name = |n: usize| steps[n]["as"].as_str().unwrap().to_owned();
    choose(&mut a.0, &format!("{at}/steps/{n}/card"), &name(first));
    choose(&mut a.0, &format!("{at}/steps/{n}/to"), &name(first + 1));
    a.shot(1280, 1400, "/tmp/columns-step.png");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    values(&mut a);
    a.tab("play");
    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
    // Sun 1, then Sun 2 and 3, then Sun 4, Moon 1 and 2.
    a.click("play-offer-lay-out-the-cards");
    assert_eq!(
        pile(&a, "column-3")[0],
        json!({"id": "sun-4", "down": true})
    );
    a.shot(1280, 1400, "/tmp/columns-table.png");
    a.click("play-offer-move-a-card");
    let shown = told(&a);
    assert!(!shown.contains("Sun 4"), "{shown}");
    // Sun 1 or Moon 2 can move, and Moon 2 only to the three.
    let open = offers(&mut a);
    assert_eq!(open[1], "play-offer-answer-try-1", "{open:?}");
    a.shot(1280, 1400, "/tmp/columns-move.png");
    a.click(&open[1]);
    let open = offers(&mut a);
    assert!(
        !open.contains(&"play-offer-answer-try-1".to_string()),
        "{open:?}"
    );
    a.click(&open[0]);
    assert_eq!(pile(&a, "column-2")[2], "moon-2", "{}", told(&a));
    assert_eq!(pile(&a, "column-3")[1], "moon-1", "it turned up");
    a.click("play-offer-turn-up-a-card");
    assert_eq!(pile(&a, "turned-up"), json!(["moon-3"]));
}
