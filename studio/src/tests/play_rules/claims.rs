//! M14 part B. A blank book gets a claim that others can challenge from the steps
//! page, and its table bluffs, objects and sees what proves it.
use super::sealed::press_ending;
use super::who_answers::{
    AT, asking, by_keyboard, choose, press_on, reach_and, reopen_and_play, steps,
};
use super::*;

#[test]
fn a_blank_book_lets_players_doubt_what_was_said() {
    let mut a = asking();
    let first = steps(&a).as_array().map_or(0, Vec::len);
    let at = |step: usize| format!("{AT}/steps/{}", first + step);
    let rt = &mut a.0;
    let mut add = |rt: &mut Runtime<Studio>, step: usize, op: &str| {
        choose(rt, &format!("{AT}/add-step"), op);
        press_on(rt, &format!("engine-step-{}", first + step));
    };
    // Everyone keeps an answer secret, and whoever acts says what theirs is.
    add(rt, 0, "choice");
    choose(rt, &format!("{}/participant", at(0)), "everyone");
    reach_and(
        rt,
        &format!("{}/sealed", at(0)),
        rune::Key::Text(" ".into()),
    );
    choose(rt, &format!("{}/sealed/keep", at(0)), "keep");
    add(rt, 1, "choice");
    add(rt, 2, "challenge");
    by_keyboard(rt, &format!("{}/order", at(2)));
    by_keyboard(rt, &format!("{}/order/turn", at(2)));
    a.words(&format!("{}/yes", at(2)), "I doubt it");
    a.shot(1280, 1400, "/tmp/challenge-step.png");
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.invalidate();
    settle(&mut a.0);
    let rt = &mut a.0;
    add(rt, 3, "prove");
    choose(rt, &format!("{}/shows", at(3)), "nothing");
    choose(rt, &format!("{}/shows", at(3)), "proof");
    a.shot(1280, 1400, "/tmp/prove-step.png");
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.invalidate();
    settle(&mut a.0);
    let rt = &mut a.0;
    add(rt, 4, "adjust");
    let named = |step: usize| steps(&a)[first + step]["as"].as_str().unwrap().to_owned();
    let (secret, claim, doubt) = (named(0), named(1), named(2));
    choose(
        &mut a.0,
        &format!("{}/target", at(4)),
        &format!("asked/{doubt}/objected"),
    );
    let saved = steps(&a);
    let (challenge, proof) = (&saved[first + 2], &saved[first + 3]);
    assert_eq!(challenge["order"], "turn", "{challenge}");
    assert_eq!(challenge["yes"], "I doubt it", "{challenge}");
    assert_eq!(proof["asked"], json!(secret), "{proof}");
    assert_eq!(proof["is"], json!({ "ref": claim }), "{proof}");
    reopen_and_play(&mut a, |a| {
        for seat in ["ada", "bo", "cy"] {
            press_ending(a, seat, "-0");
        }
        press_ending(a, "ada", "-0");
        press_ending(a, "bo", "-no");
        a.click("play-try-seat-cy");
        a.shot(1280, 1000, "/tmp/challenge-table.png");
        press_ending(a, "cy", "-yes");
        let heard = told(a);
        assert!(heard.contains("Cy: I doubt it"), "{heard}");
        assert!(heard.contains("Ada: Accept"), "{heard}");
    });
}
