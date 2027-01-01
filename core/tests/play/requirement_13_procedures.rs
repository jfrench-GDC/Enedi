//! Requirement 13. Procedures and expressions, one live case per clause.
//!
//! Each book is original, published, installed and played by two seats with Python
//! gameplay off. `proof` then reloads, retries and replays it.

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

#[test]
fn requirement_13_typed_inputs_and_outputs() {
    let helper = construct(
        "price",
        "Price",
        json!([
            {
                "op": "set",
                "name": "due",
                "type": "number",
                "value": calc("mul", json!([ref_to("input.goods"), 2]), json!({}))
            }
        ]),
        json!({
            "inputs": [{"name": "goods", "type": "number"}],
            "outputs": [{"name": "due", "type": "number"}]
        }),
    );

    let stall = |goods: &Value| {
        book(
            "stall",
            json!([
                action(
                    "buy",
                    json!([
                        {
                            "op": "call",
                            "procedure": "price",
                            "as": "bill",
                            "inputs": {"goods": goods}
                        },
                        adjust("coin", calc("sub", json!([0, ref_to("due")]), json!({})), json!({}))
                    ]),
                    json!({})
                ),
                helper
            ]),
            json!({"resources": [resource("coin", 9, 9, "personal", json!({}))]}),
        )
    };

    {
        let table = published(
            &stall(&lit(json!(3))),
            Dice::Seed(1),
            &Value::Null,
            &Value::Null,
        );
        table.play("buy", "ada", json!({}));
        assert_eq!(table.balance("coin", "ada"), 3);
        assert_eq!(table.balance("coin", "bo"), 9);
        table.proof();
    }
    let mut missing = stall(&lit(json!(3)));
    missing["procedures"]["procedures"][0]["steps"][0]["inputs"] = json!({});
    assert!(refused_publication(&missing)
        .rows()
        .iter()
        .any(|row| row.has("map the input goods")));
    assert!(refused_publication(&stall(&json!({"lit": "three", "type": "teapot"}))).truthy());
}

