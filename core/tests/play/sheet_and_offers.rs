//! What an authored book reads from a character's sheet, and whom a seat may act on.
//!
//! Every table here is an original published book with two seats and Python gameplay off.

use serde_json::{json, Value};

use crate::projects::action;
use crate::projects::adjust;
use crate::projects::book;
use crate::projects::calc;
use crate::projects::published;
use crate::projects::ref_to;
use crate::projects::refused_publication;
use crate::projects::resource;
use crate::projects::roll;
use crate::projects::total;
use crate::table::*;
use crate::written::*;

fn party(ada: &Value, bo: &Value) -> Value {
    json!([
        {"id": "ada", "name": "Ada", "hp": 10, "fields": ada},
        {
            "id": "bo",
            "name": "Bo",
            "hp": 10,
            "fields": if !bo.is_null() { bo.clone() } else { json!({}) }
        }
    ])
}

/// Diving needs breath. The balance is fed by one named sheet field.
fn breath_book(name: &str, field: &str, key: &str, binding: Value) -> Value {
    let dive = action(
        "dive",
        json!([adjust("depth", json!(1), json!({}))]),
        json!({"cost": [{"resource": key, "amount": 2}]}),
    );
    book(
        name,
        json!([dive]),
        json!({
            "resources": [
                resource(key, 3, 9, "personal", merged(json!({"sheet": {"field": field}}), &binding)),
                resource("depth", 0, 9, "personal", json!({}))
            ]
        }),
    )
}

// --- one-time reads
#[test]
fn a_sheet_number_decides_the_offer_and_zero_is_a_number() {
    for (value, offered) in [(0, false), (1, false), (2, true), (9, true)] {
        {
            let _case = in_case(json!({"value": value, "offered": offered}));
            {
                let table = published(
                    &breath_book("breath", "lung", "breath", json!({})),
                    Dice::Seed(1),
                    &party(&json!({"lung": value}), &json!({"lung": 9})),
                    &Value::Null,
                );
                assert_eq!(table.balance("breath", "ada"), value);
                assert!(table.offers("ada").has("dive") == offered);
                assert!(
                    table.offers("bo").has("dive"),
                    "one seat's sheet reached the other"
                );
                if !offered {
                    table.refuse("dive", "ada", json!({}));
                }
            }
        }
    }
}

#[test]
fn a_paid_balance_is_never_filled_again_from_the_sheet() {
    {
        let table = published(
            &breath_book("spent", "lung", "breath", json!({})),
            Dice::Seed(1),
            &party(&json!({"lung": 4}), &Value::Null),
            &Value::Null,
        );
        table.play("dive", "ada", json!({}));
        assert_eq!(
            json!([
                table.balance("breath", "ada"),
                table.balance("depth", "ada")
            ]),
            json!([2, 1])
        );
        table
            .engine
            .edit_card("ada", |card| card["fields"]["lung"] = json!(9));
        assert_eq!(table.balance("breath", "ada"), 2);
        table.play("dive", "ada", json!({}));
        assert_eq!(table.balance("breath", "ada"), 0);
        table.refuse("dive", "ada", json!({}));
        table.reload();
        assert_eq!(table.balance("breath", "ada"), 0);
    }
}

#[test]
fn a_missing_number_keeps_the_start_unless_the_book_requires_it() {
    {
        let table = published(
            &breath_book("optional", "lung", "breath", json!({"missing": "optional"})),
            Dice::Seed(1),
            &party(&json!({"Lung ": 9}), &Value::Null),
            &Value::Null,
        );
        assert_eq!(table.balance("breath", "ada"), 3);
    }
    {
        let table = published(
            &breath_book("required", "lung", "breath", json!({"missing": "required"})),
            Dice::Seed(1),
            &party(&json!({"lung": 5}), &json!({})),
            &Value::Null,
        );
        assert_eq!(table.balance("breath", "ada"), 5);
        assert!(table.blocked("dive", "bo").has("no number for lung"));
        assert!(table
            .refuse("dive", "bo", json!({}))
            .contains("no number for lung"));
        // The seat that did fill the sheet plays on.
        table.play("dive", "ada", json!({}));
        assert_eq!(table.balance("breath", "ada"), 3);
    }
}

