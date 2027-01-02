//! M15 part B. A blank book gets a board, a way across it and a crossing that
//! shuts, by pointer and by keyboard, and two seats move on it.
use super::*;

const AT: &str = "w3-asking-action-1";

/// Reach a control with the Tab key alone, and press it.
fn by_keyboard(a: &mut Author, key: &str) {
    with(a, key, rune::Key::Enter);
}

/// A switch turns with the space bar.
fn flip(a: &mut Author, key: &str) {
    with(a, key, rune::Key::Text(" ".into()));
}

fn with(a: &mut Author, key: &str, how: rune::Key) {
    for _ in 0..400 {
        if a.0.presented_focus_key() == Some(key) {
            press(&mut a.0, how);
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

/// Open the Engine page on the one action, and add a step on the board.
fn board_step(a: &mut Author, does: &str) -> (String, usize) {
    a.0.set_viewport((1200.0, 2400.0), 1.0);
    a.0.state.show_design(model::DesignTool::Engine);
    a.0.state.inspector.set_open(true);
    a.0.invalidate();
    settle(&mut a.0);
    if a.0.find(&format!("{AT}/add-step")).is_none() {
        press_on(a, "procedure-action-1");
        press_on(a, "engine-tab-steps");
    }
    let at = a.doc()["procedures"][0]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    by_keyboard(a, &format!("{AT}/add-step"));
    by_keyboard(a, &format!("{AT}/add-step/board"));
    by_keyboard(a, &format!("engine-step-{at}"));
    let step = format!("{AT}/steps/{at}");
    pick(a, &format!("{step}/do"), does);
    (step, at)
}

fn pick(a: &mut Author, key: &str, id: &str) {
    by_keyboard(a, key);
    by_keyboard(a, &format!("{key}/{id}"));
}

#[test]
fn a_blank_book_places_a_worker_and_sends_the_last_one_home() {
    let mut a = super::who_answers::asking();
    boards(&mut a);
    a.click("play-boards-add");
    a.number("play-boards-0-layouts-0-shape-columns", 3);
    a.number("play-boards-0-layouts-0-shape-rows", 1);
    a.click("board-0-at-floor/1,1");
    a.click("play-board-place-starts-piece");
    a.click("board-0-at-floor/3,1");
    a.words("play-board-place-tags", "slot");
    a.click("play-boards-0-pieces-0-blocks-nothing");

    // First whoever is there goes home and is paid, and then the worker comes.
    let (take, first) = board_step(&mut a, "take");
    pick(&mut a, &format!("{take}/whose"), "others");
    pick(&mut a, &format!("{take}/from/place"), "tag:slot");
    flip(&mut a, &format!("{take}/all"));
    a.shot(1280, 1300, "/tmp/board-take.png");
    by_keyboard(&mut a, &format!("{AT}/add-step"));
    by_keyboard(&mut a, &format!("{AT}/add-step/adjust"));
    by_keyboard(&mut a, &format!("engine-step-{}", first + 1));
    let taken = a.doc()["procedures"][0]["steps"][first]["as"].clone();
    let pay = format!("{AT}/steps/{}", first + 1);
    let whose = format!("asked/{}/theirs", taken.as_str().unwrap());
    pick(&mut a, &format!("{pay}/target"), &whose);
    let (put, last) = board_step(&mut a, "put");
    pick(&mut a, &format!("{put}/to/place"), "tag:slot");
    a.shot(1280, 1300, "/tmp/board-put.png");
    let steps = a.doc()["procedures"][0]["steps"].clone();
    assert_eq!(steps[first]["from"], json!({"tag": "slot"}), "{steps}");
    assert_eq!(steps[first]["all"], true);
    assert_eq!(steps[first + 1]["target"]["gave"], "theirs", "{steps}");
    assert_eq!(steps[last]["to"], json!({"tag": "slot"}), "{steps}");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    boards(&mut a);
    a.topic("try");
    a.click("play-try-start");
    for seat in ["ada", "bo"] {
        a.click(&format!("play-try-seat-{seat}"));
        a.click("play-offer-action-1");
        assert!(!told(&a).contains("Refused"), "{seat}: {}", told(&a));
    }
    a.click("play-try-seat-ada");
    a.shot(1280, 1300, "/tmp/board-worker.png");
}

#[test]
fn a_step_says_how_near_a_piece_has_to_be() {
    let mut a = super::who_answers::asking();
    boards(&mut a);
    a.click("play-boards-add");
    let (push, at) = board_step(&mut a, "push");
    flip(&mut a, &format!("{push}/from/near/sees"));
    flip(&mut a, &format!("{push}/toward"));
    pick(&mut a, &format!("{push}/spaces/form"), "pieces");
    pick(&mut a, &format!("{push}/spaces/pieces/whose"), "anyone");
    a.shot(1280, 2000, "/tmp/board-push.png");
    let step = a.doc()["procedures"][0]["steps"][at].clone();
    let near = json!({"of": "piece", "least": 1, "most": 1, "sees": true});
    assert_eq!(step["from"]["near"], near, "{step}");
    assert_eq!(step["toward"], true, "{step}");
    let count = json!({"board": "board", "whose": "anyone"});
    assert_eq!(step["spaces"]["pieces"], count, "{step}");
    pick(&mut a, &format!("{push}/from/near"), "here");
    let step = a.doc()["procedures"][0]["steps"][at].clone();
    assert_eq!(step["from"], json!({"near": {"most": 0}}), "{step}");
    pick(&mut a, &format!("{push}/from/near"), "");
    let step = a.doc()["procedures"][0]["steps"][at].clone();
    assert!(step["from"].is_null(), "{step}");
    let (jump, at) = board_step(&mut a, "jump");
    flip(&mut a, &format!("{jump}/capture"));
    let step = a.doc()["procedures"][0]["steps"][at].clone();
    assert_eq!(step["capture"], true, "{step}");
    let (turn, at) = board_step(&mut a, "become");
    pick(&mut a, &format!("{turn}/piece"), "");
    let step = a.doc()["procedures"][0]["steps"][at].clone();
    assert!(step["piece"].is_null() && step["into"] == "piece", "{step}");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
}

#[test]
fn a_blank_book_scores_whoever_holds_most_of_a_region() {
    let mut a = super::who_answers::asking();
    boards(&mut a);
    a.click("play-boards-add");
    a.number("play-boards-0-layouts-0-shape-columns", 3);
    a.number("play-boards-0-layouts-0-shape-rows", 1);
    a.click("board-0-at-floor/1,1");
    a.click("play-board-place-starts-piece");
    // A new region takes the places that are pressed next, until the author is done.
    by_keyboard(&mut a, "play-boards-0-regions-add");
    a.words("play-boards-0-regions-0-name", "Harbour");
    a.number("play-boards-0-regions-0-worth", 4);
    for place in ["2,1", "3,1", "1,1", "1,1"] {
        a.click(&format!("board-0-at-floor/{place}"));
    }
    a.shot(1280, 2000, "/tmp/board-region.png");
    flip(&mut a, "play-boards-0-regions-0-paint");
    a.click("board-0-at-floor/1,1");
    let region = a.doc()["boards"][0]["regions"][0].clone();
    let places = json!(["floor/2,1", "floor/3,1"]);
    assert_eq!(region["places"], places, "{region}");
    assert_eq!(region["worth"], 4);

    let (put, _) = board_step(&mut a, "put");
    pick(&mut a, &format!("{put}/to/place"), "region:region");
    let add = |a: &mut Author, op: &str| {
        let at = a.doc()["procedures"][0]["steps"]
            .as_array()
            .map_or(0, Vec::len);
        pick(a, &format!("{AT}/add-step"), op);
        by_keyboard(a, &format!("engine-step-{at}"));
        (format!("{AT}/steps/{at}"), at)
    };
    let (found, at) = add(&mut a, "gather");
    if a.doc()["procedures"][0]["steps"][at]["from"] != "everyone" {
        a.click(&format!("{found}/from-everyone"));
        a.click(&format!("{found}/from-others"));
    }
    if a.0.find(&format!("{found}/by/form")).is_none() {
        by_keyboard(&mut a, &format!("{found}/by"));
    }
    let by = format!("{found}/by");
    pick(&mut a, &format!("{by}/form"), "pieces");
    pick(&mut a, &format!("{by}/pieces/measure"), "route");
    flip(&mut a, &format!("{by}/pieces/through-on"));
    let step = a.doc()["procedures"][0]["steps"][at].clone();
    assert_eq!(step["by"]["pieces"]["through"], json!({}), "{step}");
    pick(&mut a, &format!("{by}/pieces/measure"), "full");
    pick(&mut a, &format!("{by}/pieces/measure"), "pieces");
    pick(&mut a, &format!("{by}/pieces/whose"), "each");
    pick(&mut a, &format!("{by}/pieces/where/place"), "region:region");
    a.shot(1280, 2200, "/tmp/board-most.png");
    let step = a.doc()["procedures"][0]["steps"][at].clone();
    let count = json!({"pieces": {"board": "board", "whose": "each",
        "where": {"region": "region"}}});
    assert_eq!(step["by"], count, "{step}");
    let (pay, _) = add(&mut a, "adjust");
    let name = step["as"].as_str().unwrap();
    pick(&mut a, &format!("{pay}/target"), &format!("picked/{name}/"));
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
}

#[test]
fn a_blank_book_lays_tiles_that_match_and_turns_one() {
    let mut a = super::who_answers::asking();
    boards(&mut a);
    a.click("play-boards-add");
    by_keyboard(&mut a, "play-boards-0-layouts-0-kind-tiles");
    a.number("play-boards-0-layouts-0-shape-columns", 3);
    a.number("play-boards-0-layouts-0-shape-rows", 3);
    by_keyboard(&mut a, "play-boards-0-tiles-add");
    a.words("play-boards-0-tiles-0-name", "Bend");
    a.words("play-boards-0-tiles-0-spots-0-name", "Road");
    a.words(
        "play-board-place-play-boards-0-tiles-0-spots-0-tags",
        "road",
    );
    a.words("play-board-place-play-boards-0-tiles-0-side-0", "road");
    a.words("play-board-place-play-boards-0-tiles-0-side-1", "road");
    a.click("play-boards-0-tiles-add");
    a.words("play-board-place-play-boards-0-tiles-1-side-2", "river");
    a.words("play-board-place-play-boards-0-tiles-1-side-2", "");
    a.click("board-0-at-floor/2,2");
    by_keyboard(&mut a, "play-board-place-tile-tile");
    a.click("play-board-place-turn");
    // The place on the tile takes the piece that begins there.
    a.click("board-0-at-floor/start.spot");
    a.click("play-board-place-starts-piece");
    a.shot(1280, 2600, "/tmp/board-tiles.png");
    let board = a.doc()["boards"][0].clone();
    assert_eq!(board["layouts"][0]["shape"]["sides"], "match", "{board}");
    assert_eq!(
        board["laid"],
        json!([{"id": "start", "tile": "tile", "layout": "floor", "column": 2, "row": 2,
            "turn": 1}])
    );
    assert_eq!(board["tiles"][0]["ports"].as_array().unwrap().len(), 2);
    assert!(board["tiles"][1]["ports"].is_null(), "{board}");
    assert_eq!(board["pieces"][0]["start"], json!(["floor/start.spot"]));

    let (lay, at) = board_step(&mut a, "lay");
    pick(&mut a, &format!("{lay}/beside/place"), "tag:road");
    let (turn, next) = board_step(&mut a, "turn");
    flip(&mut a, &format!("{turn}/far"));
    flip(&mut a, &format!("{turn}/optional"));
    a.shot(1280, 1300, "/tmp/board-lay.png");
    let steps = a.doc()["procedures"][0]["steps"].clone();
    assert_eq!(steps[at]["tile"], "tile", "{steps}");
    assert_eq!(steps[at]["beside"], json!({"tag": "road"}), "{steps}");
    assert!(steps[next]["spaces"].is_object(), "{steps}");
    flip(&mut a, &format!("{turn}/far"));
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    boards(&mut a);
    a.topic("try");
    a.click("play-try-start");
    a.click("play-offer-action-1");
    assert!(answers(&mut a) >= 2, "{}", told(&a));
    a.shot(1280, 1300, "/tmp/board-lay-try.png");
    a.click("table-board-board-at-floor/3,2");
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
}

#[test]
fn a_blank_book_joins_places_by_ways_and_draws_hexes() {
    let mut a = super::who_answers::asking();
    boards(&mut a);
    a.click("play-boards-add");
    by_keyboard(&mut a, "play-boards-0-layouts-0-kind-points");
    a.click("play-boards-0-layouts-0-spots-add");
    a.click("play-boards-0-layouts-0-spots-add");
    a.words("play-board-place-name", "Mill");
    a.number("play-board-place-across", 3);
    a.number("play-board-place-down", 2);
    let mill = a.doc()["boards"][0]["layouts"][0]["spots"][2].clone();
    assert_eq!(mill["drawn"], json!([3, 2]), "{mill}");
    // From the mill to the first place, and on by another part of the board.
    flip(&mut a, "play-board-place-way");
    a.click("board-0-at-floor/place");
    a.click("play-boards-0-layouts-add");
    by_keyboard(&mut a, "play-boards-0-layouts-1-kind-hexes");
    a.click("board-0-at-floor/place");
    flip(&mut a, "play-board-place-way");
    a.click("board-0-at-floor-2/2,2");
    a.words("play-boards-0-links-0-name", "Stairs");
    a.click("play-boards-0-links-0-one_way");
    a.shot(1280, 2600, "/tmp/board-points.png");
    let board = a.doc()["boards"][0].clone();
    let lanes = &board["layouts"][0]["shape"]["lanes"];
    assert_eq!(lanes.as_array().unwrap().len(), 1, "{board}");
    assert_eq!(
        board["links"],
        json!([{"id": "way", "name": "Stairs", "from": "floor/place", "to": "floor-2/2,2",
            "one_way": true}])
    );
    // A hex has six ways out.
    a.click("board-0-at-floor-2/3,3");
    let found = a.keys("play-boards-0-edge-floor-2-");
    assert_eq!(found.len(), 6, "{found:?}");
    a.click("board-0-at-floor/place");
    a.click("play-board-place-remove");
    let board = a.doc()["boards"][0].clone();
    assert_eq!(board["links"], json!([]), "{board}");
    assert_eq!(board["layouts"][0]["shape"]["lanes"], json!([]), "{board}");
    board_step(&mut a, "move");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
}

#[test]
fn a_blank_book_lets_a_piece_face_aim_and_breathe_fire() {
    let mut a = super::who_answers::asking();
    boards(&mut a);
    a.click("play-boards-add");
    a.click("board-0-at-floor/1,1");
    a.click("play-board-place-starts-piece");
    a.click("board-0-at-floor/3,1");
    a.click("play-board-place-starts-piece");
    a.click("board-0-at-floor/2,1");
    a.number("play-board-place-cover", 2);
    flip(&mut a, "play-board-place-opaque");
    flip(&mut a, "play-board-place-opaque");
    a.click("play-boards-0-edge-floor-2,2");
    a.click("play-boards-0-edges-0-sees-always");
    a.number("play-boards-0-edges-0-cover", 1);
    flip(&mut a, "play-boards-0-pieces-0-faces");
    by_keyboard(&mut a, "play-boards-0-pieces-0-facing-1");
    a.shot(1280, 2600, "/tmp/board-faces.png");
    let board = a.doc()["boards"][0].clone();
    assert_eq!(board["pieces"][0]["facing"], 1, "{board}");
    let place = board["layouts"][0]["spots"].as_array().unwrap();
    assert!(place.iter().any(|row| row["cover"] == 2), "{board}");
    assert_eq!(board["edges"][0]["sees"], "always", "{board}");

    let (aim, at) = board_step(&mut a, "aim");
    pick(&mut a, &format!("{aim}/from/near/arc"), "front");
    pick(&mut a, &format!("{aim}/from/near/flank"), "back");
    a.shot(1280, 1500, "/tmp/board-aim.png");
    let (sweep, next) = board_step(&mut a, "sweep");
    pick(&mut a, &format!("{sweep}/area"), "cone");
    flip(&mut a, &format!("{sweep}/sees"));
    pick(&mut a, &format!("{sweep}/to/near/arc"), "ahead");
    a.shot(1280, 1500, "/tmp/board-sweep.png");
    let (take, last) = board_step(&mut a, "take");
    pick(&mut a, &format!("{take}/from/place"), "area");
    let (drive, way) = board_step(&mut a, "drive");
    pick(&mut a, &format!("{drive}/way"), "left");
    pick(&mut a, &format!("{drive}/way-0"), "back");
    board_step(&mut a, "face");
    let steps = a.doc()["procedures"][0]["steps"].clone();
    assert_eq!(steps[at]["from"]["near"]["arc"], "front", "{steps}");
    assert_eq!(steps[at]["from"]["near"]["flank"], "back", "{steps}");
    assert_eq!(steps[next]["to"]["near"]["arc"], "ahead", "{steps}");
    assert_eq!(steps[next]["sees"], true, "{steps}");
    assert_eq!(steps[last]["from"], json!({"area": "last"}), "{steps}");
    assert_eq!(steps[way]["way"], json!(["back", "left"]), "{steps}");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
}

#[test]
fn a_blank_book_hides_a_piece_and_looks_for_it() {
    let mut a = super::who_answers::asking();
    boards(&mut a);
    a.click("play-boards-add");
    a.number("play-boards-0-layouts-0-shape-columns", 4);
    a.number("play-boards-0-layouts-0-shape-rows", 2);
    flip(&mut a, "play-boards-0-sight");
    a.number("play-boards-0-sight-range", 1);
    flip(&mut a, "play-boards-0-sight-ground");
    flip(&mut a, "play-boards-0-pieces-0-hidden");
    a.click("board-0-at-floor/4,2");
    a.click("play-board-place-starts-piece");
    a.click("board-0-at-floor/3,1");
    a.words("play-board-place-name", "Vault");
    let board = a.doc()["boards"][0].clone();
    assert_eq!(
        board["sight"],
        json!({"range": 1, "ground": true}),
        "{board}"
    );
    assert_eq!(board["pieces"][0]["hidden"], true, "{board}");
    let (seek, at) = board_step(&mut a, "seek");
    flip(&mut a, &format!("{seek}/trail"));
    a.shot(1280, 1300, "/tmp/board-seek.png");
    let (show, next) = board_step(&mut a, "show");
    flip(&mut a, &format!("{show}/far"));
    board_step(&mut a, "conceal");
    board_step(&mut a, "expose");
    let steps = a.doc()["procedures"][0]["steps"].clone();
    assert_eq!(steps[at]["trail"], true, "{steps}");
    assert!(steps[next]["spaces"].is_object(), "{steps}");
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    boards(&mut a);
    a.topic("try");
    a.click("play-try-start");
    a.click("play-offer-action-1");
    // She can look only at the ground that she knows.
    assert_eq!(answers(&mut a), 4, "{}", told(&a));
    a.shot(1280, 1300, "/tmp/board-fog.png");
    a.click("table-board-board-at-floor/2,1");
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
}
