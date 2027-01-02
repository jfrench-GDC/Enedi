//! M14 part B. A blank book gets a pot that players stake into from the steps
//! page, and its table raises, drops out and pays it.
use super::sealed::{number, press_ending};
use super::who_answers::{AT, asking, by_keyboard, choose, press_on, reopen_and_play, steps};
use super::*;

#[test]
fn a_blank_book_lets_players_stake_and_pays_the_pot() {
    let mut a = asking();
    let first = steps(&a).as_array().map_or(0, Vec::len);
    let (stake, pay) = (
        format!("{AT}/steps/{first}"),
        format!("{AT}/steps/{}", first + 1),
    );
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "stake");
    press_on(rt, &format!("engine-step-{first}"));
    press_on(rt, &format!("{stake}/pot-new"));
    by_keyboard(rt, &format!("{stake}/first/add"));
    press_on(rt, &format!("{stake}/most/add"));
    number(rt, &format!("{stake}/most/number"), "2");
    press_on(rt, &format!("{stake}/grows"));
    press_on(rt, &format!("{stake}/grows"));
    a.shot(1280, 1400, "/tmp/stake-step.png");
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.invalidate();
    settle(&mut a.0);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "share_out");
    press_on(rt, &format!("engine-step-{}", first + 1));
    choose(rt, &format!("{pay}/low"), "low");
    a.shot(1280, 1400, "/tmp/share-step.png");
    let saved = steps(&a);
    let (round, paid) = (&saved[first], &saved[first + 1]);
    assert_eq!(round["pot"], a.doc()["pots"][0]["id"], "{saved}");
    assert_eq!(round["pot"], paid["pot"], "{saved}");
    assert_eq!(round["most"]["lit"], 2, "{saved}");
    assert_eq!(paid["low"], true, "{saved}");
    reopen_and_play(&mut a, |a| {
        press_ending(a, "ada", "-match");
        a.click("play-try-seat-bo");
        let open = super::sealed::mine(a, "bo");
        let key = open.iter().find(|key| key.ends_with("-write")).unwrap();
        let action = key.strip_prefix("play-offer-").unwrap();
        a.words(&format!("@engine.play.words.{action}"), "2");
        a.click(key);
        a.click("play-try-seat-cy");
        a.shot(1280, 1000, "/tmp/stake-table.png");
        press_ending(a, "cy", "-fold");
        press_ending(a, "ada", "-match");
        let heard = told(a);
        assert!(heard.contains(" wins "), "{heard}");
    });
}