#[test]
fn a_number_the_book_cannot_hold_is_refused_and_changes_nothing() {
    for (value, words) in [
        (json!(12), "outside bounds"),
        (json!(-1), "outside bounds"),
        (json!("many"), "whole number"),
        (json!(1.5), "whole number"),
        (json!(true), "whole number"),
    ] {
        {
            let _case = in_case(json!({"value": value, "words": words}));
            {
                let table = published(
                    &breath_book("bounds", "lung", "breath", json!({})),
                    Dice::Seed(1),
                    &party(&json!({"lung": 4}), &json!({"lung": 4})),
                    &Value::Null,
                );
                table
                    .engine
                    .edit_card("ada", |card| card["fields"]["lung"] = value.clone());
                // The page still opens, and the greyed-out action says what is wrong.
                assert!(table.blocked("dive", "ada").has(words));
                assert!(table.refuse("dive", "ada", json!({})).contains(words));
                table.play("dive", "bo", json!({}));
                assert_eq!(table.balance("breath", "bo"), 2);
            }
        }
    }
}

#[test]
fn renaming_the_balance_and_the_field_changes_nothing_a_player_sees() {
    let mut shown = json!([]);
    for (name, field, key) in [("plain", "lung", "breath"), ("renamed", "kelp", "quartz")] {
        {
            let table = published(
                &breath_book(name, field, key, json!({})),
                Dice::Seed(1),
                &party(
                    &json!({(field): 5, (key): 1, "depth": 8}),
                    &json!({(field): 2}),
                ),
                &Value::Null,
            );
            table.play("dive", "ada", json!({}));
            shown.push(json!([
                table.balance(key, "ada"),
                table.balance("depth", "ada"),
                table.balance(key, "bo"),
                sorted(&table.offers("ada")),
                sorted(&table.offers("bo"))
            ]));
            // A field that merely shares a balance's name is not a source for it.
            assert_eq!(table.balance("depth", "ada"), 1);
            table.proof();
        }
    }
    assert_eq!(shown[0], shown[1]);
}

// --- live reads
/// Reach is read from the sheet each time. It sets how far a throw goes.
fn reach_book(name: &str, mut extra: Value) -> Value {
    let throw = action(
        "throw",
        json!([
            roll("die", 6, 1, json!({})),
            adjust(
                "shore",
                calc(
                    "add",
                    json!([total("die", "sum"), ref_to("resource.reach")]),
                    json!({})
                ),
                json!({})
            )
        ]),
        json!({}),
    );
    book(
        name,
        joined(json!([throw]), extra.drop_or("actions", json!([]))),
        merged(
            json!({
                "resources": [
                    resource("reach", 1, 9, "personal", json!({
                        "sheet": {"field": "arm"},
                        "read": "execution"
                    })),
                    resource("shore", 0, 99, "personal", json!({}))
                ]
            }),
            &extra,
        ),
    )
}

#[test]
fn a_live_number_follows_the_sheet_and_a_repeat_keeps_the_old_answer() {
    {
        let table = published(
            &reach_book("live", json!({})),
            Dice::Faces(vec![3, 3]),
            &party(&json!({"arm": 2}), &json!({"arm": 7})),
            &Value::Null,
        );
        table.play("throw", "ada", json!({}));
        assert_eq!(table.balance("shore", "ada"), 5);
        table
            .engine
            .edit_card("ada", |card| card["fields"]["arm"] = json!(6));
        assert_eq!(table.balance("reach", "ada"), 6);
        assert_eq!(
            table.balance("shore", "ada"),
            5,
            "a finished throw moved with the sheet"
        );
        table.play("throw", "ada", json!({}));
        assert_eq!(table.balance("shore", "ada"), 14);
        assert!(table.repeat(0)["duplicate"] == true);
        assert_eq!(table.balance("shore", "ada"), 14);
    }
}

/// Studio rehearsal reads the sheet again before each action, and so does the table.
#[test]
fn a_live_number_can_be_spent_only_inside_one_action() {
    let lean = action(
        "lean",
        json!([adjust("shore", ref_to("resource.reach"), json!({}))]),
        json!({"cost": [{"resource": "reach", "amount": 2}]}),
    );
    {
        let table = published(
            &reach_book("paid", json!({"actions": [lean]})),
            Dice::Seed(1),
            &party(&json!({"arm": 3}), &Value::Null),
            &Value::Null,
        );
        for landed in [1, 2] {
            table.play("lean", "ada", json!({}));
            assert_eq!(
                table.balance("shore", "ada"),
                landed,
                "the cost was not taken before the step"
            );
            assert_eq!(table.balance("reach", "ada"), 3);
        }
        table
            .engine
            .edit_card("ada", |card| card["fields"]["arm"] = json!(1));
        table.refuse("lean", "ada", json!({}));
    }
}

