//! M12 part 6. Rules that count what was done, spinners whose parts grow and
//! close, and bags that run out.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;
use crate::written::in_case;

fn done(what: Value, since: Value, more: Value) -> Value {
    merged(json!({"done": what, "since": since}), more)
}

fn is(node: Value, number: i64) -> Value {
    calc("eq", json!([node, number]), json!({}))
}

/// A step that leaves everything as it was.
fn nothing() -> Value {
    json!([{"op": "set", "name": "idle", "value": {"lit": 1}}])
}

fn seated(acts: Value, more: Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat)}));
    let parts = merged(
        json!({"resources": [
            resource("luck", 0, 99, "personal", json!({})),
            resource("heat", 0, 1, "personal", json!({})),
        ]}),
        more,
    );
    published(
        &book("doings", acts, parts),
        Dice::Seed(1),
        &json!(seats),
        &Value::Null,
    )
}

/// Luck for a second thing done that was not done yet.
fn deed(id: &str, since: &Value) -> Value {
    let different = done(json!("any"), since.clone(), json!({"distinct": true}));
    let this = done(json!([id]), since.clone(), json!({}));
    let second = json!({"all": [is(different, 1), is(this, 0)]});
    let steps = json!([branch(
        second,
        json!([adjust("luck", 1, json!({}))]),
        json!([])
    )]);
    action(id, steps, json!({}))
}

fn round_of(table: &Project) {
    for seat in ["ada", "bo", "cy"] {
        table.play("end-turn", seat, json!({}));
    }
}

fn turns() -> Value {
    json!({"turns": {"phases": [{"id": "day", "who": "each"}]}})
}

#[test]
fn the_second_different_thing_done_in_a_round_is_rewarded() {
    let round = json!("round");
    let table = seated(json!([deed("dig", &round), deed("sing", &round)]), turns());
    let luck = || table.balance("luck", "ada");
    for (act, now) in [("dig", 0), ("dig", 0), ("sing", 1), ("sing", 1), ("dig", 1)] {
        let _case = in_case(json!({ "act": act }));
        table.play(act, "ada", json!({}));
        assert_eq!(luck(), now);
    }
    table.play("end-turn", "ada", json!({}));
    // What Ada did is not what Bo did.
    table.play("sing", "bo", json!({}));
    assert_eq!(table.balance("luck", "bo"), 0);
    table.reload();
    for seat in ["bo", "cy"] {
        table.play("end-turn", seat, json!({}));
    }
    table.play("sing", "ada", json!({}));
    assert_eq!(luck(), 1);
    table.play("dig", "ada", json!({}));
    assert_eq!(luck(), 2);
    table.proof();
}

/// The author's own window goes on past a round and ends when they say.
#[test]
fn a_scene_lasts_until_somebody_starts_the_next() {
    let scene = json!({"played": "scene"});
    let acts = json!([
        deed("dig", &scene),
        deed("sing", &scene),
        action("scene", nothing(), json!({}))
    ]);
    let table = seated(acts, turns());
    table.play("dig", "ada", json!({}));
    round_of(&table);
    table.play("sing", "ada", json!({}));
    assert_eq!(table.balance("luck", "ada"), 1);
    table.play("scene", "ada", json!({}));
    table.play("sing", "ada", json!({}));
    assert_eq!(table.balance("luck", "ada"), 1);
    table.play("dig", "ada", json!({}));
    assert_eq!(table.balance("luck", "ada"), 2);
    table.proof();
}

#[test]
fn a_limit_starts_again_with_the_turn() {
    for (named, more) in [("by phases", turns()), ("with one clock", json!({}))] {
        let _case = in_case(json!({ "turns": named }));
        let once = calc(
            "lt",
            json!([done(json!(["nap"]), json!("turn"), json!({})), 1]),
            json!({}),
        );
        let nap = action("nap", nothing(), json!({ "available": once }));
        let table = seated(json!([nap]), more);
        table.play("nap", "ada", json!({}));
        assert!(table.blocked("nap", "ada").truthy());
        table.refuse("nap", "ada", json!({}));
        round_of(&table);
        assert!(!table.blocked("nap", "ada").truthy());
        table.play("nap", "ada", json!({}));
        table.proof();
    }
}

