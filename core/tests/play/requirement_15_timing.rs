//! Requirement 15. Windows, reactions and interrupts, one live case per clause.

use serde_json::{json, Value};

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

fn window(kind: &str, procedure: &str, prompt: &str, optional: bool) -> Value {
    json!({
        "op": "wait",
        "kind": kind,
        "procedure": procedure,
        "optional": optional,
        "prompt": prompt
    })
}

fn reaction(name: &str, steps: &Value, cost: &str) -> Value {
    construct(
        name,
        &capital(name),
        steps.clone(),
        json!({"cost": [{"resource": cost, "amount": 1}]}),
    )
}

#[test]
fn requirement_15_before_and_after_execution_windows() {
    for (kind, harm_seen) in [("before", 0), ("after", 3)] {
        let (hit, wait) = (
            adjust("harm", json!(3), json!({})),
            window(kind, "brace", "Respond?", true),
        );
        let authored = book(
            "gate",
            json!([
                action(
                    "ram",
                    &if kind == "before" {
                        json!([wait, hit])
                    } else {
                        json!([hit, wait])
                    },
                    json!({})
                ),
                reaction(
                    "brace",
                    &json!([
                        adjust("harm", json!(-1), json!({})),
                        adjust("braced", json!(1), json!({}))
                    ]),
                    "guard"
                )
            ]),
            json!({
                "resources": [
                    resource("harm", 0, 9, "personal", json!({})),
                    resource("guard", 1, 9, "personal", json!({})),
                    resource("braced", 0, 9, "personal", json!({}))
                ]
            }),
        );
        {
            let _case = in_case(json!({"window": kind}));
            {
                let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
                table.play("ram", "ada", json!({}));
                assert_eq!(table.balance("harm", "ada"), harm_seen);
                table.reload();
                table.answer("Play", "ada");
                // Before the blow there is no harm to remove. After it, one is taken back.
                assert_eq!(
                    table.balance("harm", "ada"),
                    if kind == "before" { 3 } else { 2 }
                );
                assert_eq!(
                    json!([
                        table.balance("guard", "ada"),
                        table.balance("braced", "ada")
                    ]),
                    json!([0, 1])
                );
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_15_simultaneous_decisions() {
    let authored = book(
        "vote",
        json!([action(
            "call-vote",
            json!([
                {
                    "op": "choice",
                    "participants": ["ada", "bo"],
                    "as": "votes",
                    "prompt": "Vote.",
                    "options": [{"id": "yes", "label": "Yes"}, {"id": "no", "label": "No"}]
                },
                {"op": "advance", "track": "motion", "amount": lit(json!(1))}
            ]),
            json!({})
        )]),
        json!({
            "tracks": [{"id": "motion", "label": "Motion", "min": 0, "max": 3, "initial": 0}]
        }),
    );
    for order in [json!(["ada", "bo"]), json!(["bo", "ada"])] {
        {
            let _case = in_case(json!({"order": order}));
            {
                let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
                table.play("call-vote", "ada", json!({}));
                let found = order.clone();
                table.answer("Yes", found[0].s());
                assert_eq!(table.state()["values"]["[\"track\", \"motion\"]"], 0);
                // The other seat cannot see that vote, and the first seat cannot vote again.
                assert!(!text(
                    &table.view(found[1].s()).get_or("procedures", json!({}))["pending"]
                )
                .contains("yes"));
                assert_eq!(table.answers(found[0].s()), json!({}));
                table.reload();
                table.answer("No", found[1].s());
                assert_eq!(table.state()["values"]["[\"track\", \"motion\"]"], 1);
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_15_reaction_allowances() {
    for allowance in [2, 1] {
        let authored = book(
            "duel",
            json!([
                action(
                    "press",
                    json!([
                        adjust("harm", json!(2), json!({})),
                        window("reaction", "parry", "Respond?", true),
                        adjust("round", json!(1), json!({}))
                    ]),
                    json!({})
                ),
                reaction(
                    "parry",
                    &json!([adjust("harm", json!(-2), json!({}))]),
                    "guard"
                )
            ]),
            json!({
                "resources": [
                    resource("harm", 0, 9, "personal", json!({})),
                    resource("round", 0, 9, "personal", json!({})),
                    resource("guard", allowance, 9, "personal", json!({}))
                ]
            }),
        );
        {
            let _case = in_case(json!({"allowance": allowance}));
            {
                let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
                table.play("press", "ada", json!({}));
                table.answer("Parry", "ada");
                table.play("press", "ada", json!({}));
                assert_eq!(table.answers("ada").has("Parry"), allowance == 2);
                table.answer(if allowance == 2 { "Parry" } else { "Pass" }, "ada");
                assert_eq!(
                    table.balance("harm", "ada"),
                    if allowance == 2 { 0 } else { 2 }
                );
                assert_eq!(table.balance("round", "ada"), 2);
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_15_priority_resolution() {
    let ward = |name: &str, priority: i64, change: Value| {
        merged(
            json!({
                "op": "effect",
                "id": name,
                "listen": "adjust",
                "resource": "harm",
                "priority": priority
            }),
            &change,
        )
    };

    for (shield, hex_, harm) in [(1, 2, 3), (2, 1, 1)] {
        let authored = book(
            "ward",
            json!([
                action(
                    "prepare",
                    json!([
                        ward("shield", shield, json!({"replace": 1})),
                        ward("hex", hex_, json!({"add": 2}))
                    ]),
                    json!({})
                ),
                action(
                    "suffer",
                    json!([adjust("harm", json!(5), json!({}))]),
                    json!({})
                )
            ]),
            json!({"resources": [resource("harm", 0, 9, "personal", json!({}))]}),
        );
        {
            let _case = in_case(json!({"shield": shield, "hex": hex_}));
            {
                let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
                table.play("prepare", "ada", json!({}));
                table.reload();
                table.play("suffer", "ada", json!({}));
                assert_eq!(table.balance("harm", "ada"), harm);
                table.proof();
            }
        }
    }
}

#[test]
fn requirement_15_protected_execution_steps() {
    let authored = book(
        "rite",
        json!([
            action(
                "bind",
                json!([
                    adjust("salt", json!(-1), json!({})),
                    {"op": "commit"},
                    adjust("circle", json!(1), json!({})),
                    window("reaction", "break-off", "Respond?", true),
                    roll("die", 6, 1, json!({"against": lit(json!(4))})),
                    branch(calc("lt", json!([total("die", "margin"), 0]), json!({})), json!([
                        {"op": "cancel", "refund": ["staged"], "stop": true}
                    ]), &Value::Null),
                    adjust("bound", json!(1), json!({}))
                ]),
                json!({})
            ),
            action(
                "wander",
                json!([adjust("circle", json!(1), json!({}))]),
                json!({})
            ),
            reaction(
                "break-off",
                &json!([adjust("bound", json!(0), json!({}))]),
                "guard"
            )
        ]),
        json!({
            "resources": [
                resource("salt", 2, 9, "personal", json!({})),
                resource("circle", 0, 9, "personal", json!({})),
                resource("bound", 0, 9, "personal", json!({})),
                resource("guard", 1, 9, "personal", json!({}))
            ]
        }),
    );
    {
        let table = published(&authored, Dice::Faces(vec![1]), &Value::Null, &Value::Null);
        table.play("bind", "ada", json!({}));
        // The open step cannot be entered by another action from either seat.
        for seat in ["ada", "bo"] {
            table.refuse("wander", seat, json!({}));
        }
        table.answer("Pass", "ada");
        assert_eq!(
            list(
                ["circle", "bound"]
                    .into_iter()
                    .map(|n| table.balance(n, "ada"))
            ),
            json!([0, 0])
        );
        table.proof();
    }
}

#[test]
fn requirement_15_nested_interruptions() {
    let authored = book(
        "fence",
        json!([
            action(
                "lunge",
                json!([
                    adjust("harm", json!(3), json!({})),
                    window("reaction", "parry", "Respond?", true),
                    adjust("beats", json!(1), json!({}))
                ]),
                json!({})
            ),
            reaction(
                "parry",
                &json!([
                    adjust("harm", json!(-3), json!({})),
                    window("reaction", "feint", "Respond?", true),
                    adjust("beats", json!(1), json!({}))
                ]),
                "guard"
            ),
            reaction(
                "feint",
                &json!([adjust("harm", json!(1), json!({}))]),
                "wit"
            )
        ]),
        json!({
            "resources": [
                resource("harm", 0, 9, "personal", json!({})),
                resource("beats", 0, 9, "personal", json!({})),
                resource("guard", 1, 9, "personal", json!({})),
                resource("wit", 1, 9, "personal", json!({}))
            ]
        }),
    );
    {
        let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
        table.play("lunge", "ada", json!({}));
        table.answer("Parry", "ada");
        assert_eq!(
            json!([table.balance("harm", "ada"), table.balance("beats", "ada")]),
            json!([0, 0])
        );
        table.reload();
        table.answer("Feint", "ada");
        assert_eq!(
            json!([table.balance("harm", "ada"), table.balance("beats", "ada")]),
            json!([1, 2])
        );
        assert_eq!(
            json!([table.balance("guard", "ada"), table.balance("wit", "ada")]),
            json!([0, 0])
        );
        table.proof();
    }
}

#[test]
fn requirement_15_pass_and_decline_handling() {
    let bout = |optional: bool| {
        book(
            "bout",
            json!([
                action(
                    "swing",
                    json!([
                        window("reaction", "duck", "Respond?", optional),
                        adjust("harm", json!(2), json!({}))
                    ]),
                    json!({})
                ),
                reaction(
                    "duck",
                    &json!([adjust("poise", json!(1), json!({}))]),
                    "guard"
                )
            ]),
            json!({
                "resources": [
                    resource("harm", 0, 9, "personal", json!({})),
                    resource("poise", 0, 9, "personal", json!({})),
                    resource("guard", 1, 9, "personal", json!({}))
                ]
            }),
        )
    };

    {
        let table = published(&bout(true), Dice::Seed(1), &Value::Null, &Value::Null);
        table.play("swing", "ada", json!({}));
        table.answer("Pass", "ada");
        assert_eq!(
            list(
                ["harm", "poise", "guard"]
                    .into_iter()
                    .map(|n| table.balance(n, "ada"))
            ),
            json!([2, 0, 1])
        );
        assert!(table.offers("ada").has("swing"));
        table.proof();
    }
    {
        let table = published(&bout(false), Dice::Seed(1), &Value::Null, &Value::Null);
        table.play("swing", "ada", json!({}));
        assert_eq!(set(keys(&table.answers("ada")).rows()), set(["Duck"]));
    }
}

#[test]
fn requirement_15_suspended_execution_across_restarts() {
    let authored = book(
        "siege",
        json!([
            action(
                "assault",
                json!([
                    roll("die", 6, 1, json!({})),
                    adjust("harm", total("die", "sum"), json!({})),
                    window("reaction", "shelter", "Respond?", true),
                    roll("second", 6, 1, json!({})),
                    adjust("harm", total("second", "sum"), json!({}))
                ]),
                json!({})
            ),
            reaction(
                "shelter",
                &json!([adjust("harm", json!(-1), json!({}))]),
                "guard"
            )
        ]),
        json!({
            "resources": [
                resource("harm", 0, 20, "personal", json!({})),
                resource("guard", 1, 9, "personal", json!({}))
            ]
        }),
    );
    {
        let table = published(
            &authored,
            Dice::Faces(vec![4, 2]),
            &Value::Null,
            &Value::Null,
        );
        table.play("assault", "ada", json!({}));
        assert_eq!(
            json!([table.balance("harm", "ada"), table.rolls()]),
            json!([4, [4]])
        );
        let before = table.view("ada");
        table.reload();
        table.reload();
        assert_eq!(table.view("ada"), before);
        table.answer("Shelter", "ada");
        // The first die was not drawn again, and the second follows it in the stream.
        assert_eq!(
            json!([table.balance("harm", "ada"), table.rolls()]),
            json!([5, [4, 2]])
        );
        table.proof();
    }
}
