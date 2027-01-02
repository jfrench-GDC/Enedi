//! M11 part A. A blank book gets its phases from the Turns page, by pointer and
//! by keyboard, and the table keeps to them.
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

fn blocked(a: &mut Author, seat: &str) -> bool {
    a.click(&format!("play-try-seat-{seat}"));
    a.click("play-offer-end-turn");
    told(a).contains("Refused")
}

#[test]
fn a_blank_book_gives_each_player_a_turn() {
    let mut a = super::who_answers::asking();
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("turns");
    by_keyboard(&mut a, "play-turns-add");
    a.click("play-turns-add");
    a.words("play-turns-phases-0-label", "Trade");
    a.words("play-turns-phases-1-label", "Rest");
    by_keyboard(&mut a, "play-turns-phases-1-who-everyone");
    a.click("play-turns-phases-0-actions-action-1");
    a.shot(1280, 1200, "/tmp/whose-turn-page.png");
    assert_eq!(
        a.doc()["turns"]["phases"],
        json!([{"id": "phase", "label": "Trade", "who": "each", "actions": ["action-1"]},
            {"id": "phase-2", "label": "Rest", "who": "everyone"}])
    );
    assert!(a.doc()["journeys"].is_null(), "turns need no journey");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    a.topic("try");
    a.click("play-try-start");
    assert!(blocked(&mut a, "bo"), "{}", told(&a));
    assert!(told(&a).contains("It is Ada's turn"), "{}", told(&a));
    for seat in ["ada", "bo", "cy", "bo"] {
        assert!(!blocked(&mut a, seat), "{seat}: {}", told(&a));
    }
    assert!(blocked(&mut a, "bo"), "{}", told(&a));
    a.shot(1280, 1000, "/tmp/whose-turn-table.png");

    // Phases move and go, and the last one takes the round with it.
    a.topic("turns");
    a.click("play-turns-phases-1-up");
    assert_eq!(a.doc()["turns"]["phases"][0]["label"], "Rest");
    a.click("play-turns-phases-0-remove");
    a.click("play-turns-phases-0-remove");
    assert!(a.doc().get("turns").is_none());
}
