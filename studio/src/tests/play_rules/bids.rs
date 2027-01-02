//! M14 part B. A blank book gets an auction and a vote from the steps page, and
//! its table plays both.
use super::sealed::{give_number, mine, number, press_ending};
use super::who_answers::{
    AT, asking, by_keyboard, choose, press_on, reach_and, reopen_and_play, steps,
};
use super::*;

/// Back to the short window the step panel is pressed in.
fn small(a: &mut Author) {
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.invalidate();
    settle(&mut a.0);
}

#[test]
fn a_blank_book_auctions_something_and_the_winner_pays() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let lot = format!("{AT}/steps/{at}");
    let pays = format!("{AT}/steps/{}", at + 1);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "auction");
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{lot}/style"), "sealed");
    choose(rt, &format!("{lot}/price"), "second");
    choose(rt, &format!("{lot}/tie"), "nobody");
    choose(rt, &format!("{lot}/style"), "rising");
    by_keyboard(rt, &format!("{lot}/raise/add"));
    number(rt, &format!("{lot}/raise/number"), "2");
    reach_and(rt, &format!("{lot}/back"), rune::Key::Text(" ".into()));
    a.shot(1280, 1400, "/tmp/auction-step.png");
    small(&mut a);
    // The winner is somebody a later step can change.
    let name = steps(&a)[at]["as"].as_str().unwrap().to_owned();
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "adjust");
    press_on(rt, &format!("engine-step-{}", at + 1));
    choose(rt, &format!("{pays}/target"), &format!("asked/{name}/won"));
    let saved = steps(&a);
    let step = &saved[at];
    assert_eq!(step["raise"]["lit"], 2, "{step}");
    assert_eq!(step["back"], true, "{step}");
    for gone in ["tie", "price"] {
        assert!(step[gone].is_null(), "{step}");
    }
    assert!(step["resource"].is_string(), "{step}");
    assert_eq!(
        saved[at + 1]["target"],
        json!({"asked": name, "gave": "won"})
    );
    reopen_and_play(&mut a, |a| {
        // Each of them has two coins, so a bid of one cannot be raised by two.
        give_number(a, "ada", "3");
        assert!(told(a).contains("Refused"), "{}", told(a));
        give_number(a, "ada", "1");
        a.shot(1280, 1000, "/tmp/auction-table.png");
        for seat in ["bo", "cy"] {
            press_ending(a, seat, "-pass");
        }
        assert!(mine(a, "ada").is_empty());
    });
}

#[test]
fn a_blank_book_holds_a_secret_vote_and_shows_the_totals() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let ask = format!("{AT}/steps/{at}");
    let count = format!("{AT}/steps/{}", at + 1);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "choice");
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{ask}/participant"), "everyone");
    press_on(rt, &format!("{ask}/sealed"));
    choose(rt, &format!("{ask}/sealed/keep"), "keep");
    choose(rt, &format!("{AT}/add-step"), "tally");
    press_on(rt, &format!("engine-step-{}", at + 1));
    choose(rt, &format!("{count}/needs"), "half");
    choose(rt, &format!("{count}/tie"), "self");
    press_on(rt, &format!("{count}/at_least/add"));
    number(rt, &format!("{count}/at_least/number"), "3");
    a.shot(1280, 1400, "/tmp/vote-step.png");
    let saved = steps(&a);
    let step = &saved[at + 1];
    assert_eq!(step["asked"], saved[at]["as"], "{saved}");
    assert_eq!(
        (&step["needs"], &step["tie"]),
        (&json!("half"), &json!("self"))
    );
    assert_eq!(step["at_least"]["lit"], 3, "{step}");
    reopen_and_play(&mut a, |a| {
        for (seat, end) in [("bo", "-0"), ("cy", "-1"), ("ada", "-0")] {
            press_ending(a, seat, end);
        }
        let heard = told(a);
        assert!(heard.contains("Accept: 2. Refuse: 1."), "{heard}");
        assert!(!heard.contains("Bo"), "{heard}");
    });
}
