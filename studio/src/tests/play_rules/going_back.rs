//! M19. A blank book lets its table go back, and the table asks everybody.
use super::who_answers::{AT, asking, by_keyboard, choose, press_on, reach_and};
use super::*;

#[test]
fn a_blank_book_says_when_a_table_can_go_back() {
    let mut a = Author::blank("Expedition", &["Ada", "Bo"]);
    a.tab("play");
    a.topic("moments");
    // By keyboard first, and then by pointer.
    reach_and(&mut a.0, "play-moments-on", rune::Key::Text(" ".into()));
    assert_eq!(a.doc()["moments"], json!({"at": "place"}));
    assert!(a.0.find("play-moments-at-turn").is_none(), "no turns yet");
    reach_and(&mut a.0, "play-moments-on", rune::Key::Text(" ".into()));
    assert!(a.0.find("play-moments-at-place").is_none());
    a.topic("turns");
    a.click("play-turns-add");
    a.topic("moments");
    a.click("play-moments-on");
    assert_eq!(a.doc()["moments"]["at"], "turn");
    a.click("play-moments-at-round");
    a.number("play-moments-keep", 5);
    a.click("play-moments-agree-most");
    by_keyboard(&mut a.0, "play-moments-dice-same");
    a.click("play-moments-secrets-close");
    assert_eq!(
        a.doc()["moments"],
        json!({"at": "round", "keep": 5, "agree": "most", "dice": "same", "secrets": "close"})
    );
    assert_eq!(a.problems(), 0);
    a.shot(1280, 1000, "/tmp/moments.png");
    a.shot(760, 1100, "/tmp/moments-narrow.png");
    // Without the turns it goes by, the page says what is missing.
    a.topic("turns");
    a.click("play-turns-phases-0-remove");
    a.topic("moments");
    assert!(a.0.find("play-moments-problem-0").is_some());
}

#[test]
fn an_action_closes_the_moments_before_it() {
    let mut a = asking();
    let first = a.doc()["procedures"][0]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "moment");
    press_on(rt, &format!("engine-step-{first}"));
    choose(rt, &format!("{AT}/steps/{first}/do"), "close");
    assert_eq!(
        a.doc()["procedures"][0]["steps"][first],
        json!({"op": "moment", "do": "close"})
    );
    a.shot(1280, 1000, "/tmp/moment-step.png");
}

fn shown(rewind: Value, status: &str) -> rune::Runtime<Studio> {
    let state = json!({
        "scenario": "The pass", "ruleset": "expedition", "seat": "ada", "status": status,
        "location": {"name": "Camp", "description": "", "exits": []},
        "pc": {"name": "Ada"}, "party": [{"id": "ada"}, {"id": "bo"}], "rewind": rewind,
        "authored": {"actions": [], "resources": [], "tracks": []}, "transcript": []
    });
    super::super::playing(&state.to_string(), (1440.0, 900.0), 1.0)
}

#[test]
fn a_player_picks_a_moment_and_the_others_answer() {
    let list = json!([
        {"id": "moment-1", "label": "The start", "shut": true},
        {"id": "moment-2", "label": "Round 2"}
    ]);
    for (status, path) in [
        ("active", "/tmp/back-list.png"),
        ("lost", "/tmp/back-over.png"),
    ] {
        let mut rt = shown(json!({"list": list}), status);
        assert!(rt.find("back-to-moment-2").is_none());
        press_on(&mut rt, "back-list");
        assert!(rt.find("back-to-moment-1").is_some() && rt.find("back-to-moment-2").is_some());
        paint_studio(&mut rt, 1440, 900, path);
    }
    let ask = |mine: bool, ends: bool| {
        json!({"list": list, "ask": {"label": "Round 2", "by": "Bo", "waits": ["Ada"],
            "mine": mine, "ends": ends}})
    };
    let mut rt = shown(ask(true, false), "active");
    assert!(rt.find("back-agree").is_some() && rt.find("back-refuse").is_some());
    paint_studio(&mut rt, 1440, 900, "/tmp/back-ask.png");
    let rt = shown(ask(false, true), "active");
    assert!(rt.find("back-agree").is_none() && rt.find("back-end").is_some());
    let rt = shown(ask(false, false), "active");
    assert!(rt.find("back-asks").is_some() && rt.find("back-end").is_none());
}