/// The author's own field, spent by an action and changed at the table in between.
#[test]
fn a_number_kept_on_the_sheet_is_read_and_written_there() {
    let dive = action(
        "dive",
        json!([adjust("depth", json!(1), json!({}))]),
        json!({"cost": [{"resource": "breath", "amount": 2}]}),
    );
    let authored = book(
        "kept",
        json!([dive]),
        json!({
            "resources": [
                resource("breath", 3, 9, "personal", json!({
                    "sheet": {"field": "lung"},
                    "read": "linked"
                })),
                resource("depth", 0, 9, "personal", json!({}))
            ]
        }),
    );
    {
        let table = published(
            &authored,
            Dice::Seed(1),
            &party(&json!({"lung": 6, "other": 1}), &json!({})),
            &Value::Null,
        );
        table.play("dive", "ada", json!({}));
        assert_eq!(
            table.engine.sheet("ada")["fields"],
            json!({"lung": 4, "other": 1})
        );
        table
            .engine
            .edit_card("ada", |card| card["fields"]["lung"] = json!(3));
        assert_eq!(table.balance("breath", "ada"), 3);
        table.play("dive", "ada", json!({}));
        table.refuse("dive", "ada", json!({}));
        assert_eq!(table.engine.sheet("ada")["fields"]["lung"], 1);
        // A sheet without the number starts from the book's, and keeps what is left.
        assert_eq!(
            table.engine.sheet("bo").get_or("fields", json!({})),
            json!({})
        );
        table.play("dive", "bo", json!({}));
        assert_eq!(table.engine.sheet("bo")["fields"], json!({"lung": 1}));
        table.reload();
        assert_eq!(
            json!([
                table.balance("breath", "ada"),
                table.balance("breath", "bo")
            ]),
            json!([1, 1])
        );
    }
}

#[test]
fn a_number_worked_out_from_others_cannot_be_kept_on_the_sheet() {
    let reasons = refused_publication(&book(
        "derived",
        json!([action(
            "wait",
            json!([adjust("aim", json!(1), json!({}))]),
            json!({})
        )]),
        json!({
            "resources": [
                resource("aim", 0, 9, "personal", json!({
                    "sheet": {"modifier": "STR"},
                    "read": "linked"
                }))
            ]
        }),
    ));
    assert!(
        reasons
            .rows()
            .iter()
            .any(|reason| reason.has("worked out from others")),
        "{}",
        reasons
    );
}

// --- whom a seat may act on
/// Ada spends her own rope to lift another seat, whose reply waits on them.
fn crew_book(name: &str, other_write: bool, parts: Value) -> Value {
    let haul = action(
        "haul",
        json!([
            roll("die", 6, 1, json!({})),
            adjust("height", total("die", "sum"), json!({"target": "other"}))
        ]),
        merged(
            json!({"target": "other_actor", "cost": [{"resource": "rope", "amount": 1}]}),
            &parts,
        ),
    );
    book(
        name,
        json!([haul]),
        json!({
            "resources": [
                resource("rope", 2, 9, "personal", json!({})),
                resource("height", 0, 9, "personal", json!({"other_write": other_write})),
                resource("secret", 4, 9, "personal", json!({"visibility": "gm"}))
            ]
        }),
    )
}

#[test]
fn the_payer_and_the_target_are_never_confused() {
    {
        let table = published(
            &crew_book("crew", true, json!({})),
            Dice::Faces(vec![6, 2]),
            &Value::Null,
            &Value::Null,
        );
        assert!(table.offers("ada").has("haul"));
        table.play("haul", "ada", json!({"target": "bo"}));
        assert_eq!(
            json!([table.balance("rope", "ada"), table.balance("rope", "bo")]),
            json!([1, 2])
        );
        assert_eq!(
            json!([
                table.balance("height", "ada"),
                table.balance("height", "bo")
            ]),
            json!([0, 6])
        );
        table.play("haul", "ada", json!({"target": "bo"}));
        // Ada's rope is gone. Bo never paid, so Bo may still haul.
        assert!(!table.offers("ada").has("haul"));
        table.refuse("haul", "ada", json!({"target": "bo"}));
        assert!(table.offers("bo").has("haul"));
        table.proof();
    }
}

#[test]
fn an_unavailable_target_draws_and_spends_nothing() {
    for target in [Value::Null, json!("ada"), json!("nobody"), json!("chest")] {
        {
            let _case = in_case(json!({"target": target}));
            {
                let table = published(
                    &crew_book("refused", true, json!({})),
                    Dice::Faces(vec![2]),
                    &Value::Null,
                    &Value::Null,
                );
                table.refuse(
                    "haul",
                    "ada",
                    if target.truthy() {
                        json!({"target": target})
                    } else {
                        json!({})
                    },
                );
                assert_eq!(table.balance("rope", "ada"), 2);
            }
        }
    }
}

