//! M19. A blank book says what lasts, and an adventure leads to the next one.
use super::*;

const PLACE: &str = "id: TITLE
title: TITLE
ruleset: BOOK
starting_location: gate
locations:
  - id: gate
    name: Gate
party:
  - id: ada
    name: Ada
";

#[test]
fn a_blank_book_says_what_lasts_and_an_adventure_says_what_comes_next() {
    let mut a = Author::blank("Trading", &["Ada", "Bo"]);
    a.tab("tracks");
    let coin = a.value("resource", "Coin", 9, 2, false);
    let ore = a.value("resource", "Ore", 9, 0, false);
    a.tab("play");
    a.topic("lasting");
    for id in [&coin, &ore, &ore] {
        a.click(&format!("play-lasting-numbers-{id}"));
    }
    a.click("play-lasting-people");
    a.click("play-lasting-retired");
    assert_eq!(
        a.doc()["lasting"],
        json!({"numbers": [coin], "people": true, "retired": true})
    );
    assert!(a.doc()["journeys"].is_null());
    a.shot(1280, 1000, "/tmp/lasting.png");

    let folder = std::env::temp_dir().join(format!("trading-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let book = a.0.state.book.clone().unwrap();
    for name in ["valley", "hills"] {
        let path = folder.join(format!("{name}.yaml"));
        let words = PLACE.replace("TITLE", name).replace("BOOK", &book);
        std::fs::write(&path, words).unwrap();
        if name == "hills" {
            // With nowhere to go yet, the page says what to make first.
            assert!(a.0.find("play-next-none").is_some());
        }
        let scene = crate::catalog::read_scenario(&path).expect("a readable adventure");
        a.0.state.scenarios.push(scene);
        a.0.state.dirty = false;
        a.0.state.open_scenario_board("valley");
        a.0.state.set_section(model::Section::Rules.index());
        a.0.invalidate();
        settle(&mut a.0);
        a.topic("next");
    }
    // The way is added from the keyboard, and the rest by pointer.
    who_answers::by_keyboard(&mut a.0, "play-next-add");
    a.words("play-next-0-label", "");
    a.words("play-next-0-label", "Into the hills");
    a.click("play-next-0-after-won");
    a.click("play-next-0-needs-add");
    a.number("play-next-0-needs-0-than", 3);
    a.click("play-next-0-who-everyone");
    a.shot(1280, 1000, "/tmp/next.png");
    a.shot(760, 1200, "/tmp/next-narrow.png");
    let scene = a.0.state.open_scenario().unwrap();
    let count = json!({"ref": format!("resource.{coin}")});
    assert_eq!(
        scene.play["next"],
        json!([{"id": "way", "to": "hills", "label": "Into the hills", "after": ["won"],
            "who": "everyone", "needs": [{"count": count, "is": "at_least", "than": 3}]}])
    );
    let saved = crate::catalog::apply_board_in(scene, false, false, &folder).unwrap();
    assert_eq!(saved["ok"], true, "{saved}");
    let again = crate::catalog::read_scenario(&folder.join("valley.yaml")).unwrap();
    assert_eq!(again.play, scene.play, "it saves and opens the same");
    a.click("play-next-0-remove");
    assert!(
        a.0.state
            .open_scenario()
            .unwrap()
            .play
            .get("next")
            .is_none()
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// Whoever runs the table sees each way that is open once the game is over.
#[test]
fn the_end_of_a_scenario_offers_the_ways_on() {
    let state = json!({
        "scenario": "Valley", "ruleset": "trading", "seat": "ada", "status": "won",
        "location": {"name": "Gate", "description": "", "exits": []},
        "pc": {"name": "Ada"}, "party": [{"id": "ada"}],
        "next": [{"id": "up", "label": "Into the hills"}, {"id": "down", "label": "Down the river"}],
        "authored": {"actions": [], "resources": [], "tracks": []}, "transcript": []
    });
    let mut rt = super::super::playing(&state.to_string(), (1440.0, 900.0), 1.0);
    assert!(rt.find("desk-next-up").is_some() && rt.find("desk-next-down").is_some());
    paint_studio(&mut rt, 1440, 900, "/tmp/next-table.png");
}
