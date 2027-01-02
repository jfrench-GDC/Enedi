//! M20. A blank book has one player measure something, others object and a judge
//! settle it, and a second action corrects it. All from the steps page.
use super::who_answers::{AT, asking, by_keyboard, choose, press_on, reopen_and_play, steps};
use super::*;

/// Press the answer of whoever has one, by its place in the list.
fn answer(a: &mut Author, which: &str) {
    let open = offers(a);
    let key = open.iter().find(|key| key.ends_with(which));
    let key = key.unwrap_or_else(|| panic!("no {which} in {open:?}"));
    a.click(key);
    assert!(!told(a).contains("Refused"), "{}", told(a));
}

#[test]
fn a_blank_book_measures_a_throw_and_has_the_table_agree() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let look = format!("{AT}/steps/{at}");
    let then = format!("{AT}/steps/{}", at + 1);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "observe");
    press_on(rt, &format!("engine-step-{at}"));
    assert!(rt.find(&format!("{look}/judge")).is_none());
    choose(rt, &format!("{look}/type"), "boolean");
    assert!(rt.find(&format!("{look}/unit")).is_none());
    by_keyboard(rt, &format!("{look}/agree"));
    by_keyboard(rt, &format!("{look}/agree/next"));
    choose(rt, &format!("{look}/judge"), "gm");
    a.shot(1280, 1400, "/tmp/measured-step.png");
    let step = steps(&a)[at].clone();
    assert_eq!(step["agree"], json!({"who": "next"}), "{step}");
    assert_eq!(
        (&step["judge"], &step["type"]),
        (&json!("gm"), &json!("boolean"))
    );
    assert!(step["range"].is_null(), "{step}");
    // A later step acts on what was settled.
    let kept = step["as"].as_str().unwrap().to_owned();
    let rt = &mut a.0;
    rt.set_viewport((1200.0, 760.0), 1.0);
    settle(rt);
    choose(rt, &format!("{AT}/add-step"), "branch");
    press_on(rt, &format!("engine-step-{}", at + 1));
    choose(rt, &format!("{then}/when/form"), "ref");
    choose(rt, &format!("{then}/when/reference"), &kept);
    choose(rt, &format!("{then}/then/add-step"), "adjust");
    reopen_and_play(&mut a, |a| {
        answer(a, "-0");
        answer(a, "-1");
        a.shot(1280, 1000, "/tmp/measured-table.png");
        answer(a, "gm-1");
        let open = offers(a);
        assert!(!open.iter().any(|key| key.contains("answer-")), "{open:?}");
        assert!(told(a).contains("settles it"), "{}", told(a));
    });
}

#[test]
fn a_correction_asks_for_the_same_thing_once_more() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let (look, fix) = (format!("{AT}/steps/{at}"), format!("{AT}/steps/{}", at + 1));
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "observe");
    press_on(rt, &format!("engine-step-{at}"));
    press_on(rt, &format!("{look}/unit"));
    type_into(rt, "cm");
    press(rt, rune::Key::Enter);
    settle(rt);
    let first = steps(&a)[at].clone();
    assert_eq!(first["unit"], "cm", "{first}");
    let name = first["as"].as_str().unwrap();
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "observe");
    press_on(rt, &format!("engine-step-{}", at + 1));
    choose(rt, &format!("{fix}/corrects"), name);
    press_on(rt, &format!("{fix}/reason"));
    a.shot(1280, 1400, "/tmp/measured-correct.png");
    let step = steps(&a)[at + 1].clone();
    for key in ["prompt", "range", "unit"] {
        assert_eq!(step[key], first[key], "{step}");
    }
    assert_eq!(step["corrects"], first["as"]);
    assert_eq!(step["reason"], true);
    assert_ne!(step["as"], first["as"]);
    // The same step can take the last correction back. Nobody gives a result then.
    let rt = &mut a.0;
    rt.set_viewport((1200.0, 760.0), 1.0);
    settle(rt);
    press_on(rt, &format!("{fix}/takes_back"));
    for gone in ["prompt", "range", "by"] {
        assert!(rt.find(&format!("{fix}/{gone}")).is_none(), "{gone}");
    }
    choose(rt, &format!("{fix}/whose"), "target");
    choose(rt, &format!("{fix}/shown"), "asked");
    a.shot(1280, 1400, "/tmp/measured-back.png");
    let step = steps(&a)[at + 1].clone();
    assert_eq!(step["takes_back"], true, "{step}");
    assert_eq!(
        (&step["whose"], &step["shown"]),
        (&json!("target"), &json!("asked"))
    );
    assert!(
        enedi_core::table_talk::faults(&step, &[&first]).is_empty(),
        "{step}"
    );
}

#[test]
fn a_blank_book_sends_one_player_a_word_that_has_limits() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let ask = format!("{AT}/steps/{at}");
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "choice");
    press_on(rt, &format!("engine-step-{at}"));
    by_keyboard(rt, &format!("{ask}/tell"));
    by_keyboard(rt, &format!("{ask}/tell/next"));
    assert!(rt.find(&format!("{ask}/tell/never")).is_none());
    choose(rt, &format!("{ask}/gives"), "text");
    press_on(rt, &format!("{ask}/tell/never"));
    type_into(rt, "ship, harbour");
    press(rt, rune::Key::Enter);
    settle(rt);
    a.shot(1280, 1400, "/tmp/message-step.png");
    let step = steps(&a)[at].clone();
    assert_eq!(
        step["tell"],
        json!({"who": "next", "never": ["ship", "harbour"]}),
        "{step}"
    );
    // A question for everyone has no one sender, so its answers are open again.
    let rt = &mut a.0;
    rt.set_viewport((1200.0, 760.0), 1.0);
    settle(rt);
    choose(rt, &format!("{ask}/participant"), "everyone");
    assert!(steps(&a)[at]["tell"].is_null());
}