#[test]
fn a_dead_or_departed_target_stops_being_offered() {
    let mut fallen = crew_book("fallen", true, json!({}));
    fallen["procedures"]["resources"].push(resource(
        "health",
        9,
        9,
        "personal",
        json!({"sheet": {"entry": "hp"}}),
    ));
    {
        let table = published(&fallen, Dice::Seed(1), &Value::Null, &Value::Null);
        assert!(table.offers("ada").has("haul"));
        table.engine.edit_sheet("bo", json!({"hp": 0}));
        assert!(!table.offers("ada").has("haul"));
        table.refuse("haul", "ada", json!({"target": "bo"}));
    }
}

#[test]
fn a_refusal_never_tells_one_seat_what_the_other_hides() {
    let peek = action(
        "peek",
        json!([adjust("height", json!(1), json!({}))]),
        json!({"available": calc("gt", json!([ref_to("resource.secret"), 5]), json!({}))}),
    );
    {
        let table = published(
            &book(
                "quiet",
                json!([peek]),
                json!({
                    "resources": [
                        resource("height", 0, 9, "personal", json!({})),
                        resource("secret", 4, 9, "personal", json!({"visibility": "gm"}))
                    ]
                }),
            ),
            Dice::Seed(1),
            &Value::Null,
            &Value::Null,
        );
        let words = format!(
            "{}{}",
            table.view("ada"),
            table.refuse("peek", "ada", json!({}))
        );
        assert!(!words.to_lowercase().contains("secret"));
    }
}

/// Too little of it, or a sheet that lacks it, greys the action out without saying which.
#[test]
fn a_reason_never_names_a_number_only_the_gm_sees() {
    let pay = action(
        "pay",
        json!([adjust("height", json!(1), json!({}))]),
        json!({"cost": [{"resource": "omen", "amount": 5}]}),
    );
    let read = action(
        "read",
        json!([adjust("height", ref_to("resource.omen"), json!({}))]),
        json!({}),
    );
    let hidden = resource(
        "omen",
        4,
        9,
        "personal",
        json!({
            "visibility": "gm",
            "label": "Buried crown",
            "sheet": {"field": "crown"},
            "missing": "required"
        }),
    );
    {
        let table = published(
            &book(
                "hush",
                json!([pay, read]),
                json!({"resources": [resource("height", 0, 9, "personal", json!({})), hidden]}),
            ),
            Dice::Seed(1),
            &party(&json!({"crown": 4}), &json!({})),
            &Value::Null,
        );
        assert_eq!(table.blocked("pay", "ada"), "Requirement not met");
        assert!(table.offers("ada").has("read"));
        assert_eq!(
            table.blocked("read", "bo"),
            "The GM needs to finish your character sheet"
        );
        for seat in ["ada", "bo"] {
            let words = format!(
                "{}{}",
                table.view(seat),
                table.refuse("pay", seat, json!({}))
            )
            .to_lowercase();
            assert!(
                !(["omen", "crown"]
                    .into_iter()
                    .any(|name| words.contains(name))),
                "{}",
                words
            );
        }
    }
}

#[test]
fn an_effect_on_everyone_changes_a_shared_number_once() {
    let mut steps = list(["shared-pot", "own-pot"].into_iter().map(|name| {
        merged(
            adjust(name, json!(2), json!({})),
            json!({"target": "party"}),
        )
    }));
    steps.extend(list(["shared-clock", "own-clock"].into_iter().map(
        |name| json!({"op": "advance", "track": name, "amount": {"lit": 1}, "target": "party"}),
    )));
    let tracks = list([("shared", "shared"), ("own", "personal")].into_iter().map(
        |(owner, kind)| {
            json!({
                "id": format!("{owner}-clock"),
                "label": owner,
                "min": 0,
                "max": 9,
                "initial": 0,
                "owner": kind
            })
        },
    ));
    {
        let table = published(
            &book(
                "tide",
                json!([action("rise", &steps, json!({}))]),
                json!({
                    "tracks": tracks,
                    "resources": [
                        resource("shared-pot", 0, 9, "shared", json!({})),
                        resource("own-pot", 0, 9, "personal", json!({}))
                    ]
                }),
            ),
            Dice::Seed(1),
            &Value::Null,
            &Value::Null,
        );
        table.play("rise", "ada", json!({}));
        for seat in ["ada", "bo"] {
            let view = table.view(seat);
            let parts = ["resources", "tracks"]
                .into_iter()
                .flat_map(|part| view[part].rows());
            let shown = object(parts.map(|row| (text(&row["id"]), row["current"].clone())));
            assert_eq!(
                shown,
                json!({"shared-pot": 2, "own-pot": 2, "shared-clock": 1, "own-clock": 1})
            );
        }
        table.proof();
    }
}

