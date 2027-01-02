//! M14 part B. A blank book gets a trade with a promise from the steps page, and
//! its table haggles, agrees and breaks it.
use super::sealed::{mine, number, press_ending};
use super::who_answers::{
    AT, asking, by_keyboard, choose, press_on, reach_and, reopen_and_play, steps,
};
use super::*;

/// Write a number on one line of an offer. The lines are counted from the first.
fn write(a: &mut Author, seat: &str, line: usize, number: &str) {
    let open = mine(a, seat);
    let end = format!("-{line}-write");
    let key = open.iter().find(|key| key.ends_with(&end));
    let key = key.unwrap_or_else(|| panic!("{seat} has no {end}: {open:?}"));
    let action = key.strip_prefix("play-offer-").unwrap();
    a.words(&format!("@engine.play.words.{action}"), number);
    a.click(key);
}

#[test]
fn a_blank_book_lets_players_trade_on_a_promise() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let deal = format!("{AT}/steps/{at}");
    let call = format!("{AT}/steps/{}", at + 1);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "trade");
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{deal}/later"), "deposit");
    by_keyboard(rt, &format!("{deal}/due/add"));
    choose(rt, &format!("{deal}/later"), "");
    choose(rt, &format!("{deal}/later"), "promise");
    reach_and(rt, &format!("{deal}/private"), rune::Key::Text(" ".into()));
    reach_and(rt, &format!("{deal}/private"), rune::Key::Text(" ".into()));
    number(rt, &format!("{deal}/rounds"), "1");
    a.shot(1280, 1400, "/tmp/trade-step.png");
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.invalidate();
    settle(&mut a.0);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "collect");
    press_on(rt, &format!("engine-step-{}", at + 1));
    choose(rt, &format!("{call}/steps/add-step"), "adjust");
    a.shot(1280, 1400, "/tmp/collect-step.png");
    let saved = steps(&a);
    let (step, next) = (&saved[at], &saved[at + 1]);
    assert_eq!(
        (&step["later"], &step["rounds"]),
        (&json!("promise"), &json!(1)),
        "{step}"
    );
    assert!(step["due"].is_null() && step["private"] != true, "{step}");
    assert_eq!(next["asked"], step["as"], "{saved}");
    assert_eq!(next["steps"][0]["op"], "adjust", "{next}");
    reopen_and_play(&mut a, |a| {
        // Bo gives Ada a coin now, and Ada promises nine for it later.
        write(a, "ada", 2, "1");
        write(a, "ada", 1, "9");
        press_ending(a, "ada", "-send");
        assert!(told(a).contains("Ada promises Bo 9 Coin"), "{}", told(a));
        a.click("play-try-seat-bo");
        a.shot(1280, 1000, "/tmp/trade-table.png");
        press_ending(a, "bo", "-yes");
        let heard = told(a);
        assert!(heard.contains("The trade is made"), "{heard}");
        assert!(heard.contains("A promise is broken"), "{heard}");
    });
}
