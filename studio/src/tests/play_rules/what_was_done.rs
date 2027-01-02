//! M12 part 6. A blank book gets a spinner, a rule that counts what was done, and
//! a bag that says what happens when it is empty.
use super::what_is_picked::{add, number, steps_of};
use super::who_answers::{AT, asking, by_keyboard, choose, press_on, reach_and, reopen_and_play};
use super::*;

#[test]
fn a_blank_book_makes_a_spinner_and_asks_what_came_up() {
    let mut a = asking();
    let (first, spin) = add(&mut a, "spin");
    by_keyboard(&mut a.0, &format!("{spin}/parts"));
    a.words(&format!("{spin}/parts/2/label"), "Jackpot");
    number(&mut a, &format!("{spin}/parts/2/width/number"), "3");
    press_on(&mut a.0, &format!("{spin}/parts/2/worth"));
    number(&mut a, &format!("{spin}/parts/2/worth/number"), "9");
    press_on(&mut a.0, &format!("{spin}/parts/0/remove"));
    a.shot(1280, 1500, "/tmp/spin-step.png");
    let (second, branch) = add(&mut a, "branch");
    let name = steps_of(&a.0)[first]["as"].as_str().unwrap().to_owned();
    choose(&mut a.0, &format!("{branch}/when/form"), "graded");
    choose(
        &mut a.0,
        &format!("{branch}/when/graded"),
        &format!("{name}/part-3"),
    );
    let saved = steps_of(&a.0);
    let parts = &saved[first]["parts"];
    assert_eq!(parts.as_array().map(Vec::len), Some(2), "{saved}");
    assert_eq!(
        parts[1],
        json!({"id": "part-3", "label": "Jackpot", "width": {"lit": 3}, "worth": {"lit": 9}})
    );
    assert_eq!(
        saved[second]["when"],
        json!({"graded": name, "is": "part-3"})
    );
    reopen_and_play(&mut a, |a| {
        assert!(!told(a).contains("Refused"), "{}", told(a));
        a.shot(1280, 1000, "/tmp/spin-table.png");
    });
}

#[test]
fn a_blank_book_counts_what_was_done_this_turn() {
    let mut a = asking();
    let (at, branch) = add(&mut a, "branch");
    let rt = &mut a.0;
    choose(rt, &format!("{branch}/when/form"), "gte");
    let count = format!("{branch}/when/of/0");
    choose(rt, &format!("{count}/form"), "done");
    choose(rt, &format!("{count}/since"), "turn");
    choose(rt, &format!("{count}/by"), "anyone");
    let space = rune::Key::Text(" ".into());
    reach_and(rt, &format!("{count}/distinct"), space);
    let node = |rt: &Runtime<Studio>| steps_of(rt)[at]["when"]["of"][0].clone();
    assert_eq!(
        node(rt),
        json!({"done": "any", "since": "turn", "by": "anyone", "distinct": true})
    );
    choose(rt, &format!("{count}/done"), "some");
    press_on(rt, &format!("{count}/distinct"));
    a.shot(1280, 1500, "/tmp/count-step.png");
    let action = a.doc()["procedures"][0]["id"].clone();
    assert_eq!(
        node(&a.0),
        json!({"done": [action], "since": "turn", "by": "anyone"})
    );
    reopen_and_play(&mut a, |a| {
        assert!(!told(a).contains("Refused"), "{}", told(a));
    });
}

#[test]
fn a_blank_book_says_what_an_empty_bag_does() {
    let mut a = asking();
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("piles");
    for name in ["Bag", "Used"] {
        a.words("@engine.piles.add-zone", name);
        a.click("@engine.piles.add-zone-add");
        a.click(&format!("definition-zones-{}", name.to_lowercase()));
        a.click("pile-owner-shared");
    }
    a.0.state.show_design(model::DesignTool::Engine);
    a.0.state.inspector.set_open(true);
    a.0.invalidate();
    settle(&mut a.0);
    press_on(&mut a.0, "procedure-action-1");
    press_on(&mut a.0, "engine-tab-steps");
    let (at, draw) = add(&mut a, "token_draw");
    let rt = &mut a.0;
    choose(rt, &format!("{draw}/from"), "bag");
    press_on(rt, &format!("{draw}/keep_in"));
    choose(rt, &format!("{draw}/empty"), "refill");
    choose(rt, &format!("{draw}/refill"), "used");
    a.shot(1280, 1500, "/tmp/bag-step.png");
    let saved = steps_of(&a.0)[at].clone();
    assert_eq!(saved["keep_in"], true);
    assert_eq!(
        (&saved["empty"], &saved["refill"]),
        (&json!("refill"), &json!("used"))
    );
    choose(&mut a.0, &format!("{draw}/empty"), "refuse");
    reopen_and_play(&mut a, |a| {
        assert!(told(a).contains("nothing left to draw"), "{}", told(a));
    });
}

/// A fee that is asked for only after the goods are chosen.
#[test]
fn a_blank_book_offers_only_what_can_be_finished() {
    let mut a = asking();
    press_on(&mut a.0, "engine-tab-authority");
    let whole = format!("{AT}/whole");
    choose(&mut a.0, &whole, "best");
    by_keyboard(&mut a.0, &format!("{AT}/whole-add"));
    choose(&mut a.0, &format!("{AT}/whole/most/0/form"), "ref");
    a.shot(1280, 1500, "/tmp/whole-page.png");
    let rule = |a: &Author| a.doc()["procedures"][0]["whole"].clone();
    let most = rule(&a)["most"].clone();
    assert_eq!(most.as_array().map(Vec::len), Some(2), "{most}");
    assert!(most[0]["ref"].is_string(), "{most}");
    press_on(&mut a.0, &format!("{AT}/whole/most/1/remove"));
    assert_eq!(rule(&a)["most"].as_array().map(Vec::len), Some(1));
    choose(&mut a.0, &whole, "any");
    assert_eq!(rule(&a), true);
    press_on(&mut a.0, "engine-tab-steps");
    // Everyone holds two coins. This asks something first, and then takes three.
    add(&mut a, "choice");
    let (_, pay) = add(&mut a, "pay");
    number(&mut a, &format!("{pay}/ways/0/costs/0/amount/number"), "3");
    super::who_answers::reopen_at_the_table(&mut a);
    a.shot(1280, 1000, "/tmp/whole-table.png");
    a.click("play-offer-action-1");
    assert!(told(&a).contains("no way to finish"), "{}", told(&a));
}

#[test]
fn a_blank_book_lets_the_player_pick_dice_to_throw_again() {
    let mut a = asking();
    let (_, roll) = add(&mut a, "roll");
    number(&mut a, &format!("{roll}/count/number"), "5");
    let (first, pick) = add(&mut a, "select");
    let hand = steps_of(&a.0)[first - 1]["as"].as_str().unwrap().to_owned();
    press_on(&mut a.0, &format!("{pick}/from-roll.{hand}"));
    let (second, again) = add(&mut a, "reroll");
    let chosen = steps_of(&a.0)[first]["as"].clone();
    choose(
        &mut a.0,
        &format!("{again}/picked"),
        chosen.as_str().unwrap(),
    );
    a.shot(1280, 1500, "/tmp/again-step.png");
    let saved = steps_of(&a.0)[second].clone();
    assert_eq!(
        (&saved["roll"], &saved["picked"]),
        (&json!(hand), &chosen),
        "{saved}"
    );
    reopen_and_play(&mut a, |a| {
        assert!(!told(a).contains("Refused"), "{}", told(a));
        a.shot(1280, 1000, "/tmp/again-table.png");
    });
}
