//! Requirement 18. Dice and pools, one live case per clause.

use serde_json::{json, Value};

use crate::projects::action;
use crate::projects::adjust;
use crate::projects::book;
use crate::projects::branch;
use crate::projects::calc;
use crate::projects::lit;
use crate::projects::published;
use crate::projects::ref_to;
use crate::projects::refused_publication;
use crate::projects::resource;
use crate::projects::roll;
use crate::projects::total;
use crate::table::*;
use crate::written::*;

/// A named die. Each face is a value and its weight; null is blank.
fn die(name: &str, faces: &Value) -> Value {
    let value = |face: &Value| match face {
        Value::Null => json!("blank"),
        Value::String(symbol) => json!({"symbol": symbol}),
        number => json!({"number": number}),
    };
    let faces = faces.rows().iter();
    let faces = faces.map(|row| json!({"value": value(&row[0]), "weight": row[1]}));
    json!({"id": name, "label": capital(name), "faces": list(faces)})
}

fn omen() -> Value {
    die(
        "omen",
        &json!([["skull", 1], ["star", 1], [null, 1], [9, 1]]),
    )
}

fn shown(roll_name: &str, symbol: &str) -> Value {
    json!({"read": roll_name, "reading": "symbols", "at": lit(json!(symbol))})
}

fn game(name: &str, steps: &Value, resources: &Value, dice: &Value) -> Value {
    book(
        name,
        json!([action("throw", steps, json!({}))]),
        json!({
            "resources": list(resources.rows().iter().map(|row| resource(row.s(), 0, 99, "personal", json!({})))),
            "instruments": dice.clone()
        }),
    )
}

