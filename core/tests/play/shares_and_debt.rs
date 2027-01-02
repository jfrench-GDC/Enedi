//! M18 part 3. Shares in a profit, and a debt that costs something every round,
//! made from the same step that feeds and harvests.

use serde_json::{json, Value};

use crate::projects::{action, adjust, book, calc, lit, published, ref_to, resource, Project};
use crate::table::*;
use crate::written::in_case;

fn of(resource: &str) -> Value {
    json!([{"resource": resource}])
}

fn own(name: &str) -> Value {
    json!({"item": format!("resource.{name}")})
}

fn seated(acts: Value, resources: Value) -> Project {
    published(
        &book("bank", acts, json!({"resources": resources})),
        Dice::Seed(1),
        &json!(["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat)}))),
        &Value::Null,
    )
}

fn all(table: &Project, name: &str) -> [i64; 3] {
    ["ada", "bo", "cy"].map(|seat| table.balance(name, seat).as_i64().unwrap())
}

fn open(name: &str, initial: i64) -> Value {
    resource(name, initial, 99, "personal", json!({"other_write": true}))
}

/// Seven is divided by who holds what on the day. What is bought later changes
/// nothing, and nobody collects twice.
#[test]
fn seven_is_shared_out_as_held_on_the_day_and_collected_once() {
    for (rest, due, bank) in [
        ("keep", [4, 1, 1], 1),
        ("largest", [4, 2, 1], 0),
        ("first", [5, 1, 1], 0),
    ] {
        let _case = in_case(json!(rest));
        let day = json!({"op": "provide", "from": "everyone", "total": lit(7), "rest": rest,
            "times": own("shares"), "takes": of("bank"), "gives": of("due")});
        let acts = json!([
            action(
                "buy-share",
                json!([adjust("shares", 1, json!({}))]),
                json!({})
            ),
            action("declare", json!([day]), json!({})),
            action(
                "collect",
                json!([
                    {"op": "provide", "from": "self", "times": own("due"), "as": "got",
                     "takes": of("due"), "gives": of("coin")}
                ]),
                json!({"available": calc("gt", json!([ref_to("resource.due"), lit(0)]), json!({}))})
            ),
        ]);
        let table = seated(
            acts,
            json!([
                open("shares", 1),
                open("due", 0),
                open("coin", 0),
                resource("bank", 7, 99, "shared", json!({}))
            ]),
        );
        // 3, 1 and 1 of 5: 4.2, 1.4 and 1.4.
        (0..2).for_each(|_| drop(table.play("buy-share", "ada", json!({}))));
        table.refuse("collect", "ada", json!({}));
        table.play("declare", "ada", json!({}));
        assert_eq!(all(&table, "due"), due);
        assert_eq!(table.balance("bank", "ada"), bank);
        table.play("buy-share", "cy", json!({}));
        for seat in ["cy", "ada"] {
            table.play("collect", seat, json!({}));
            table.refuse("collect", seat, json!({}));
        }
        assert_eq!(all(&table, "coin"), [due[0], 0, due[2]]);
        assert_eq!(all(&table, "due"), [0, due[1], 0]);
        table.proof();
    }
}

/// Every round a debt costs a tenth of it, rounded up. Whoever cannot pay all of
/// that owes the rest on top, once.
#[test]
fn a_missed_payment_is_added_to_the_debt_once() {
    let tenth = calc(
        "div",
        json!([own("debt"), lit(10)]),
        json!({"round": "ceil"}),
    );
    let acts = json!([
        action(
            "borrow",
            json!([adjust("coin", 10, json!({})), adjust("debt", 20, json!({}))]),
            json!({})
        ),
        action("spend", json!([adjust("coin", -3, json!({}))]), json!({})),
        action(
            "round",
            json!([
                {"op": "provide", "from": "everyone", "label": "Interest", "times": tenth,
                 "takes": of("coin"), "as": "paid"},
                adjust("debt", json!({"item": "amount"}), json!({"target": {"picked": "paid.short"}})),
            ]),
            json!({})
        ),
    ]);
    let table = seated(acts, json!([open("coin", 1), open("debt", 0)]));
    table.play("borrow", "ada", json!({}));
    table.play("borrow", "bo", json!({}));
    table.play("borrow", "bo", json!({}));
    (0..6).for_each(|_| drop(table.play("spend", "bo", json!({}))));
    assert_eq!(all(&table, "coin"), [11, 3, 1]);
    table.play("round", "cy", json!({}));
    assert_eq!(all(&table, "coin"), [9, 0, 1]);
    assert_eq!(all(&table, "debt"), [20, 41, 0]);
    let heard = table.engine.ask("ada", "/api/state")["transcript"].to_string();
    assert!(
        heard.contains("Interest: there is not enough for Bo"),
        "{heard}"
    );
    table.proof();
}
