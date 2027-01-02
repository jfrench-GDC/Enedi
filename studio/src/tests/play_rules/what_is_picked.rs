//! M12 part 1. A blank book shares a number out over two other characters and
//! gives dice a job each, by pointer and by keyboard, and its table plays them.
use super::who_answers::{AT, asking, by_keyboard, choose, press_on, reopen_and_play, steps};
use super::*;

/// Add a step at the end and open it. Gives back where its controls are.
pub(super) fn add(a: &mut Author, op: &str) -> (usize, String) {
    let at = steps(a).as_array().map_or(0, Vec::len);
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.invalidate();
    settle(&mut a.0);
    choose(&mut a.0, &format!("{AT}/add-step"), op);
    press_on(&mut a.0, &format!("engine-step-{at}"));
    (at, format!("{AT}/steps/{at}"))
}

pub(super) fn number(a: &mut Author, key: &str, to: &str) {
    press_on(&mut a.0, key);
    type_in(&mut a.0, to);
}

fn type_in(rt: &mut Runtime<Studio>, to: &str) {
    for _ in 0..4 {
        press(rt, rune::Key::Backspace);
    }
    for digit in to.chars() {
        press(rt, rune::Key::Text(digit.to_string()));
    }
    press(rt, rune::Key::Enter);
    settle(rt);
}

#[test]
fn a_blank_book_splits_five_between_two_others() {
    let mut a = asking();
    let (first, pick) = add(&mut a, "select");
    let rt = &mut a.0;
    // A plain choice shows none of the controls for shares and jobs.
    assert!(rt.find(&format!("{pick}/total/number")).is_none());
    by_keyboard(rt, &format!("{pick}/how"));
    by_keyboard(rt, &format!("{pick}/how/share"));
    press_on(rt, &format!("{pick}/where"));
    for (field, to) in [("total", "5"), ("least", "2"), ("most", "2")] {
        number(&mut a, &format!("{pick}/{field}/number"), to);
    }
    let (second, change) = add(&mut a, "adjust");
    let rt = &mut a.0;
    let split = steps_of(rt)[first]["as"].as_str().unwrap().to_owned();
    choose(rt, &format!("{change}/target"), &format!("picked/{split}/"));
    choose(rt, &format!("{change}/amount/form"), "item");
    choose(rt, &format!("{change}/amount/item"), "amount");
    a.shot(1280, 1400, "/tmp/picked-change.png");
    press_on(&mut a.0, &format!("engine-step-{first}"));
    a.shot(1280, 1700, "/tmp/picked-step.png");
    let saved = steps(&a);
    assert_eq!(saved[first]["total"], json!({"lit": 5}), "{saved}");
    assert_eq!(saved[first]["least"], json!({"lit": 2}));
    assert_eq!(saved[second]["target"], json!({"picked": split}));
    assert_eq!(saved[second]["amount"], json!({"item": "amount"}));
    // The quick check picks for the stand-ins.
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_try_it();
    a.0.invalidate();
    settle(&mut a.0);
    a.click("native-run");
    let tried = a.0.state.drafts["@try.asking.action-1.native"].text.clone();
    assert!(tried.contains("Ran"), "{tried}");
    reopen_and_play(&mut a, |a| {
        let things = a.keys("@pick:");
        let of = |who: &str| {
            let end = format!("/{who}");
            things.iter().find(|key| key.ends_with(&end)).cloned()
        };
        let (bo, cy) = (of("bo").unwrap(), of("cy").unwrap());
        assert!(of("ada").is_none(), "{things:?}");
        a.click(&bo);
        type_in(&mut a.0, "3");
        let done = |a: &mut Author| offers(a).into_iter().find(|key| key.contains("-pick"));
        assert_eq!(done(a), None, "three of five is not an answer");
        a.click(&cy);
        type_in(&mut a.0, "2");
        a.shot(1280, 1000, "/tmp/picked-table.png");
        let done = done(a).expect("the whole five can be sent");
        a.click(&done);
        assert!(!told(a).contains("Refused"), "{}", told(a));
        assert!(a.keys("@pick:").is_empty(), "the question is answered");
    });
}

pub(super) fn steps_of(rt: &Runtime<Studio>) -> Value {
    rt.state.mechanic("procedures").unwrap()["procedures"][0]["steps"].clone()
}

