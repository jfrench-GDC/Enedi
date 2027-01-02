//! M19. A blank book is played in hands that make a match, from the Scoring page.
use super::scoring::earning;
use super::who_answers::{by_keyboard, reach_and};
use super::*;

fn lines(a: &Author) -> String {
    crate::procedure_ui::journeys_page::tried_score(&a.0.state, "ada").join("\n")
}

#[test]
fn a_blank_book_is_played_in_hands_and_the_match_ends_early() {
    let mut a = earning();
    assert!(a.0.find("play-scoring-series-add").is_none());
    a.click("play-scoring-endings-add");
    a.click("play-scoring-endings-0-needs-add");
    a.number("play-scoring-endings-0-needs-0-than", 3);
    a.words("play-scoring-endings-0-round", "");
    press(&mut a.0, rune::Key::Enter);
    settle(&mut a.0);
    by_keyboard(&mut a.0, "play-scoring-series-add");
    a.words("play-scoring-series-0-label", "");
    a.words("play-scoring-series-0-label", "Bout");
    reach_and(
        &mut a.0,
        "play-scoring-series-0-early",
        rune::Key::Text(" ".into()),
    );
    by_keyboard(&mut a.0, "play-scoring-series-0-first-loser");
    a.click("play-scoring-series-0-first-plain");
    a.shot(1280, 2400, "/tmp/hands.png");
    a.shot(760, 2400, "/tmp/hands-narrow.png");
    assert_eq!(
        a.doc()["scoring"]["series"],
        json!([{"label": "Bout", "goal": 3, "by": "wins", "early": true}])
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    // Ada wins two bouts of three, and the third is never played.
    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
    a.click("play-offer-action-1");
    assert!(lines(&a).contains("Bout 2 of 3."), "{}", lines(&a));
    assert!(lines(&a).contains("Bout wins: Ada 1, Bo 0, Cy 0."));
    a.shot(1280, 1000, "/tmp/hands-table.png");
    for seat in ["bo", "cy"] {
        a.click(&format!("play-try-seat-{seat}"));
        a.click("play-offer-end-turn");
    }
    a.click("play-try-seat-ada");
    a.click("play-offer-action-1");
    assert!(lines(&a).contains("Ada wins with 2."), "{}", lines(&a));
}

#[test]
fn a_match_keeps_what_is_chosen_and_says_what_to_mend() {
    let mut a = earning();
    a.click("play-scoring-endings-add");
    a.click("play-scoring-series-add");
    a.click("play-scoring-series-add");
    let coin = text_of(&a.doc()["resources"][0]["id"]);
    let coins = format!("play-scoring-series-0-keeps-numbers-{coin}");
    a.click(&coins);
    a.click("play-scoring-series-0-over-last");
    assert!(a.0.find("play-scoring-problem-0").is_some());
    a.click("play-scoring-series-0-leaves-add");
    a.click("play-scoring-series-0-leaves-0-is-at_most");
    a.number("play-scoring-series-0-leaves-0-than", 0);
    assert!(a.0.find("play-scoring-problem-0").is_none());
    let level = &a.doc()["scoring"]["series"][0];
    assert_eq!(level["keeps"], json!({"numbers": [coin]}));
    assert_eq!(level["over"], "last");
    assert!(a.0.find("play-scoring-series-1-over-last").is_none());
    a.shot(1280, 3200, "/tmp/hands-series.png");
    a.click(&coins);
    assert!(a.doc()["scoring"]["series"][0]["keeps"].is_null());
    a.click("play-scoring-series-1-remove");
    a.click("play-scoring-series-0-remove");
    assert!(a.doc()["scoring"].get("series").is_none());
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap().to_string()
}
