//! M12 part 2. Characters roll against each other, others help, a score is read
//! off the author's own results, and a player risks what they have won.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    roll, total, Project,
};
use crate::table::*;
use crate::written::in_case;

fn item(field: &str) -> Value {
    json!({"item": field})
}

fn contest(name: &str, from: Value, more: Value) -> Value {
    let row = json!({"op": "contest", "as": name, "from": from, "count": lit(1), "sides": lit(20)});
    merged(row, more)
}

fn grade(name: &str, value: Value, bands: Value) -> Value {
    json!({"op": "grade", "as": name, "value": value, "bands": bands})
}

fn came_up(name: &str, band: &str) -> Value {
    json!({"graded": name, "is": band})
}

fn parts() -> Value {
    json!({"resources": [
        resource("skill", 2, 9, "personal", json!({"other_write": true})),
        resource("fame", 0, 99, "personal", json!({"other_write": true})),
    ]})
}

fn three(steps: Value, dice: Dice) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat)}));
    let acts = json!([
        action("try", steps, json!({})),
        action("learn", json!([adjust("skill", 1, json!({}))]), json!({})),
    ]);
    published(
        &book("trials", acts, parts()),
        dice,
        &json!(seats),
        &Value::Null,
    )
}

#[test]
fn two_roll_against_each_other_and_a_tie_goes_as_the_author_says() {
    let fame = adjust("fame", 1, json!({"target": {"picked": "duel"}}));
    // Nine and eight, with one more skill for the second of them, is a tie.
    for (ties, dice, held) in [
        ("all", vec![9, 8], [1, 1]),
        ("first", vec![9, 8], [1, 0]),
        ("none", vec![9, 8], [0, 0]),
        ("again", vec![9, 8, 4, 12], [0, 1]),
        ("again", vec![9, 8, 9, 8, 15, 2], [1, 0]),
    ] {
        let _case = in_case(json!({"ties": ties, "dice": dice}));
        let steps = json!([
            contest(
                "duel",
                json!(["self", "target"]),
                json!({
                "bonus": item("resource.skill"), "keep": "best", "ties": ties})
            ),
            fame.clone(),
        ]);
        let table = three(steps, Dice::Faces(dice.clone()));
        table.play("learn", "bo", json!({}));
        table.play("try", "ada", json!({"target": "bo"}));
        assert_eq!(table.drawn().len(), dice.len(), "each throw is made once");
        assert_eq!(table.balance("fame", "ada"), held[0]);
        assert_eq!(table.balance("fame", "bo"), held[1]);
        assert_eq!(table.balance("fame", "cy"), 0, "Cy took no part");
        table.proof();
    }
}

#[test]
fn a_group_passes_when_enough_of_it_reaches_the_number() {
    let steps = json!([
        contest(
            "group",
            json!("everyone"),
            json!({
            "bonus": item("resource.skill"), "keep": "reached", "against": lit(10)})
        ),
        branch(
            calc("gte", json!([{"picked": "group"}, 2]), json!({})),
            json!([adjust("fame", 5, json!({}))]),
            json!([]),
        ),
    ]);
    for (dice, fame) in [([8, 7, 8], 5), ([7, 7, 8], 0)] {
        let table = three(steps.clone(), dice.into());
        table.play("try", "ada", json!({}));
        assert_eq!(table.balance("fame", "ada"), fame);
    }
}

/// The same dice pass or fail by how the author counts help.
#[test]
fn the_same_dice_go_differently_when_help_counts_differently() {
    let ask = json!({"op": "choice", "as": "help", "prompt": "Will you help?", "type": "boolean",
        "ask": {"who": "others"}, "options": [
            {"id": "yes", "label": "Yes", "value": true}, {"id": "no", "label": "No", "value": false}]});
    let best = json!({"op": "gather", "as": "helper", "from": "asked.help.yes",
        "by": item("resource.skill"), "take": lit(1)});
    let each = json!({"asked": "help", "gave": "yes"});
    let skill = json!({"picked": "helper", "do": "sum", "of": item("resource.skill")});
    for (help, steps, fame) in [
        ("each adds one", json!([]), 0),
        ("the best adds their skill", json!([best]), 3),
    ] {
        let _case = in_case(json!({ "help": help }));
        let counts = if steps.rows().is_empty() {
            &each
        } else {
            &skill
        };
        let mut all = vec![ask.clone()];
        all.extend(steps.rows().iter().cloned());
        all.push(roll("effort", 20, 1, json!({})));
        let score = calc("add", json!([total("effort", "sum"), counts]), json!({}));
        all.push(branch(
            calc("gte", json!([score, 12]), json!({})),
            json!([adjust("fame", 3, json!({}))]),
            json!([]),
        ));
        let table = three(json!(all), [9].into());
        table.play("learn", "bo", json!({}));
        table.play("try", "ada", json!({}));
        table.answer("Yes", "bo");
        table.answer("Yes", "cy");
        assert_eq!(table.balance("fame", "ada"), fame);
        table.proof();
    }
}

