//! M12 part 5. Something is about to happen, and the players answer it, and answer
//! each other's answers, before any of it counts.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;
use crate::written::in_case;

fn event(read: &str) -> Value {
    json!({"event": "", "what": read})
}

fn affect(does: &str, more: Value) -> Value {
    merged(json!({"op": "affect", "do": does}), more)
}

fn answer(id: &str, label: &str, to: &str, available: Value, steps: Value, more: Value) -> Value {
    let row = json!({"id": id, "label": label, "responds": {"to": [to]},
        "cost": [{"resource": "focus", "amount": 1}], "steps": steps});
    let mut row = merged(row, more);
    if !available.is_null() {
        row["available"] = available;
    }
    row
}

/// A blow of six, which hurts only as far as it gets through.
fn strike(more: Value) -> Value {
    let hurt = calc("sub", json!([0, ref_to("hit")]), json!({}));
    let respond = json!({"op": "respond", "as": "hit", "event": "blow", "label": "A blow",
        "amount": lit(6), "target": "other", "prompt": "A blow is coming. Answer it?"});
    let through = json!([
        adjust("health", hurt, json!({"target": {"event": "hit"}})),
        adjust("fame", 1, json!({})),
    ]);
    action(
        "strike",
        json!([
            merged(respond, more),
            branch(
                calc("gt", json!([ref_to("hit"), 0]), json!({})),
                through,
                json!([])
            ),
        ]),
        json!({}),
    )
}

fn turn_back() -> Value {
    answer(
        "turn-back",
        "Turn it back",
        "blow",
        event("at_me"),
        json!([affect("redirect", json!({"to": "by"}))]),
        json!({}),
    )
}

/// A player may not deny their own answer.
fn deny(to: &str) -> Value {
    let steps = json!([affect("counter", json!({}))]);
    answer(
        "deny",
        "Deny",
        to,
        json!({"not": event("by_me")}),
        steps,
        json!({}),
    )
}

fn shield() -> Value {
    answer(
        "shield",
        "Raise a shield",
        "blow",
        event("at_me"),
        json!([affect("prevent", json!({"amount": lit(4)}))]),
        json!({}),
    )
}

fn parts() -> Value {
    json!({"resources": [
        resource("health", 9, 9, "personal", json!({"other_write": true})),
        resource("focus", 2, 9, "personal", json!({})),
        resource("fame", 0, 99, "personal", json!({})),
    ]})
}

fn seated(acts: Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat)}));
    published(
        &book("answers", acts, parts()),
        Dice::Seed(1),
        &json!(seats),
        &Value::Null,
    )
}

fn asked(table: &Project, seat: &str) -> Vec<String> {
    let mut labels: Vec<String> = table.answers(seat).pairs().keys().cloned().collect();
    labels.sort();
    labels
}

fn health(table: &Project) -> [Value; 3] {
    ["ada", "bo", "cy"].map(|seat| table.balance("health", seat))
}

#[test]
fn a_blow_is_turned_back_that_is_denied_and_then_part_of_it_is_stopped() {
    let table = seated(json!([
        strike(json!({})),
        turn_back(),
        deny("response.turn-back"),
        shield()
    ]));
    // An answer is for when something asks for one.
    table.refuse("shield", "bo", json!({}));
    table.play("strike", "ada", json!({"target": "bo"}));
    assert!(asked(&table, "ada").is_empty());
    assert!(asked(&table, "cy").is_empty(), "the blow is not at Cy");
    assert_eq!(
        asked(&table, "bo"),
        ["Pass", "Raise a shield", "Turn it back"]
    );
    table.refuse("strike", "cy", json!({"target": "bo"}));
    table.answer("Turn it back", "bo");
    // Two deep now: nothing has happened yet, though each answer is paid for.
    assert_eq!(asked(&table, "ada"), ["Deny", "Pass"]);
    assert_eq!(table.balance("focus", "bo"), 1);
    table.reload();
    table.answer("Deny", "ada");
    assert_eq!(health(&table), [9, 9, 9].map(Value::from));
    // The blow is at Bo again, who has used one answer.
    table.reload();
    assert_eq!(asked(&table, "bo"), ["Pass", "Raise a shield"]);
    table.answer("Raise a shield", "bo");
    assert_eq!(health(&table), [9, 7, 9].map(Value::from));
    assert_eq!(table.balance("fame", "ada"), 1);
    let focus = ["ada", "bo", "cy"].map(|seat| table.balance("focus", seat));
    assert_eq!(focus, [1, 0, 2].map(Value::from));
    table.proof();
}

#[test]
fn a_blow_goes_where_it_was_turned_and_everyone_may_pass() {
    let acts = json!([
        strike(json!({})),
        turn_back(),
        deny("response.turn-back"),
        shield()
    ]);
    let table = seated(acts.clone());
    table.play("strike", "ada", json!({"target": "bo"}));
    table.answer("Turn it back", "bo");
    table.answer("Pass", "ada");
    // An answer waits for everybody but the one who gave it.
    assert!(asked(&table, "bo").is_empty());
    table.answer("Pass", "cy");
    // Now it is at Ada, who may answer it in turn.
    assert_eq!(
        asked(&table, "ada"),
        ["Pass", "Raise a shield", "Turn it back"]
    );
    table.answer("Pass", "ada");
    assert_eq!(health(&table), [3, 9, 9].map(Value::from));
    table.proof();

    let idle = seated(acts);
    idle.play("strike", "ada", json!({"target": "bo"}));
    idle.answer("Pass", "bo");
    assert_eq!(health(&idle), [9, 3, 9].map(Value::from));
}