/// Also when a helper does it. The GM's own procedures may still roll in private.
#[test]
fn an_action_no_player_could_use_is_refused_before_publication() {
    for (bad, words) in [
        (
            merged(roll("die", 6, 1, json!({})), json!({"visibility": "owner"})),
            "private step",
        ),
        (
            merged(roll("die", 6, 1, json!({})), json!({"instrument": "flat"})),
            "weight of at least 1",
        ),
        (
            json!({"op": "reroll", "roll": "fair", "count": 1}),
            "Name the die",
        ),
    ] {
        {
            let _case = in_case(json!({"bad": bad, "words": words}));
            let flat = json!([{"id": "flat", "faces": [{"value": {"number": 1}, "weight": 0}]}]);
            let mut steps = json!([
                roll("fair", 6, 1, json!({})),
                adjust("height", total("fair", "sum"), json!({})),
                bad
            ]);
            if bad["op"] == "roll" {
                steps.push(adjust("height", total("die", "sum"), json!({})));
            }
            let helper = merged(
                action("helper", &steps, json!({})),
                json!({"player_action": false}),
            );
            let call = action(
                "call",
                json!([{"op": "call", "procedure": "helper", "inputs": {}}]),
                json!({}),
            );
            let kept = json!([resource("height", 0, 99, "personal", json!({}))]);
            for rows in [
                json!([action("open", &steps, json!({}))]),
                json!([call, helper]),
            ] {
                let reasons = refused_publication(&book(
                    "dud",
                    &rows,
                    json!({"resources": kept, "instruments": flat}),
                ));
                assert!(
                    reasons.rows().iter().any(|reason| reason.has(words)),
                    "{}",
                    reasons
                );
            }
            let wait = action(
                "wait",
                json!([adjust("height", json!(1), json!({}))]),
                json!({}),
            );
            {
                let table = published(
                    &book(
                        "fine",
                        json!([wait, helper]),
                        json!({"resources": kept, "instruments": flat}),
                    ),
                    Dice::Seed(1),
                    &Value::Null,
                    &Value::Null,
                );
                assert!(table.offers("ada").has("wait"));
            }
        }
    }
}

/// The offer is drawn before the target is picked, so this could never be played.
#[test]
fn a_requirement_cannot_read_a_seat_that_is_not_chosen_yet() {
    let reasons = refused_publication(&crew_book(
        "guess",
        true,
        json!({"available": calc("lt", json!([ref_to("aim.resource.height"), 6]), json!({}))}),
    ));
    assert!(
        reasons
            .rows()
            .iter()
            .any(|reason| reason.has("another seat's number")),
        "{}",
        reasons
    );
}

#[test]
fn a_book_cannot_reach_a_balance_its_owner_did_not_open() {
    assert!(refused_publication(&crew_book("closed", false, json!({}))).truthy());
}

/// Nobody else may answer Ada's question, and the lift lands once on the seat she chose.
#[test]
fn only_the_asking_seat_answers_and_the_lift_lands_once() {
    let ask = action(
        "lift",
        json!([
            {
                "op": "choice",
                "as": "grip",
                "options": [{"id": "hold", "label": "Hold"}, {"id": "let", "label": "Let go"}]
            },
            adjust("height", json!(3), json!({"target": "other"}))
        ]),
        json!({"target": "other_actor", "cost": [{"resource": "rope", "amount": 1}]}),
    );
    {
        let table = published(
            &book(
                "pause",
                json!([ask]),
                json!({
                    "resources": [
                        resource("rope", 2, 9, "personal", json!({})),
                        resource("height", 0, 9, "personal", json!({"other_write": true}))
                    ]
                }),
            ),
            Dice::Seed(1),
            &Value::Null,
            &Value::Null,
        );
        table.play("lift", "ada", json!({"target": "bo"}));
        assert_eq!(table.balance("height", "bo"), 0);
        table.reload();
        denied(|| table.play("lift", "bo", json!({"target": "ada"})));
        table.answer("Hold", "ada");
        assert_eq!(
            json!([table.balance("rope", "ada"), table.balance("height", "bo")]),
            json!([1, 3])
        );
        table.proof();
    }
}
