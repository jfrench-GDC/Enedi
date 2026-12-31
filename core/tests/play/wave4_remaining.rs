//! Seated remaining wave 4 documents: push die, trauma, clocks, harm, spends, auction, stuff, hunger.

use serde_json::json;

use crate::table::*;
use crate::written::*;

#[test]
fn push_pays_stress_and_rolls_the_extra_die() {
    let doc = book("fitd_push_die", json!({"rating": 2, "stress": 1}));
    assert_eq!(diagnose(&doc), json!([]));
    let made = run(
        &doc,
        "push",
        json!({}),
        json!({"force": {"die": [3, 6, 2]}, "actor": "ada"}),
    );
    assert_eq!(made["outputs"]["face"], 6);
    assert_eq!(made["outputs"]["stress"], 3);
    assert_eq!(*kept_by(&made, "ada", "mark"), 1);
    let refused = run(
        &book("fitd_push_die", json!({"stress": 8})),
        "push",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(refused["status"], "refused");
    assert_eq!(*kept_by(&refused, "ada", "stress"), 8);
}

#[test]
fn trauma_harm_and_clock_write_their_tracks() {
    let trauma = run(
        &book("fitd_trauma", json!({"stress": 9, "trauma": 0})),
        "trauma",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(trauma["outputs"]["trauma"], 1);
    assert_eq!(trauma["outputs"]["stress"], 0);
    let harm = run(
        &book("fitd_harm", json!({"level": 2})),
        "harm",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(harm["outputs"]["harm"], 2);
    let clock = run(
        &book("fitd_clock", json!({"ticks": 2})),
        "clock",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(clock["outputs"]["clock"], 2);
}

#[test]
fn gumshoe_spend_two_and_general_test() {
    let spent = run(
        &book("gumshoe_spend_two", json!({"rating": 3})),
        "spend",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(spent["status"], "completed");
    assert_eq!(*kept_by(&spent, "ada", "rating"), 1);
    let refused = run(
        &book("gumshoe_spend_two", json!({"rating": 1})),
        "spend",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(refused["status"], "refused");
    let tested = run(
        &book("gumshoe_test", json!({"rating": 4, "difficulty": 4})),
        "test",
        json!({}),
        json!({"force": {"die": [4]}, "actor": "ada"}),
    );
    assert_eq!(tested["outputs"]["total"], 5);
    assert!(tested["outputs"].on("success"));
}

#[test]
fn amber_auction_and_stuff_and_hunger_pool() {
    let auction = run(
        &book("amber_auction", json!({"bid": 2})),
        "auction",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(auction["outputs"]["rank"], 2);
    let stuff = run(
        &book("amber_stuff", json!({"stuff": 1})),
        "stuff",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(stuff["outputs"]["stuff"], 1);
    let hungry = run(
        &book("hunger", json!({"dice": 3, "hunger": 1, "difficulty": 8})),
        "hunger",
        json!({}),
        json!({"force": {"die": [2, 3], "blood": [6]}, "actor": "ada"}),
    );
    assert_eq!(hungry["captures"]["die"]["faces"], json!([2, 3]));
    assert_eq!(hungry["captures"]["blood"]["faces"], json!([6]));
    assert!(hungry["outputs"].on("success"));
    assert_eq!(hungry["outputs"]["successes"], 1);
    assert_eq!(*kept_by(&hungry, "ada", "hunger"), 1);
    let calm = run(
        &book("hunger", json!({"dice": 3, "hunger": 0, "difficulty": 8})),
        "hunger",
        json!({}),
        json!({"force": {"die": [2, 3, 6]}, "actor": "ada"}),
    );
    assert!(calm["outputs"].off("success"));
    let overflow = run(
        &book("hunger", json!({"dice": 3, "hunger": 5, "difficulty": 8})),
        "hunger",
        json!({}),
        json!({"force": {"blood": [6, 6, 6, 6, 6]}, "actor": "ada"}),
    );
    assert_eq!(overflow["captures"]["blood"]["faces"], json!([6, 6, 6]));
    assert!(!overflow["captures"].has("die"));
    assert_eq!(overflow["outputs"]["successes"], 3);
}
