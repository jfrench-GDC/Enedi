//! M15 part B. A blank book gets a board, a way across it and a crossing that
//! shuts, by pointer and by keyboard, and two seats move on it.
use super::*;

const AT: &str = "w3-asking-action-1";

/// Reach a control with the Tab key alone, and press it.
fn by_keyboard(a: &mut Author, key: &str) {
    for _ in 0..400 {
        if a.0.presented_focus_key() == Some(key) {
            press(&mut a.0, rune::Key::Enter);
            settle(&mut a.0);
            return;
        }
        press(&mut a.0, rune::Key::Tab);
    }
    panic!("the keyboard could not reach {key}");
}

fn boards(a: &mut Author) {
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("boards");
}

fn press_on(a: &mut Author, key: &str) {
    super::super::click(&mut a.0, key);
    settle(&mut a.0);
}

fn choose(a: &mut Author, key: &str, id: &str) {
    press_on(a, key);
    press_on(a, &format!("{key}/{id}"));
}

fn answers(a: &mut Author) -> usize {
    let open = offers(a);
    open.iter().filter(|key| key.contains("answer-")).count()
}

#[test]
fn a_blank_book_moves_a_piece_and_shuts_a_crossing() {
    let mut a = super::who_answers::asking();
    boards(&mut a);
    by_keyboard(&mut a, "play-boards-add");
    a.number("play-boards-0-layouts-0-shape-columns", 3);
    a.number("play-boards-0-layouts-0-shape-rows", 2);
    a.words("play-boards-0-name", "Yard");
    a.click("board-0-at-floor/1,1");
    a.click("play-boards-0-edge-floor-2,1");
    a.words("play-boards-0-edges-0-name", "Gate");
    a.words("play-board-place-tags", "door, mud");
    a.click("play-boards-0-happens-add");
    a.click("play-boards-0-happens-0-when-stops");
    a.click("play-boards-0-happens-0-where-tag:mud");
    by_keyboard(&mut a, "play-boards-0-happens-0-piece-piece");
    a.shot(1280, 2400, "/tmp/board-page.png");
    let board = a.doc()["boards"][0].clone();
    assert_eq!(board["name"], "Yard");
    assert_eq!(
        board["layouts"][0]["shape"],
        json!({"kind": "squares", "columns": 3, "rows": 2})
    );
    assert_eq!(board["edges"][0]["open"], false, "{board}");
    assert_eq!(
        board["happens"],
        json!([{"id": "rule", "when": "stops", "tag": "mud", "piece": "piece",
            "procedure": "action-1"}])
    );
    // Another board has the same squares, and a press belongs to one of them.
    a.click("play-boards-add");
    a.click("play-boards-1-layouts-0-shape-diagonals-free");
    a.click("board-1-at-floor/2,2");
    assert!(a.shows("play-boards-1-edge-floor-1,1"), "a corner is a way");
    assert!(!a.shows("play-boards-0-edge-floor-1,2"));
    a.click("play-boards-1-remove");
    // Taken off again, it leaves nothing behind.
    a.click("play-boards-0-happens-0-remove");
    assert!(a.doc()["boards"][0]["happens"].is_null());
    assert!(a.doc()["journeys"].is_null(), "a board needs no journey");

    // One action moves the piece, and another opens and shuts the gate.
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.state.show_design(model::DesignTool::Engine);
    a.0.state.inspector.set_open(true);
    a.0.invalidate();
    settle(&mut a.0);
    press_on(&mut a, "procedure-action-1");
    press_on(&mut a, "engine-tab-steps");
    let first = a.doc()["procedures"][0]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    choose(&mut a, &format!("{AT}/add-step"), "board");
    press_on(&mut a, &format!("engine-step-{first}"));
    let step = format!("{AT}/steps/{first}");
    by_keyboard(&mut a, &format!("{step}/far"));
    by_keyboard(&mut a, &format!("{step}/far/spaces"));
    a.shot(1280, 1000, "/tmp/board-step.png");
    let made = a.doc()["procedures"][0]["steps"][first].clone();
    assert_eq!(made["op"], "board", "{made}");
    assert_eq!(made["piece"], "piece", "{made}");
    assert!(
        made["spaces"].is_object() && made["points"].is_null(),
        "{made}"
    );
    press_on(&mut a, "engine-proc-back");
    press_on(&mut a, "procedure-create");
    press_on(&mut a, "engine-tab-authority");
    press_on(&mut a, "role-true");
    press_on(&mut a, "engine-tab-steps");
    let other = "w3-asking-action-2";
    let at = a.doc()["procedures"][1]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    by_keyboard(&mut a, &format!("{other}/add-step"));
    by_keyboard(&mut a, &format!("{other}/add-step/board"));
    press_on(&mut a, &format!("engine-step-{at}"));
    choose(&mut a, &format!("{other}/steps/{at}/do"), "crossing");
    assert_eq!(
        a.doc()["procedures"][1]["steps"][at]["crossing"],
        "crossing"
    );

    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    boards(&mut a);
    a.topic("try");
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));
    a.click("play-try-start");
    // The gate is shut, so two steps reach A2 and B2.
    a.click("play-offer-action-1");
    assert_eq!(answers(&mut a), 2, "{}", told(&a));
    a.shot(1280, 1600, "/tmp/board-try.png");
    a.click("table-board-board-at-floor/1,2");
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
    assert_eq!(answers(&mut a), 0);
    // Open, it lets the next player reach two more places.
    a.click("play-try-seat-bo");
    a.click("play-offer-action-2");
    a.click("play-offer-action-1");
    assert_eq!(answers(&mut a), 3, "{}", told(&a));
    by_keyboard(&mut a, "table-board-board-at-floor/2,1");
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
    assert_eq!(answers(&mut a), 0);

    // At a real table, closed and opened again in the middle of the question.
    let shelf = super::super::seated::Folder::new();
    let kept = shelf.publish(a.0.state.open_book_doc().unwrap());
    let party: Vec<Value> = kept
        .characters
        .iter()
        .take(2)
        .map(|row| json!({"id": row["id"], "name": row["name"]}))
        .collect();
    let table = shelf.open(&kept.id, json!({"party": party}), 1);
    table.act("ada", "action-2", "gate").unwrap();
    table.act("ada", "action-1", "go").unwrap();
    let table = table.reload();
    let state = table.ask("ada", "/api/state", Value::Null).unwrap();
    let mut desk = super::super::playing(&state.to_string(), (1440.0, 900.0), 1.0);
    paint_studio(&mut desk, 1440, 900, "/tmp/board-desk.png");
    for (place, there) in [
        ("floor/2,1", true),
        ("floor/3,1", true),
        ("floor/3,2", false),
    ] {
        let key = format!("table-board-board-at-{place}");
        desk.find(&key).unwrap_or_else(|| panic!("missing {key}"));
        let rows = state["authored"]["actions"].as_array().unwrap();
        assert_eq!(rows.iter().any(|row| row["to"] == place), there, "{place}");
    }
}