/// Only harm that was done has an aftermath.
#[test]
fn what_is_stopped_altogether_has_no_aftermath() {
    for (row, label) in [
        (deny("blow"), "Deny"),
        (
            answer(
                "wall",
                "Wall",
                "blow",
                event("at_me"),
                json!([affect("prevent", json!({"amount": lit(9)}))]),
                json!({}),
            ),
            "Wall",
        ),
    ] {
        let _case = in_case(json!({ "label": label }));
        let table = seated(json!([strike(json!({"who": "target"})), row]));
        table.play("strike", "ada", json!({"target": "bo"}));
        table.answer(label, "bo");
        assert_eq!(health(&table), [9, 9, 9].map(Value::from));
        assert_eq!(table.balance("fame", "ada"), 0);
        table.proof();
    }
}

/// What always happens does so before anyone is asked, the first priority first.
#[test]
fn a_forced_answer_comes_first_and_priority_decides_who_is_asked() {
    let must = json!({"responds": {"to": ["blow"], "must": true}, "cost": []});
    let halve = calc("half", json!([event("amount")]), json!({"round": "floor"}));
    let hide = answer(
        "hide",
        "Thick hide",
        "blow",
        event("at_me"),
        json!([affect("make", json!({"amount": halve}))]),
        must,
    );
    let first = json!({"responds": {"to": ["blow"], "priority": 5}});
    let guard = answer(
        "guard",
        "Step in",
        "blow",
        json!({"not": event("at_me")}),
        json!([affect("redirect", json!({"to": "self"}))]),
        first,
    );
    let table = seated(json!([
        strike(json!({"who": "others"})),
        hide,
        guard,
        shield()
    ]));
    table.play("strike", "ada", json!({"target": "bo"}));
    // Cy goes first by priority, though Bo sits nearer.
    assert_eq!(asked(&table, "cy"), ["Pass", "Step in"]);
    assert!(asked(&table, "bo").is_empty());
    table.answer("Step in", "cy");
    // Six was halved for Bo, and is halved again for Cy. Now Bo could step back in.
    table.answer("Pass", "bo");
    table.answer("Pass", "cy");
    assert_eq!(health(&table), [9, 9, 8].map(Value::from));
    table.proof();
}

/// When the author hides who could answer, everybody is asked.
#[test]
fn asking_everyone_tells_nobody_who_could_answer() {
    let table = seated(json!([strike(json!({"hide": true})), shield()]));
    table.play("strike", "ada", json!({"target": "bo"}));
    assert_eq!(asked(&table, "ada"), ["Pass"]);
    table.answer("Pass", "ada");
    assert_eq!(asked(&table, "bo"), ["Pass", "Raise a shield"]);
    table.answer("Pass", "bo");
    table.answer("Pass", "cy");
    assert_eq!(health(&table), [9, 3, 9].map(Value::from));
    table.proof();
}

/// An answer is a procedure like any other, so its player can be asked inside it.
#[test]
fn an_answer_asks_its_own_player_where_the_blow_goes() {
    let steps = json!([
        {"op": "select", "as": "one", "prompt": "Who takes it?", "from": "others"},
        affect("redirect", json!({"to": {"picked": "one"}})),
    ]);
    let duck = answer("duck", "Duck", "blow", event("at_me"), steps, json!({}));
    // The blow may also be struck by a rule that the action calls.
    let called = json!([{"op": "call", "procedure": "strike"}]);
    let flurry = action("flurry", called, json!({}));
    for act in ["strike", "flurry"] {
        let _case = in_case(json!({ "act": act }));
        let table = seated(json!([strike(json!({})), flurry.clone(), duck.clone()]));
        table.play(act, "ada", json!({"target": "bo"}));
        table.answer("Duck", "bo");
        table.reload();
        assert!(!table.view("ada")["actions"]
            .rows()
            .iter()
            .any(|row| row["pick"].is_object()));
        let row = table.view("bo")["actions"]
            .rows()
            .iter()
            .find(|row| row["pick"].is_object())
            .cloned()
            .unwrap();
        table.refuse(row["id"].s(), "ada", json!({"picked": ["cy"]}));
        table.play(row["id"].s(), "bo", json!({"picked": ["cy"]}));
        table.answer("Pass", "cy");
        assert_eq!(health(&table), [9, 9, 3].map(Value::from));
        table.proof();
    }
}

#[test]
fn an_answer_to_nothing_is_not_published() {
    let said = |acts: Value| text(refused_publication(&book("broken", acts, parts())));
    for (acts, why) in [
        (
            json!([strike(json!({})), deny("gone")]),
            "nothing in this book announces that",
        ),
        (
            json!([
                strike(json!({})),
                action("odd", json!([affect("counter", json!({}))]), json!({}))
            ]),
            "only a procedure that answers",
        ),
        (
            json!([strike(json!({"event": ""}))]),
            "name what is about to happen",
        ),
        (
            json!([
                strike(json!({})),
                answer(
                    "odd",
                    "Odd",
                    "blow",
                    Value::Null,
                    json!([affect("redirect", json!({}))]),
                    json!({})
                )
            ]),
            "choose whom it goes to",
        ),
    ] {
        let _case = in_case(json!({ "why": why }));
        let said = said(acts);
        assert!(said.contains(why), "{said}");
    }
}