#[test]
fn a_count_of_nothing_in_the_book_is_not_published() {
    for (node, why) in [
        (
            done(json!(["gone"]), json!("round"), json!({})),
            "choose an action of this book",
        ),
        (
            done(json!("any"), json!("phase"), json!({})),
            "this book has no phases",
        ),
        (
            done(json!("any"), json!({"played": "gone"}), json!({})),
            "starts the count again",
        ),
    ] {
        let _case = in_case(json!({ "why": why }));
        let acts = json!([action(
            "dig",
            json!([adjust("luck", node, json!({}))]),
            json!({})
        )]);
        let parts = json!({"resources": [resource("luck", 0, 99, "personal", json!({}))]});
        let said = text(refused_publication(&book("broken", acts, parts)));
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn a_part_of_a_spinner_can_close_and_another_open() {
    let wheel = json!({"op": "spin", "as": "prize", "parts": [
        {"id": "small", "label": "Small", "width": calc("sub", json!([1, ref_to("resource.heat")]), json!({})), "worth": {"lit": 1}},
        {"id": "big", "label": "Big", "width": ref_to("resource.heat"), "worth": {"lit": 10}}]});
    let warm = branch(
        json!({"graded": "prize", "is": "small"}),
        json!([adjust("heat", 1, json!({}))]),
        json!([]),
    );
    let win = adjust("luck", ref_to("prize"), json!({}));
    let table = seated(
        json!([action("spin", json!([wheel, win, warm]), json!({}))]),
        json!({}),
    );
    for now in [1, 11, 21] {
        table.play("spin", "ada", json!({}));
        assert!(table.drawn().rows().is_empty(), "one place needs no throw");
        assert_eq!(table.balance("luck", "ada"), now);
        table.reload();
    }
    table.proof();
}

fn bag(more: Value) -> Project {
    let pull = merged(
        json!({"op": "token_draw", "as": "token", "from": "bag"}),
        more,
    );
    let keep = json!({"op": "choice", "as": "back", "type": "boolean", "prompt": "Put it back?",
        "options": [{"id": "yes", "label": "Yes", "value": true}, {"id": "no", "label": "No", "value": false}]});
    let back = json!([{"op": "token_return", "token": ref_to("token"), "to": "bag"}]);
    let steps = json!([pull, keep, branch(ref_to("back"), back, json!([]))]);
    let zones = json!({"zones": [
        {"id": "bag", "initial": ["red"]},
        {"id": "revealed", "visibility": "public", "initial": []}]});
    seated(json!([action("pull", steps, json!({}))]), zones)
}

/// The last token can go back or stay out, and the author says what an empty bag does.
#[test]
fn an_empty_bag_does_what_its_author_wrote() {
    let table = bag(json!({"empty": "refuse"}));
    table.play("pull", "ada", json!({}));
    table.answer("Yes", "ada");
    table.play("pull", "ada", json!({}));
    table.answer("No", "ada");
    assert_eq!(table.zone("bag", "ada"), json!([]));
    table.refuse("pull", "ada", json!({}));
    table.proof();

    let table = bag(json!({"empty": "refill", "refill": "revealed"}));
    for _ in 0..3 {
        table.play("pull", "bo", json!({}));
        table.answer("No", "bo");
        assert_eq!(table.zone("bag", "bo"), json!([]));
    }
    table.proof();

    let table = bag(json!({"keep_in": true, "empty": "refuse"}));
    for _ in 0..3 {
        table.play("pull", "cy", json!({}));
        table.answer("No", "cy");
        assert_eq!(table.zone("bag", "cy"), json!(["red"]));
    }
    table.proof();
}