#[test]
fn requirement_13_arithmetic_and_derived_values() {
    for (bonus, rounding, expected) in [(1, "floor", 2), (1, "ceil", 3), (4, "floor", 4)] {
        let derived = json!({
            "calc": "div",
            "round": rounding,
            "of": [
                calc("add", json!([ref_to("resource.might"), ref_to("value.bonus")]), json!({})),
                lit(json!(2))
            ]
        });
        let authored = book(
            "forge",
            json!([action(
                "shape",
                json!([
                    {"op": "set", "name": "force", "type": "number", "value": derived},
                    adjust("work", calc("min", json!([ref_to("force"), 6]), json!({})), json!({}))
                ]),
                json!({})
            )]),
            json!({
                "resources": [
                    resource("might", 4, 9, "personal", json!({})),
                    resource("work", 0, 9, "personal", json!({}))
                ],
                "values": [{"id": "bonus", "label": "Bonus", "type": "number", "initial": bonus}]
            }),
        );
        {
            let _case = in_case(json!({"bonus": bonus, "rounding": rounding}));
            {
                let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
                table.play("shape", "ada", json!({}));
                assert_eq!(table.balance("work", "ada"), expected);
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_13_comparisons_and_logical_conditions() {
    let (warm, fed) = (
        calc("gte", json!([ref_to("resource.heat"), 2]), json!({})),
        calc("gt", json!([ref_to("resource.food"), 0]), json!({})),
    );
    let authored = book(
        "camp",
        json!([
            action(
                "rest",
                json!([adjust("vigour", json!(1), json!({}))]),
                json!({"available": {"all": [warm, fed]}})
            ),
            action(
                "wake",
                json!([adjust("vigour", json!(1), json!({}))]),
                json!({"available": {"any": [warm, fed]}})
            ),
            action(
                "stoke",
                json!([adjust("heat", json!(1), json!({}))]),
                json!({})
            )
        ]),
        json!({
            "resources": [
                resource("heat", 1, 9, "personal", json!({})),
                resource("food", 1, 9, "personal", json!({})),
                resource("vigour", 0, 9, "personal", json!({}))
            ]
        }),
    );
    {
        let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
        assert_eq!(table.offers("ada"), set(["wake", "stoke"]));
        table.refuse("rest", "ada", json!({}));
        table.play("stoke", "ada", json!({}));
        assert_eq!(table.offers("ada"), set(["rest", "wake", "stoke"]));
        assert_eq!(table.offers("bo"), set(["wake", "stoke"]));
        table.play("rest", "ada", json!({}));
        assert_eq!(table.balance("vigour", "ada"), 1);
        table.proof();
    }
}

#[test]
fn requirement_13_target_selection() {
    let authored = book(
        "ferry",
        json!([action(
            "pass-rope",
            json!([
                adjust("rope", json!(-1), json!({})),
                adjust("rope", json!(1), json!({"target": "other"}))
            ]),
            json!({
                "available": calc("gte", json!([ref_to("resource.rope"), 1]), json!({}))
            })
        )]),
        json!({"resources": [resource("rope", 1, 9, "personal", json!({"other_write": true}))]}),
    );
    {
        let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
        let offer = by_id(&table.view("ada")["actions"], "pass-rope").clone();
        assert_eq!(
            list(offer["targets"].rows().iter().map(|row| &row["id"])),
            json!(["bo"])
        );
        for wrong in [
            json!({}),
            json!({"target": "ada"}),
            json!({"target": "nobody"}),
        ] {
            table.refuse("pass-rope", "ada", wrong.clone());
        }
        table.play("pass-rope", "ada", json!({"target": "bo"}));
        assert_eq!(
            json!([table.balance("rope", "ada"), table.balance("rope", "bo")]),
            json!([0, 2])
        );
        table.proof();
    }
}

#[test]
fn requirement_13_result_bands_and_degrees_of_success() {
    for (face, marks) in [(1, 0), (3, 1), (6, 2)] {
        let authored = book(
            "lock",
            json!([action(
                "pick",
                json!([
                    roll("die", 6, 1, json!({"against": lit(json!(3))})),
                    {
                        "op": "compare",
                        "as": "degree",
                        "left": total("die", "sum"),
                        "right": lit(json!(3))
                    },
                    branch(calc("gte", json!([ref_to("degree"), 3]), json!({})), json!([
                        adjust("marks", json!(2), json!({}))
                    ]), json!([
                        branch(calc("gte", json!([ref_to("degree"), 0]), json!({})), json!([
                            adjust("marks", json!(1), json!({}))
                        ]), &Value::Null)
                    ]))
                ]),
                json!({})
            )]),
            json!({"resources": [resource("marks", 0, 9, "personal", json!({}))]}),
        );
        {
            let _case = in_case(json!({"face": face}));
            {
                let table = published(
                    &authored,
                    Dice::Faces(vec![face]),
                    &Value::Null,
                    &Value::Null,
                );
                table.play("pick", "ada", json!({}));
                assert_eq!(table.rolls(), json!([face]));
                assert_eq!(table.balance("marks", "ada"), marks);
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_13_branches_and_nested_effects() {
    let authored = book(
        "mill",
        json!([action(
            "grind",
            json!([branch(
                calc("gt", json!([ref_to("resource.grain"), 0]), json!({})),
                json!([
                    adjust("grain", json!(-1), json!({})),
                    branch(
                        calc("gte", json!([ref_to("resource.wind"), 2]), json!({})),
                        json!([adjust("flour", json!(2), json!({}))]),
                        json!([adjust("flour", json!(1), json!({}))])
                    )
                ]),
                json!([adjust("dust", json!(1), json!({}))])
            )]),
            json!({})
        )]),
        json!({
            "resources": [
                resource("grain", 1, 9, "personal", json!({})),
                resource("wind", 1, 9, "personal", json!({})),
                resource("flour", 0, 9, "personal", json!({})),
                resource("dust", 0, 9, "personal", json!({}))
            ]
        }),
    );
    {
        let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
        table.play("grind", "ada", json!({}));
        assert_eq!(
            list(
                ["grain", "flour", "dust"]
                    .into_iter()
                    .map(|name| table.balance(name, "ada"))
            ),
            json!([0, 1, 0])
        );
        table.play("grind", "ada", json!({}));
        assert_eq!(
            list(
                ["grain", "flour", "dust"]
                    .into_iter()
                    .map(|name| table.balance(name, "ada"))
            ),
            json!([0, 1, 1])
        );
        table.proof();
    }
}

#[test]
fn requirement_13_bounded_loops() {
    let climb = |bound: i64| {
        book(
            "climb",
            json!([action(
                "climb",
                json!([
                    {
                        "op": "repeat",
                        "max": bound,
                        "steps": [
                            adjust("height", json!(1), json!({})),
                            adjust("breath", json!(-1), json!({}))
                        ],
                        "stop_when": calc("lte", json!([ref_to("resource.breath"), 0]), json!({}))
                    }
                ]),
                json!({})
            )]),
            json!({
                "resources": [
                    resource("height", 0, 9, "personal", json!({})),
                    resource("breath", 3, 9, "personal", json!({}))
                ]
            }),
        )
    };

    for (bound, height) in [(8, 3), (2, 2)] {
        {
            let _case = in_case(json!({"bound": bound}));
            {
                let table = published(&climb(bound), Dice::Seed(1), &Value::Null, &Value::Null);
                table.play("climb", "ada", json!({}));
                assert_eq!(table.balance("height", "ada"), height);
                table.proof();
            }
        }
    }
    assert!(refused_publication(&climb(33))
        .rows()
        .iter()
        .any(|row| row.has("bound from 1 to 32")));
}

#[test]
fn requirement_13_reusable_helper_procedures() {
    let mend = construct(
        "mend",
        "Mend",
        json!([adjust("cloth", ref_to("input.by"), json!({}))]),
        json!({"inputs": [{"name": "by", "type": "number"}]}),
    );

    let call =
        |by: i64| json!({"op": "call", "procedure": "mend", "inputs": {"by": lit(json!(by))}});

    let authored = book(
        "loom",
        json!([
            action("patch", json!([call(1)]), json!({})),
            action("weave", json!([call(2), call(1)]), json!({})),
            mend
        ]),
        json!({"resources": [resource("cloth", 0, 9, "personal", json!({}))]}),
    );
    {
        let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
        table.play("patch", "ada", json!({}));
        assert_eq!(table.balance("cloth", "ada"), 1);
        table.play("weave", "ada", json!({}));
        assert_eq!(table.balance("cloth", "ada"), 4);
        assert!(!set(table.view("ada")["actions"]
            .rows()
            .iter()
            .map(|row| &row["id"]))
        .has("mend"));
        table.proof();
    }
}

#[test]
fn requirement_13_explicit_return_values() {
    let judge = construct(
        "judge",
        "Judge",
        json!([
            {"op": "set", "name": "hidden", "type": "number", "value": lit(json!(7))},
            {
                "op": "set",
                "name": "worth",
                "type": "number",
                "value": calc("sub", json!([ref_to("hidden"), 4]), json!({}))
            }
        ]),
        json!({"outputs": [{"name": "worth", "type": "number"}]}),
    );
    let mut steps = json!([
        {"op": "call", "procedure": "judge"},
        adjust("credit", ref_to("worth"), json!({}))
    ]);
    {
        let table = published(
            &book(
                "court",
                json!([action("plead", &steps, json!({})), judge]),
                json!({"resources": [resource("credit", 0, 9, "personal", json!({}))]}),
            ),
            Dice::Seed(1),
            &Value::Null,
            &Value::Null,
        );
        table.play("plead", "ada", json!({}));
        assert_eq!(table.balance("credit", "ada"), 3);
        table.proof();
    }
    steps[1] = adjust("credit", ref_to("hidden"), json!({}));
    assert!(refused_publication(&book(
        "court",
        json!([action("plead", &steps, json!({})), judge]),
        json!({"resources": [resource("credit", 0, 9, "personal", json!({}))]})
    ))
    .rows()
    .iter()
    .any(|row| row.has("missing reference hidden")));
}

#[test]
fn requirement_13_circular_dependency_detection() {
    let ring = |last: &str| {
        book(
            "ring",
            json!([
                action(
                    "one",
                    json!([{"op": "call", "procedure": "two"}]),
                    json!({})
                ),
                construct(
                    "two",
                    "Two",
                    json!([{"op": "call", "procedure": last}]),
                    json!({})
                ),
                construct(
                    "three",
                    "Three",
                    json!([adjust("turns", json!(1), json!({}))]),
                    json!({})
                )
            ]),
            json!({"resources": [resource("turns", 0, 9, "personal", json!({}))]}),
        )
    };

    let found = refused_publication(&ring("two"));
    assert!(
        found
            .rows()
            .iter()
            .any(|row| row.has("calls two with no depth bound")),
        "{}",
        found
    );
    {
        let table = published(&ring("three"), Dice::Seed(1), &Value::Null, &Value::Null);
        table.play("one", "ada", json!({}));
        assert_eq!(table.balance("turns", "ada"), 1);
        table.proof();
    }
}
