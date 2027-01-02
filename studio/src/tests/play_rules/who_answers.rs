//! M11 part A. A blank book puts a question to another player, by pointer and
//! by keyboard, and two seats play it.
use super::*;

pub(super) const AT: &str = "w3-asking-action-1";

pub(super) fn press_on(rt: &mut Runtime<Studio>, key: &str) {
    super::super::click(rt, key);
    settle(rt);
}

pub(super) fn choose(rt: &mut Runtime<Studio>, key: &str, id: &str) {
    press_on(rt, key);
    press_on(rt, &format!("{key}/{id}"));
}

/// Reach a control with the Tab key alone, and press it.
pub(super) fn by_keyboard(rt: &mut Runtime<Studio>, key: &str) {
    reach_and(rt, key, rune::Key::Enter);
}

/// Reach a control with the Tab key alone, and press another key on it.
pub(super) fn reach_and(rt: &mut Runtime<Studio>, key: &str, with: rune::Key) {
    for _ in 0..400 {
        if rt.presented_focus_key() == Some(key) {
            press(rt, with);
            settle(rt);
            return;
        }
        press(rt, rune::Key::Tab);
    }
    panic!("the keyboard could not reach {key}");
}

/// A book with a coin others may change, and an action open on its steps.
pub(super) fn asking() -> Author {
    asking_with(true)
}

/// The same book, whose coin may be one that only its own player changes.
pub(super) fn asking_with(open: bool) -> Author {
    let mut a = Author::blank("Asking", &["Ada", "Bo", "Cy"]);
    a.tab("tracks");
    let coin = a.value("resource", "Coin", 9, 2, false);
    let book = a.0.state.book.clone().unwrap();
    if open {
        a.click(&format!("definition-{book}-resources-{coin}-other-write"));
    }
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.state.show_design(model::DesignTool::Engine);
    a.0.state.inspector.set_open(true);
    a.0.invalidate();
    settle(&mut a.0);
    press_on(&mut a.0, "procedure-create");
    press_on(&mut a.0, "engine-tab-authority");
    press_on(&mut a.0, "role-true");
    press_on(&mut a.0, "engine-tab-steps");
    a
}

pub(super) fn steps(a: &Author) -> Value {
    a.doc()["procedures"][0]["steps"].clone()
}

#[test]
fn a_blank_book_asks_the_next_player_and_changes_who_said_yes() {
    let mut a = asking();
    let first = steps(&a).as_array().map_or(0, Vec::len);
    let (ask, change) = (
        format!("{AT}/steps/{first}"),
        format!("{AT}/steps/{}", first + 1),
    );
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "choice");
    press_on(rt, &format!("engine-step-{first}"));
    by_keyboard(rt, &format!("{ask}/participant"));
    by_keyboard(rt, &format!("{ask}/participant/next"));
    choose(rt, &format!("{ask}/ask/none"), "refuse");
    choose(rt, &format!("{AT}/add-step"), "adjust");
    press_on(rt, &format!("engine-step-{}", first + 1));
    let question = steps(&a)[first]["as"].as_str().unwrap().to_owned();
    let rt = &mut a.0;
    choose(
        rt,
        &format!("{change}/target"),
        &format!("asked/{question}/accept"),
    );
    a.shot(1280, 1400, "/tmp/who-answers-step.png");
    let saved = steps(&a);
    assert_eq!(
        saved[first]["ask"],
        json!({"who": "next", "none": "refuse"}),
        "{saved}"
    );
    assert_eq!(
        saved[first + 1]["target"],
        json!({"asked": question, "gave": "accept"})
    );
    // The quick check has stand-ins to put the question to.
    let tried = |a: &mut Author| {
        a.click("native-run");
        a.0.state.drafts["@try.asking.action-1.native"].text.clone()
    };
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_try_it();
    a.0.invalidate();
    settle(&mut a.0);
    let waits = tried(&mut a);
    assert!(waits.contains("Waiting for another player"), "{waits}");
    a.click("native-option-accept");
    let done = tried(&mut a);
    assert!(done.contains("Ran"), "{done}");
    reopen_and_play(&mut a, |a| {
        // The next player has the question in front of them, and only they do.
        let open = offers(a);
        assert!(open.iter().any(|key| key.contains("answer-")), "{open:?}");
        a.shot(1280, 1000, "/tmp/who-answers-table.png");
        a.click(open.iter().find(|key| key.contains("answer-")).unwrap());
        assert!(!told(a).contains("Refused"), "{}", told(a));
        let open = offers(a);
        assert!(!open.iter().any(|key| key.contains("answer-")), "{open:?}");
    });
}

#[test]
fn a_question_for_everyone_drops_what_only_one_seat_could_answer() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let ask = format!("{AT}/steps/{at}");
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "choice");
    press_on(rt, &format!("engine-step-{at}"));
    press_on(rt, &format!("{ask}/options/0/offered"));
    choose(rt, &format!("{ask}/participant"), "others");
    assert!(rt.find(&format!("{ask}/options/0/offered")).is_none());
    assert!(rt.find(&format!("{ask}/gives")).is_none());
    press_on(rt, &format!("{ask}/ask/when"));
    a.shot(1280, 1400, "/tmp/who-answers-all.png");
    let step = steps(&a)[at].clone();
    assert_eq!(step["ask"]["who"], "others", "{step}");
    assert!(step["ask"]["when"].is_object(), "{step}");
    assert!(step["options"][0]["when"].is_null(), "{step}");
    reopen_and_play(&mut a, |a| {
        for _ in 0..2 {
            let open = offers(a);
            let answer = open.iter().find(|key| key.contains("answer-"));
            a.click(answer.unwrap_or_else(|| panic!("{open:?}")));
        }
        let open = offers(a);
        assert!(!open.iter().any(|key| key.contains("answer-")), "{open:?}");
    });
    // Back to one seat, the step holds nothing of the question it was.
    a.0.set_viewport((1200.0, 760.0), 1.0);
    let rt = &mut a.0;
    rt.state.show_design(model::DesignTool::Engine);
    rt.state.inspector.set_open(true);
    rt.state.open_named_procedure("action-1");
    rt.invalidate();
    settle(rt);
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{ask}/participant"), "");
    assert!(steps(&a)[at]["ask"].is_null());
}

/// Publish, open the saved book again, and press the action at its table.
pub(super) fn reopen_and_play(a: &mut Author, answer: impl Fn(&mut Author)) {
    reopen_at_the_table(a);
    a.click("play-offer-action-1");
    answer(a);
}

/// Save the book, open it again and sit down at its try-out table.
pub(super) fn reopen_at_the_table(a: &mut Author) {
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("try");
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));
    a.click("play-try-start");
}
