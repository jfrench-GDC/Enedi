//! M20. A blank book makes a board, and two players push pieces along it: one draws
//! the push, the other types the same numbers. Both end in the same place.
use super::who_answers::{AT, asking, by_keyboard, choose, press_on, reopen_and_play, steps};
use super::*;

/// The push that waits in this seat's panel.
fn planned(a: &Author) -> Value {
    let drafts = &a.0.state.drafts;
    let kept = drafts.iter().find(|(key, _)| key.starts_with("@pick:"));
    kept.map_or(Value::Null, |(_, kept)| {
        serde_json::from_str(&kept.text).unwrap()
    })
}

fn key_with(a: &mut Author, part: &str) -> String {
    let open = offers(a);
    let key = open.iter().find(|key| key.contains(part));
    key.unwrap_or_else(|| panic!("no {part} in {open:?}"))
        .clone()
}

#[test]
fn a_blank_book_makes_a_board_and_both_ways_of_pushing_count_the_same() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let push = format!("{AT}/steps/{at}");
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "launch");
    press_on(rt, &format!("engine-step-{at}"));
    by_keyboard(rt, &format!("{push}/surface-new"));
    let board = format!("{push}/surface");
    press_on(rt, &format!("{board}/place-new"));
    choose(rt, &format!("{board}/2/shape"), "ring");
    press_on(rt, &format!("{board}/1/remove"));
    choose(rt, &format!("{board}/edge"), "bounce");
    a.shot(1280, 1900, "/tmp/pushed-step.png");
    let doc = a.doc();
    let made = doc["surfaces"][0].clone();
    assert_eq!(made["edge"], "bounce", "{made}");
    assert_eq!(made["zones"].as_array().map(Vec::len), Some(2), "{made}");
    assert!(made["zones"][1]["ring"].is_i64(), "{made}");
    assert_eq!(steps(&a)[at]["surface"], made["id"]);
    a.0.set_viewport((1200.0, 760.0), 1.0);
    settle(&mut a.0);
    reopen_and_play(&mut a, |a| {
        let send = key_with(a, "-launch");
        let action = send.trim_start_matches("play-offer-").to_owned();
        let view = format!("@pick:{action}/board");
        a.shot(1280, 1200, "/tmp/pushed-table.png");
        // Draw it from the near edge, a little to the right.
        let rt = &mut a.0;
        rt.set_viewport((1280.0, 1300.0), 1.0);
        settle(rt);
        let (x, y) = rt.find(&view).unwrap();
        rt.pointer_down(x, y + 160.0);
        rt.pointer_move(x + 10.0, y + 60.0);
        rt.pointer_move(x + 20.0, y - 40.0);
        rt.pointer_up(x + 20.0, y - 40.0);
        settle(rt);
        let drawn = planned(a);
        assert!(drawn["at"].as_i64() > drawn["from"].as_i64(), "{drawn}");
        assert!(drawn["strength"].as_i64() > Some(30), "{drawn}");
        // The steppers hold the same push, and change one number of it.
        by_keyboard(&mut a.0, &format!("@pick:{action}/strength"));
        press(&mut a.0, rune::Key::Up);
        press(&mut a.0, rune::Key::Enter);
        settle(&mut a.0);
        let typed = planned(a);
        assert_eq!(typed["from"], drawn["from"]);
        assert_eq!(
            typed["strength"].as_i64(),
            drawn["strength"].as_i64().map(|n| n + 1),
            "{typed}"
        );
        a.0.set_viewport(VIEW, 1.0);
        settle(&mut a.0);
        a.click(&send);
        assert!(!told(a).contains("Refused"), "{}", told(a));
        assert!(told(a).contains("pushes a piece"), "{}", told(a));
        let open = offers(a);
        assert!(!open.iter().any(|key| key.contains("answer-")), "{open:?}");
        a.shot(1280, 1200, "/tmp/pushed-done.png");
    });
}
