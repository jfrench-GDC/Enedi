//! M12 part 4. A price with several ways to pay it, and pots that several players
//! pay into, take their share back from, and settle once.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;
use crate::written::in_case;

fn cost(resource: &str, amount: Value) -> Value {
    json!({"resource": resource, "amount": amount})
}

fn pay(more: Value) -> Value {
    let ways = json!([
        {"id": "coins", "label": "In coin", "costs": [cost("coin", lit(3))]},
        {"id": "kind", "label": "In kind", "costs": [cost("coin", lit(1)), cost("wood", lit(2))]},
    ]);
    merged(
        json!({"op": "pay", "as": "price", "prompt": "How do you pay?", "ways": ways}),
        more,
    )
}

fn pot(does: &str, more: Value) -> Value {
    merged(json!({"op": "pot", "do": does, "pot": "fund"}), more)
}

fn stock(coin: i64, wood: i64) -> Value {
    json!({
        "resources": [
            resource("coin", coin, 9, "personal", json!({"other_write": true})),
            resource("wood", wood, 9, "personal", json!({})),
            resource("fame", 0, 99, "personal", json!({"other_write": true})),
            resource("store", 2, 9, "shared", json!({})),
        ],
        "pots": [{"id": "fund", "label": "Ship fund"}],
    })
}

