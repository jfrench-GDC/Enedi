//! M17. A blank book gets an opponent that plays by itself, by pointer and by
//! keyboard, and the table says what it did and why.
use super::scoring::{by_keyboard, earning};
use super::*;

const AT: &str = "play-opponents-0";

#[test]
fn a_blank_book_gets_an_opponent_that_plays_by_itself() {
    let mut a = earning();
    a.tab("tracks");
    a.click("definition-asking-resources-resource-1-visibility-public");
    a.tab("play");
    a.topic("opponents");
    a.shot(1280, 1000, "/tmp/opponents-empty.png");
    by_keyboard(&mut a, "play-opponents-add");
    a.words(&format!("{AT}-label"), "Raider");
    a.click(&format!("{AT}-starts-resource-1"));
    a.click(&format!("{AT}-shows-resource-1"));
    a.click(&format!("{AT}-out_at"));
    a.words(&format!("{AT}-rules-0-label"), "Loot");
    by_keyboard(&mut a, &format!("{AT}-rules-0-does-action-1"));
    a.click(&format!("{AT}-rules-0-aims-from-everyone"));
    a.click(&format!("{AT}-rules-0-aims-by-add"));
    a.click(&format!("{AT}-rules-0-aims-ties-chance"));
    a.number(&format!("{AT}-rules-0-most"), 2);
    a.shot(1280, 3000, "/tmp/opponents-page.png");
    a.shot(760, 3600, "/tmp/opponents-narrow.png");
    assert!(
        a.shows("play-opponents-problem-0"),
        "no phase is theirs yet"
    );
    by_keyboard(&mut a, "play-opponents-phase");
    assert!(!a.shows("play-opponents-problem-0"));

    assert_eq!(
        a.doc()["opponents"],
        json!([{
            "id": "opponent", "label": "Raider",
            "starts": {"resource-1": {"lit": 1}},
            "shows": ["resource-1"],
            "out_at": {"resource": "resource-1", "at": 0},
            "rules": [{"id": "rule", "label": "Loot", "does": "action-1", "most": 2,
                "aims": {"from": "everyone", "ties": "chance",
                    "by": [{"of": {"item": "resource.resource-1"}, "order": "lowest"}]}}],
        }])
    );
    let phases = a.doc()["turns"]["phases"].clone();
    assert_eq!(
        phases.as_array().unwrap().last().unwrap()["who"],
        "opponents"
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    a.topic("try");
    a.click("play-try-start");
    for seat in ["ada", "bo", "cy"] {
        a.click(&format!("play-try-seat-{seat}"));
        a.click("play-offer-end-turn");
        assert!(!told(&a).contains("Refused"), "{seat}: {}", told(&a));
    }
    a.shot(1280, 1400, "/tmp/opponents-table.png");
    let seen = told(&a);
    assert!(seen.contains("Raider: Loot, at "), "{seen}");
    assert!(a.0.a11y_json().contains("Raider: Coin 1"));
}

#[test]
fn an_opponent_takes_turns_among_the_players_or_comes_out_again() {
    let mut a = earning();
    a.topic("opponents");
    a.click("play-opponents-add");
    a.click(&format!("{AT}-rules-0-does-action-1"));
    a.click(&format!("{AT}-plays-all"));
    a.click(&format!("{AT}-otherwise-action-1"));
    a.topic("turns");
    a.click("play-turns-phases-0");
    a.click("play-turns-phases-0-opponents");
    assert_eq!(a.doc()["turns"]["phases"][0]["opponents"], true);
    a.click("play-turns-phases-0-who-opponents");
    assert!(a.doc()["turns"]["phases"][0]["opponents"].is_null());
    assert_eq!(a.doc()["turns"]["phases"][0]["who"], "opponents");
    a.topic("opponents");
    assert_eq!(a.doc()["opponents"][0]["plays"], "all");
    a.click(&format!("{AT}-remove"));
    assert!(a.doc().get("opponents").is_none());
}
