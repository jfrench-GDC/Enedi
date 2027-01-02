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

#[test]
fn a_phase_goes_by_a_number_until_all_have_passed() {
    let mut a = super::who_answers::asking();
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("turns");
    a.click("play-turns-add");
    a.click("play-turns-phases-0-order-rotate");
    assert_eq!(a.doc()["turns"]["phases"][0]["order"], "rotate");
    by_keyboard(&mut a, "play-turns-phases-0-order-low");
    a.click("play-turns-phases-0-until-in_a_row");
    a.click("play-turns-phases-0-until-passed");
    a.shot(1280, 1000, "/tmp/whose-turn-order.png");
    let phase = a.doc()["turns"]["phases"][0].clone();
    assert_eq!(
        phase["order"],
        json!({"by": {"ref": "resource.resource-1"}, "low": true})
    );
    assert_eq!(phase["until"], "passed");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    a.topic("try");
    a.click("play-try-start");
    for seat in ["ada", "bo", "cy"] {
        a.click(&format!("play-try-seat-{seat}"));
        a.click("play-offer-pass-turn");
        assert!(!told(&a).contains("Refused"), "{seat}: {}", told(&a));
    }
    // Everyone at once has no order, so choosing it takes both settings out.
    a.topic("turns");
    a.click("play-turns-phases-0-who-everyone");
    let phase = a.doc()["turns"]["phases"][0].clone();
    assert!(
        phase["order"].is_null() && phase["until"].is_null(),
        "{phase}"
    );
}

#[test]
fn a_blank_book_gives_a_turn_and_takes_one_away() {
    let mut a = super::who_answers::asking();
    let at = "w3-asking-action-1";
    let steps = |a: &Author| a.doc()["procedures"][0]["steps"].clone();
    let first = steps(&a).as_array().map_or(0, Vec::len);
    let choose = |a: &mut Author, key: String, id: &str| {
        for key in [key.clone(), format!("{key}/{id}")] {
            super::super::click(&mut a.0, &key);
            settle(&mut a.0);
        }
    };
    choose(&mut a, format!("{at}/add-step"), "turn");
    super::super::click(&mut a.0, &format!("engine-step-{first}"));
    settle(&mut a.0);
    let step = format!("{at}/steps/{first}");
    by_keyboard(&mut a, &format!("{step}/do"));
    by_keyboard(&mut a, &format!("{step}/do/skip"));
    choose(&mut a, format!("{step}/target"), "other");
    a.shot(1280, 1000, "/tmp/whose-turn-step.png");
    assert_eq!(
        steps(&a)[first],
        json!({"op": "turn", "do": "skip", "target": "other"})
    );
    // Without phases there is no turn to change, and the check says so.
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert!(
        saved.to_string().contains("Setup and turns page"),
        "{saved}"
    );
    choose(&mut a, format!("{step}/do"), "end_round");
    assert_eq!(steps(&a)[first], json!({"op": "turn", "do": "end_round"}));

    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("turns");
    a.click("play-turns-add");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
    a.click("play-offer-action-1");
    a.click("play-offer-end-turn");
    assert!(blocked(&mut a, "bo"), "{}", told(&a));
    assert!(told(&a).contains("It is Ada's turn"), "{}", told(&a));
}

#[test]
fn a_blank_book_limits_a_kind_of_action_and_makes_one_a_must() {
    let mut a = super::who_answers::asking();
    for key in ["add-step", "add-step/adjust"] {
        super::super::click(&mut a.0, &format!("w3-asking-action-1/{key}"));
        settle(&mut a.0);
    }
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("turns");
    a.click("play-turns-add");
    by_keyboard(&mut a, "play-turns-kinds-add");
    a.words("play-turns-kinds-0-label", "Main");
    by_keyboard(&mut a, "play-turns-kinds-0-actions-action-1");
    a.click("play-turns-kinds-0-per-round");
    a.click("play-turns-kinds-0-per-turn");
    a.click("play-turns-kinds-0-must");
    a.shot(1280, 1400, "/tmp/whose-turn-kinds.png");
    assert_eq!(
        a.doc()["turns"]["kinds"],
        json!([{"id": "kind", "label": "Main", "limit": 1, "actions": ["action-1"], "must": true}])
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    a.topic("try");
    a.click("play-try-start");
    assert!(blocked(&mut a, "ada"), "{}", told(&a));
    assert!(told(&a).contains("Take a Main first"), "{}", told(&a));
    a.click("play-offer-action-1");
    a.click("play-offer-action-1");
    assert!(told(&a).contains("No Main left this turn"), "{}", told(&a));
    assert!(!blocked(&mut a, "ada"), "{}", told(&a));
    a.topic("turns");
    a.click("play-turns-kinds-0-remove");
    assert!(a.doc()["turns"]["kinds"].is_null());
}

#[test]
fn a_game_says_who_can_play_and_each_deal_who_it_is_for() {
    let mut a = super::who_answers::asking();
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("turns");
    a.number("play-setup-min", 4);
    by_keyboard(&mut a, "play-setup-first-random");
    by_keyboard(&mut a, "play-setup-variants-add");
    a.words("play-setup-variants-0-label", "Quick game");
    a.shot(1280, 1200, "/tmp/setup-page.png");
    assert_eq!(
        a.doc()["setup"],
        json!({"players": {"min": 4}, "first": "random",
            "variants": [{"id": "variant", "label": "Quick game"}]})
    );
    // Three characters sit at this table, so it does not open.
    a.topic("try");
    a.click("play-try-variant-variant");
    a.click("play-try-start");
    let words = told(&a);
    assert!(
        words.contains("This game is for 4 to 20 players"),
        "{words}"
    );
    a.topic("turns");
    a.number("play-setup-min", 2);
    a.topic("try");
    a.click("play-try-start");
    assert!(!told(&a).contains("This game is for"));
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    // What nobody set is not kept.
    a.topic("turns");
    a.click("play-setup-variants-0-remove");
    a.click("play-setup-first-seat");
    a.words("play-setup-min", "");
    assert!(a.doc().get("setup").is_none(), "{}", a.doc()["setup"]);
}
