//! M20. A blank book gets a question with a time limit from the steps page, by
//! pointer and by keyboard, and the steps after it act on a late answer.
use super::who_answers::{AT, asking, choose, press_on, reach_and, reopen_and_play, steps};
use super::*;

fn space() -> rune::Key {
    rune::Key::Text(" ".into())
}

#[test]
fn a_blank_book_gives_the_next_player_ten_seconds() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let ask = format!("{AT}/steps/{at}");
    let change = format!("{AT}/steps/{}", at + 1);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "choice");
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{ask}/participant"), "next");
    reach_and(rt, &format!("{ask}/time"), space());
    press_on(rt, &format!("{ask}/time/limit/number"));
    press(rt, rune::Key::End);
    for _ in 0..6 {
        press(rt, rune::Key::Backspace);
    }
    type_into(rt, "10");
    press(rt, rune::Key::Enter);
    settle(rt);
    reach_and(rt, &format!("{ask}/time/more"), rune::Key::Enter);
    choose(rt, &format!("{ask}/time/pause"), "anyone");
    a.shot(1280, 1400, "/tmp/timed-question.png");
    let rt = &mut a.0;
    rt.set_viewport((1200.0, 760.0), 1.0);
    settle(rt);
    let question = steps(&a)[at].clone();
    assert_eq!(
        question["time"],
        json!({"limit": {"lit": 10}, "out": "refuse", "pause": "anyone"}),
        "{question}"
    );
    // A later step acts on how long it took.
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "branch");
    press_on(rt, &format!("engine-step-{}", at + 1));
    let late = format!("{}.late", question["as"].as_str().unwrap());
    choose(rt, &format!("{change}/when/form"), "ref");
    choose(rt, &format!("{change}/when/reference"), &late);
    choose(rt, &format!("{change}/then/add-step"), "adjust");
    a.shot(1280, 1400, "/tmp/timed-branch.png");
    let question = question["as"].as_str().unwrap();
    assert_eq!(
        steps(&a)[at + 1]["when"],
        json!({"ref": format!("{question}.late")})
    );
    a.0.set_viewport(VIEW, 1.0);
    reopen_and_play(&mut a, |a| {
        let open = offers(a);
        assert!(open.contains(&"play-offer-time-up".to_string()), "{open:?}");
        a.shot(1280, 1000, "/tmp/timed-table.png");
        a.click("play-offer-time-up");
        assert!(!told(a).contains("Refused"), "{}", told(a));
        let open = offers(a);
        assert!(!open.iter().any(|key| key.contains("answer-")), "{open:?}");
    });
}

#[test]
fn a_race_ends_with_the_first_answer_and_follows_who_is_asked() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let ask = format!("{AT}/steps/{at}");
    let each = format!("{AT}/steps/{}", at + 1);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "choice");
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{ask}/participant"), "everyone");
    press_on(rt, &format!("{ask}/time"));
    press_on(rt, &format!("{ask}/time/more"));
    choose(rt, &format!("{ask}/time/ends"), "first");
    let race = steps(&a)[at]["time"].clone();
    assert_eq!(race, json!({"limit": {"lit": 30}, "first": 1}));
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "each_answer");
    press_on(rt, &format!("engine-step-{}", at + 1));
    choose(rt, &format!("{each}/order"), "time/high");
    assert_eq!(steps(&a)[at + 1]["order"], "time");
    // One player has nobody to race, and the question stays one that can end.
    let rt = &mut a.0;
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{ask}/participant"), "next");
    let alone = steps(&a)[at]["time"].clone();
    assert_eq!(alone, json!({"limit": {"lit": 30}, "out": "refuse"}));
}
