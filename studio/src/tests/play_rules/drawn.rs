//! M20. A blank book gets a drawing that its players share and a thing that stands on
//! a real table. Marks come from the pointer and from the keyboard.
use super::who_answers::{AT, asking, by_keyboard, choose, press_on, reopen_and_play, steps};
use super::*;

/// The marks that wait in this seat's panel.
fn planned(a: &Author) -> Value {
    let drafts = &a.0.state.drafts;
    let mut kept = drafts.iter().filter(|(key, _)| key.starts_with("@pick:"));
    let kept = kept.find_map(|(_, kept)| serde_json::from_str::<Value>(&kept.text).ok());
    kept.filter(Value::is_object).unwrap_or_default()
}

#[test]
fn a_blank_book_keeps_a_drawing_made_by_pointer_and_by_keyboard() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let draw = format!("{AT}/steps/{at}");
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "sketch");
    press_on(rt, &format!("engine-step-{at}"));
    by_keyboard(rt, &format!("{draw}/canvas-new"));
    press_on(rt, &format!("{draw}/canvas/layer-new"));
    choose(rt, &format!("{draw}/canvas/0/seen"), "team");
    press_on(rt, &format!("{draw}/canvas/0/remove"));
    a.shot(1280, 1500, "/tmp/drawn-step.png");
    let doc = a.doc();
    let made = doc["canvases"][0].clone();
    assert_eq!(made["layers"], json!([]), "{made}");
    assert_eq!(steps(&a)[at]["canvas"], made["id"]);
    a.0.set_viewport((1200.0, 760.0), 1.0);
    settle(&mut a.0);
    press_on(&mut a.0, &format!("{draw}/most"));
    type_into(&mut a.0, "1");
    press(&mut a.0, rune::Key::Enter);
    settle(&mut a.0);
    assert_eq!(steps(&a)[at]["most"], 1, "{}", steps(&a));
    a.0.set_viewport((1200.0, 760.0), 1.0);
    settle(&mut a.0);
    reopen_and_play(&mut a, |a| {
        let sheets = a.keys("@pick:");
        let key = sheets.iter().find_map(|key| key.strip_suffix("/sheet"));
        let key = key.expect("somewhere to draw").to_owned();
        let send = key.replace("@pick:", "play-offer-");
        let rt = &mut a.0;
        rt.set_viewport((1280.0, 1400.0), 1.0);
        settle(rt);
        let (x, y) = rt.find(&format!("{key}/sheet")).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 30.0, y);
        rt.pointer_move(x + 60.0, y - 40.0);
        rt.pointer_up(x + 60.0, y - 40.0);
        settle(rt);
        let drawn = planned(a)["marks"][0]["points"].clone();
        assert!(drawn.as_array().map_or(0, Vec::len) >= 3, "{drawn}");
        assert!(drawn[2][1].as_i64() > drawn[0][1].as_i64(), "{drawn}");
        // It is not sent before it says what it is.
        assert!(!offers(a).contains(&send));
        let rt = &mut a.0;
        rt.set_viewport(VIEW, 1.0);
        settle(rt);
        press_on(rt, &format!("{key}/says-1"));
        type_into(rt, "river");
        press(rt, rune::Key::Enter);
        settle(rt);
        a.shot(1280, 1400, "/tmp/drawn-table.png");
        a.0.set_viewport(VIEW, 1.0);
        settle(&mut a.0);
        // Drawn once more by the keyboard alone, under the name that it has.
        by_keyboard(&mut a.0, &format!("{key}/spot"));
        by_keyboard(&mut a.0, &format!("{key}/up"));
        for _ in 0..3 {
            press(&mut a.0, rune::Key::Up);
        }
        press(&mut a.0, rune::Key::Enter);
        settle(&mut a.0);
        by_keyboard(&mut a.0, &format!("{key}/on"));
        let drawn = planned(a)["marks"].clone();
        assert_eq!(drawn.as_array().map(Vec::len), Some(1), "{drawn}");
        assert_eq!(
            drawn[0]["points"].as_array().map(Vec::len),
            Some(2),
            "{drawn}"
        );
        a.click(&send);
        assert!(!told(a).contains("Refused"), "{}", told(a));
        assert!(told(a).contains("river"), "{}", told(a));
        // The next action finds the drawing as the last one left it.
        a.click("play-offer-action-1");
        assert_eq!(a.keys("/there-").len(), 1);
    });
}

#[test]
fn a_blank_book_waits_for_a_thing_that_has_to_stand() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let stand = format!("{AT}/steps/{at}");
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "physical");
    press_on(rt, &format!("engine-step-{at}"));
    by_keyboard(rt, &format!("{stand}/thing-new"));
    press_on(rt, &format!("{stand}/thing/needs"));
    type_into(rt, "54 blocks, a flat table");
    press(rt, rune::Key::Enter);
    settle(rt);
    choose(rt, &format!("{stand}/thing/holds"), "all");
    choose(rt, &format!("{stand}/agree"), "next");
    a.shot(1280, 1500, "/tmp/stands-step.png");
    let doc = a.doc();
    let made = doc["props"][0].clone();
    assert_eq!(
        made["needs"],
        json!(["54 blocks", "a flat table"]),
        "{made}"
    );
    assert_eq!(made["holds"], true);
    a.0.set_viewport((1200.0, 760.0), 1.0);
    settle(&mut a.0);
    reopen_and_play(&mut a, |a| {
        for which in ["-0", "-0"] {
            let key = offers(a).into_iter().find(|key| key.ends_with(which));
            a.click(&key.expect("an answer"));
            assert!(!told(a).contains("Refused"), "{}", told(a));
        }
        assert!(told(a).contains("is ready"), "{}", told(a));
    });
}
