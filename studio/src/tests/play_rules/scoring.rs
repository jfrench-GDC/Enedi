//! M19. A blank book gets its score and its ending from the Scoring page, by
//! pointer and by keyboard, and the table plays to them.
use super::*;

/// Reach a control with the Tab key alone, and press it.
fn by_keyboard(a: &mut Author, key: &str) {
    for _ in 0..400 {
        if a.0.presented_focus_key() == Some(key) {
            press(&mut a.0, rune::Key::Enter);
            settle(&mut a.0);
            return;
        }
        press(&mut a.0, rune::Key::Tab);
    }
    panic!("the keyboard could not reach {key}");
}

/// A book where one action earns a coin, open on its play rules.
pub(super) fn earning() -> Author {
    let mut a = super::who_answers::asking();
    let at = "w3-asking-action-1/add-step";
    for key in [at.to_string(), format!("{at}/adjust")] {
        super::super::click(&mut a.0, &key);
        settle(&mut a.0);
    }
    super::super::click(&mut a.0, "engine-step-1");
    settle(&mut a.0);
    a.number("w3-asking-action-1/steps/1/amount/number", 1);
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("turns");
    a.click("play-turns-add");
    a.topic("scoring");
    a
}

fn scoring(a: &Author) -> Value {
    a.doc()["scoring"].clone()
}

#[test]
fn a_blank_book_scores_breaks_a_tie_and_ends() {
    let mut a = earning();
    a.shot(1280, 1000, "/tmp/scoring-empty.png");
    by_keyboard(&mut a, "play-scoring-lines-add");
    a.words("play-scoring-lines-0-label", "Purse");
    a.number("play-scoring-lines-0-worth", 2);
    a.click("play-scoring-lines-add");
    a.words("play-scoring-lines-1-label", "Richest");
    by_keyboard(&mut a, "play-scoring-lines-1-pays-most");
    a.number("play-scoring-lines-1-most-0", 5);
    a.click("play-scoring-lines-1-level-none");
    a.click("play-scoring-lines-1-shown-end");
    a.click("play-scoring-ties-add");
    a.click("play-scoring-ties-0-low");
    a.click("play-scoring-endings-add");
    a.words("play-scoring-endings-0-label", "Payday");
    a.click("play-scoring-endings-0-needs-add");
    a.number("play-scoring-endings-0-needs-0-than", 3);
    a.number("play-scoring-endings-0-round", 1);
    by_keyboard(&mut a, "play-scoring-endings-0-last-again");
    a.click("play-scoring-endings-0-last-round");
    a.shot(1280, 2600, "/tmp/scoring-page.png");
    a.shot(760, 1400, "/tmp/scoring-narrow.png");

    let coin = json!({"ref": "resource.resource-1"});
    assert_eq!(
        scoring(&a),
        json!({
            "lines": [
                {"id": "score", "label": "Purse", "count": coin, "worth": 2},
                {"id": "score-2", "label": "Richest", "count": coin, "most": [5],
                    "level": "none", "shown": "end"}],
            "ties": [{"label": "coin", "count": coin, "low": true}],
            "endings": [{"id": "ending", "label": "Payday", "round": 1, "gives": "score",
                "last": "round", "needs": [{"count": coin, "is": "at_least", "than": 3}]}],
        })
    );
    assert!(a.doc()["journeys"].is_null(), "a score needs no journey");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    a.topic("try");
    a.click("play-try-start");
    for (seat, earns) in [("ada", false), ("bo", true), ("cy", false)] {
        a.click(&format!("play-try-seat-{seat}"));
        if earns {
            a.click("play-offer-action-1");
        }
        a.click("play-offer-end-turn");
        assert!(!told(&a).contains("Refused"), "{seat}: {}", told(&a));
    }
    a.shot(1280, 1000, "/tmp/scoring-table.png");
    a.click("play-offer-end-turn");
    assert!(told(&a).contains("Refused"), "{}", told(&a));
}

#[test]
fn a_score_that_cannot_be_played_says_what_to_mend() {
    let mut a = earning();
    a.click("play-scoring-endings-add");
    assert_eq!(scoring(&a)["endings"][0]["gives"], "those");
    assert!(a.0.find("play-scoring-endings-0-gives-score").is_none());
    // An ending with no time and no needs never comes.
    a.words("play-scoring-endings-0-round", "");
    press(&mut a.0, rune::Key::Enter);
    settle(&mut a.0);
    assert!(a.0.find("play-scoring-problem-0").is_some());
    a.shot(1280, 1000, "/tmp/scoring-problem.png");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert!(saved.to_string().contains("say when the game ends"));
    a.click("play-scoring-endings-0-remove");
    assert!(a.doc().get("scoring").is_none());
    assert!(a.0.find("play-scoring-problem-0").is_none());
}

/// A table as the rules send it, halfway through and at the end.
fn seated(over: bool) -> Runtime<Studio> {
    let row = |name: &str, total: i64, place: i64| {
        json!({"id": name.to_lowercase(), "name": name, "total": total,
            "place": place, "won": place == 1, "parts": [
                {"label": "Grain", "points": total - 1},
                {"label": "The pact", "points": 1, "hidden": !over && name == "Ada"}]})
    };
    let says = match over {
        true => "The barn is full. Ada wins with 7, level on points and ahead on tools.",
        false => "The barn is full. The game ends with this round.",
    };
    let state = json!({
        "scenario": "Harvest", "ruleset": "harvest", "seat": "ada",
        "status": if over { "ended" } else { "active" },
        "location": {"name": "The Barn", "description": "Dry straw.", "exits": []},
        "pc": {"name": "Ada"}, "party": [{"id": "ada"}, {"id": "bo"}],
        "authored": {"actions": [{"id": "reap", "label": "Reap", "blocked": ""}],
            "resources": [], "tracks": [],
            "score": {"over": over, "scored": true, "says": says,
                "rows": [row("Ada", 7, 1), row("Bo", 7, 2)]}},
        "transcript": []
    });
    super::super::playing(&state.to_string(), (1440.0, 900.0), 1.0)
}

#[test]
fn players_see_the_score_while_they_play_and_when_it_is_over() {
    for (over, path) in [
        (false, "/tmp/score-open.png"),
        (true, "/tmp/score-over.png"),
    ] {
        let mut rt = seated(over);
        assert!(rt.find("score-sheet").is_some(), "over: {over}");
        assert!(rt.find("score-says").is_some(), "over: {over}");
        paint_studio(&mut rt, 1440, 900, path);
    }
}
