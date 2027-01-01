//! Where a rule has to stop: an effect that runs out, a track that is full, and one die of many.

use serde_json::{json, Value};

use crate::projects::{action, adjust, book, published, resource, roll, total};
use crate::table::*;
use crate::written::in_case;

#[test]
fn an_effect_stops_after_the_rounds_it_was_given() {
    let ward = json!({
        "op": "effect",
        "id": "hex",
        "listen": "adjust",
        "resource": "harm",
        "add": 2,
        "duration": {"rounds": 2}
    });
    let authored = book(
        "hexed",
        json!([
            action("curse", json!([ward]), json!({})),
            action(
                "suffer",
                json!([adjust("harm", json!(1), json!({}))]),
                json!({})
            )
        ]),
        json!({"resources": [resource("harm", 0, 20, "personal", json!({}))]}),
    );
    let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
    table.play("curse", "ada", json!({}));
    let mut harm = 0;
    // Three a hit while the hex lasts, and one a hit when its two rounds are over.
    for hit in [3, 3, 1, 1] {
        table.play("suffer", "ada", json!({}));
        harm += hit;
        assert_eq!(table.balance("harm", "ada"), harm);
        table.engine.end_turn();
        table.reload();
    }
    assert_eq!(table.state()["effects"], json!([]));
    table.proof();
}

#[test]
fn a_track_stops_at_its_top() {
    let authored = book(
        "tide",
        json!([action(
            "rise",
            json!([{"op": "advance", "track": "tide", "amount": {"lit": 3}}]),
            json!({})
        )]),
        json!({
            "tracks": [
                {"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0, "owner": "personal"}
            ]
        }),
    );
    let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
    for level in [3, 4, 4] {
        table.play("rise", "ada", json!({}));
        assert_eq!(table.engine.track("ada", "tide"), level);
    }
    assert_eq!(table.engine.track("bo", "tide"), 0);
    table.proof();
}

#[test]
fn a_roll_counts_its_highest_or_its_lowest_die() {
    for (mode, counted) in [("highest", 5), ("lowest", 2), ("sum", 10)] {
        let _case = in_case(json!({"mode": mode}));
        let authored = book(
            "bones",
            json!([action(
                "throw",
                json!([
                    roll("bones", 6, 3, json!({"mode": mode})),
                    adjust("tally", total("bones", "successes"), json!({}))
                ]),
                json!({})
            )]),
            json!({"resources": [resource("tally", 0, 20, "personal", json!({}))]}),
        );
        let table = published(&authored, [3, 5, 2].into(), &Value::Null, &Value::Null);
        table.play("throw", "ada", json!({}));
        assert_eq!(table.balance("tally", "ada"), counted);
        table.proof();
    }
}
