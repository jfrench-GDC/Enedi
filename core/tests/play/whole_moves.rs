//! M12 part 6. A first step is offered only when the whole decision can be done.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;
use crate::written::in_case;

fn seated(acts: Value, kept: &[(&str, i64)]) -> Project {
    let resources: Vec<Value> = (kept.iter())
        .map(|(id, start)| resource(id, *start, 9, "personal", json!({})))
        .collect();
    let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat)}));
    published(
        &book("whole", acts, json!({ "resources": resources })),
        Dice::Seed(1),
        &json!(seats),
        &Value::Null,
    )
}

fn math(op: &str, left: Value, right: Value) -> Value {
    calc(op, json!([left, right]), json!({}))
}

fn is(id: &str, number: i64) -> Value {
    math("eq", ref_to(id), lit(number))
}

fn all(rules: &[Value]) -> Value {
    json!({ "all": rules })
}

fn pick(name: &str, options: Value) -> Value {
    json!({"op": "choice", "as": name, "type": "number", "prompt": "How far?", "options": options})
}

/// What one chosen step does: it moves the piece and uses the step up.
fn walk(name: &str) -> [Value; 2] {
    let spend = |left: &str| json!([adjust(left, -1, json!({}))]);
    let long = branch(is(name, 3), spend("three"), json!([]));
    [
        adjust("place", ref_to(name), json!({})),
        branch(is(name, 2), spend("two"), json!([long])),
    ]
}

/// A piece has one step of two and one of three. It can land on two and on three,
/// and go on to five only where the crossing from there is open.
fn journey(whole: Value, stop: bool) -> Value {
    let left = |id: &str| is(&format!("resource.{id}"), 1);
    let on = |place: i64| is("resource.place", place);
    let first = json!([
        {"id": "two", "label": "Two", "value": 2, "when": all(&[left("two"), on(0)])},
        {"id": "three", "label": "Three", "value": 3, "when": all(&[left("three"), on(0)])},
    ]);
    let mut second = vec![
        json!({"id": "two", "label": "Two", "value": 2,
            "when": all(&[left("two"), on(3), left("from_three")])}),
        json!({"id": "three", "label": "Three", "value": 3,
            "when": all(&[left("three"), on(2), left("from_two")])}),
    ];
    if stop {
        second.push(json!({"id": "stop", "label": "Stop", "value": 0}));
    }
    let mut steps = vec![pick("first", first)];
    steps.extend(walk("first"));
    steps.push(pick("second", json!(second)));
    steps.extend(walk("second"));
    action("travel", json!(steps), json!({ "whole": whole }))
}

/// Both steps if that can be done, and otherwise the larger one.
fn both_then_larger() -> Value {
    let left = math("add", ref_to("resource.two"), ref_to("resource.three"));
    json!({"most": [math("sub", lit(2), left), ref_to("resource.place")]})
}

fn piece(whole: Value, from_two: i64, from_three: i64) -> Project {
    seated(
        json!([journey(whole, true)]),
        &[
            ("place", 0),
            ("two", 1),
            ("three", 1),
            ("from_two", from_two),
            ("from_three", from_three),
        ],
    )
}

fn open(table: &Project, seat: &str) -> Vec<String> {
    let mut labels: Vec<String> = table.answers(seat).pairs().keys().cloned().collect();
    labels.sort();
    labels
}

fn stands(table: &Project) -> [Value; 3] {
    ["place", "two", "three"].map(|id| table.balance(id, "ada"))
}

#[test]
fn a_first_step_is_offered_only_when_the_rest_can_follow() {
    for (from_two, from_three, first) in [
        // Five can be reached only through three.
        (0, 1, vec!["Three"]),
        (1, 1, vec!["Three", "Two"]),
        (1, 0, vec!["Two"]),
        // Neither goes on, so the larger single step is the best there is.
        (0, 0, vec!["Three"]),
    ] {
        let _case = in_case(json!({"from two": from_two, "from three": from_three}));
        let table = piece(both_then_larger(), from_two, from_three);
        table.play("travel", "ada", json!({}));
        assert_eq!(open(&table, "ada"), first);
        table.reload();
        assert_eq!(open(&table, "ada"), first);
        table.answer(first[0], "ada");
        let goes_on = from_two + from_three > 0;
        let (second, place) = match goes_on {
            true => (if first[0] == "Two" { "Three" } else { "Two" }, 5),
            false => ("Stop", 3),
        };
        assert_eq!(open(&table, "ada"), [second]);
        table.answer(second, "ada");
        assert_eq!(table.balance("place", "ada"), place);
        table.proof();
    }
}

