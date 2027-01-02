//! M20. A blank book is set to be played at several tables, and the desks seat them,
//! deal, and show how they compared.
use super::scoring::{by_keyboard, earning};
use super::*;
use enedi_core::linked_tables;

#[test]
fn a_blank_book_is_played_at_three_tables() {
    let mut a = earning();
    let space = rune::Key::Text(" ".into());
    super::who_answers::reach_and(&mut a.0, "play-linked", space);
    assert_eq!(a.doc()["linked"], json!({"tables": 2}));
    assert!(
        a.0.find("play-linked-problem-0").is_some(),
        "nothing scores"
    );
    a.click("play-scoring-lines-add");
    a.click("play-scoring-endings-add");
    a.number("play-scoring-endings-0-round", 1);
    assert!(a.0.find("play-linked-problem-0").is_none());
    a.number("play-linked-tables", 3);
    by_keyboard(&mut a, "play-linked-score-places");
    a.click("play-linked-rotate");
    a.click("play-linked-missing-last");
    a.click("play-linked-release-gm");
    a.click("play-linked-correct");
    assert!(
        a.0.find("play-linked-sides-team").is_none(),
        "no teams here"
    );
    a.shot(1280, 2200, "/tmp/linked-page.png");
    a.shot(760, 2200, "/tmp/linked-narrow.png");
    assert_eq!(
        a.doc()["linked"],
        json!({"tables": 3, "score": "places", "rotate": true, "missing": "last",
            "release": "gm", "correct": true})
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    a.click("play-linked");
    assert!(a.doc().get("linked").is_none());
}

fn record() -> Value {
    let book = json!({"scoring": {"lines": [{"id": "gold"}], "endings": [{"id": "over"}]},
        "linked": {"tables": 2, "correct": true}});
    let seats = [
        json!({"id": "ada", "name": "Ada"}),
        json!({"id": "bo", "name": "Bo"}),
    ];
    linked_tables::start(&book, "home", &seats, &Value::Null)
}

/// Bring the tables' panel into reach. Each press below it is then a plain one.
fn press_in_panel(rt: &mut Runtime<Studio>, key: &str) {
    for _ in 0..20 {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        if (560.0..1380.0).contains(&y) {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            settle(rt);
            return;
        }
        rt.wheel(650.0, 800.0, if y >= 1380.0 { 200.0 } else { -200.0 });
        settle(rt);
    }
    panic!("{key} stayed out of reach");
}

fn gm_desk(linked: Value) -> Runtime<Studio> {
    let mut studio = Studio::sample();
    crate::demo::gm_table(&mut studio);
    studio.table_state.as_mut().unwrap()["linked"] = linked;
    let mut rt = Runtime::new(studio, crate::view, (1440.0, 1400.0), rune::Env::default());
    settle(&mut rt);
    rt
}

#[test]
fn the_gm_seats_the_tables_and_settles_the_results() {
    let mut record = record();
    let mut shown = linked_tables::shown(&record, "1", true);
    shown["may_deal"] = json!(true);
    let mut rt = gm_desk(shown);
    paint_studio(&mut rt, 1440, 1400, "/tmp/linked-seats.png");
    for key in ["@linked:2/bo", "linked-deal", "linked-alone"] {
        assert!(rt.find(key).is_some(), "{key}");
    }

    record["stage"] = json!("playing");
    let mut shown = linked_tables::shown(&record, "1", true);
    shown["tables"][1]["links"] =
        json!({"invite": "http://here/join?k=a", "gm": "http://here/gm?k=b"});
    let mut rt = gm_desk(shown);
    assert!(rt.find("linked-missing-2").is_some() && rt.find("linked-gm-2").is_some());
    assert!(rt.find("linked-line-0").is_none());

    for (table, ada, bo) in [("1", 5, 3), ("2", 2, 3)] {
        let scores = json!([{"seat": "ada", "side": "ada", "points": ada},
            {"seat": "bo", "side": "bo", "points": bo}]);
        assert!(linked_tables::hand_in(&mut record, table, &scores));
    }
    let mut rt = gm_desk(linked_tables::shown(&record, "1", true));
    press_in_panel(&mut rt, "linked-pick-2-ada");
    assert!(
        rt.find("linked-correct").is_none(),
        "no points and no reason yet"
    );
    for (key, words) in [("@linked:points", "6"), ("@linked:why", "Miscounted")] {
        press_in_panel(&mut rt, key);
        type_into(&mut rt, words);
        settle(&mut rt);
    }
    assert!(rt.find("linked-correct").is_some());
    paint_studio(&mut rt, 1440, 1400, "/tmp/linked-results.png");

    // A player reads the results and can change nothing.
    let mut studio = Studio::sample();
    crate::demo::gm_player(&mut studio);
    studio.table_state.as_mut().unwrap()["linked"] = linked_tables::shown(&record, "2", false);
    let mut rt = Runtime::new(studio, crate::view, (1440.0, 1400.0), rune::Env::default());
    settle(&mut rt);
    assert!(rt.find("linked-line-0").is_some());
    assert!(rt.find("linked-pick-2-ada").is_none());
}
