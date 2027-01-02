//! M18 part 1. Production, wages and upkeep: each character makes or uses
//! something in an order the author chose, and there is not enough for all.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, lit, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;
use crate::written::in_case;

fn of(resource: &str, amount: Value) -> Value {
    json!([{"resource": resource, "amount": amount}])
}

fn provide(more: Value) -> Value {
    merged(json!({"op": "provide", "from": "everyone"}), more)
}

/// Every seat has people to feed from one store, and a rank that others see.
fn stock(store: i64) -> Value {
    let own = json!({"other_write": true});
    json!({"resources": [
        resource("store", store, 99, "shared", json!({})),
        resource("people", 0, 9, "personal", own.clone()),
        resource("rank", 0, 9, "personal", own.clone()),
        resource("coin", 0, 5, "personal", own.clone()),
        resource("hungry", 0, 9, "personal", own),
    ]})
}

fn seated(steps: Value, stock: Value, people: [i64; 3], rank: [i64; 3]) -> Project {
    let more = |name: &str| action(name, json!([adjust(name, 1, json!({}))]), json!({}));
    let acts = json!([
        action("run", steps, json!({})),
        more("people"),
        more("rank")
    ]);
    let table = published(
        &book("winter", acts, stock),
        Dice::Seed(1),
        &json!(["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat)}))),
        &Value::Null,
    );
    for (at, seat) in ["ada", "bo", "cy"].into_iter().enumerate() {
        for (name, to) in [("people", people[at]), ("rank", rank[at])] {
            (0..to).for_each(|_| drop(table.play(name, seat, json!({}))));
        }
    }
    table
}

fn all(table: &Project, name: &str) -> [i64; 3] {
    ["ada", "bo", "cy"].map(|seat| table.balance(name, seat).as_i64().unwrap())
}

/// Three ask for two. Who goes without is the author's choice, and not a matter of
/// where anyone sits.
#[test]
fn three_ask_for_two_and_the_author_says_who_goes_without() {
    let rank = json!({"item": "resource.rank"});
    for (more, hungry) in [
        (json!({}), [0, 0, 1]),
        (json!({"by": rank}), [1, 0, 0]),
        (json!({"by": rank, "order": "lowest"}), [0, 0, 1]),
        // The line can begin anywhere, and the one with the most still comes first.
        (json!({"by": rank, "from": ["others", "self"]}), [1, 0, 0]),
        (json!({"how": "everyone"}), [1, 1, 1]),
    ] {
        let _case = in_case(more.clone());
        let steps = json!([
            provide(merged(
                json!({"as": "fed", "takes": of("store", lit(1))}),
                more
            )),
            adjust(
                "hungry",
                json!({"item": "amount"}),
                json!({"target": {"picked": "fed.short"}})
            ),
        ]);
        let table = seated(steps, stock(2), [1, 1, 1], [0, 1, 2]);
        table.play("run", "ada", json!({}));
        assert_eq!(all(&table, "hungry"), hungry);
        let left = 2 - (3 - hungry.iter().sum::<i64>());
        assert_eq!(table.balance("store", "ada"), left);
        table.proof();
    }
}

/// Everyone harvests into the store first, and then it feeds what it can. Where
/// nothing else puts them in line, whoever acts comes first.
#[test]
fn production_and_upkeep_run_when_there_is_too_little() {
    for (how, store, hungry) in [
        ("first", 0, [2, 0, 0]),
        ("turns", 0, [1, 0, 1]),
        ("full", 1, [3, 0, 0]),
    ] {
        let _case = in_case(json!(how));
        let people = json!({"item": "resource.people"});
        let steps = json!([
            provide(json!({"gives": of("store", lit(1))})),
            provide(
                json!({"as": "fed", "label": "Winter", "times": people, "how": how,
                "takes": of("store", lit(1))})
            ),
            adjust(
                "hungry",
                json!({"item": "amount"}),
                json!({"target": {"picked": "fed.short"}})
            ),
        ]);
        let table = seated(steps, stock(2), [3, 1, 3], [0, 0, 0]);
        table.play("run", "bo", json!({}));
        assert_eq!(all(&table, "hungry"), hungry);
        assert_eq!(table.balance("store", "ada"), store);
        let heard = table.engine.ask("ada", "/api/state")["transcript"].to_string();
        assert!(heard.contains("Winter: there is not enough for"), "{heard}");
        table.proof();
    }
}

/// Each pays their own way, makes what they have room for, and is never left
/// owing part of it.
#[test]
fn what_is_made_goes_to_whoever_made_it_while_there_is_room() {
    for (full, store, coin) in [("lose", 0, [5, 4, 2]), ("stop", 1, [4, 4, 2])] {
        let _case = in_case(json!(full));
        let steps = json!([provide(json!({
            "times": {"item": "resource.people"}, "full": full,
            "takes": of("store", lit(1)), "gives": of("coin", lit(2)),
        }))]);
        let table = seated(steps, stock(6), [3, 2, 1], [0, 0, 0]);
        table.play("run", "ada", json!({}));
        assert_eq!(all(&table, "coin"), coin);
        assert_eq!(table.balance("store", "ada"), store);
        table.proof();
    }
}

/// Who went short is not told when it would give a hidden number away.
#[test]
fn a_hidden_number_is_not_given_away_by_who_goes_short() {
    let mut parts = stock(0);
    parts["resources"][1]["visibility"] = json!("owner");
    let steps = json!([provide(json!({"label": "Winter",
        "times": {"item": "resource.people"}, "takes": of("store", lit(1))}))]);
    let table = seated(steps, parts, [0, 1, 0], [0, 0, 0]);
    table.play("run", "ada", json!({}));
    for seat in ["ada", "bo"] {
        let seen = table.engine.ask(seat, "/api/state").to_string();
        assert!(!seen.contains("not enough"), "{seen}");
    }
    table.proof();
}

#[test]
fn a_step_that_cannot_work_is_not_published() {
    for (step, why) in [
        (provide(json!({})), "uses up or gets"),
        (
            provide(json!({"takes": of("gone", lit(1))})),
            "choose what is used up or made",
        ),
        (
            provide(json!({"takes": of("store", lit(1)), "by": ref_to("gone")})),
            "gone",
        ),
        (
            provide(json!({"takes": of("store", lit(1)), "how": "luck"})),
            "when there is too little",
        ),
        (
            provide(json!({"gives": of("purse", lit(1))})),
            "let other players change this number",
        ),
    ] {
        let _case = in_case(json!({ "why": why }));
        let mut parts = stock(1);
        let purse = resource("purse", 0, 9, "personal", json!({}));
        parts["resources"].as_array_mut().unwrap().push(purse);
        let acts = json!([action("try", json!([step]), json!({}))]);
        let said = text(refused_publication(&book("broken", acts, parts)));
        assert!(said.contains(why), "{said}");
    }
}
