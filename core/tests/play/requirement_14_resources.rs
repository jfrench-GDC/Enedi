//! Requirement 14. Costs and bounds, one live case per clause.
//!
//! Object-owned, location-owned and independent-instance balances are proved with
//! the kit and travel journeys, which own those routes.

use serde_json::{json, Value};

use crate::clauses;
use crate::clauses::change;
use crate::journeys::journey_book;
use crate::journeys::world_row as world;
use crate::projects::action;
use crate::projects::adjust;
use crate::projects::book;
use crate::projects::branch;
use crate::projects::calc;
use crate::projects::lit;
use crate::projects::published;
use crate::projects::resource;
use crate::projects::roll;
use crate::projects::total;
use crate::table::*;
use crate::written::*;

#[test]
fn requirement_14_personal_resources() {
    let authored = book(
        "kiln",
        json!([action(
            "fire",
            json!([adjust("ware", json!(1), json!({}))]),
            json!({"cost": [{"resource": "fuel", "amount": 1}]})
        )]),
        json!({
            "resources": [
                resource("fuel", 1, 9, "personal", json!({})),
                resource("ware", 0, 9, "personal", json!({}))
            ]
        }),
    );
    {
        let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
        table.play("fire", "ada", json!({}));
        assert_eq!(
            json!([table.balance("fuel", "ada"), table.balance("ware", "ada")]),
            json!([0, 1])
        );
        assert_eq!(
            json!([table.balance("fuel", "bo"), table.balance("ware", "bo")]),
            json!([1, 0])
        );
        assert_eq!(
            json!([table.offers("ada"), table.offers("bo")]),
            json!([[], set(["fire"])])
        );
        table.refuse("fire", "ada", json!({}));
        table.proof();
    }
}

#[test]
fn requirement_14_shared_resources() {
    let authored = book(
        "well",
        json!([action(
            "draw-water",
            json!([adjust("cup", json!(1), json!({}))]),
            json!({"cost": [{"resource": "water", "amount": 2}]})
        )]),
        json!({
            "resources": [
                resource("water", 3, 9, "shared", json!({})),
                resource("cup", 0, 9, "personal", json!({}))
            ]
        }),
    );
    {
        let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
        table.play("draw-water", "ada", json!({}));
        assert_eq!(
            json!([table.balance("water", "ada"), table.balance("water", "bo")]),
            json!([1, 1])
        );
        assert_eq!(
            json!([table.balance("cup", "ada"), table.balance("cup", "bo")]),
            json!([1, 0])
        );
        assert_eq!(
            json!([table.offers("ada"), table.offers("bo")]),
            json!([[], []])
        );
        table.refuse("draw-water", "bo", json!({}));
        table.proof();
    }
}

#[test]
fn requirement_14_multiple_simultaneous_costs() {
    let costs = json!([{"resource": "ink", "amount": 1}, {"resource": "page", "amount": 2}]);
    for (pages, offered) in [(2, true), (1, false)] {
        let authored = book(
            "press",
            json!([action(
                "print",
                json!([adjust("proof", json!(1), json!({}))]),
                json!({"cost": costs})
            )]),
            json!({
                "resources": [
                    resource("ink", 1, 9, "personal", json!({})),
                    resource("page", pages, 9, "personal", json!({})),
                    resource("proof", 0, 9, "personal", json!({}))
                ]
            }),
        );
        {
            let _case = in_case(json!({"pages": pages}));
            {
                let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
                assert_eq!(table.offers("ada").has("print"), offered);
                if offered {
                    table.play("print", "ada", json!({}));
                    assert_eq!(
                        list(
                            ["ink", "page", "proof"]
                                .into_iter()
                                .map(|n| table.balance(n, "ada"))
                        ),
                        json!([0, 0, 1])
                    );
                    table.proof();
                } else {
                    table.refuse("print", "ada", json!({}));
                    assert_eq!(
                        list(
                            ["ink", "page", "proof"]
                                .into_iter()
                                .map(|n| table.balance(n, "ada"))
                        ),
                        json!([1, 1, 0])
                    );
                }
            }
        }
    }
}