#[test]
fn requirement_18_standard_and_custom_dice() {
    for sides in [4, 6, 20] {
        let authored = game(
            "plain",
            &json!([
                roll("die", sides, 1, json!({})),
                adjust("score", total("die", "sum"), json!({}))
            ]),
            &json!(["score"]),
            &json!([]),
        );
        {
            let _case = in_case(json!({"sides": sides}));
            {
                let table = published(
                    &authored,
                    Dice::Faces(vec![sides]),
                    &Value::Null,
                    &Value::Null,
                );
                table.play("throw", "ada", json!({}));
                assert_eq!(table.balance("score", "ada"), sides);
                table.proof();
            }
        }
    }
    let authored = game(
        "custom",
        &json!([
            roll("die", 6, 1, json!({"instrument": "odd"})),
            adjust("score", total("die", "sum"), json!({}))
        ]),
        &json!(["score"]),
        &json!([die("odd", &json!([[11, 1], [22, 1], [33, 1]]))]),
    );
    for (ticket, face) in [(1, 11), (2, 22), (3, 33)] {
        {
            let _case = in_case(json!({"face": face}));
            {
                let table = published(
                    &authored,
                    Dice::Faces(vec![ticket]),
                    &Value::Null,
                    &Value::Null,
                );
                table.play("throw", "ada", json!({}));
                assert_eq!(table.balance("score", "ada"), face);
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_18_weighted_faces() {
    let authored = game(
        "loaded",
        &json!([
            roll("die", 6, 1, json!({"instrument": "loaded"})),
            adjust("score", total("die", "sum"), json!({}))
        ]),
        &json!(["score"]),
        &json!([die("loaded", &json!([[1, 3], [7, 1]]))]),
    );
    let mut seen = json!([]);
    for ticket in [1, 2, 3, 4] {
        {
            let table = published(
                &authored,
                Dice::Faces(vec![ticket]),
                &Value::Null,
                &Value::Null,
            );
            table.play("throw", "ada", json!({}));
            seen.push(table.balance("score", "ada"));
            table.proof();
        }
    }
    assert_eq!(seen, json!([1, 1, 1, 7]));
    let broken = game(
        "loaded",
        &json!([roll("die", 6, 1, json!({"instrument": "loaded"}))]),
        &json!(["score"]),
        &json!([die("loaded", &json!([[1, 0]]))]),
    );
    assert!(refused_publication(&broken)
        .rows()
        .iter()
        .any(|row| row.has("weight of at least 1")));
}

#[test]
fn requirement_18_symbols_and_blanks() {
    let authored = game(
        "omens",
        &json!([
            roll("die", 6, 4, json!({"instrument": "omen"})),
            adjust("skulls", shown("die", "skull"), json!({})),
            adjust("blanks", shown("die", "blank"), json!({})),
            adjust("score", total("die", "sum"), json!({}))
        ]),
        &json!(["skulls", "blanks", "score"]),
        &json!([omen()]),
    );
    {
        let table = published(
            &authored,
            Dice::Faces(vec![1, 3, 1, 4]),
            &Value::Null,
            &Value::Null,
        );
        table.play("throw", "ada", json!({}));
        assert_eq!(
            list(
                ["skulls", "blanks", "score"]
                    .into_iter()
                    .map(|n| table.balance(n, "ada"))
            ),
            json!([2, 1, 9])
        );
        table.proof();
    }
    let nameless = game(
        "omens",
        &json!([
            roll("die", 6, 1, json!({"instrument": "omen"})),
            adjust(
                "score",
                json!({"read": "die", "reading": "symbols"}),
                json!({})
            )
        ]),
        &json!(["score"]),
        &json!([omen()]),
    );
    assert!(refused_publication(&nameless)
        .rows()
        .iter()
        .any(|row| row.has("name the symbol")));
}

#[test]
fn requirement_18_multiple_dice_and_pools() {
    let mut authored = game(
        "pool",
        &json!([
            merged(
                roll("die", 6, 1, json!({"mode": "successes"})),
                json!({
                    "count": ref_to("resource.might"),
                    "success_at": lit(json!(5))
                })
            ),
            adjust(
                "hits",
                json!({"read": "die", "reading": "successes"}),
                json!({})
            )
        ]),
        &json!(["might", "hits"]),
        &json!([]),
    );
    for (might, hits) in [(2, 1), (4, 3)] {
        authored["procedures"]["resources"][0]["initial"] = json!(might);
        {
            let _case = in_case(json!({"might": might}));
            {
                let table = published(
                    &authored,
                    Dice::Faces(vec![5, 2, 6, 5]),
                    &Value::Null,
                    &Value::Null,
                );
                table.play("throw", "ada", json!({}));
                assert_eq!(
                    json!([table.rolls().len(), table.balance("hits", "ada")]),
                    json!([might, hits])
                );
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_18_rerolls() {
    let authored = game(
        "again",
        &json!([
            roll("die", 6, 2, json!({})),
            {"op": "reroll", "roll": "die", "indices": [0], "sides": 6},
            adjust("score", total("die", "sum"), json!({}))
        ]),
        &json!(["score"]),
        &json!([]),
    );
    {
        let table = published(
            &authored,
            Dice::Faces(vec![1, 4, 6]),
            &Value::Null,
            &Value::Null,
        );
        table.play("throw", "ada", json!({}));
        assert_eq!(
            json!([table.rolls(), table.balance("score", "ada")]),
            json!([[1, 4, 6], 10])
        );
        table.proof();
    }
    // A reroll that names no die would draw a ten-sided one, so it is refused before publication.
    let nameless = game(
        "again",
        &json!([
            roll("die", 6, 2, json!({})),
            {"op": "reroll", "roll": "die"},
            adjust("score", total("die", "sum"), json!({}))
        ]),
        &json!(["score"]),
        &json!([]),
    );
    assert!(refused_publication(&nameless)
        .rows()
        .iter()
        .any(|row| row.has("Name the die")));
}

#[test]
fn requirement_18_keep_and_discard() {
    for (keep, count, score) in [("highest", 2, 9), ("lowest", 1, 1)] {
        let authored = game(
            "keep",
            &json!([
                roll("die", 6, 3, json!({"keep": keep, "keep_n": count})),
                adjust("score", total("die", "sum"), json!({}))
            ]),
            &json!(["score"]),
            &json!([]),
        );
        {
            let _case = in_case(json!({"keep": keep}));
            {
                let table = published(
                    &authored,
                    Dice::Faces(vec![4, 1, 5]),
                    &Value::Null,
                    &Value::Null,
                );
                table.play("throw", "ada", json!({}));
                assert_eq!(
                    json!([table.rolls(), table.balance("score", "ada")]),
                    json!([[4, 1, 5], score])
                );
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_18_symbol_cancellation() {
    let net = calc(
        "max",
        json!([
            calc(
                "sub",
                json!([shown("die", "star"), shown("die", "skull")]),
                json!({})
            ),
            0
        ]),
        json!({}),
    );
    let authored = game(
        "cancel",
        &json!([
            roll("die", 6, 3, json!({"instrument": "omen"})),
            adjust("score", &net, json!({}))
        ]),
        &json!(["score"]),
        &json!([omen()]),
    );
    for (tickets, score) in [
        (json!([2, 2, 1]), 1),
        (json!([2, 1, 1]), 0),
        (json!([2, 2, 3]), 2),
    ] {
        {
            let _case = in_case(json!({"tickets": tickets}));
            {
                let table = published(
                    &authored,
                    Dice::Faces(as_faces(&tickets)),
                    &Value::Null,
                    &Value::Null,
                );
                table.play("throw", "ada", json!({}));
                assert_eq!(table.balance("score", "ada"), score);
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_18_derived_readings() {
    let kinds = json!([
        "highest",
        "lowest",
        "difference",
        "count",
        "width",
        "height"
    ]);
    let authored =
        game(
            "read",
            &joined(
                json!([roll("die", 6, 4, json!({}))]),
                list(kinds.rows().iter().map(|kind| {
                    adjust(kind.s(), json!({"read": "die", "reading": kind}), json!({}))
                })),
            ),
            &kinds,
            &json!([]),
        );
    {
        let table = published(
            &authored,
            Dice::Faces(vec![3, 6, 3, 2]),
            &Value::Null,
            &Value::Null,
        );
        table.play("throw", "ada", json!({}));
        assert_eq!(
            list(
                kinds
                    .rows()
                    .iter()
                    .map(|kind| table.balance(kind.s(), "ada"))
            ),
            json!([6, 2, 4, 4, 2, 3])
        );
        assert_eq!(table.rolls().len(), 4);
        table.proof();
    }
}

#[test]
fn requirement_18_tie_resolution() {
    for (tie_to, winner) in [("gte", "mine"), ("gt", "theirs")] {
        let authored = game(
            "tie",
            &json!([
                roll("left", 6, 1, json!({})),
                roll("right", 6, 1, json!({})),
                branch(
                    calc(
                        tie_to,
                        json!([total("left", "sum"), total("right", "sum")]),
                        json!({})
                    ),
                    json!([adjust("mine", json!(1), json!({}))]),
                    json!([adjust("theirs", json!(1), json!({}))])
                )
            ]),
            &json!(["mine", "theirs"]),
            &json!([]),
        );
        {
            let _case = in_case(json!({"tie": tie_to}));
            {
                let table = published(
                    &authored,
                    Dice::Faces(vec![4, 4]),
                    &Value::Null,
                    &Value::Null,
                );
                table.play("throw", "ada", json!({}));
                assert_eq!(table.balance(winner, "ada"), 1);
                assert_eq!(
                    table.balance("mine", "ada").n() + table.balance("theirs", "ada").n(),
                    1
                );
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_18_probability_verification() {
    // Twelve dice a throw, seventy-five throws: the drawn share must match the weights.
    let authored = game(
        "odds",
        &json!([
            roll("die", 6, 12, json!({"instrument": "biased"})),
            adjust(
                "score",
                calc(
                    "sub",
                    json!([shown("die", "star"), ref_to("resource.score")]),
                    json!({})
                ),
                json!({})
            )
        ]),
        &json!(["score"]),
        &json!([die(
            "biased",
            &json!([["star", 1], ["skull", 2], [null, 3]])
        )]),
    );
    let mut stars = 0;
    let faces = {
        let table = published(&authored, Dice::Own, &Value::Null, &Value::Null);
        for _ in 0..75 {
            table.play("throw", "ada", json!({}));
            stars += table.balance("score", "ada").n();
        }
        table.rolls()
    };
    let count = |face: Value| faces.rows().iter().filter(|one| **one == face).count() as f64;
    let (star, skull, blank) = (
        count(json!("star")),
        count(json!("skull")),
        count(Value::Null),
    );
    assert_eq!((star + skull + blank) as usize, faces.len());
    assert_eq!(faces.len(), 900);
    assert_eq!(stars as f64, star);
    let off = |drawn: f64, share: f64| (drawn - share).powi(2) / share;
    // 13.8 is the 0.1% bound for two degrees of freedom.
    assert!(off(star, 150.0) + off(skull, 300.0) + off(blank, 450.0) < 13.8);
    assert!((star / 900.0 - 1.0 / 6.0).abs() < 0.05);
}