#[test]
fn a_blank_book_gives_each_die_a_job_and_adds_up_one_of_them() {
    let mut a = asking();
    let (rolled, _) = add(&mut a, "roll");
    let dice = steps(&a)[rolled]["as"].as_str().unwrap().to_owned();
    number(&mut a, &format!("{AT}/steps/{rolled}/count/number"), "2");
    let (picked, pick) = add(&mut a, "select");
    let rt = &mut a.0;
    // Dice take the place of the characters: one pick holds one kind of thing.
    press_on(rt, &format!("{pick}/from-roll.{dice}"));
    choose(rt, &format!("{pick}/how"), "assign");
    for _ in 0..2 {
        press_on(rt, &format!("{pick}/slots"));
    }
    for field in ["least", "most"] {
        press_on(rt, &format!("{pick}/{field}"));
    }
    let (sum, change) = add(&mut a, "adjust");
    let rt = &mut a.0;
    let jobs = steps_of(rt)[picked]["as"].as_str().unwrap().to_owned();
    choose(rt, &format!("{change}/amount/form"), "picked");
    choose(
        rt,
        &format!("{change}/amount/picked"),
        &format!("picked/{jobs}/job-1"),
    );
    choose(rt, &format!("{change}/amount/do"), "sum");
    a.shot(1280, 1400, "/tmp/picked-sum.png");
    press_on(&mut a.0, &format!("engine-step-{picked}"));
    a.shot(1280, 1700, "/tmp/picked-jobs.png");
    let saved = steps(&a);
    assert_eq!(saved[picked]["from"], json!(format!("roll.{dice}")));
    assert!(saved[picked]["least"].is_null(), "{saved}");
    assert_eq!(
        saved[sum]["amount"],
        json!({"picked": jobs, "slot": "job-1", "do": "sum", "of": {"item": "face"}})
    );
    reopen_and_play(&mut a, |a| {
        for (die, job) in [(1, "job-1"), (2, "job-2")] {
            let end = format!("/{dice}-{die}-{job}");
            let keys = a.keys("@pick:");
            let key = keys.iter().find(|key| key.ends_with(&end));
            a.click(key.unwrap_or_else(|| panic!("{end} in {keys:?}")));
        }
        a.shot(1280, 1000, "/tmp/picked-jobs-table.png");
        let done = offers(a).into_iter().find(|key| key.contains("-pick"));
        a.click(&done.expect("both dice have a job"));
        assert!(!told(a).contains("Refused"), "{}", told(a));
    });
}

#[test]
fn a_blank_book_settles_a_contest_and_names_its_results() {
    let mut a = asking();
    let (first, contest) = add(&mut a, "contest");
    let rt = &mut a.0;
    assert!(rt.find(&format!("{contest}/against/number")).is_none());
    by_keyboard(rt, &format!("{contest}/keep"));
    by_keyboard(rt, &format!("{contest}/keep/reached"));
    number(&mut a, &format!("{contest}/against/number"), "4");
    press_on(&mut a.0, &format!("{contest}/bonus"));
    a.shot(1280, 1500, "/tmp/contest-step.png");
    let (second, grade) = add(&mut a, "grade");
    let rt = &mut a.0;
    let duel = steps_of(rt)[first]["as"].as_str().unwrap().to_owned();
    choose(rt, &format!("{grade}/value/form"), "picked");
    press_on(rt, &format!("{grade}/bands"));
    number(&mut a, &format!("{grade}/bands/0/from/number"), "3");
    a.shot(1280, 1500, "/tmp/grade-step.png");
    let (third, branch) = add(&mut a, "branch");
    let rt = &mut a.0;
    let how = steps_of(rt)[second]["as"].as_str().unwrap().to_owned();
    choose(rt, &format!("{branch}/when/form"), "graded");
    choose(
        rt,
        &format!("{branch}/when/graded"),
        &format!("{how}/result-1"),
    );
    let saved = steps(&a);
    assert_eq!(saved[first]["keep"], "reached", "{saved}");
    assert_eq!(
        saved[first]["bonus"],
        json!({"item": "resource.resource-1"})
    );
    assert_eq!(saved[second]["value"], json!({"picked": duel}));
    assert_eq!(saved[second]["bands"][0]["id"], "result-3");
    assert_eq!(saved[second]["bands"][0]["from"], json!({"lit": 3}));
    assert_eq!(
        saved[third]["when"],
        json!({"graded": how, "is": "result-1"})
    );
    reopen_and_play(&mut a, |a| {
        assert!(!told(a).contains("Refused"), "{}", told(a));
        assert!(told(a).contains("Rolled"), "{}", told(a));
        a.shot(1280, 1000, "/tmp/contest-table.png");
    });
}