#[test]
fn requirement_14_conditional_payments() {
    let authored = book(
        "toll",
        json!([action(
            "cross",
            json!([
                roll("die", 6, 1, json!({"against": lit(json!(4))})),
                branch(
                    calc("lt", json!([total("die", "margin"), 0]), json!({})),
                    json!([adjust("coin", json!(-2), json!({}))]),
                    &Value::Null
                ),
                adjust("miles", json!(1), json!({}))
            ]),
            json!({})
        )]),
        json!({
            "resources": [
                resource("coin", 5, 9, "personal", json!({})),
                resource("miles", 0, 9, "personal", json!({}))
            ]
        }),
    );
    for (face, coin) in [(2, 3), (5, 5)] {
        {
            let _case = in_case(json!({"face": face}));
            {
                let table = published(
                    &authored,
                    Dice::Faces(vec![face]),
                    &Value::Null,
                    &Value::Null,
                );
                table.play("cross", "ada", json!({}));
                assert_eq!(
                    json!([table.balance("coin", "ada"), table.balance("miles", "ada")]),
                    json!([coin, 1])
                );
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_14_refunds_and_refusal_handling() {
    let authored = book(
        "barter",
        json!([action(
            "offer-goods",
            json!([
                adjust("favour", json!(1), json!({})),
                roll("die", 6, 1, json!({"against": lit(json!(4))})),
                branch(
                    calc("lt", json!([total("die", "margin"), 0]), json!({})),
                    json!([
                        {"op": "cancel", "refund": ["cost", "staged"], "stop": true}
                    ]),
                    &Value::Null
                ),
                adjust("trade", json!(1), json!({}))
            ]),
            json!({"cost": [{"resource": "goods", "amount": 2}]})
        )]),
        json!({
            "resources": [
                resource("goods", 3, 9, "personal", json!({})),
                resource("favour", 0, 9, "personal", json!({})),
                resource("trade", 0, 9, "personal", json!({}))
            ]
        }),
    );
    for (face, left) in [(1, json!([3, 0, 0])), (6, json!([1, 1, 1]))] {
        {
            let _case = in_case(json!({"face": face}));
            {
                let table = published(
                    &authored,
                    Dice::Faces(vec![face]),
                    &Value::Null,
                    &Value::Null,
                );
                table.play("offer-goods", "ada", json!({}));
                assert_eq!(
                    list(
                        ["goods", "favour", "trade"]
                            .into_iter()
                            .map(|n| table.balance(n, "ada"))
                    ),
                    left
                );
                assert_eq!(table.offers("ada").has("offer-goods"), face == 1);
                if face == 6 {
                    table.refuse("offer-goods", "ada", json!({}));
                }
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_14_minimum_and_maximum_bounds() {
    let authored = book(
        "boiler",
        json!([
            action(
                "stoke",
                json!([adjust("steam", json!(3), json!({}))]),
                json!({})
            ),
            action(
                "vent",
                json!([adjust("steam", json!(-9), json!({}))]),
                json!({})
            ),
            action(
                "bank",
                json!([adjust("coal", json!(0), json!({}))]),
                json!({"cost": [{"resource": "coal", "amount": 1}]})
            )
        ]),
        json!({
            "resources": [
                resource("steam", 4, 6, "personal", json!({"min": 2})),
                resource("coal", 3, 9, "personal", json!({"min": 3}))
            ]
        }),
    );
    {
        let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
        table.play("stoke", "ada", json!({}));
        assert_eq!(table.balance("steam", "ada"), 6);
        table.play("vent", "ada", json!({}));
        assert_eq!(table.balance("steam", "ada"), 2);
        // A cost may not take a balance below its floor, though it holds three.
        assert!(!table.offers("ada").has("bank"));
        table.refuse("bank", "ada", json!({}));
        assert_eq!(table.balance("coal", "ada"), 3);
        table.proof();
    }
}

fn oil(tower: i64) -> Value {
    let mut world = world();
    world["places"]["quay"]["connections"] = json!([{"to": "tower"}]);
    world["places"]["tower"]["holds"] = json!({"oil": tower});
    let document = json!({
        "travel": {"start": "quay"},
        "rewards": [
            {
                "id": "fill",
                "label": "Fill the lamp",
                "cost": [{"resource": "oil", "amount": 2}],
                "gives": [change("grit", 1, json!({}))]
            }
        ]
    });
    let resources = joined(
        &journey_book(&json!({}), json!({}))["resources"],
        json!([
            {"id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": 1, "owner": "location"}
        ]),
    );
    json!([document, {"world": world, "resources": resources}])
}

#[test]
fn requirement_14_location_owned_resources() {
    let shelf = &Shelf::new();
    let found = oil(4);
    let table = clauses::table(shelf, found[0].clone(), Dice::Own, found[1].clone());
    assert_eq!(
        json!([table.value("ada", "oil"), table.value("bo", "oil")]),
        json!([1, 1])
    );
    table.refuses(|| table.play("ada", "reward-fill", &[]));
    table.play("ada", "travel-quay-tower", &[]);
    assert_eq!(
        json!([table.value("ada", "oil"), table.value("bo", "oil")]),
        json!([4, 1])
    );
    table.play("ada", "reward-fill", &[]);
    assert_eq!(
        json!([table.value("ada", "oil"), table.value("bo", "oil")]),
        json!([2, 1])
    );
    // Whoever stands there finds what is left. Nobody carries it away.
    table.play("bo", "travel-quay-tower", &[]);
    assert_eq!(table.value("bo", "oil"), 2);
    table.play("ada", "travel-tower-quay", &[]);
    assert_eq!(
        json!([table.value("ada", "oil"), table.value("ada", "coin")]),
        json!([1, 3])
    );
    table.replays();
    clauses::reloaded(&table);
}

#[test]
fn requirement_14_object_owned_resources_and_independent_instances() {
    let shelf = &Shelf::new();
    let table = clauses::table(
        shelf,
        json!({
            "items": [
                {
                    "id": "lamp",
                    "label": "Lamp",
                    "charges": 2,
                    "starts": [{"who": "ada", "count": 2}, {"who": "bo"}],
                    "used": {
                        "label": "Burn oil",
                        "gives": [{"do": "clock", "track": "tide", "by": 1}]
                    }
                }
            ]
        }),
        Dice::Own,
        json!({}),
    );

    let left = |actor: &str| {
        list(
            table.panel(actor)["journey"]["items"]
                .rows()
                .iter()
                .map(|row| &row["charges"]),
        )
    };

    table.play("ada", "use-lamp", &[]);
    assert_eq!(json!([left("ada"), left("bo")]), json!([[1, 2], [2]]));
    table.play("bo", "use-lamp", &[]);
    table.play("bo", "use-lamp", &[]);
    assert_eq!(json!([left("ada"), left("bo")]), json!([[1, 2], [0]]));
    table.refuses(|| table.play("bo", "use-lamp", &[]));
    assert_eq!(table.track("ada", "tide"), 3);
    clauses::reloaded(&table);
}