fn seated(acts: Value, stock: Value) -> Project {
    published(
        &book("prices", acts, stock),
        Dice::Seed(1),
        &json!(["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat)}))),
        &Value::Null,
    )
}

fn labels(table: &Project, seat: &str) -> Vec<String> {
    table.answers(seat).pairs().keys().cloned().collect()
}

#[test]
fn a_price_is_paid_one_way_out_of_those_the_player_can_afford() {
    let kind = json!({"graded": "price", "is": "kind"});
    let steps = json!([
        pay(json!({})),
        branch(
            kind,
            json!([adjust("fame", 5, json!({}))]),
            json!([adjust("fame", 1, json!({}))])
        ),
    ]);
    let acts = json!([action("buy", steps, json!({}))]);
    let both = ["In coin (3 Coin)", "In kind (1 Coin and 2 Wood)"];
    // With one way open there is nothing to ask.
    for (coin, wood, asked, paid, left, fame) in [
        (4, 2, true, "In kind (1 Coin and 2 Wood)", [3, 0], 5),
        (4, 2, true, "In coin (3 Coin)", [1, 2], 1),
        (4, 1, false, "", [1, 1], 1),
        (2, 2, false, "", [1, 0], 5),
    ] {
        let _case = in_case(json!({"coin": coin, "wood": wood, "paid": paid}));
        let table = seated(acts.clone(), stock(coin, wood));
        table.play("buy", "ada", json!({}));
        if asked {
            assert_eq!(labels(&table, "ada"), both);
            assert!(labels(&table, "bo").is_empty());
            table.reload();
            table.answer(paid, "ada");
        }
        let now = ["coin", "wood"].map(|name| table.balance(name, "ada"));
        assert_eq!(now, left.map(Value::from));
        assert_eq!(table.balance("fame", "ada"), fame);
        table.proof();
    }
    let poor = seated(acts, stock(1, 1));
    assert_eq!(poor.blocked("buy", "ada"), "You cannot pay for this");
    poor.refuse("buy", "ada", json!({}));
}

/// The price is worked out, so a discount is a change to a number.
#[test]
fn another_player_is_asked_to_pay_a_price_with_a_discount_or_may_decline() {
    let owed =
        json!([{"id": "toll", "label": "Toll", "costs": [cost("coin", ref_to("derived.toll"))]}]);
    let steps = json!([
        pay(json!({"ways": owed, "ask": {"who": "next"}, "may": true, "none": "skip"})),
        branch(
            json!({"graded": "price", "is": "unpaid"}),
            json!([]),
            json!([adjust("fame", 1, json!({}))])
        ),
    ]);
    let ease = json!([{"op": "condition", "id": "friend"}]);
    let mut parts = stock(3, 0);
    parts["conditions"] = json!([{"id": "friend", "label": "Friend"}]);
    parts["derived"] = json!([{"id": "toll", "label": "Toll", "base": lit(3)}]);
    parts["modifiers"] = json!([{"id": "ease", "label": "Friend", "on": "toll", "do": "add",
        "by": lit(-2), "when": ref_to("condition.friend")}]);
    let acts = json!([
        action("pass", steps, json!({})),
        action("ease", ease, json!({}))
    ]);
    for (friend, label, left, fame) in [
        (false, "Toll (3 Coin)", 0, 1),
        (true, "Toll (1 Coin)", 2, 1),
        (true, "Do not pay", 3, 0),
    ] {
        let _case = in_case(json!({"label": label, "friend": friend}));
        let table = seated(acts.clone(), parts.clone());
        if friend {
            // The discount belongs to whoever pays.
            table.play("ease", "bo", json!({}));
        }
        table.play("pass", "ada", json!({}));
        assert!(labels(&table, "ada").is_empty());
        table.answer(label, "bo");
        assert_eq!(table.balance("coin", "bo"), left);
        assert_eq!(table.balance("coin", "ada"), 3);
        assert_eq!(table.balance("fame", "ada"), fame);
        table.proof();
    }
}

fn fund() -> Value {
    json!([
        action(
            "chip-in",
            json!([pot("add", json!({"resource": "coin", "amount": lit(2)}))]),
            json!({})
        ),
        action("withdraw", json!([pot("take_back", json!({}))]), json!({})),
        action("lock", json!([pot("lock", json!({}))]), json!({})),
        action(
            "launch",
            json!([
                pot(
                    "settle",
                    json!({"costs": [cost("coin", lit(3))], "extra": "return"})
                ),
                adjust("fame", 7, json!({})),
            ]),
            json!({})
        ),
        action("call-off", json!([pot("return", json!({}))]), json!({})),
    ])
}

#[test]
fn a_pot_gives_back_only_one_share_and_settles_once() {
    let table = seated(fund(), stock(3, 0));
    let coins = || ["ada", "bo", "cy"].map(|seat| table.balance("coin", seat));
    let have = |want: [i64; 3]| assert_eq!(coins(), want.map(Value::from));
    assert_eq!(
        table.blocked("launch", "ada"),
        "There is nothing in Ship fund"
    );
    table.play("chip-in", "ada", json!({}));
    table.play("chip-in", "bo", json!({}));
    have([1, 1, 3]);
    // What is set aside cannot be spent again.
    assert!(text(table.blocked("chip-in", "ada")).contains("not enough"));
    table.refuse("chip-in", "ada", json!({}));
    table.refuse("withdraw", "cy", json!({}));
    let told = by_id(&table.view("cy")["pots"], "fund").clone();
    assert_eq!(
        told["rows"][1],
        json!({"who": "Bo", "what": "Coin", "amount": 2})
    );
    table.reload();
    table.play("withdraw", "ada", json!({}));
    have([3, 1, 3]);
    table.refuse("launch", "ada", json!({}));
    table.play("chip-in", "cy", json!({}));
    table.play("lock", "ada", json!({}));
    assert_eq!(table.blocked("withdraw", "bo"), "Ship fund is locked");
    table.refuse("withdraw", "bo", json!({}));
    table.refuse("chip-in", "ada", json!({}));
    // It held four for a price of three, so one goes back.
    table.play("launch", "ada", json!({}));
    have([3, 2, 1]);
    assert_eq!(table.balance("fame", "ada"), 7);
    table.refuse("launch", "ada", json!({}));
    assert!(table.view("ada")["pots"].is_null());
    table.proof();
}

#[test]
fn a_locked_pot_can_be_called_off_and_gives_everyone_their_own() {
    let table = seated(fund(), stock(3, 0));
    for seat in ["ada", "bo"] {
        table.play("chip-in", seat, json!({}));
    }
    table.play("lock", "ada", json!({}));
    table.play("call-off", "cy", json!({}));
    for seat in ["ada", "bo", "cy"] {
        assert_eq!(table.balance("coin", seat), 3);
    }
    // It is open again.
    table.play("chip-in", "ada", json!({}));
    table.proof();
}

/// A pot is paid to the character aimed at, and an action that is called off puts
/// back what it had set aside.
#[test]
fn a_pot_goes_to_one_character_or_back_when_the_action_is_called_off() {
    let give = json!([
        pot("add", json!({"resource": "coin"})),
        pot("settle", json!({"target": "other"}))
    ]);
    let size = calc(
        "gte",
        json!([{"pot": "fund", "resource": "coin"}, 2]),
        json!({}),
    );
    let fail = json!([
        pot("add", json!({"resource": "coin", "amount": lit(2)})),
        branch(
            size,
            json!([{"op": "cancel", "refund": ["cost", "staged"]}]),
            json!([])
        ),
    ]);
    let acts = json!([
        action("give", give, json!({})),
        action("fail", fail, json!({})),
    ]);
    let table = seated(acts, stock(3, 0));
    table.play("give", "ada", json!({"target": "bo"}));
    assert_eq!(table.balance("coin", "ada"), 2);
    assert_eq!(table.balance("coin", "bo"), 4);
    table.play("fail", "ada", json!({}));
    assert_eq!(table.balance("coin", "ada"), 2);
    assert!(table.view("ada")["pots"].is_null());
    table.proof();
}

#[test]
fn a_payment_that_cannot_work_is_not_published() {
    let twice = json!({"id": "a", "costs": [cost("coin", lit(1))]});
    for (step, why) in [
        (pay(json!({"ways": []})), "at least one way to pay"),
        (pay(json!({"ways": [twice, twice]})), "a name of its own"),
        (
            pay(json!({"ways": [{"id": "a", "costs": [cost("gold", lit(1))]}]})),
            "what this costs",
        ),
        (
            pot("add", json!({"pot": "gone", "resource": "coin"})),
            "a pot this book has",
        ),
        (pot("lock", json!({"target": "self"})), "nobody's balance"),
    ] {
        let _case = in_case(json!({ "why": why }));
        let acts = json!([action("try", json!([step]), json!({}))]);
        let said = text(refused_publication(&book("broken", acts, stock(1, 1))));
        assert!(said.contains(why), "{said}");
    }
}