#[test]
fn a_free_choice_keeps_every_way_that_can_be_finished() {
    let table = piece(json!(true), 0, 1);
    table.play("travel", "ada", json!({}));
    assert_eq!(open(&table, "ada"), ["Three", "Two"]);
    table.answer("Three", "ada");
    assert_eq!(open(&table, "ada"), ["Stop", "Two"]);
    table.answer("Stop", "ada");
    assert_eq!(stands(&table), [3, 1, 0].map(Value::from));
    table.proof();
}

#[test]
fn an_answer_that_leads_nowhere_is_refused_and_uses_nothing() {
    let table = piece(both_then_larger(), 0, 1);
    table.play("travel", "ada", json!({}));
    let before = stands(&table);
    let open_one = table.answers("ada").at("Three").s().to_string();
    let shut = open_one.replace("-0", "-1");
    assert_ne!(shut, open_one);
    table.refuse(&shut, "ada", json!({}));
    assert_eq!(stands(&table), before);
    table.answer("Three", "ada");
    table.proof();
}

/// Another rule altogether: a fee that is asked for only after the goods are chosen.
#[test]
fn an_action_that_cannot_be_finished_is_not_begun() {
    let goods = json!([
        {"id": "rug", "label": "Rug", "value": 2},
        {"id": "lamp", "label": "Lamp", "value": 5},
    ]);
    let fee = json!([{"resource": "coin", "amount": math("add", lit(1), ref_to("goods"))}]);
    let sure = json!([{"id": "yes", "label": "Yes", "value": 1}]);
    let steps = json!([
        pick("goods", goods),
        pick("sure", sure),
        {"op": "pay", "as": "fee", "prompt": "Pay", "ways": [{"id": "coin", "label": "Coin", "costs": fee}]},
    ]);
    let shop = |coin: i64| {
        let buy = action("buy", steps.clone(), json!({"whole": true}));
        seated(json!([buy]), &[("coin", coin)])
    };
    let table = shop(2);
    let why = text(table.blocked("buy", "ada"));
    assert!(why.contains("no way to finish"), "{why}");
    table.refuse("buy", "ada", json!({}));
    table.proof();

    let table = shop(3);
    assert!(!table.blocked("buy", "ada").truthy());
    table.play("buy", "ada", json!({}));
    assert_eq!(open(&table, "ada"), ["Rug"]);
    table.answer("Rug", "ada");
    table.answer("Yes", "ada");
    assert_eq!(table.balance("coin", "ada"), 0);
    table.proof();
}

/// Nobody is told what the dice would do.
#[test]
fn looking_ahead_stops_at_the_dice() {
    let ways = json!([
        {"id": "high", "label": "High", "value": 9},
        {"id": "low", "label": "Low", "value": 1},
    ]);
    let roll = json!({"op": "roll", "as": "die", "count": lit(1), "sides": 6});
    let lose = adjust("coin", math("sub", lit(0), ref_to("way")), json!({}));
    let lucky = math("gt", json!({"read": "die", "reading": "sum"}), lit(6));
    let won = branch(lucky, json!([adjust("coin", 1, json!({}))]), json!([]));
    let bet = json!([pick("way", ways), roll, won, lose]);
    let table = seated(
        json!([action("bet", bet, json!({"whole": true}))]),
        &[("coin", 3)],
    );
    assert!(!table.blocked("bet", "ada").truthy());
    table.play("bet", "ada", json!({}));
    assert_eq!(open(&table, "ada"), ["High", "Low"]);
    assert!(table.drawn().rows().is_empty());
    table.answer("Low", "ada");
    assert_eq!(table.balance("coin", "ada"), 2);
    table.proof();
}

#[test]
fn a_rule_that_would_give_a_secret_away_is_not_published() {
    let steps = json!([
        pick(
            "goods",
            json!([{"id": "a", "label": "A", "value": 1}, {"id": "b", "label": "B", "value": 2}])
        ),
        branch(
            math("gt", ref_to("resource.secret"), lit(1)),
            json!([adjust("coin", -1, json!({}))]),
            json!([])
        ),
    ]);
    let parts = json!({"resources": [
        resource("coin", 1, 9, "personal", json!({})),
        resource("secret", 1, 9, "personal", json!({"visibility": "gm"})),
    ]});
    for (whole, why) in [
        (json!(true), "only the GM sees"),
        (json!({"most": []}), "what the best way has most of"),
        (json!({"most": [lit(1)], "best": 1}), "unknown field best"),
    ] {
        let _case = in_case(json!({ "why": why }));
        let acts = json!([action("buy", steps.clone(), json!({ "whole": whole }))]);
        let said = text(refused_publication(&book("broken", acts, parts.clone())));
        assert!(said.contains(why), "{said}");
    }
}