#[test]
fn a_tie_can_be_a_result_of_its_own() {
    let wins =
        json!({"op": "compare", "as": "edge", "left": total("effort", "sum"), "right": lit(10)});
    let bands = |partial: i64| {
        json!([
            {"id": "critical", "label": "Critical", "when": calc("eq", json!([total("effort", "highest"), 20]), json!({}))},
            {"id": "full", "label": "Full success", "from": lit(1)},
            {"id": "partial", "label": "Partial success", "from": lit(partial)},
            {"id": "miss", "label": "Miss"},
        ])
    };
    let pays = |band: &str, fame: i64| {
        branch(
            came_up("how", band),
            json!([adjust("fame", fame, json!({}))]),
            json!([]),
        )
    };
    for (partial, face, fame) in [
        (0, 20, 9),
        (0, 11, 4),
        (0, 10, 1),
        (0, 9, 0),
        (-2, 8, 1),
        (-2, 7, 0),
    ] {
        let _case = in_case(json!({"partial": partial, "face": face}));
        let steps = json!([
            roll("effort", 20, 1, json!({})),
            wins,
            grade("how", total("edge", "margin"), bands(partial)),
            pays("critical", 9),
            pays("full", 4),
            pays("partial", 1),
        ]);
        let table = three(steps, [face].into());
        table.play("try", "ada", json!({}));
        assert_eq!(table.balance("fame", "ada"), fame);
    }
}

/// Keep what was won so far, or roll again and lose it all on a one.
#[test]
fn a_player_banks_what_they_won_or_risks_it() {
    let set = |value: Value, kind: &str, name: &str| json!({"op": "set", "as": name, "type": kind, "value": value});
    let bank = json!([{"id": "bank", "label": "Bank it", "value": false}, {"id": "risk", "label": "Risk it", "value": true}]);
    let steps = json!([
        set(lit(0), "number", "pot"),
        set(json!({"lit": true, "type": "boolean"}), "boolean", "more"),
        {"op": "repeat", "max": 9, "stop_when": {"not": ref_to("more")}, "steps": [
            roll("luck", 6, 1, json!({})),
            branch(calc("eq", json!([total("luck", "sum"), 1]), json!({})),
                json!([set(lit(0), "number", "pot"), set(json!({"lit": false, "type": "boolean"}), "boolean", "more")]),
                json!([set(calc("add", json!([ref_to("pot"), total("luck", "sum")]), json!({})), "number", "pot"),
                    {"op": "choice", "as": "more", "prompt": "Go on?", "type": "boolean", "options": bank}])),
        ]},
        adjust("fame", ref_to("pot"), json!({})),
    ]);
    let banked = three(steps.clone(), [5, 3, 1].into());
    banked.play("try", "ada", json!({}));
    banked.answer("Risk it", "ada");
    banked.reload();
    banked.answer("Bank it", "ada");
    assert_eq!(banked.balance("fame", "ada"), 8);
    assert_eq!(
        banked.drawn().len(),
        2,
        "a banked result throws nothing more"
    );
    banked.proof();
    let lost = three(steps, [5, 3, 1].into());
    lost.play("try", "ada", json!({}));
    lost.answer("Risk it", "ada");
    lost.answer("Risk it", "ada");
    assert_eq!(lost.balance("fame", "ada"), 0);
    assert_eq!(lost.answers("ada"), json!({}), "nothing is left to risk");
    lost.proof();
}

/// A player stakes any part of what they hold, and no more than that.
#[test]
fn a_wager_is_held_to_what_the_player_has() {
    let stake = json!({"picked": "stake", "do": "sum", "of": item("amount")});
    let steps = json!([
        {"op": "select", "as": "stake", "prompt": "Stake how much?", "from": "self",
            "how": "share", "total": ref_to("resource.skill"), "spare": true},
        adjust("skill", calc("sub", json!([0, stake]), json!({})), json!({})),
        contest("duel", json!("everyone"), json!({"keep": "best", "ties": "none"})),
        {"op": "repeat", "as": "winner", "over": ref_to("duel"), "max": 1, "steps": [
            adjust("fame", calc("mul", json!([stake, 3]), json!({})), json!({}))]},
    ]);
    let table = three(steps, [4, 19, 3].into());
    table.play("try", "ada", json!({}));
    let row = table.view("ada")["actions"]
        .rows()
        .iter()
        .find(|row| row["pick"].is_object())
        .cloned()
        .unwrap();
    let put = |amount: i64| json!({"picked": [{"id": "ada", "amount": amount}], "command_id": format!("stake-{amount}")});
    table.refuse(row["id"].s(), "ada", put(3));
    table.refuse(row["id"].s(), "bo", put(1));
    table.play(row["id"].s(), "ada", put(2));
    assert_eq!(table.balance("skill", "ada"), 0);
    assert_eq!(table.balance("fame", "ada"), 6);
    table.proof();
}

#[test]
fn a_contest_or_a_result_that_cannot_work_is_not_published() {
    let said = |steps: Value| {
        text(refused_publication(&book(
            "broken",
            json!([action("try", steps, json!({}))]),
            parts(),
        )))
    };
    for (steps, why) in [
        (
            json!([contest(
                "duel",
                json!("everyone"),
                json!({"keep": "reached"})
            )]),
            "what number",
        ),
        (
            json!([contest(
                "duel",
                json!("everyone"),
                json!({"mode": "successes"})
            )]),
            "what face",
        ),
        (
            json!([
                roll("luck", 6, 2, json!({})),
                contest("duel", json!("roll.luck"), json!({}))
            ]),
            "only characters",
        ),
        (
            json!([grade(
                "how",
                lit(1),
                json!([{"id": "any"}, {"id": "never", "from": lit(3)}])
            )]),
            "never come up",
        ),
        (
            json!([
                grade("how", lit(1), json!([{"id": "any"}])),
                branch(
                    came_up("how", "best"),
                    json!([adjust("fame", 1, json!({}))]),
                    json!([])
                )
            ]),
            "an earlier step can give",
        ),
    ] {
        let found = said(steps);
        assert!(found.contains(why), "{why}: {found}");
    }
}
